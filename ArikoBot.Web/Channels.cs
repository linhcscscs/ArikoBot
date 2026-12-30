using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

public class Channel
{
    public string Id { get; set; } = "";
    public string Url { get; set; } = "";
    public string Name { get; set; } = "";
    public int EveryMinutes { get; set; } = 60;
    public string Action { get; set; } = ""; // "" | "download" | "workflow:<flow id>"
    public bool Enabled { get; set; } = true;
    public bool FragmentVideos { get; set; }  // the part after '#' in a video's address names another video (off: the same video)
    // switched on since the last list: at the next one, a '#' address whose part before '#' was seen is seen too, not new (once)
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)] public bool FragmentCatchUp { get; set; }
    public DateTimeOffset? LastChecked { get; set; }
    public bool Primed { get; set; }         // a check went through once: what existed then is never acted on
    public int Failures { get; set; }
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
    public List<string> Seen { get; set; } = []; // video ids (or links), newest first
    public void SetError(I18nText? t) => _error = t;
}

public class ChannelVideo
{
    public string Id { get; set; } = "";
    public string Channel { get; set; } = "";
    public string Url { get; set; } = "";
    public string Title { get; set; } = "";
    public DateTimeOffset Found { get; set; }
    public string? Job { get; set; }  // download job
    public string? Run { get; set; }  // workflow run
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
    public void SetError(I18nText t) => _error = t;
}

/// <summary>
/// Channel watch: channels and playlists checked on a schedule through yt-dlp (the same arguments and guard as Downloader).
/// The first check only records what is there; later, new videos are listed and the chosen action runs for a few of them.
/// </summary>
public class Channels(JobRunner runner, Downloader downloader, SetupService setup, FlowEngine flows, IConfiguration cfg) : BackgroundService
{
    public const int Max = 50, PerCheck = 15, ActionsPerCheck = 3, MinMinutes = 30;
    const int SeenKept = 300, VideosKept = 200;
    class Store { public List<Channel> Channels { get; set; } = []; public List<ChannelVideo> Videos { get; set; } = []; }
    static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);
    readonly Lock _lock = new();
    readonly HashSet<string> busy = [];
    Store? _store;
    string StoreFile => Path.Combine(runner.DataDir, "channels.json");
    /// <summary>VideoTranslator:Channels:CooldownSeconds, default 60: the least time between two checks of one channel by hand.</summary>
    public TimeSpan Cooldown => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Channels:CooldownSeconds"], CultureInfo.InvariantCulture, out var s) && s >= 0 ? s : 60);

    Store Current()
    {
        if (_store is not null) return _store;
        // a file that cannot be read (a field of another type) is kept as channels.json.bad: the next save must not replace the channels with nothing.
        // One held by another program (antivirus, a sync tool) throws and is read again next time: taken as empty, a save would write over it
        try { if (SafeFile.Load<Store>(StoreFile, Web) is { } s) return _store = Repaired(s); }
        catch (IOException e) when (e.InnerException is JsonException) { Console.Error.WriteLine("channel watch: " + e.Message); }
        return _store = new();
    }

    /// <summary>An empty entry or a missing list or field (a sync conflict, a hand edit) is read as nothing, not as a crash of every page and check.</summary>
    static Store Repaired(Store s)
    {
        s.Channels = [.. (s.Channels ?? []).OfType<Channel>()];
        foreach (var c in s.Channels)
        {
            c.Id ??= ""; c.Url ??= ""; c.Name ??= ""; c.Action ??= "";
            c.Seen = [.. (c.Seen ?? []).OfType<string>()];
        }
        s.Videos = [.. (s.Videos ?? []).OfType<ChannelVideo>()];
        foreach (var v in s.Videos) { v.Id ??= ""; v.Channel ??= ""; v.Url ??= ""; v.Title ??= ""; }
        return s;
    }

    void Save()
    {
        Directory.CreateDirectory(runner.DataDir);
        SafeFile.Write(StoreFile, JsonSerializer.Serialize(_store, Web));
        unsaved = false;
    }

    /// <summary>
    /// Save for what already happened (a download that runs, a check that ended): a channels.json held by another program (antivirus, a sync
    /// tool) does not fail it. What was not written stays in memory and the loop writes it once the file is free.
    /// </summary>
    bool unsaved;
    void SaveLater()
    {
        try { Save(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { if (!unsaved) Console.Error.WriteLine("channel watch: " + e.Message); unsaved = true; }
    }

    /// <summary>
    /// Save for a change the user asked for: when it fails (channels.json held by another program) the list is read from disk again,
    /// so the app never holds a channel the file does not (a retry said "already in list" for one lost at the next start).
    /// </summary>
    void SaveOrForget()
    {
        try { Save(); }
        catch { _store = null; unsaved = false; throw; }
    }

    /// <summary>Copies for the page, without the seen ids.</summary>
    public (List<object> Channels, List<ChannelVideo> Videos) Snapshot()
    {
        lock (_lock)
        {
            var s = Current();
            return (s.Channels.Select(c => (object)new { c.Id, c.Url, c.Name, c.EveryMinutes, c.Action, c.Enabled, c.FragmentVideos, c.LastChecked, c.Primed, c.Error, c.ErrorCode, c.ErrorArgs, checking = busy.Contains(c.Id) }).ToList(),
                s.Videos.ToList());
        }
    }

    /// <summary>A YouTube channel address lists its tabs (Videos, Shorts, Live): its Videos tab is what is watched.</summary>
    public static Uri ListUrl(Uri u) =>
        Downloader.IsYoutube(u) && Regex.IsMatch(u.AbsolutePath, @"^/(@[^/]+|channel/[^/]+|c/[^/]+|user/[^/]+)/?$") ? new Uri(u, u.AbsolutePath.TrimEnd('/') + "/videos") : u;

    public I18nText? CheckAction(string action) =>
        action is "" or "download" || action.StartsWith("workflow:") && flows.Flows().Any(f => f.Id == action[9..]) ? null
            : I18n.Of("INVALID_CHANNEL_ACTION", "Việc làm với video mới không hợp lệ");

    /// <summary>
    /// One channel written two ways must not be watched twice (every new video would be acted on twice): a trailing slash,
    /// and on YouTube www./m. and the case of an @handle make no difference; nor does what a Share button or a newsletter adds to a link
    /// (utm_..., fbclid, gclid; on YouTube si, feature, pp).
    /// </summary>
    static string Same(string url)
    {
        if (!Uri.TryCreate(url, UriKind.Absolute, out var u)) return url;
        var yt = Downloader.IsYoutube(u);
        var path = u.AbsolutePath.TrimEnd('/');
        if (yt && path.StartsWith("/@")) path = path.ToLowerInvariant();
        var query = string.Join("&", u.Query.TrimStart('?').Split('&', StringSplitOptions.RemoveEmptyEntries).Where(p => p.Split('=')[0] is var name
            && !(name.StartsWith("utm_") || name is "fbclid" or "gclid" || yt && name is "si" or "feature" or "pp")));
        return (yt ? "youtube.com" : u.Authority) + path + (query == "" ? "" : "?" + query);
    }

    static bool Watched(Store s, string url, Channel? but = null) => s.Channels.Any(c => c != but && Same(c.Url) == Same(url));

    static I18nText? Refusal(Store s, Uri url) =>
        s.Channels.Count >= Max ? I18n.Of("AT_MOST_CHANNELS", $"Tối đa {Max} kênh", Max.ToString())
        : Watched(s, url.AbsoluteUri) ? I18n.Of("CHANNEL_ALREADY_IN_LIST", "Kênh này đã có trong danh sách") : null;

    /// <summary>Why Add would refuse this link now (list full, already in it), or null; adds nothing.</summary>
    public I18nText? CanAdd(Uri url) { lock (_lock) return Refusal(Current(), url); }

    public I18nText? Add(Uri url, string name, int every, string action, bool enabled, out Channel? added, bool fragments = false)
    {
        added = null;
        lock (_lock)
        {
            var s = Current();
            if (Refusal(s, url) is { } no) return no;
            added = new Channel { Id = Guid.NewGuid().ToString("N")[..12], Url = url.AbsoluteUri, Name = name, EveryMinutes = Math.Clamp(every, MinMinutes, 10080), Action = action, Enabled = enabled, FragmentVideos = fragments };
            s.Channels.Add(added);
            SaveOrForget();
            return null;
        }
    }

    /// <summary>Null when saved; CHANNEL_NOT_FOUND or CHANNEL_ALREADY_IN_LIST otherwise.</summary>
    public I18nText? Edit(string id, Uri? url, string? name, int? every, string? action, bool? enabled, bool? fragments = null)
    {
        lock (_lock)
        {
            var c = Current().Channels.FirstOrDefault(c => c.Id == id);
            if (c is null) return I18n.Of("CHANNEL_NOT_FOUND", "Không thấy kênh này.");
            // two channels on one link would act on every new video twice
            if (url is not null && Watched(Current(), url.AbsoluteUri, c)) return I18n.Of("CHANNEL_ALREADY_IN_LIST", "Kênh này đã có trong danh sách");
            if (url is not null && url.AbsoluteUri != c.Url) { c.Url = url.AbsoluteUri; c.Seen = []; c.Primed = false; c.LastChecked = null; c.Failures = 0; c.SetError(null); }
            if (name is not null) c.Name = name;
            if (every is { } e) c.EveryMinutes = Math.Clamp(e, MinMinutes, 10080);
            if (action is not null) c.Action = action;
            if (enabled is { } on) { if (on && !c.Enabled) c.Failures = 0; c.Enabled = on; }
            // switched on: what was seen so far was seen by the part before '#' only, and the next list must not take every '#' address of
            // those videos as new (downloaded again): they are marked seen once, then only a '#' address never listed is a new video
            if (fragments is { } apart && apart != c.FragmentVideos) { c.FragmentVideos = apart; c.FragmentCatchUp = apart && c.Seen.Count > 0; }
            SaveOrForget();
            return null;
        }
    }

    /// <summary>For a backup: the list as saved (its seen ids too), without the videos found.</summary>
    public List<Channel> Export() { lock (_lock) return [.. Current().Channels]; }

    /// <summary>
    /// From a backup, after its workflows: merged by link (a link already here stays as it is), each one switched off (it can download
    /// by itself) with a new id, Primed and its seen ids as saved (so the next check does not take the whole channel as new),
    /// and an action whose workflow is not here cleared. The number added.
    /// </summary>
    public int Restore(IEnumerable<Channel?> list)
    {
        lock (_lock)
        {
            var s = Current();
            var added = 0;
            foreach (var c in list)
            {
                if (s.Channels.Count >= Max) break;
                if (c is null || !Crawler.IsWebUrl(c.Url ?? "", out var u)) continue;
                var url = ListUrl(u).AbsoluteUri; // as Add stores it, so the same channel is found
                if (Watched(s, url)) continue;
                var name = (c.Name ?? "").Trim();
                s.Channels.Add(new Channel
                {
                    Id = Guid.NewGuid().ToString("N")[..12], Url = url, Name = name.Length > 100 ? name[..100] : name,
                    EveryMinutes = Math.Clamp(c.EveryMinutes, MinMinutes, 10080), Action = CheckAction(c.Action ?? "") is null ? c.Action ?? "" : "",
                    Enabled = false, FragmentVideos = c.FragmentVideos, FragmentCatchUp = c.FragmentCatchUp, Primed = c.Primed, Seen = [.. (c.Seen ?? []).Where(k => k is { Length: > 0 and <= 2000 }).Distinct().Take(SeenKept)],
                });
                added++;
            }
            if (added > 0) SaveOrForget();
            return added;
        }
    }

    public bool Delete(string id)
    {
        lock (_lock)
        {
            var s = Current();
            if (s.Channels.RemoveAll(c => c.Id == id) == 0) return false;
            s.Videos.RemoveAll(v => v.Channel == id);
            SaveOrForget();
            return true;
        }
    }

    /// <summary>Starts the download of one found video by hand.</summary>
    public ChannelVideo? Download(string videoId)
    {
        lock (_lock)
        {
            var v = Current().Videos.FirstOrDefault(v => v.Id == videoId);
            if (v is null) return null;
            // a second click while it runs answers with the same job, not a second download
            if (v.Job is not null && runner.Jobs.GetValueOrDefault(v.Job) is { Status: "queued" or "running" }) return v;
            v.Job =runner.StartDownload(Guid.NewGuid().ToString("N")[..12], new Uri(v.Url)).Id;
            // the download runs: a channels.json that is held is no failed request ("try again" then started a second download once the first had ended)
            SaveLater();
            return v;
        }
    }

    /// <summary>The time left before the channel may be checked by hand again; null when it may.</summary>
    public TimeSpan? Wait(string id)
    {
        lock (_lock)
        {
            var c = Current().Channels.FirstOrDefault(c => c.Id == id);
            return c?.LastChecked is { } last && last <= DateTimeOffset.Now && DateTimeOffset.Now - last < Cooldown ? Cooldown - (DateTimeOffset.Now - last) : null;
        }
    }

    public bool Exists(string id) { lock (_lock) return Current().Channels.Any(c => c.Id == id); }
    public bool Busy(string id) { lock (_lock) return busy.Contains(id); }

    /// <summary>Lists the channel and records what is new; the number of new videos. Throws the coded error yt-dlp or the guard gave.</summary>
    public async Task<int> Check(string id, CancellationToken ct)
    {
        string url;
        bool apart;
        lock (_lock)
        {
            var c = Current().Channels.FirstOrDefault(c => c.Id == id);
            if (c is null) return 0;
            apart = c.FragmentVideos;
            // taken in the same lock as the test: a hand check and the loop never both list one channel
            if (!busy.Add(id)) throw new InvalidOperationException("Kênh này đang được kiểm tra").With("CHANNEL_CHECK_RUNNING");
            url = c.Url;
        }
        try
        {
            JsonObject list;
            try { list = await downloader.ListAsync(new Uri(url), PerCheck, ct); }
            catch (Exception e) when (!ct.IsCancellationRequested)
            {
                lock (_lock)
                    if (Current().Channels.FirstOrDefault(c => c.Id == id && c.Url == url) is { } c) { c.LastChecked = DateTimeOffset.Now; c.Failures++; c.SetError(I18n.From(e)); SaveLater(); } // a save that fails must not take the place of the channel's own error
                throw;
            }
            // an entry that links back to the list itself is a video found on an HTML page answered in its place (a host or proxy error page): not new
            var entries = (list["entries"] as JsonArray ?? new JsonArray()).OfType<JsonObject>().Select(e =>
            {
                // an RSS entry carries its guid smuggled into the link
                var link = (e["webpage_url"]?.ToString() ?? e["url"]?.ToString() ?? "").Split("#__youtubedl_smuggle")[0];
                var title = (e["title"]?.ToString() ?? "").Trim(); // a feed's own text, kept in channels.json
                // a feed's video has no id, only its link: without what changes while the video stays the same (http or https, a tracking tag)
                // (Base: the key without the part after '#', for a key that was built with or without it; null for a video with an id)
                var hasId = e["id"]?.ToString() is { Length: > 0 };
                var key = hasId ? e["id"]!.ToString() : Same(link);
                var part = !hasId && apart && Uri.TryCreate(link, UriKind.Absolute, out var u) && u.Fragment.Length > 1 ? u.Fragment : "";
                return (Key: key + part, Base: hasId ? null : key, Link: link, Title: title.Length > 300 ? title[..300] : title);
            }).Where(e => Crawler.IsWebUrl(e.Link, out _) && Same(e.Link) != Same(url)).DistinctBy(e => e.Key).ToList();
            lock (_lock)
            {
                var s = Current();
                var c = s.Channels.FirstOrDefault(c => c.Id == id);
                // deleted meanwhile, or its link edited: the old link's videos must not prime the new one (all of its videos would count as new)
                if (c is null || c.Url != url || c.FragmentVideos != apart) return 0; // (or the '#' switch changed: its keys are built another way)
                if (c.Action.StartsWith("workflow:")) flows.HistoryReady(); // the run history is held: found at the next check, not marked seen with no run started
                if (c.Name == "" && list["title"]?.ToString() is { Length: > 0 } title) c.Name = title.Length > 100 ? title[..100] : title;
                // seen under its whole link (a list saved before the link was cut down, or a video that had no id then): the same video
                foreach (var e in entries) if (e.Key != e.Link && !c.Seen.Contains(e.Key) && c.Seen.Contains(e.Link)) c.Seen.Add(e.Key);
                // the '#' switch: just switched on, a '#' address of a video seen by its part before '#' is that video, seen (once: after this
                // list a new '#' address is a new video). Switched off, a video seen under any '#' address is seen
                foreach (var e in entries)
                    if (e.Base is not null && !c.Seen.Contains(e.Key) && (apart ? c.FragmentCatchUp && e.Key != e.Base && c.Seen.Contains(e.Base) : c.Seen.Any(k => k.StartsWith(e.Base + "#", StringComparison.Ordinal))))
                        c.Seen.Add(e.Key);
                if (entries.Count > 0) c.FragmentCatchUp = false;
                var playlist = System.Web.HttpUtility.ParseQueryString(new Uri(url).Query)["list"] is not null; // first and last items: Downloader.ListAsync
                var fresh = entries.Where((e, i) => c.Primed && !c.Seen.Contains(e.Key) && !MovedUp(entries.ConvertAll(x => x.Key), i, c.Seen, playlist)).ToList();
                // found by an earlier check whose seen list was lost since (channels.json went back to an older copy): seen, not found again
                var known = Known();
                if (known is not null) fresh.RemoveAll(e => known.ContainsKey(Mark(url, e.Key)) || known.ContainsKey(Mark(url, e.Link)));
                // downloads over the queue's cap wait for the next round: neither seen nor listed now
                HashSet<string> held = c.Action == "download" ? [.. fresh.Take(ActionsPerCheck).Skip(runner.DownloadRoom).Select(e => e.Key)] : [];
                fresh.RemoveAll(e => held.Contains(e.Key));
                c.Seen = [.. entries.Select(e => e.Key).Where(k => !held.Contains(k)).Concat(c.Seen).Distinct().Take(SeenKept)];
                // an empty list (a passing platform error) must not prime: the next check would take the whole channel as new
                if (entries.Count > 0) c.Primed = true;
                c.LastChecked = DateTimeOffset.Now;
                c.Failures = 0;
                c.SetError(null);
                var found = fresh.Select(e => new ChannelVideo { Id = Guid.NewGuid().ToString("N")[..12], Channel = id, Url = e.Link, Title = e.Title, Found = DateTimeOffset.Now }).ToList();
                if (known is not null && fresh.Count > 0) Keep(known, fresh.Select(e => Mark(url, e.Key))); // before any action starts
                // a channel that dumps its back catalogue at once must not flood the queue: the rest stays listed for the user
                foreach (var v in found.Take(ActionsPerCheck)) Act(c, v);
                s.Videos.InsertRange(0, found);
                if (s.Videos.Count > VideosKept) s.Videos.RemoveRange(VideosKept, s.Videos.Count - VideosKept);
                SaveLater(); // the actions started: the check found what it found, whether or not channels.json can be written now
                return found.Count;
            }
        }
        finally { lock (_lock) busy.Remove(id); }
    }

    /* The videos checks found (listed, and acted on for the first few), kept OUTSIDE the data folder (LocalState). The data folder may sit in
       OneDrive or come back from a backup: a channels.json that went back to an older copy has lost them from its seen ids, and each would be
       downloaded or run through its workflow again (a second translation, a second post): never found twice.
       Channel link (as Same: a backup restored under a new id is the same channel) and video key, hashed -> unix seconds; 30 days kept. */
    static readonly TimeSpan KnownKept = TimeSpan.FromDays(30);
    const int KnownMax = 20000;
    string KnownFile => LocalState.File(cfg, runner.DataDir, "channel-found.json");
    static string Mark(string url, string key) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(Same(url) + "\n" + key)))[..16];
    /// <summary>Null when the file cannot be read now (held by another program): then it is not written either, or what it holds would be lost.</summary>
    Dictionary<string, long>? Known()
    {
        try { return File.Exists(KnownFile) ? JsonSerializer.Deserialize<Dictionary<string, long>>(File.ReadAllText(KnownFile)) ?? [] : []; }
        catch (JsonException) { return []; } // this machine's own file, damaged: what is found from now on is kept
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("channel watch: " + e.Message); return null; }
    }
    void Keep(Dictionary<string, long> all, IEnumerable<string> marks)
    {
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        foreach (var old in all.Where(kv => now - kv.Value > KnownKept.TotalSeconds).Select(kv => kv.Key).ToList()) all.Remove(old);
        foreach (var m in marks) all[m] = now;
        foreach (var old in all.OrderBy(kv => kv.Value).Take(all.Count - KnownMax).Select(kv => kv.Key).ToList()) all.Remove(old);
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(KnownFile)!);
            SafeFile.Write(KnownFile, JsonSerializer.Serialize(all));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("channel watch: " + e.Message); }
    }

    /// <summary>
    /// A video deleted from the channel moves an older one, never listed before, into the part a check looks at: not a new video.
    /// Newest first, it stands after everything seen; in a longer playlist (first and last items) between seen ones.
    /// A list shorter than a check's part was seen whole: nothing can move up.
    /// </summary>
    static bool MovedUp(List<string> keys, int at, List<string> seen, bool playlist) =>
        keys.Count >= (playlist ? 2 : 1) * PerCheck && keys.Take(at).Any(seen.Contains) && (!playlist || keys.Skip(at + 1).Any(seen.Contains));

    void Act(Channel c, ChannelVideo v)
    {
        try
        {
            if (c.Action == "download") v.Job = runner.StartDownload(Guid.NewGuid().ToString("N")[..12], new Uri(v.Url)).Id;
            else if (c.Action.StartsWith("workflow:"))
            {
                var flow = flows.Flows().FirstOrDefault(f => f.Id == c.Action[9..]);
                if (flow is null) { v.SetError(I18n.Of("THIS_WORKFLOW_WAS_NOT_FOUND", "Không thấy workflow này.")); return; }
                // switched off on the Workflow page: it runs by hand only, never by itself (as its schedule, folder and webhook triggers)
                if (!flow.Enabled) { v.SetError(I18n.Of("CHANNEL_WORKFLOW_IS_OFF", "Workflow này đang tắt: bật nó ở trang Workflow để chạy với video mới")); return; }
                // the item enters at the flow's first trigger; its link node takes {{url}}
                var trigger = flow.Nodes?.FirstOrDefault(n => n.Type.StartsWith("t_"));
                if (trigger is null) { v.SetError(I18n.Of("WORKFLOW_NEEDS_TRIGGER_NODE", "Workflow này cần một node kích hoạt để nhận video mới")); return; }
                var run = flows.Start(flow, trigger.Id, [new JsonObject { ["url"] = v.Url, ["title"] = v.Title, ["channel"] = c.Name, ["channel_url"] = c.Url }], "channel");
                if (run is null) v.SetError(I18n.Of("TOO_MANY_RUNS_WORKFLOW_WAITING", "Workflow này đang chờ quá nhiều lượt."));
                else v.Run = run.Id;
            }
        }
        catch (Exception e) { v.SetError(I18n.From(e)); }
    }

    /// <summary>Due: enabled, and its interval passed; after failures the interval doubles (at most a day).</summary>
    List<string> Due()
    {
        lock (_lock)
        {
            // read inside the lock: read before it, a check by hand that ended while this waited for the lock had a last check
            // "in the future", and the channel was checked a second time at once (a check by hand then answered "being checked")
            var now = DateTimeOffset.Now;
            return [.. Current().Channels.Where(c => c.Enabled && !busy.Contains(c.Id) && (c.LastChecked is not { } last || last > now // in the future: the clock was set back, waiting for it could take years
                || now - last >= TimeSpan.FromMinutes(Math.Min(c.EveryMinutes * Math.Pow(2, Math.Min(c.Failures, 6)), 1440)))).Select(c => c.Id)];
        }
    }

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        var every = TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Channels:PollSeconds"], CultureInfo.InvariantCulture, out var p) && p > 0 ? p : 60);
        while (!stop.IsCancellationRequested)
        {
            try
            {
                lock (_lock) if (unsaved && _store is not null) SaveLater();
                if (setup.State == "ready")
                    foreach (var id in Due())
                        try { await Check(id, stop); }
                        catch (Exception e) when (!stop.IsCancellationRequested) { Console.Error.WriteLine("channel watch: " + e.Message); } // kept on the channel; the next round backs off
            }
            catch (Exception e) when (!stop.IsCancellationRequested) { Console.Error.WriteLine("channel watch: " + e.Message); }
            await Task.Delay(every, stop).ContinueWith(_ => { }, CancellationToken.None);
        }
    }
}
