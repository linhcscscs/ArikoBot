using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using Microsoft.AspNetCore.DataProtection;

public class SocialPost
{
    public string Id { get; set; } = "";
    public string Platform { get; set; } = "";      // youtube | facebook | instagram | threads
    public string Video { get; set; } = "";         // full path on this machine
    public string VideoUrl { get; set; } = "";      // threads only: it cannot take a file, only a public address
    public string Title { get; set; } = "";
    public string Description { get; set; } = "";
    public string Comment { get; set; } = "";       // posted under the new video (affiliate link goes here)
    public string Privacy { get; set; } = "public"; // youtube only
    public bool MadeForKids { get; set; }
    public bool Synthetic { get; set; }             // youtube "altered or synthetic content" declaration
    public DateTimeOffset PublishAt { get; set; }
    /// <summary>youtube only (2.1 F1): the video is uploaded at once and the platform publishes it at PublishAt (status.publishAt in the upload); the post stays "scheduled" until its upload is through.</summary>
    public bool PlatformScheduled { get; set; }
    public string Status { get; set; } = "scheduled"; // scheduled | uploading | done | error | missed
    public string CommentStatus { get; set; } = "";   // "" | done | error
    public string? RemoteId { get; set; }
    public string Link { get; set; } = "";            // permanent https address of the published post ("" when the platform did not give one)
    public bool Added { get; set; }                   // an existing post the user added by its link: the app did not upload it
    public string? Error { get; set; }
    /// <summary>How many times the post, or then its comment, was sent: a client confirming an unsure post says what it saw (retry?seen=) and is refused when another try came since.</summary>
    public int Tries { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? ErrorCode { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string[]? ErrorArgs { get; set; }
    public void SetError(I18nText? t) { Error = t?.Text; ErrorCode = t?.Code; ErrorArgs = t?.Args; }
    /// <summary>The post (or, on a published post, its first comment) may be online already: it is sent again only when the user says so after checking the page (never by itself).</summary>
    [JsonIgnore] public bool Unsure => (ErrorCode is "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE" or "APP_CLOSED_WHILE_POSTING_CHECK_PAGE")
        && (Status == "error" || Status == "done" && CommentStatus == "error");
    /// <summary>Only in GET /api/social/posts, never stored: "reconnect" | "expires" when the account cannot post it at its time (SocialSessions.Risk).</summary>
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? SessionRisk { get; set; }
}

public record AffiliateTemplate(string Name, string Template, string Disclosure);

/// <summary>The first comment a new post starts with: one text for all, and per platform ("" = the common one).</summary>
public class CommentDefaults
{
    public string? Comment { get; set; } = "";
    public Dictionary<string, string>? Platforms { get; set; } = [];
}

/// <summary>Accounts, scheduled posts and affiliate templates, kept in DataDir/social on this machine. Tokens are encrypted.</summary>
public class SocialStore(JobRunner runner, IDataProtectionProvider dp, IConfiguration cfg)
{
    readonly IDataProtector protector = dp.CreateProtector("VideoTranslator.Social");
    readonly object gate = new();
    static readonly JsonSerializerOptions Json = new() { WriteIndented = true };
    string Dir => Path.Combine(runner.DataDir, "social");

    /// <summary>
    /// A file that is not what the app wrote (a sync conflict, a hand edit): one that is not JSON, or holds null, is kept as "name.bad" and read
    /// as empty (SafeFile.Load: never saved over); an empty entry or field in it is read as nothing. A file in use still throws IOException.
    /// </summary>
    T Load<T>(string name) where T : class, new()
    {
        try { return Repaired(SafeFile.Load<T>(Path.Combine(Dir, name)) ?? new T()); }
        catch (IOException e) when (e.InnerException is JsonException) { Console.Error.WriteLine("social: " + e.Message); return new T(); }
    }

    static T Repaired<T>(T value)
    {
        switch (value)
        {
            case List<SocialPost> posts:
                posts.RemoveAll(p => p?.Id is not { Length: > 0 }); // without its id nothing can be done with it
                foreach (var p in posts)
                {
                    p.Platform ??= ""; p.Video ??= ""; p.VideoUrl ??= ""; p.Title ??= ""; p.Description ??= ""; p.Comment ??= "";
                    p.Privacy ??= "public"; p.Status ??= ""; p.CommentStatus ??= ""; p.Link ??= "";
                }
                break;
            case List<AffiliateTemplate> templates:
                templates.RemoveAll(t => t?.Name is null || t.Template is null);
                for (var i = 0; i < templates.Count; i++) if (templates[i].Disclosure is null) templates[i] = templates[i] with { Disclosure = "" };
                break;
            case Dictionary<string, string> accounts:
                foreach (var k in accounts.Where(a => a.Value is null).Select(a => a.Key).ToList()) accounts.Remove(k);
                break;
            case PostStatsFile stats:
                stats.Posts ??= []; stats.PausedUntil ??= []; stats.RateHits ??= [];
                foreach (var k in stats.Posts.Where(s => s.Value is null).Select(s => s.Key).ToList()) stats.Posts.Remove(k);
                foreach (var s in stats.Posts.Values) { s.Snaps = [.. (s.Snaps ?? []).OfType<StatSnap>()]; s.State ??= ""; }
                break;
        }
        return value;
    }

    void Save<T>(string name, T value)
    {
        Directory.CreateDirectory(Dir);
        var p = Path.Combine(Dir, name);
        SafeFile.Write(p, JsonSerializer.Serialize(value, Json)); // a crash never leaves half a file
    }

    TResult Change<T, TResult>(string name, Func<T, TResult> f) where T : class, new()
    {
        lock (gate) { var v = Load<T>(name); var r = f(v); Save(name, v); return r; }
    }

    /* accounts: platform -> {field: value}; secret fields are encrypted on disk */
    public Dictionary<string, string>? Account(string platform)
    {
        lock (gate)
        {
            if (!Load<Dictionary<string, string>>("accounts.json").TryGetValue(platform, out var blob)) return null;
            try { return JsonSerializer.Deserialize<Dictionary<string, string>>(protector.Unprotect(blob)); }
            catch (CryptographicException) { return null; } // copied from another machine/user: connect again
        }
    }
    public void SetAccount(string platform, Dictionary<string, string>? fields) => Change<Dictionary<string, string>, bool>("accounts.json", a =>
    {
        if (fields is null) a.Remove(platform); else a[platform] = protector.Protect(JsonSerializer.Serialize(fields));
        return true;
    });
    /// <summary>Read, change and write one account in one locked step (a renewed token is never lost to a parallel write); f false = leave it.</summary>
    public bool ChangeAccount(string platform, Func<Dictionary<string, string>, bool> f)
    {
        lock (gate)
        {
            var all = Load<Dictionary<string, string>>("accounts.json");
            if (!all.TryGetValue(platform, out var blob)) return false;
            Dictionary<string, string> a;
            try { a = JsonSerializer.Deserialize<Dictionary<string, string>>(protector.Unprotect(blob))!; }
            catch (CryptographicException) { return false; }
            if (!f(a)) return false;
            all[platform] = protector.Protect(JsonSerializer.Serialize(a));
            Save("accounts.json", all);
            return true;
        }
    }

    public List<SocialPost> Posts() { lock (gate) return Load<List<SocialPost>>("posts.json"); }
    /// <summary>All of them in one write: a failure stores none, so the same Add tried again never schedules a platform twice.</summary>
    public void Add(IEnumerable<SocialPost> posts) => Change<List<SocialPost>, bool>("posts.json", l => { l.AddRange(posts); return true; });
    public bool Update(string id, Action<SocialPost> f) => Change<List<SocialPost>, bool>("posts.json", l =>
    {
        var p = l.Find(x => x.Id == id); if (p is null) return false; f(p); return true;
    });
    public bool Remove(string id) => Change<List<SocialPost>, bool>("posts.json", l => l.RemoveAll(x => x.Id == id && x.Status != "uploading") > 0);
    /// <summary>Adds p unless the list already holds the same post of the platform; returns the one kept.</summary>
    public SocialPost Keep(SocialPost p) => Change<List<SocialPost>, SocialPost>("posts.json", l =>
    {
        var old = l.Find(x => x.Platform == p.Platform && x.RemoteId == p.RemoteId);
        if (old is null) l.Add(p);
        return old ?? p;
    });

    /* The posts whose upload started: id -> [unix seconds, the post's Tries at that start], kept OUTSIDE the data folder. The data folder may sit in
       OneDrive or come back from a backup: a posts.json that went back to an older copy shows a published post as "scheduled" (or failed) again,
       and it would go up a second time. A post whose Tries in the list is lower than here was sent since that copy: it is not sent again by itself. */
    static readonly TimeSpan StartedKept = TimeSpan.FromDays(30);
    readonly object startedGate = new();
    /// <summary>VideoTranslator:LocalStateDir, else a folder of this Windows user (never synced) named after the data folder, so two data folders do not mix.</summary>
    string StartedFile
    {
        get
        {
            if (cfg["VideoTranslator:LocalStateDir"] is { Length: > 0 } set) return Path.Combine(set, "started-posts.json");
            var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
            if (local == "") return Path.Combine(Dir, "started-posts.json"); // no per-user folder (a service account): beside the list, better than nothing
            return Path.Combine(local, "VideoTranslator", "state-" + LocalState.Name(runner.DataDir), "started-posts.json"); // the name the data folder keeps, also after it was moved
        }
    }
    /// <summary>
    /// Under this name: [unix seconds] of the moment the file was found damaged (cut short, not JSON, null). Which posts were sent is then not known
    /// any more, and reading it as "none" would let a post from an older copy of the list go out again. The damaged file is kept as "name.bad";
    /// until the note is dropped with the old entries, a post that was tried before and has no entry of its own counts as sent since (StartedSince),
    /// and so does one that was never tried and whose time was before that moment: an older copy of the list holds a sent post as "scheduled", tries 0.
    /// The moment is written down when the damage is found, so that it does not move with every read and the posts asked for later go out by themselves.
    /// </summary>
    const string Lost = "?";
    Dictionary<string, long[]> Started()
    {
        if (!File.Exists(StartedFile)) return [];
        try { return (JsonSerializer.Deserialize<Dictionary<string, long[]>>(File.ReadAllText(StartedFile)) ?? throw new JsonException("null")).Where(kv => kv.Value is not null).ToDictionary(); }
        catch (JsonException)
        {
            try { File.Copy(StartedFile, StartedFile + ".bad", true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            var lost = new Dictionary<string, long[]> { [Lost] = [DateTimeOffset.UtcNow.ToUnixTimeSeconds()] };
            // not written: the moment is "now" at every read, and every post that is due asks (the side on which nothing is sent twice)
            try { SafeFile.Write(StartedFile, JsonSerializer.Serialize(lost)); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            return lost;
        }
    }
    /// <summary>The upload of this post started after the copy of the list that p comes from was written: the list went back to an older copy.</summary>
    public bool StartedSince(SocialPost p)
    {
        lock (startedGate)
        {
            var all = Started();
            return all.TryGetValue(p.Id, out var s) ? s.Length > 1 && s[1] > p.Tries
                : all.TryGetValue(Lost, out var lost) && (p.Tries > 0 || lost.Length > 0 && p.PublishAt.ToUnixTimeSeconds() < lost[0]);
        }
    }
    /// <summary>Notes that the upload of p starts now (tries = its Tries); null forgets it, once the user said "post it again" after checking the page. Old entries are dropped.</summary>
    public void SetStarted(string id, int? tries)
    {
        lock (startedGate)
        {
            var all = Started();
            if (tries is null && !all.ContainsKey(id) && !all.ContainsKey(Lost)) return;
            var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
            foreach (var old in all.Where(kv => kv.Value.Length == 0 || now - kv.Value[0] > StartedKept.TotalSeconds).Select(kv => kv.Key).ToList()) all.Remove(old);
            // while the marks are lost, "forgotten" must be written down: without an entry the post would count as sent since, again and again
            if (tries is { } t) all[id] = [now, t]; else if (all.ContainsKey(Lost)) all[id] = [now, 0]; else all.Remove(id);
            Directory.CreateDirectory(Path.GetDirectoryName(StartedFile)!);
            SafeFile.Write(StartedFile, JsonSerializer.Serialize(all));
        }
    }
    /* Another machine on this data folder (OneDrive, a shared folder): server.lock stops a second server on THIS machine only, and two machines
       each running the schedule could post a post twice. Each server rewrites machines/<its id>.json in the data folder every minute (the
       computer's name and the time); a fresh file of another id is warned about, posting is not blocked. One file per machine: no two machines
       write the same file, so a sync tool has nothing to merge. The id is random and kept beside started-posts.json (never synced). */
    static readonly TimeSpan MachineFresh = TimeSpan.FromMinutes(10);
    record MachineBeat(string Name, long At);
    string MachinesDir => Path.Combine(runner.DataDir, "machines");
    string? machineId;
    string MachineId
    {
        get
        {
            if (machineId is not null) return machineId;
            var local = Path.GetDirectoryName(StartedFile)!;
            // no per-user folder: an id file beside the list would be shared by every machine, so the computer's name stands in
            if (Path.GetFullPath(local) == Path.GetFullPath(Dir)) return machineId = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(Environment.MachineName)))[..16].ToLowerInvariant();
            var file = Path.Combine(local, "machine-id");
            try { if (File.ReadAllText(file).Trim() is { Length: 16 } kept && kept.All(char.IsAsciiHexDigitLower)) return machineId = kept; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            var made = Convert.ToHexString(RandomNumberGenerator.GetBytes(8)).ToLowerInvariant();
            Directory.CreateDirectory(local);
            SafeFile.Write(file, made);
            return machineId = made;
        }
    }
    /// <summary>Tells the other machines this one runs now; drops the files of machines silent for 10 minutes.</summary>
    public void Beat()
    {
        Directory.CreateDirectory(MachinesDir);
        SafeFile.Write(Path.Combine(MachinesDir, MachineId + ".json"), JsonSerializer.Serialize(new MachineBeat(Environment.MachineName, DateTimeOffset.UtcNow.ToUnixTimeSeconds())));
        foreach (var (file, beat) in Beats())
            if (beat is null || DateTimeOffset.UtcNow.ToUnixTimeSeconds() - beat.At > MachineFresh.TotalSeconds)
                try { File.Delete(file); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }
    IEnumerable<(string File, MachineBeat? Beat)> Beats()
    {
        if (!Directory.Exists(MachinesDir)) yield break;
        foreach (var f in Directory.GetFiles(MachinesDir, "*.json"))
        {
            MachineBeat? b = null;
            try { b = JsonSerializer.Deserialize<MachineBeat>(File.ReadAllText(f)); } catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException) { }
            yield return (f, b);
        }
    }
    /// <summary>The names of the other machines that ran on this data folder in the last 10 minutes (a clock up to 10 minutes ahead counts too).</summary>
    public List<string> OtherMachines()
    {
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        return [.. Beats().Where(x => x.Beat is { Name.Length: > 0 } b && Math.Abs(now - b.At) <= MachineFresh.TotalSeconds
            && !Path.GetFileNameWithoutExtension(x.File).Equals(MachineId, StringComparison.OrdinalIgnoreCase)).Select(x => x.Beat!.Name).Distinct().Order()];
    }
    public static I18nText OtherMachine(string names) => I18n.Of("OTHER_MACHINE_SAME_DATA", $"Máy {names} cũng đang mở app với thư mục dữ liệu này (OneDrive hoặc thư mục dùng chung): hai máy cùng chạy lịch có thể đăng một bài hai lần. Chỉ để app mở trên một máy.", names);

    const string OlderCopy = "danh sách bài đã quay về một bản cũ hơn, sau khi bài này được gửi đi";
    /// <summary>The error of a post that StartedSince: it may be online, so it is "check the page" as any unsure post (SocialPost.Unsure).</summary>
    public static I18nText Restored() => I18n.Of("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", $"Không rõ đã đăng được chưa ({OlderCopy}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", OlderCopy);

    public CommentDefaults Defaults() { lock (gate) return Load<CommentDefaults>("comment.json"); }
    public void SetDefaults(CommentDefaults d) { lock (gate) Save("comment.json", d); }

    /* post statistics (SocialStats.cs): their own file beside posts.json, so posts.json stays small */
    public PostStatsFile Stats() { lock (gate) return Load<PostStatsFile>("stats.json"); }
    public TResult ChangeStats<TResult>(Func<PostStatsFile, TResult> f) => Change("stats.json", f);

    public List<AffiliateTemplate> Templates() { lock (gate) return Load<List<AffiliateTemplate>>("affiliate.json"); }
    public void SetTemplate(AffiliateTemplate t) => Change<List<AffiliateTemplate>, bool>("affiliate.json", l => { l.RemoveAll(x => x.Name == t.Name); l.Add(t); return true; });
    public void RemoveTemplate(string name) => Change<List<AffiliateTemplate>, bool>("affiliate.json", l => l.RemoveAll(x => x.Name == name) > 0);

    /// <summary>Template with {url} / {url_enc} wraps the product link; otherwise it is "key=value&amp;..." parameters added to the link.</summary>
    public static string Affiliate(string template, string url, string sub)
    {
        if (!Uri.TryCreate(url.Trim(), UriKind.Absolute, out var u) || (u.Scheme != "http" && u.Scheme != "https"))
            throw new ArgumentException("Link sản phẩm phải bắt đầu bằng http(s)://").With("PRODUCT_LINK_MUST_START_HTTP_S");
        var t = template.Trim().Replace("{sub}", Uri.EscapeDataString(sub.Trim()));
        string result;
        if (t.Contains("{url}") || t.Contains("{url_enc}")) result = t.Replace("{url_enc}", Uri.EscapeDataString(u.AbsoluteUri)).Replace("{url}", u.AbsoluteUri);
        else
        {
            var add = t.TrimStart('?', '&').Split('&', StringSplitOptions.RemoveEmptyEntries);
            var names = add.Select(a => a.Split('=')[0]).ToHashSet();
            var keep = u.Query.TrimStart('?').Split('&', StringSplitOptions.RemoveEmptyEntries).Where(a => !names.Contains(a.Split('=')[0]));
            result = new UriBuilder(u) { Query = string.Join('&', keep.Concat(add)) }.Uri.AbsoluteUri;
        }
        return Uri.TryCreate(result, UriKind.Absolute, out var r) && (r.Scheme == "http" || r.Scheme == "https")
            ? result : throw new ArgumentException("Mẫu link không tạo ra địa chỉ http(s) hợp lệ").With("LINK_TEMPLATE_DOES_NOT_PRODUCE_VALID");
    }
}

/// <summary>Official APIs only: YouTube Data API v3, Facebook / Instagram Graph API, Threads API. Base URLs are configurable for testing.</summary>
public class SocialApi(SocialStore store, SocialSessions sessions, IConfiguration cfg)
{
    // never follows a redirect: a 307/308 would send the whole request again, with the token in its form, to wherever the answer points
    static readonly HttpClient Http = new(new SocketsHttpHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromHours(3) };
    // for the calls that publish (Final): each on its own new connection. A kept connection that died before the first byte of the answer is
    // a reason for the client to send the request again by itself, and a post or comment must reach the platform once
    static readonly HttpClient Once = new(new SocketsHttpHandler { AllowAutoRedirect = false, PooledConnectionLifetime = TimeSpan.Zero }) { Timeout = TimeSpan.FromHours(3) };
    string Base(string key, string def) => cfg["VideoTranslator:Social:" + key] is { Length: > 0 } v ? v.TrimEnd('/') : def;
    public string GoogleAuth => Base("GoogleAuth", "https://accounts.google.com/o/oauth2/v2/auth");
    string GoogleToken => Base("GoogleToken", "https://oauth2.googleapis.com/token");
    string Google => Base("GoogleApi", "https://www.googleapis.com");
    string Graph => Base("GraphApi", "https://graph.facebook.com");
    string GraphVideo => Base("GraphVideoApi", "https://graph-video.facebook.com");
    string RUpload => Base("RUploadApi", "https://rupload.facebook.com");
    string Threads => Base("ThreadsApi", "https://graph.threads.net") + "/v1.0";
    TimeSpan Poll => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:PollSeconds"], out var s) && s > 0 ? s : 10);

    async Task<JsonNode> Get(string url, string token) => await Read(await Http.SendAsync(Bearer(HttpMethod.Get, url, token)));
    static FormUrlEncodedContent Form((string Key, string Value)[] fields) => new(fields.Select(f => KeyValuePair.Create(f.Key, f.Value)));
    static async Task<string> PostForm(string url, params (string Key, string Value)[] fields) => (string)(await Read(await Http.PostAsync(url, Form(fields))))["id"]!;
    static async Task<string> PublishForm(string url, params (string Key, string Value)[] fields) => Id(await Final(() => Once.PostAsync(url, Form(fields))));

    /// <summary>
    /// The id in the answer of a call that published, read without a cast that can throw: the post is online whatever stands there (a number, nothing,
    /// a list), and an exception after the 2xx made it a plain failure that "post now" sends a second time.
    /// </summary>
    static string Id(JsonNode answer) => answer is JsonObject o && o["id"] is JsonValue v ? v.TryGetValue<string>(out var s) ? s : v.ToString() : null!;

    /// <summary>
    /// The call that puts a post or comment online. Without a clear answer (the network dropped, a time-out, a 5xx) it may have worked:
    /// the error then says to check the page before posting again. A connection never made, a refusal (4xx) or a redirect that asks for
    /// the same request elsewhere (307/308: it was not processed there, and it is not followed) is a plain failure. A 301, 302 or 303 does
    /// not say that: 303 "see other" is the answer of a POST that was processed. Not every 4xx is a refusal: 408, 409 and 429 do not
    /// say that nothing was done, and Meta answers 400 with "is_transient": true for a request that may still have gone through
    /// (also written 1 or "true": read as true, the side on which nothing is sent twice).
    /// </summary>
    static async Task<JsonNode> Final(Func<Task<HttpResponseMessage>> send)
    {
        var status = 0;
        try
        {
            using var r = await send();
            var code = (int)r.StatusCode;
            status = code is 301 or 302 or 303 or 408 or 409 or 429 || code is >= 400 and < 500 && Transient(await r.Content.ReadAsStringAsync()) ? 0 : code;
            return await Read(r);
        }
        catch (Exception e) when (status is 0 or < 300 or >= 500 && e is not HttpRequestException
            { HttpRequestError: HttpRequestError.NameResolutionError or HttpRequestError.ConnectionError or HttpRequestError.SecureConnectionError or HttpRequestError.ProxyTunnelError })
        {
            throw new Exception($"Không rõ đã đăng được chưa ({e.Message}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", e).With("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", e.Message);
        }
    }

    static bool Transient(string body)
    {
        try
        {
            return JsonNode.Parse(body) is JsonObject j && j["error"] is JsonObject e && e["is_transient"] is JsonValue v
                && (v.TryGetValue<bool>(out var yes) ? yes : v.TryGetValue<double>(out var n) ? n != 0 : v.TryGetValue<string>(out var s) && s.Trim().ToLowerInvariant() is "true" or "1");
        }
        catch (JsonException) { return false; }
    }

    /// <summary>
    /// Meta processes a video before it can be published: wait for FINISHED. A container that reads PUBLISHED before the app published it is
    /// online by the platform's word: published again it is a second post, and a refused publication was a plain failure that "post now" sent again.
    /// </summary>
    async Task WaitReady(string url, string field, string token)
    {
        for (var end = DateTime.UtcNow.AddMinutes(15); DateTime.UtcNow < end; await Task.Delay(Poll))
        {
            var state = (string?)(await Get(url, token))[field];
            if (state is "FINISHED") return;
            if (state is "PUBLISHED") throw new Exception($"Không rõ đã đăng được chưa ({state}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.").With("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", state);
            if (state is "ERROR" or "EXPIRED") throw new Exception("Máy chủ không xử lý được video (kiểm tra định dạng, độ dài, dung lượng)").With("SERVER_COULD_NOT_PROCESS_VIDEO_CHECK");
        }
        throw new Exception("Chờ máy chủ xử lý video quá 15 phút").With("SERVER_TOOK_OVER_15_MINUTES_PROCESS");
    }

    async Task<string> Instagram(SocialPost p)
    {
        var fb = store.Account("facebook"); var ig = fb?.GetValueOrDefault("ig_id") ?? throw new Exception("Trang Facebook chưa liên kết Instagram").With("FACEBOOK_PAGE_NOT_LINKED_INSTAGRAM");
        var token = await sessions.Token("facebook");
        var caption = string.Join("\n\n", new[] { p.Title, p.Description }.Where(x => x != ""));
        var made = await Read(await Http.PostAsync($"{Graph}/{ig}/media", new FormUrlEncodedContent(new Dictionary<string, string>
        { ["media_type"] = "REELS", ["upload_type"] = "resumable", ["caption"] = caption, ["access_token"] = token })));
        var id = (string)made["id"]!;
        var target = (string?)made["uri"] ?? $"{RUpload}/ig-api-upload/{id}";
        if (!target.StartsWith(RUpload + "/", StringComparison.OrdinalIgnoreCase)) throw new Exception("Địa chỉ tải lên lạ, không gửi token tới đó: " + target).With("UNEXPECTED_UPLOAD_ADDRESS_NOT_SENDING_TOKEN", target);
        await using (var file = File.OpenRead(p.Video))
        {
            var req = new HttpRequestMessage(HttpMethod.Post, target) { Content = new StreamContent(file) };
            req.Headers.TryAddWithoutValidation("Authorization", "OAuth " + token);
            req.Headers.Add("offset", "0");
            req.Headers.Add("file_size", file.Length.ToString());
            await Read(await Http.SendAsync(req));
        }
        await WaitReady($"{Graph}/{id}?fields=status_code", "status_code", token);
        return await PublishForm($"{Graph}/{ig}/media_publish", ("creation_id", id), ("access_token", token));
    }

    /// <summary>A Threads post or (replyTo) reply.</summary>
    async Task<string> Thread(string text, string videoUrl, string? replyTo)
    {
        var a = store.Account("threads") ?? throw new Exception("Chưa kết nối Threads").With("THREADS_NOT_CONNECTED");
        var token = await sessions.Token("threads");
        var fields = new List<(string, string)> { ("text", text), ("access_token", token), ("media_type", videoUrl == "" ? "TEXT" : "VIDEO") };
        if (videoUrl != "") fields.Add(("video_url", videoUrl));
        if (replyTo is not null) fields.Add(("reply_to_id", replyTo));
        var id = await PostForm($"{Threads}/{a["user_id"]}/threads", fields.ToArray());
        if (videoUrl != "") await WaitReady($"{Threads}/{id}?fields=status", "status", token);
        return await PublishForm($"{Threads}/{a["user_id"]}/threads_publish", ("creation_id", id), ("access_token", token));
    }

    public async Task<(string Id, string Name)> ThreadsUser(string token)
    {
        var me = await Get($"{Threads}/me?fields=id,username", token);
        return ((string)me["id"]!, (string)me["username"]!);
    }

    /* read-only, for post statistics (SocialStats.cs); posting does not use these */
    public string StatsBase(string platform) => platform switch { "youtube" => Google, "threads" => Threads, _ => Graph };

    static async Task<JsonNode> Read(HttpResponseMessage r)
    {
        var body = await r.Content.ReadAsStringAsync();
        if (!r.IsSuccessStatusCode)
        {
            string? msg = null;
            // the words of the refusal where the platforms put them; a list or an object there is shown as it was sent, never an exception of ours
            try { var j = JsonNode.Parse(body) as JsonObject; msg = Words(j?["error"] is JsonObject e ? e["message"] : j?["error_description"] ?? j?["error"]); } catch (JsonException) { }
            var detail = SocialSessions.HideTokens(msg ?? body[..Math.Min(body.Length, 300)]);
            throw new Exception($"Máy chủ trả {(int)r.StatusCode}: {detail}").With("SERVER_RETURNED_3", ((int)r.StatusCode).ToString(), detail);
        }
        return body.Length == 0 ? new JsonObject() : JsonNode.Parse(body)!;
    }

    static readonly JsonSerializerOptions Plain = new() { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    static string? Words(JsonNode? n) => n is null ? null : n is JsonValue v && v.TryGetValue<string>(out var s) ? s : n.ToJsonString(Plain) is var t && t.Length > 300 ? t[..300] : t;

    public async Task<JsonNode> Token(Dictionary<string, string> form) => await Read(await Http.PostAsync(GoogleToken, new FormUrlEncodedContent(form)));

    async Task<string> YouTubeAccess()
    {
        _ = store.Account("youtube") ?? throw new Exception("Chưa kết nối YouTube").With("YOUTUBE_NOT_CONNECTED");
        return await sessions.Token("youtube"); // a new access token per use as before; uses at the same moment share one refresh
    }

    static HttpRequestMessage Bearer(HttpMethod m, string url, string token, HttpContent? content = null) =>
        new(m, url) { Content = content, Headers = { Authorization = new AuthenticationHeaderValue("Bearer", token) } };

    /// <summary>Name of the page behind a Page id + token, and its linked Instagram account; throws when they do not work.</summary>
    public async Task<(string Name, string? InstagramId)> FacebookPageInfo(string pageId, string token)
    {
        var page = await Get($"{Graph}/{Uri.EscapeDataString(pageId)}?fields=name,instagram_business_account", token);
        return ((string)page["name"]!, (string?)page["instagram_business_account"]?["id"]);
    }

    public async Task<string> Upload(SocialPost p)
    {
        if (p.Platform == "instagram") return await Instagram(p);
        if (p.Platform == "threads") return await Thread(string.Join("\n\n", new[] { p.Title, p.Description }.Where(x => x != "")), p.VideoUrl, null);
        await using var file = File.OpenRead(p.Video);
        if (p.Platform == "youtube")
        {
            var token = await YouTubeAccess();
            // 2.1 F1: a platform-scheduled post goes up ahead of time and YouTube publishes it at publishAt (RFC 3339 UTC, the time the user asked for).
            // A post whose time passed while it waited (the app was closed, an upload came late) is not scheduled any more: PUBLISH_TIME_IN_PAST, a plain
            // error the user sees — its "post now" clears the flag (SocialController.Retry) and the video goes up as it is, without a publishAt.
            if (p.PlatformScheduled && p.PublishAt <= DateTimeOffset.Now)
                throw new Exception("Giờ hẹn đăng đã qua, YouTube không xếp lịch được nữa. Chọn giờ khác hoặc bấm Đăng ngay.").With("PUBLISH_TIME_PASSED_BEFORE_UPLOAD");
            var status = new Dictionary<string, object>
            {
                ["privacyStatus"] = p.Privacy, ["selfDeclaredMadeForKids"] = p.MadeForKids, ["containsSyntheticMedia"] = p.Synthetic, // kept: the declaration of an AI video
            };
            if (p.PlatformScheduled) status["publishAt"] = p.PublishAt.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ", System.Globalization.CultureInfo.InvariantCulture);
            var meta = JsonContent.Create(new
            {
                snippet = new { title = p.Title, description = p.Description, categoryId = "22" },
                status,
            });
            var start = Bearer(HttpMethod.Post, $"{Google}/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status", token, meta);
            using var opened = await Http.SendAsync(start);
            if (!opened.IsSuccessStatusCode || opened.Headers.Location is not { } location) { await Read(opened); throw new Exception("YouTube không trả địa chỉ tải lên").With("YOUTUBE_DID_NOT_RETURN_UPLOAD_ADDRESS"); }
            var session = new Uri(new Uri(Google), location);
            if (session.GetLeftPart(UriPartial.Authority) != new Uri(Google).GetLeftPart(UriPartial.Authority)) throw new Exception("YouTube không trả địa chỉ tải lên").With("YOUTUBE_DID_NOT_RETURN_UPLOAD_ADDRESS");
            var content = new StreamContent(file) { Headers = { ContentType = new MediaTypeHeaderValue("video/*") } };
            // shortcut: one PUT without resume; add chunked resume if large uploads fail on this connection
            return Id(await Final(() => Once.SendAsync(Bearer(HttpMethod.Put, session.ToString(), token, content))));
        }
        var fb = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED");
        var form = new MultipartFormDataContent
        {
            { new StringContent(await sessions.Token("facebook")), "access_token" }, { new StringContent(p.Title, Encoding.UTF8), "title" },
            { new StringContent(p.Description, Encoding.UTF8), "description" }, { new StreamContent(file), "source", Path.GetFileName(p.Video) },
        };
        // shortcut: non-resumable upload (Graph limit about 1 GB); switch to upload_phase chunks for longer videos
        return Id(await Final(() => Once.PostAsync($"{GraphVideo}/{Uri.EscapeDataString(fb["page_id"])}/videos", form)));
    }

    public async Task Comment(SocialPost p)
    {
        if (p.Platform == "youtube")
        {
            var body = JsonContent.Create(new { snippet = new { videoId = p.RemoteId, topLevelComment = new { snippet = new { textOriginal = p.Comment } } } });
            var access = await YouTubeAccess();
            await Final(() => Once.SendAsync(Bearer(HttpMethod.Post, $"{Google}/youtube/v3/commentThreads?part=snippet", access, body)));
            return;
        }
        if (p.Platform == "threads") { await Thread(p.Comment, "", p.RemoteId); return; }
        _ = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED"); // also serves Instagram
        var token = await sessions.Token("facebook");
        await Final(() => Once.PostAsync($"{Graph}/{Uri.EscapeDataString(p.RemoteId!)}/comments",
            new FormUrlEncodedContent(new Dictionary<string, string> { ["message"] = p.Comment, ["access_token"] = token })));
    }

    /* links of posts: kept after publishing, and read back from a link the user pastes */
    public static readonly Dictionary<string, string[]> Hosts = new()
    {
        ["youtube"] = ["youtube.com", "www.youtube.com", "m.youtube.com", "youtu.be"],
        ["facebook"] = ["facebook.com", "www.facebook.com", "m.facebook.com", "web.facebook.com"],
        ["instagram"] = ["instagram.com", "www.instagram.com"],
        ["threads"] = ["threads.net", "www.threads.net", "threads.com", "www.threads.com"],
    };
    const int LookupPages = 5, PageSize = 100; // the link of a Meta/Threads post is looked up among the last 500 posts (per list)

    /// <summary>The address if it is https on one of the platform's hosts; it is only parsed, never fetched.</summary>
    public static Uri? PostUrl(string platform, string url) =>
        Uri.TryCreate(url.Trim(), UriKind.Absolute, out var u) && u.Scheme == "https" && Hosts.TryGetValue(platform, out var hosts) && hosts.Contains(u.Host.ToLowerInvariant()) ? u : null;

    static string YouTubeLink(string id) => "https://www.youtube.com/watch?v=" + Uri.EscapeDataString(id);
    static string Https(string? link) =>
        Uri.TryCreate(link?.StartsWith('/') == true ? "https://www.facebook.com" + link : link, UriKind.Absolute, out var u) && u.Scheme == "https" ? u.AbsoluteUri : ""; // Facebook video links come relative

    public static string? YouTubeId(Uri u)
    {
        var parts = u.AbsolutePath.Trim('/').Split('/');
        string? id = u.Host.Equals("youtu.be", StringComparison.OrdinalIgnoreCase) ? parts[0]
            : parts[0] is "shorts" or "live" && parts.Length > 1 ? parts[1]
            : parts[0] == "watch" ? Microsoft.AspNetCore.WebUtilities.QueryHelpers.ParseQuery(u.Query).GetValueOrDefault("v").ToString() : null;
        return id is not null && System.Text.RegularExpressions.Regex.IsMatch(id, "^[A-Za-z0-9_-]{11}$") ? id : null;
    }

    /// <summary>What identifies a post in its link: the last path part, or the id in the query of watch?v= / permalink.php.</summary>
    public static string PostKey(Uri u)
    {
        var path = u.AbsolutePath.TrimEnd('/');
        var last = path[(path.LastIndexOf('/') + 1)..];
        if (last == "watch" || last.EndsWith(".php"))
        {
            var q = Microsoft.AspNetCore.WebUtilities.QueryHelpers.ParseQuery(u.Query);
            last = q.TryGetValue("v", out var v) ? v.ToString() : q.TryGetValue("story_fbid", out var s) ? s.ToString() : q.TryGetValue("fbid", out var f) ? f.ToString() : "";
        }
        return last.Length >= 5 ? last : "";
    }

    async Task<(string Api, string Owner, string Token)> Owner(string platform)
    {
        if (platform == "threads") { var t = store.Account("threads") ?? throw new Exception("Chưa kết nối Threads").With("THREADS_NOT_CONNECTED"); return (Threads, t["user_id"], await sessions.Token("threads")); }
        var fb = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED");
        var owner = platform == "facebook" ? fb["page_id"] : fb.GetValueOrDefault("ig_id") ?? throw new Exception("Trang Facebook chưa liên kết Instagram").With("FACEBOOK_PAGE_NOT_LINKED_INSTAGRAM");
        return (Graph, owner, await sessions.Token("facebook"));
    }
    static string LinkField(string platform) => platform == "facebook" ? "permalink_url" : "permalink";

    /// <summary>Permanent address of a published post: YouTube from its id, the others read once from the platform.</summary>
    public async Task<string> Permalink(SocialPost p)
    {
        if (p.Platform == "youtube") return YouTubeLink(p.RemoteId!);
        var (api, _, token) = await Owner(p.Platform);
        return Https((string?)(await Get($"{api}/{Uri.EscapeDataString(p.RemoteId!)}?fields={LinkField(p.Platform)}", token))[LinkField(p.Platform)]);
    }

    /// <summary>The platform's id and link of the post at u. Meta and Threads only find posts of the connected page/account.</summary>
    public async Task<(string Id, string Link)> FindPost(string platform, Uri u)
    {
        if (platform == "youtube")
            return YouTubeId(u) is { } yt ? (yt, YouTubeLink(yt)) : throw new ArgumentException("Không đọc được mã video YouTube trong link").With("NO_YOUTUBE_VIDEO_ID_IN_LINK");
        var key = PostKey(u);
        var (api, owner, token) = await Owner(platform);
        var field = LinkField(platform);
        foreach (var edge in platform switch { "facebook" => new[] { "videos", "posts" }, "instagram" => new[] { "media" }, _ => new[] { "threads" } })
        {
            string? next = $"{api}/{Uri.EscapeDataString(owner)}/{edge}?fields=id,{field}&limit={PageSize}";
            for (var page = 0; key != "" && page < LookupPages && next is not null; page++)
            {
                var j = await Get(next, token);
                foreach (var item in j["data"] as JsonArray ?? [])
                {
                    var id = (string?)item?["id"]; var link = Https((string?)item?[field]);
                    if (id is not null && (id == key || id.EndsWith("_" + key) || (link != "" && PostKey(new Uri(link)) == key))) return (id, link);
                }
                next = (string?)j["paging"]?["next"];
                if (next is not null && !next.StartsWith(api + "/", StringComparison.OrdinalIgnoreCase)) next = null; // the token only goes to the platform
            }
        }
        throw new ArgumentException("Không thấy bài này trong các bài gần đây của trang/tài khoản đã kết nối. Chỉ bình luận được bài của kênh/trang đã kết nối.").With("POST_NOT_FOUND_ONLY_CONNECTED_ACCOUNT");
    }
}

/// <summary>Posts due items while the app is running. A post more than MissedAfter late is not sent by itself.</summary>
public class SocialScheduler(SocialStore store, SocialApi api, IConfiguration cfg) : BackgroundService
{
    static readonly TimeSpan MissedAfter = TimeSpan.FromHours(6);
    /// <summary>A post went online (true) or failed or was missed (false): the bots tell whom they were asked to (Bots.cs).</summary>
    public event Action<SocialPost, bool>? Ended;
    CancellationToken stopping;

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        stopping = stop;
        var every = TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:PollSeconds"], out var s) && s > 0 ? s : 20);
        var started = false;
        while (!stop.IsCancellationRequested)
        {
            try
            {
                // inside the try: posts.json may be unreadable for a moment, and that must not end the scheduler
                if (!started)
                {
                    foreach (var p in store.Posts().Where(p => p.Status == "uploading")) // interrupted: it may already be online
                    {
                        var cut = false;
                        store.Update(p.Id, x => { if (x.Status == "uploading") { x.Status = "error"; x.SetError(I18n.Of("APP_CLOSED_WHILE_POSTING_CHECK_PAGE", "App tắt giữa lúc đăng. Kiểm tra trên trang trước khi đăng lại để tránh trùng.")); cut = true; } });
                        if (cut) Ended?.Invoke(p, false); // a failed post as any other: the bots' post_failed
                    }
                    // closed while a first comment was being sent (its state is written only after the answer): the comment may be online
                    foreach (var p in store.Posts().Where(CutComment))
                        store.Update(p.Id, x => { if (CutComment(x)) { x.CommentStatus = "error"; x.SetError(I18n.Of("APP_CLOSED_WHILE_POSTING_CHECK_PAGE", "App tắt giữa lúc đăng. Kiểm tra trên trang trước khi đăng lại để tránh trùng.")); } });
                    started = true;
                }
                // a failure written by version 1.x: once per post, since the new code is Unsure. At every round, not only the first: an older
                // copy of the list (a sync tool, a copy by hand) may come back while the app runs
                foreach (var p in store.Posts().Where(FromOld))
                    store.Update(p.Id, x => { if (FromOld(x)) x.SetError(I18n.Of("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", $"Không rõ đã đăng được chưa ({x.Error}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", x.Error!)); });
                foreach (var p in store.Posts().Where(Due).OrderBy(p => p.PublishAt))
                {
                    if (DateTimeOffset.Now - p.PublishAt <= MissedAfter) { await Publish(p.Id); continue; }
                    var missed = false;
                    store.Update(p.Id, x =>
                    {
                        if (!Due(x) || DateTimeOffset.Now - x.PublishAt <= MissedAfter) return;
                        // an older copy of the list (SocialStore.StartedSince): not "missed", whose button posts without a question
                        if (store.StartedSince(x)) { x.Status = "error"; x.SetError(SocialStore.Restored()); } else x.Status = "missed";
                        missed = true;
                    });
                    if (missed) Ended?.Invoke(p, false);
                }
            }
            catch (Exception e) { Console.Error.WriteLine("social scheduler: " + e.Message); }
            Beat();
            try { await Task.Delay(every, stop); } catch (OperationCanceledException) { }
        }
    }

    DateTimeOffset beaten;
    string told = "";
    /// <summary>Every minute: this machine's beat in the data folder (SocialStore.Beat), and a line in the log once for each new set of other
    /// machines seen on it. Posting goes on: the owner decides; the Post page and the calendar show the same warning.</summary>
    void Beat()
    {
        if (DateTimeOffset.UtcNow - beaten < TimeSpan.FromMinutes(1)) return;
        beaten = DateTimeOffset.UtcNow;
        try
        {
            store.Beat();
            var others = string.Join(", ", store.OtherMachines());
            if (others != "" && others != told) { var t = SocialStore.OtherMachine(others); Console.Error.WriteLine("social scheduler: " + t.Code + ": " + t.Text); }
            told = others;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social scheduler: machines: " + e.Message); }
    }

    // PlatformScheduled (2.1 F1) is due at once: the upload goes up now and YouTube makes the video public at its time (SocialApi.Upload sends status.publishAt)
    static bool Due(SocialPost p) => p.Status == "scheduled" && (p.PlatformScheduled || p.PublishAt <= DateTimeOffset.Now);

    static bool CutComment(SocialPost p) => p.Status == "done" && !string.IsNullOrEmpty(p.Comment) && string.IsNullOrEmpty(p.CommentStatus);

    /// <summary>
    /// A failed post, or a failed first comment, that version 1.x left: it had no "result unknown" (a time-out or a 5xx after the upload was a plain
    /// error) and did not count tries. This version counts a try before anything is sent, so its own failures have Tries > 0 and stay as they are.
    /// </summary>
    static bool FromOld(SocialPost p) => p.Tries == 0 && !p.Unsure && !string.IsNullOrEmpty(p.Error) && (p.Status == "error" || p.Status == "done" && p.CommentStatus == "error");

    /// <summary>
    /// Writes down what the platform already did. Another program may hold posts.json at that moment: tried until it is written or
    /// the app closes, because a lost result leaves the post "uploading" for ever, or as an error that invites posting it twice.
    /// </summary>
    async Task Record(string id, Action<SocialPost> f)
    {
        for (var told = false; ; told = true)
            try { store.Update(id, f); return; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                if (!told) Console.Error.WriteLine("social scheduler: posts.json is in use, trying again: " + e.Message);
                await Task.Delay(TimeSpan.FromSeconds(1), stopping);
            }
    }

    async Task Publish(string id)
    {
        SocialPost? p = null, back = null;
        // Due again, not only "scheduled": the list was read before the posts ahead of this one went up, and it may have been moved since
        store.Update(id, x =>
        {
            if (!Due(x)) return;
            // sent already, by what this machine noted outside the data folder: the list went back to an older copy. Only the user sends it again, after checking the page
            if (store.StartedSince(x)) { x.Status = "error"; x.SetError(SocialStore.Restored()); back = x; }
            else { x.Status = "uploading"; x.Tries++; x.SetError(null); p = x; }
        });
        if (back is not null) { Ended?.Invoke(back, false); return; }
        if (p is null) return; // deleted or changed meanwhile
        // after the list says "uploading" (an app closed right here is "check the page" at the next start), before anything is sent
        try { store.SetStarted(id, p.Tries); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social scheduler: the list of started posts cannot be written: " + e.Message); }
        string remote;
        try { remote = await api.Upload(p); }
        catch (Exception e) { await Record(id, x => { x.Status = "error"; x.SetError(I18n.From(e)); }); Ended?.Invoke(p, false); return; }
        p.RemoteId = remote;
        await Record(id, x => { x.RemoteId = remote; x.Status = "done"; }); // outside the try: the post is online, failing to write that is not a failed post
        try { p.Link = await api.Permalink(p); if (p.Link != "") await Record(id, x => x.Link = p.Link); }
        catch (Exception e) { Console.Error.WriteLine("social link: " + e.Message); } // the post is online: a missing link keeps the id and never fails it
        Ended?.Invoke(p, true);
        if (p.Comment != "") await TryComment(p);
    }

    public async Task TryComment(SocialPost p)
    {
        // online, but the platform's answer held no id (SocialApi.Id): there is no post to put the comment under. Sent all the same, Threads
        // took it as a new post (no reply_to_id). Nothing is sent, so it is no try either
        if (string.IsNullOrEmpty(p.RemoteId))
        {
            await Record(p.Id, x => { x.CommentStatus = "error"; x.SetError(I18n.Of("POST_ONLINE_NO_ID_COMMENT_NOT_SENT", "Bài đã đăng nhưng nền tảng không trả mã bài nên bình luận chưa được gửi. Hãy bình luận trực tiếp trên trang.")); });
            return;
        }
        await Record(p.Id, x => x.Tries++);
        try { await api.Comment(p); }
        catch (Exception e)
        {
            // an unknown result keeps its own code (SocialPost.Unsure): the comment may be online, so it is never re-sent without the user's "sure"
            var t = I18n.From(e) is { Code: "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE" } unknown ? unknown : I18n.Of("VIDEO_POSTED_COMMENT_FAILED", "Video đã đăng, bình luận lỗi: " + e.Message, e.Message);
            await Record(p.Id, x => { x.CommentStatus = "error"; x.SetError(t); });
            return;
        }
        await Record(p.Id, x => { x.CommentStatus = "done"; x.SetError(null); });
    }
}
