using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using Microsoft.AspNetCore.DataProtection;

/// <summary>Accounts, scheduled posts and affiliate templates, kept in DataDir/social on this machine. Tokens are encrypted.</summary>
public sealed class SocialStore(JobRunner runner, IDataProtectionProvider dp, IConfiguration cfg)
{
    private readonly IDataProtector _protector = dp.CreateProtector("VideoTranslator.Social");
    private readonly Lock _gate = new();
    private static readonly JsonSerializerOptions Json = new() { WriteIndented = true };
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
        lock (_gate) { var v = Load<T>(name); var r = f(v); Save(name, v); return r; }
    }

    /* accounts: platform -> {field: value}; secret fields are encrypted on disk */
    public Dictionary<string, string>? Account(string platform)
    {
        lock (_gate)
        {
            if (!Load<Dictionary<string, string>>("accounts.json").TryGetValue(platform, out var blob)) return null;
            try { return JsonSerializer.Deserialize<Dictionary<string, string>>(_protector.Unprotect(blob)); }
            catch (CryptographicException) { return null; } // copied from another machine/user: connect again
        }
    }
    public void SetAccount(string platform, Dictionary<string, string>? fields) => Change<Dictionary<string, string>, bool>("accounts.json", a =>
    {
        if (fields is null) a.Remove(platform); else a[platform] = _protector.Protect(JsonSerializer.Serialize(fields));
        return true;
    });
    /// <summary>Read, change and write one account in one locked step (a renewed token is never lost to a parallel write); f false = leave it.</summary>
    public bool ChangeAccount(string platform, Func<Dictionary<string, string>, bool> f)
    {
        lock (_gate)
        {
            var all = Load<Dictionary<string, string>>("accounts.json");
            if (!all.TryGetValue(platform, out var blob)) return false;
            Dictionary<string, string> a;
            try { a = JsonSerializer.Deserialize<Dictionary<string, string>>(_protector.Unprotect(blob))!; }
            catch (CryptographicException) { return false; }
            if (!f(a)) return false;
            all[platform] = _protector.Protect(JsonSerializer.Serialize(a));
            Save("accounts.json", all);
            return true;
        }
    }

    public List<SocialPost> Posts() { lock (_gate) return Load<List<SocialPost>>("posts.json"); }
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
    private readonly Lock _startedGate = new();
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
            try { File.Copy(StartedFile, StartedFile + ".bad", true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social: cannot keep the damaged started-posts.json: " + e.Message); }
            var lost = new Dictionary<string, long[]> { [Lost] = [DateTimeOffset.UtcNow.ToUnixTimeSeconds()] };
            // not written: the moment is "now" at every read, and every post that is due asks (the side on which nothing is sent twice)
            try { SafeFile.Write(StartedFile, JsonSerializer.Serialize(lost)); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social: cannot write the lost-marks note: " + e.Message); }
            return lost;
        }
    }
    /// <summary>The upload of this post started after the copy of the list that p comes from was written: the list went back to an older copy.</summary>
    public bool StartedSince(SocialPost p)
    {
        lock (_startedGate)
        {
            var all = Started();
            return all.TryGetValue(p.Id, out var s) ? s.Length > 1 && s[1] > p.Tries
                : all.TryGetValue(Lost, out var lost) && (p.Tries > 0 || lost.Length > 0 && p.PublishAt.ToUnixTimeSeconds() < lost[0]);
        }
    }
    /// <summary>Notes that the upload of p starts now (tries = its Tries); null forgets it, once the user said "post it again" after checking the page. Old entries are dropped.</summary>
    public void SetStarted(string id, int? tries)
    {
        lock (_startedGate)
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
    private sealed record MachineBeat(string Name, long At);
    string MachinesDir => Path.Combine(runner.DataDir, "machines");
    private string? _machineId;
    string MachineId
    {
        get
        {
            if (_machineId is not null) return _machineId;
            var local = Path.GetDirectoryName(StartedFile)!;
            // no per-user folder: an id file beside the list would be shared by every machine, so the computer's name stands in
            if (Path.GetFullPath(local) == Path.GetFullPath(Dir)) return _machineId = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(Environment.MachineName)))[..16].ToLowerInvariant();
            var file = Path.Combine(local, "machine-id");
            try { if (File.ReadAllText(file).Trim() is { Length: 16 } kept && kept.All(char.IsAsciiHexDigitLower)) return _machineId = kept; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { if (File.Exists(file)) Console.Error.WriteLine("social: the machine-id file cannot be read, making a new one: " + e.Message); } // not there yet (first run): a new id, as before, without a line in the log
            var made = Convert.ToHexString(RandomNumberGenerator.GetBytes(8)).ToLowerInvariant();
            Directory.CreateDirectory(local);
            SafeFile.Write(file, made);
            return _machineId = made;
        }
    }
    /// <summary>Tells the other machines this one runs now; drops the files of machines silent for 10 minutes.</summary>
    public void Beat()
    {
        Directory.CreateDirectory(MachinesDir);
        SafeFile.Write(Path.Combine(MachinesDir, MachineId + ".json"), JsonSerializer.Serialize(new MachineBeat(Environment.MachineName, DateTimeOffset.UtcNow.ToUnixTimeSeconds())));
        foreach (var (file, beat) in Beats())
            if (beat is null || DateTimeOffset.UtcNow.ToUnixTimeSeconds() - beat.At > MachineFresh.TotalSeconds)
                try { File.Delete(file); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social: cannot drop the stale machine file: " + e.Message); }
    }
    IEnumerable<(string File, MachineBeat? Beat)> Beats()
    {
        if (!Directory.Exists(MachinesDir)) yield break;
        foreach (var f in Directory.GetFiles(MachinesDir, "*.json"))
        {
            MachineBeat? b = null;
            try { b = JsonSerializer.Deserialize<MachineBeat>(File.ReadAllText(f)); }
            catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException) { Console.Error.WriteLine("social: a machine beat cannot be read: " + e.Message); }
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

    public CommentDefaults Defaults() { lock (_gate) return Load<CommentDefaults>("comment.json"); }
    public void SetDefaults(CommentDefaults d) { lock (_gate) Save("comment.json", d); }

    /* post statistics (SocialStats.cs): their own file beside posts.json, so posts.json stays small */
    public PostStatsFile Stats() { lock (_gate) return Load<PostStatsFile>("stats.json"); }
    public TResult ChangeStats<TResult>(Func<PostStatsFile, TResult> f) => Change("stats.json", f);

    public List<AffiliateTemplate> Templates() { lock (_gate) return Load<List<AffiliateTemplate>>("affiliate.json"); }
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
