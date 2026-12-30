using System.Net.Http.Headers;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

/// <summary>One reading of a post's numbers. A number the platform does not give is null, never 0.</summary>
public class StatSnap
{
    public DateTimeOffset T { get; set; }
    public long? Views { get; set; }
    public long? Likes { get; set; }
    public long? Comments { get; set; }
    public long? Shares { get; set; }
}

public class PostStats
{
    public List<StatSnap> Snaps { get; set; } = [];
    public DateTimeOffset? Next { get; set; }        // earliest next automatic read
    public int Fails { get; set; }                   // errors in a row, for the back-off
    public string State { get; set; } = "";          // "" | ok | reconnect | permission | gone | error
    public string? Missing { get; set; }             // the permission whose numbers are missing from a partial read
    I18nText? _error;
    [JsonIgnore] public I18nText? ErrorInfo { get => _error; set => _error = value; }
    public string? Error
    {
        get => _error?.Text;
        set => _error = value is null ? null : new(value, _error?.Code, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode
    {
        get => _error?.Code;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", value, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string[]? ErrorArgs
    {
        get => _error?.Args;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", _error?.Code, value);
    }
    public void SetError(I18nText? t) => _error = t;
}

/// <summary>social/stats.json: the switch, the readings per post id, and the pause a platform asked for.</summary>
public class PostStatsFile
{
    public bool Enabled { get; set; } = true;
    public Dictionary<string, PostStats> Posts { get; set; } = [];
    public Dictionary<string, DateTimeOffset> PausedUntil { get; set; } = [];
    public Dictionary<string, int> RateHits { get; set; } = [];
}

public record StatsSettings(bool? Enabled);

/// <summary>
/// Reads views / likes / comments / shares of the posts this app published, with the user's own connection and the
/// platforms' official APIs only (never tried against the real platforms: tests use a local fake). Nothing is sent while
/// no platform is connected or the switch is off. Each post is read at most every StatsEverySeconds (default 4 h) during
/// StatsDays (default 30) after publishing; errors back off, a rate-limit answer pauses the whole platform.
/// </summary>
public class SocialStats(SocialStore store, SocialApi api, SocialSessions sessions, IConfiguration cfg) : BackgroundService
{
    static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(60) };
    static readonly TimeSpan Day = TimeSpan.FromDays(1), MaxWait = TimeSpan.FromDays(1);
    public const int MaxSnaps = 200, MinPosts = 10, MinPerSlot = 3;
    public static readonly Dictionary<string, string> Names = new() { ["youtube"] = "YouTube", ["facebook"] = "Facebook Page", ["instagram"] = "Instagram", ["threads"] = "Threads" };
    /* how much each platform gives with the permissions the connect guide asks for (see the report / help text) */
    public static readonly Dictionary<string, string> Support = new() { ["youtube"] = "yes", ["facebook"] = "partial", ["instagram"] = "partial", ["threads"] = "scope" };

    readonly SemaphoreSlim running = new(1, 1);
    readonly object manualGate = new();
    DateTimeOffset lastManual = DateTimeOffset.MinValue;

    TimeSpan Sec(string key, double def) => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:" + key], System.Globalization.CultureInfo.InvariantCulture, out var s) && s >= 0 ? s : def);
    TimeSpan Every => Sec("StatsEverySeconds", 4 * 3600);
    TimeSpan MinGap => Sec("StatsMinSeconds", 15 * 60);       // two readings of one post are never closer, even on "update now"
    TimeSpan Cooldown => Sec("StatsCooldownSeconds", 5 * 60);
    TimeSpan Backoff => Sec("StatsBackoffSeconds", 15 * 60);
    TimeSpan Window => TimeSpan.FromDays(double.TryParse(cfg["VideoTranslator:Social:StatsDays"], System.Globalization.CultureInfo.InvariantCulture, out var d) && d > 0 ? d : 30);

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        var tick = Sec("StatsTickSeconds", 60);
        if (tick <= TimeSpan.Zero) tick = TimeSpan.FromSeconds(60);
        while (!stop.IsCancellationRequested)
        {
            try { await Task.Delay(tick, stop); } catch (OperationCanceledException) { return; }
            try { await Round(false); } catch (Exception e) { Console.Error.WriteLine("social stats: " + e.Message); }
        }
    }

    public void SetEnabled(bool on) => store.ChangeStats(f => f.Enabled = on);

    /// <summary>"Update now" that could not run (stats.json not writable) does not start the cooldown.</summary>
    public void ManualFailed() { lock (manualGate) lastManual = DateTimeOffset.MinValue; }

    /// <summary>"Update now": false and the seconds left while the cooldown runs.</summary>
    public bool TryManual(out int left)
    {
        lock (manualGate)
        {
            var wait = lastManual + Cooldown - DateTimeOffset.Now;
            left = (int)Math.Ceiling(wait.TotalSeconds);
            if (left > 0) return false;
            lastManual = DateTimeOffset.Now;
            return true;
        }
    }

    HashSet<string> Connected()
    {
        var set = new HashSet<string>();
        if (store.Account("youtube")?.ContainsKey("refresh_token") == true) set.Add("youtube");
        if (store.Account("facebook") is { } fb) { set.Add("facebook"); if (fb.ContainsKey("ig_id")) set.Add("instagram"); }
        if (store.Account("threads") is not null) set.Add("threads");
        return set;
    }

    /// <summary>The account was connected again after this read was refused for its sign-in or permission: no need to wait out MaxWait.</summary>
    bool Reconnected(string platform, PostStats s) => s.State is "reconnect" or "permission" && s.Next is { } next
        && long.TryParse(store.Account(platform == "instagram" ? "facebook" : platform)?.GetValueOrDefault("connected_at"), out var at) && at >= (next - MaxWait).ToUnixTimeSeconds();

    static bool Published(SocialPost p) => p.Status == "done" && !p.Added && !string.IsNullOrEmpty(p.RemoteId) && Names.ContainsKey(p.Platform);

    /// <summary>One pass over the due posts; force = "update now" (ignores the schedule and error back-off, never MinGap or a platform's pause).</summary>
    public async Task<int> Round(bool force)
    {
        await running.WaitAsync();
        try
        {
            var file = store.Stats();
            if (!file.Enabled) return 0;
            var connected = Connected();
            if (connected.Count == 0) return 0;
            var now = DateTimeOffset.Now;
            var posts = store.Posts();
            var gone = file.Posts.Keys.Except(posts.Select(p => p.Id)).ToList(); // deleted from the list: their numbers go too
            if (gone.Count > 0) store.ChangeStats(f => { foreach (var id in gone) f.Posts.Remove(id); return true; });
            var due = posts.Where(p => Published(p) && connected.Contains(p.Platform) && now - p.PublishAt <= Window).Where(p =>
            {
                var s = file.Posts.GetValueOrDefault(p.Id);
                // a reading "in the future" or a Next further than MaxWait: the clock was set back since, and it must not stop the reads until the clock catches up
                if (s?.Snaps.LastOrDefault()?.T is { } last && last <= now && now - last < MinGap) return false;
                return force || s?.Next is null || s.Next <= now || s.Next > now + Max(MaxWait, Every) || Reconnected(p.Platform, s);
            }).ToList();
            var read = 0; var writable = false;
            foreach (var g in due.GroupBy(p => p.Platform))
            {
                if (file.PausedUntil.TryGetValue(g.Key, out var until) && until > now) continue;
                // before the first request: numbers that cannot be stored are not asked for (stats.json read-only or held by another program throws here)
                if (!writable) writable = store.ChangeStats(f => true);
                foreach (var chunk in g.Chunk(g.Key == "youtube" ? 50 : 1)) // YouTube reads up to 50 videos in one call
                {
                    var (ok, go) = await Read(g.Key, chunk);
                    read += ok;
                    if (!go) break; // rate limit or a connection that no longer works: nothing more for this platform now
                }
            }
            return read;
        }
        finally { running.Release(); }
    }

    sealed class StatsFail(string kind, TimeSpan? wait, string detail) : Exception(detail)
    {
        public string Kind => kind;
        public TimeSpan? Wait => wait;
    }

    /// <summary>Reads one chunk: (posts read, whether to go on with this platform).</summary>
    async Task<(int, bool)> Read(string platform, SocialPost[] chunk)
    {
        var now = DateTimeOffset.Now;
        try
        {
            var got = await Fetch(platform, chunk);
            var ok = 0;
            store.ChangeStats(f =>
            {
                f.RateHits.Remove(platform);
                foreach (var p in chunk)
                {
                    var s = f.Posts.TryGetValue(p.Id, out var x) ? x : f.Posts[p.Id] = new PostStats();
                    if (got.TryGetValue(p.RemoteId!, out var r))
                    {
                        r.Snap.T = now;
                        s.Snaps.Add(r.Snap); Thin(s.Snaps);
                        s.State = "ok"; s.Missing = r.Missing; s.Fails = 0; s.Next = now + Every; s.SetError(null);
                        ok++;
                    }
                    else { s.State = "gone"; s.Next = now + MaxWait; s.SetError(I18n.Of("STATS_POST_NOT_FOUND", "Nền tảng không còn thấy bài này (đã xoá hoặc đổi sang riêng tư?)")); }
                }
                return true;
            });
            return (ok, true);
        }
        catch (Exception e)
        {
            var fail = e as StatsFail ?? new StatsFail("error", null, e.Message);
            var name = Names[platform];
            store.ChangeStats(f =>
            {
                if (fail.Kind == "rate")
                {
                    var hits = f.RateHits[platform] = f.RateHits.GetValueOrDefault(platform) + 1;
                    var wait = Min(MaxWait, Max(fail.Wait ?? TimeSpan.Zero, Backoff * Math.Pow(2, Math.Min(hits - 1, 10))));
                    f.PausedUntil[platform] = now + wait;
                    return true;
                }
                foreach (var p in chunk)
                {
                    var s = f.Posts.TryGetValue(p.Id, out var x) ? x : f.Posts[p.Id] = new PostStats();
                    s.State = fail.Kind; s.Fails++;
                    s.Next = now + (fail.Kind == "error" ? Min(MaxWait, Backoff * Math.Pow(2, Math.Min(s.Fails - 1, 10))) : MaxWait);
                    s.SetError(fail.Kind switch
                    {
                        "reconnect" => I18n.Of("STATS_RECONNECT_PLATFORM", $"Kết nối {name} đã hết hạn hoặc bị thu hồi: kết nối lại ở trang Kết nối tài khoản", name),
                        "permission" => I18n.Of("STATS_PERMISSION_MISSING", $"{name} chưa cho quyền đọc số liệu ({ScopeOf(platform)}): kết nối lại nền tảng này và cấp thêm quyền đó", name, ScopeOf(platform)),
                        "gone" => I18n.Of("STATS_POST_NOT_FOUND", "Nền tảng không còn thấy bài này (đã xoá hoặc đổi sang riêng tư?)"),
                        _ => I18n.Of("STATS_READ_FAILED", "Đọc số liệu lỗi: " + fail.Message, fail.Message),
                    });
                }
                return true;
            });
            return (0, fail.Kind is "error" or "gone");
        }
    }

    static TimeSpan Min(TimeSpan a, TimeSpan b) => a < b ? a : b;
    static TimeSpan Max(TimeSpan a, TimeSpan b) => a > b ? a : b;

    /// <summary>The permission a platform needs for its numbers (beyond what the connect guide already asks for).</summary>
    public static string ScopeOf(string platform) => platform switch
    {
        "youtube" => "youtube.force-ssl", "facebook" => "pages_read_engagement, read_insights", "instagram" => "instagram_basic, instagram_manage_insights", _ => "threads_manage_insights",
    };

    /// <summary>Keeps at most max readings: drops the one in the densest stretch, never the first or the last.</summary>
    public static void Thin(List<StatSnap> l, int max = MaxSnaps)
    {
        while (l.Count > max)
        {
            var at = 1;
            for (var i = 2; i < l.Count - 1; i++) if (l[i + 1].T - l[i - 1].T < l[at + 1].T - l[at - 1].T) at = i;
            l.RemoveAt(at);
        }
    }

    /* ---- the platforms: official endpoints as documented (not tried against the real services) ---- */

    record Got(StatSnap Snap, string? Missing);

    async Task<Dictionary<string, Got>> Fetch(string platform, SocialPost[] chunk)
    {
        var b = api.StatsBase(platform);
        var res = new Dictionary<string, Got>();
        if (platform == "youtube")
        {
            // YouTube Data API v3 videos.list part=statistics (1 quota unit per call, up to 50 ids); scope youtube.force-ssl is accepted
            var url = $"{b}/youtube/v3/videos?part=statistics&id={string.Join(',', chunk.Select(p => Uri.EscapeDataString(p.RemoteId!)))}";
            var (st, body, wait) = await Get(url, await Token("youtube"));
            if (st == 401) (st, body, wait) = await Get(url, await Token("youtube")); // the refresh path: a new access token, once
            Check(st, body, wait);
            foreach (var item in body?["items"] as JsonArray ?? [])
                if ((string?)item?["id"] is { } id && item?["statistics"] is JsonObject s)
                    res[id] = new(new() { Views = Num(s["viewCount"]), Likes = Num(s["likeCount"]), Comments = Num(s["commentCount"]) }, null); // no shares in the Data API
            return res;
        }
        var p = chunk[0]; var id1 = Uri.EscapeDataString(p.RemoteId!);
        if (platform == "threads")
        {
            // Threads API GET /{media-id}/insights; needs threads_basic + threads_manage_insights
            var token = await Token("threads");
            var (st, body, wait) = await Get($"{b}/{id1}/insights?metric=views,likes,replies,reposts,quotes,shares", token);
            Check(st, body, wait);
            var shares = Sum(Metric(body, "reposts"), Metric(body, "quotes"), Metric(body, "shares"));
            res[p.RemoteId!] = new(new() { Views = Metric(body, "views"), Likes = Metric(body, "likes"), Comments = Metric(body, "replies"), Shares = shares }, null);
            return res;
        }
        var fb = await Token("facebook");
        if (platform == "facebook")
        {
            // Graph API Video node: likes / comments with summary (pages_read_engagement); views from /video_insights (read_insights)
            var (st, body, wait) = await Get($"{b}/{id1}?fields=likes.summary(true).limit(0),comments.summary(true).limit(0)", fb);
            Check(st, body, wait);
            var snap = new StatSnap { Likes = Num(body?["likes"]?["summary"]?["total_count"]), Comments = Num(body?["comments"]?["summary"]?["total_count"]) };
            var (st2, body2, wait2) = await Get($"{b}/{id1}/video_insights?metric=total_video_views", fb);
            string? missing = null;
            if (Kind(st2, body2) == "permission") missing = "read_insights"; else { Check(st2, body2, wait2); snap.Views = Metric(body2, "total_video_views"); }
            res[p.RemoteId!] = new(snap, missing);
            return res;
        }
        // Instagram Graph API media node: like_count, comments_count (instagram_basic); views, shares from /insights (instagram_manage_insights)
        {
            var (st, body, wait) = await Get($"{b}/{id1}?fields=like_count,comments_count", fb);
            Check(st, body, wait);
            var snap = new StatSnap { Likes = Num(body?["like_count"]), Comments = Num(body?["comments_count"]) };
            var (st2, body2, wait2) = await Get($"{b}/{id1}/insights?metric=views,shares", fb);
            string? missing = null;
            if (Kind(st2, body2) == "permission") missing = "instagram_manage_insights"; else { Check(st2, body2, wait2); snap.Views = Metric(body2, "views"); snap.Shares = Metric(body2, "shares"); }
            res[p.RemoteId!] = new(snap, missing);
            return res;
        }
    }

    /// <summary>The token through SocialSessions (renewed when due); a sign-in that is gone or revoked becomes "reconnect".</summary>
    async Task<string> Token(string platform)
    {
        try { return await sessions.Token(platform); }
        catch (Exception e) when (I18n.From(e) is { Code: "ACCOUNT_NEEDS_RECONNECT_CONNECTIONS_TAB" or "NOT_CONNECTED_CONNECTIONS_TAB" or "NOT_SIGNED_IN_TO_GOOGLE" }
            or { Code: "SERVER_RETURNED_3", Args: ["400" or "401", ..] })
        { throw new StatsFail("reconnect", null, e.Message); } // Google: invalid_grant (revoked or expired sign-in)
    }

    static async Task<(int, JsonNode?, TimeSpan?)> Get(string url, string token)
    {
        using var req = new HttpRequestMessage(HttpMethod.Get, url) { Headers = { Authorization = new AuthenticationHeaderValue("Bearer", token) } };
        using var r = await Http.SendAsync(req);
        var text = await r.Content.ReadAsStringAsync();
        JsonNode? body = null;
        try { body = text.Length > 0 ? JsonNode.Parse(text) : null; } catch (System.Text.Json.JsonException) { }
        TimeSpan? wait = r.Headers.RetryAfter is { } ra ? ra.Delta ?? (ra.Date is { } at ? at - DateTimeOffset.UtcNow : null) : null;
        return ((int)r.StatusCode, body, wait);
    }

    /// <summary>What an answer means, from the HTTP status and the platform's own error code (Meta: 190 token, 10/200-299 permission, 4/17/32/613 rate).</summary>
    static string Kind(int status, JsonNode? body)
    {
        if (status is >= 200 and < 300) return "ok";
        var e = body?["error"] as JsonObject;
        var code = (int)(Num(e?["code"]) ?? 0);
        var reason = (string?)(e?["errors"] as JsonArray)?.FirstOrDefault()?["reason"] ?? "";
        if (status == 429 || code is 4 or 17 or 32 or 613 || code is >= 80001 and <= 80014 || reason is "quotaExceeded" or "rateLimitExceeded" or "userRateLimitExceeded") return "rate";
        if (status == 401 || code == 190) return "reconnect";
        if (status == 403 || code == 10 || code is >= 200 and <= 299 || reason == "insufficientPermissions") return "permission";
        if (status == 404) return "gone";
        return "error";
    }

    static void Check(int status, JsonNode? body, TimeSpan? wait)
    {
        var kind = Kind(status, body);
        if (kind == "ok") return;
        var msg = (string?)(body?["error"] is JsonObject e ? e["message"] : null) ?? ("HTTP " + status);
        throw new StatsFail(kind, wait, msg.Length > 200 ? msg[..200] : msg);
    }

    static long? Num(JsonNode? n) => n is JsonValue v
        ? v.TryGetValue<long>(out var l) ? l : v.TryGetValue<double>(out var d) ? (long)d : v.TryGetValue<string>(out var s) && long.TryParse(s, out l) ? l : null
        : null;

    /// <summary>A metric of an insights answer: data[name].values[0].value, or total_value.value.</summary>
    static long? Metric(JsonNode? body, string name) =>
        (body?["data"] as JsonArray)?.FirstOrDefault(m => (string?)m?["name"] == name) is { } m ? Num(m["total_value"]?["value"]) ?? Num((m["values"] as JsonArray)?.FirstOrDefault()?["value"]) : null;

    static long? Sum(params long?[] xs) => xs.Any(x => x is not null) ? xs.Sum(x => x ?? 0) : null;

    /* ---- what the page shows ---- */

    /// <summary>Views about a day after publishing: the reading nearest to 24 h, if one lies between 12 h and 36 h.</summary>
    public static long? ViewsAtDay(SocialPost p, PostStats? s) => s?.Snaps
        .Where(x => x.Views is not null && Math.Abs((x.T - p.PublishAt - Day).TotalHours) <= 12)
        .OrderBy(x => Math.Abs((x.T - p.PublishAt - Day).Ticks)).FirstOrDefault()?.Views;

    /// <summary>Average 24 h views per weekday x hour of publishing (this machine's time), only slots with MinPerSlot posts, and nothing below MinPosts posts.</summary>
    public static object Best(IEnumerable<SocialPost> posts, PostStatsFile f)
    {
        var rows = posts.Where(Published).Select(p => (p, v: ViewsAtDay(p, f.Posts.GetValueOrDefault(p.Id)))).Where(x => x.v is not null).ToList();
        var slots = rows.GroupBy(x => (d: (int)x.p.PublishAt.ToLocalTime().DayOfWeek, h: x.p.PublishAt.ToLocalTime().Hour))
            .Where(g => g.Count() >= MinPerSlot)
            .Select(g => new { weekday = g.Key.d, hour = g.Key.h, avg = Math.Round(g.Average(x => (double)x.v!.Value), 1), n = g.Count() })
            .OrderByDescending(s => s.avg).ThenByDescending(s => s.n).Take(5).ToList();
        if (rows.Count < MinPosts) slots.Clear(); // too little data: say so, never guess
        return new { posts = rows.Count, slots };
    }

    public object View()
    {
        var f = store.Stats(); var posts = store.Posts().Where(Published).ToList();
        var connected = Connected();
        int left; lock (manualGate) left = Math.Max(0, (int)Math.Ceiling((lastManual + Cooldown - DateTimeOffset.Now).TotalSeconds));
        return new
        {
            enabled = f.Enabled, everyHours = Every.TotalHours, days = Window.TotalDays, minPosts = MinPosts, minPerSlot = MinPerSlot, cooldownLeft = left,
            connected, support = Support, paused = f.PausedUntil.Where(kv => kv.Value > DateTimeOffset.Now).ToDictionary(),
            posts = posts.OrderByDescending(p => p.PublishAt).Select(p =>
            {
                var s = f.Posts.GetValueOrDefault(p.Id);
                return new { p.Id, p.Platform, p.Title, p.Description, p.Link, p.PublishAt, state = s?.State ?? "", missing = s?.Missing, error = s?.Error, errorCode = s?.ErrorCode, errorArgs = s?.ErrorArgs, snaps = s?.Snaps ?? [] };
            }),
            best = new[] { "all" }.Concat(Names.Keys).ToDictionary(k => k, k => Best(k == "all" ? posts : posts.Where(p => p.Platform == k), f)),
        };
    }
}
