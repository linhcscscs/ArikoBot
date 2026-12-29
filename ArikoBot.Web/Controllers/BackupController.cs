using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

/// <summary>
/// One file with the parts the user ticks, to move to another machine: .json for data alone, .zip (see BackupFiles)
/// when voices or models go along. Keys, tokens (workflow webhook tokens and HTTP headers too) and accounts are only written when asked for, and then under a password
/// (what protects them on disk only opens on this machine).
/// </summary>
[ApiController, LocalOnly, Route("api/backup")]
public class BackupController(PrefStore prefs, Agent agent, Bots bots, SocialStore social, JobRunner runner, BackupFiles files, Channels channels, IConfiguration cfg) : ControllerBase
{
    public record Sealed(string Salt, string Nonce, string Tag, string Data);
    // TelegramToken, DiscordToken, BotKey and Backup.Bots: files from before there was a list of bots; BotSecrets: bot id -> [token, AI key];
    // FlowSecrets: "flow id/node id/field" -> the workflow field taken out of the plain part (see FlowSecret)
    public record Secrets(Dictionary<string, string>? Keys, string? TelegramToken, string? DiscordToken, string? BotKey, Dictionary<string, Dictionary<string, string>>? Accounts,
        Dictionary<string, string[]>? BotSecrets = null, Dictionary<string, string>? FlowSecrets = null);
    public record Backup(string App = "", int Format = 0, Dictionary<string, string>? Prefs = null, List<AgentBundle>? Agents = null, AgentLimits? AgentLimits = null,
        ResourceLimits? Limits = null, List<AffiliateTemplate>? Affiliate = null, BotSettings? Bots = null, Sealed? Secret = null, List<Bot>? BotList = null,
        BookData? ProductBook = null, List<LedgerEntry>? Ledger = null, JsonElement? Bio = null, PostNumbers? Stats = null, List<Channel?>? Channels = null,
        // with Channels: the marks of the videos their checks already found (see Found)
        [property: System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)] Dictionary<string, long>? ChannelFound = null,
        // the file's own checksum, written by Signed as its last field and checked by Whole; never set here
        [property: System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)] string? Sha256 = null);
    /// <summary>The product book: products, the links made from them, the networks' imported reports (no remembered column maps).</summary>
    public record BookData(List<Product>? Products, List<MadeLink>? Links, List<ReportDoc>? Reports);
    /// <summary>The posts this app published and their readings (social/stats.json); scheduled posts never travel: they would post again.</summary>
    public record PostNumbers(List<SocialPost>? Posts, Dictionary<string, PostStats>? Readings);
    public record ExportRequest(string[] Sections, string? Password, string[]? Items = null);
    public record ImportRequest(string Path, string[] Sections, string? Password, bool RestoreRights, string[]? Items = null, bool Programs = false);
    public record FileRequest(string Path);

    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    static readonly string[] Platforms = ["youtube", "facebook", "threads"];
    static string SectionOf(string pref) => pref switch { "vt-workflow" => "workflow", "vt-skills" => "skills", _ => "settings" };

    /// <summary>The block fields that are passwords: a webhook's token is the password of /api/hooks/{token} (Flows.cs Hook), an HTTP
    /// block's headers usually carry "Authorization: Bearer &lt;key&gt;". The same two the page leaves out of a single workflow file (lib/workflow.js forExport).</summary>
    static string? FlowSecret(string? type) => type?.ToLowerInvariant() switch { "t_webhook" => "token", "http" => "headers", _ => null };

    /// <summary>Where a block's secret goes, as text to compare: on restore this machine's value is only put back into a block of the file that has
    /// the same place (Apply). An HTTP block: its address as written, when the address itself names the server (no {{value}} before the path);
    /// an address the item fills in or begins ({{url}}, https://{{host}}/x: Flows.KeepsHost lets the item pick the server) goes where the rest
    /// of the workflow says, so then every block and edge of the workflow counts too. A webhook: always the same place, its token is the
    /// password callers give to /api/hooks/{token} on this machine and is sent nowhere.</summary>
    static string Place(string field, System.Text.Json.Nodes.JsonObject config, System.Text.Json.Nodes.JsonObject flow)
    {
        if (field != "headers") return "";
        var url = (config["url"]?.ToString() ?? "").Trim();
        var host = url.IndexOf("://", StringComparison.Ordinal) is var i and > 0 ? url.IndexOfAny(['/', '?', '#'], i + 3) is var end and >= 0 ? url[..end] : url : null;
        if (host?.Contains("{{") == false) return url;
        var rest = new System.Text.Json.Nodes.JsonArray(flow["nodes"]?.DeepClone(), flow["edges"]?.DeepClone());
        foreach (var node in rest[0] as System.Text.Json.Nodes.JsonArray ?? [])
            if (node?["config"] is System.Text.Json.Nodes.JsonObject other && FlowSecret(node["type"]?.ToString()) is { } secret && other.ContainsKey(secret)) other[secret] = "";
        return url + "\n" + rest.ToJsonString();
    }

    /// <summary>
    /// The workflows with each secret field replaced by swap("flow id/node id/field", value, place: see Place) and, with disable, every flow switched
    /// off (a workflow from a file can post and send: its triggers stay off until the user switches it on). Null when the text
    /// cannot be read: then it is neither exported (its secrets could not be taken out) nor imported (it could not be switched off).
    /// </summary>
    static string? Rewrite(string workflows, Func<string, string, string, string> swap, bool disable = false)
    {
        try
        {
            // the engine reads names without regard to case, so this must too
            var all = System.Text.Json.Nodes.JsonNode.Parse(workflows, new() { PropertyNameCaseInsensitive = true });
            // a single graph saved by an older version (no "flows") is still one flow to the page (lib/workflow.js cleanStore)
            List<System.Text.Json.Nodes.JsonNode?> flows = all?["flows"] is System.Text.Json.Nodes.JsonArray list ? [.. list] : all?["nodes"] is not null ? [all] : [];
            foreach (var item in flows)
            {
                var flow = item!.AsObject();
                if (disable) flow["enabled"] = false;
                foreach (var node in flow["nodes"] as System.Text.Json.Nodes.JsonArray ?? [])
                    if (node?["config"] is System.Text.Json.Nodes.JsonObject config && FlowSecret(node["type"]?.ToString()) is { } field)
                    {
                        var old = config[field]?.ToString() ?? "";
                        var now = swap($"{flow["id"]}/{node["id"]}/{field}", old, Place(field, config, flow));
                        if (now != old) config[field] = now;
                    }
            }
            return all!.ToJsonString();
        }
        catch (Exception e) when (e is JsonException or InvalidOperationException or ArgumentException or NullReferenceException) { return null; }
    }

    static byte[] KeyFrom(string password, byte[] salt) => Rfc2898DeriveBytes.Pbkdf2(password, salt, 600_000, HashAlgorithmName.SHA256, 32);

    static Sealed Seal(Secrets secrets, string password)
    {
        byte[] salt = RandomNumberGenerator.GetBytes(16), nonce = RandomNumberGenerator.GetBytes(12), tag = new byte[16];
        var plain = JsonSerializer.SerializeToUtf8Bytes(secrets, Json);
        var sealed_ = new byte[plain.Length];
        using var aes = new AesGcm(KeyFrom(password, salt), 16);
        aes.Encrypt(nonce, plain, sealed_, tag);
        return new(Convert.ToBase64String(salt), Convert.ToBase64String(nonce), Convert.ToBase64String(tag), Convert.ToBase64String(sealed_));
    }

    static Secrets? Unseal(Sealed s, string password)
    {
        try
        {
            var data = Convert.FromBase64String(s.Data);
            var plain = new byte[data.Length];
            using var aes = new AesGcm(KeyFrom(password, Convert.FromBase64String(s.Salt)), 16);
            aes.Decrypt(Convert.FromBase64String(s.Nonce), data, Convert.FromBase64String(s.Tag), plain);
            return JsonSerializer.Deserialize<Secrets>(plain, Json);
        }
        catch (Exception e) when (e is CryptographicException or FormatException or ArgumentException or JsonException) { return null; }
    }

    [HttpGet("files")] public IActionResult Files() => Ok(files.List().Select(i => new { i.Id, i.Group, i.Name, nameCode = i.NameCode, i.Size }));

    [HttpPost("export"), RequestSizeLimit(100_000)]
    public IActionResult Export([FromBody] ExportRequest r)
    {
        if (r.Sections.Contains("secrets") && (r.Password?.Length ?? 0) < 8) return I18n.Bad("EXPORTING_KEYS_TOKENS_REQUIRES_PASSWORD_AT", "Xuất key và token cần mật khẩu từ 8 ký tự");
        return Guard(() =>
        {
            var items = files.List().Where(i => r.Items?.Contains(i.Id) == true).ToList();
            Directory.CreateDirectory(runner.ExportRoot);
            var data = Signed(JsonSerializer.SerializeToUtf8Bytes(Collect(r), Json));
            // one at a time, under a name no file has: a second backup within the same second (other parts ticked) was written
            // over the first, and both answers named the one file
            lock (Naming)
            {
                var target = JobRunner.Free(runner.ExportRoot, $"videotranslator-backup-{DateTime.Now:yyyyMMdd-HHmmss}" + (items.Count > 0 ? ".zip" : ".json"));
                if (items.Count > 0) files.Write(target, data, items);
                else System.IO.File.WriteAllBytes(target, data);
                return Ok(new { path = target, size = new FileInfo(target).Length });
            }
        });
    }
    static readonly Lock Naming = new();

    internal Backup Collect(ExportRequest r) // also Migrate's backup of 1.x data
    {
        bool Want(string s) => r.Sections.Contains(s);
        var saved = prefs.Read(strict: true); // prefs.json held by another program fails the backup (IOException), never one without the settings
        var chosen = saved.Values!.Where(v => Want(SectionOf(v.Key))).ToDictionary();
        // webhook tokens and request headers never stay in the plain part: they travel only in the sealed one, when asked for
        var flowSecrets = new Dictionary<string, string>();
        if (chosen.TryGetValue("vt-workflow", out var workflows))
        {
            if (Rewrite(workflows, (at, value, _) => { if (value != "") flowSecrets[at] = value; return ""; }) is { } bare) chosen["vt-workflow"] = bare;
            else chosen.Remove("vt-workflow");
        }
        List<AgentBundle>? agents = null;
        if (Want("agents") || Want("agentData"))
            agents = [.. agent.Export(null).Agents!.Select(b => b with { Skills = Want("agents") ? b.Skills : null, Memory = Want("agentData") ? b.Memory : null, Chat = Want("agentData") ? b.Chat : null })];
        // only read when asked for: a damaged store.db must not block a backup of the rest
        var bot = Want("bots") || Want("secrets") ? bots.Export() : default;
        Sealed? secret = null;
        if (Want("secrets"))
        {
            var accounts = new Dictionary<string, Dictionary<string, string>>();
            foreach (var p in Platforms) if (social.Account(p) is { } a) accounts[p] = a;
            secret = Seal(new(saved.Keys, null, null, null, accounts, bot.Secrets, flowSecrets.Count > 0 ? flowSecrets : null), r.Password!);
        }
        var store = Store;
        PostNumbers? numbers = null;
        if (Want("stats"))
        {
            var posts = social.Posts().Where(p => p.Status == "done" && !p.Added && !string.IsNullOrEmpty(p.RemoteId)).ToList();
            foreach (var p in posts) p.Video = ""; // a path on this machine, of no use elsewhere
            var read = social.Stats().Posts;
            numbers = new(posts, posts.Where(p => read.ContainsKey(p.Id)).ToDictionary(p => p.Id, p => read[p.Id]));
        }
        return new Backup("VideoTranslator", 1, chosen.Count > 0 ? chosen : null, agents,
            Want("limits") ? agent.LimitsNow() : null, Want("limits") ? runner.Limits : null,
            Want("affiliate") ? social.Templates() : null,
            null, secret, Want("bots") ? bot.Bots : null,
            Want("products") ? new BookData(store.List<Product>("products"), store.List<MadeLink>("links"), store.List<ReportDoc>("report")) : null,
            Want("ledger") ? store.List<LedgerEntry>("ledger") : null,
            Want("bio") && store.Get<BioDoc>("bio", "main") is { } bio ? JsonDocument.Parse(bio.Json).RootElement.Clone() : null,
            numbers, Want("channels") ? [.. channels.Export()] : null, Want("channels") ? Found() : null);
    }

    /* The videos the channel checks already found (Channels.cs, channel-found.json): channel link and video key, hashed -> unix seconds, kept
       OUTSIDE the data folder (LocalState), so a copy of the data folder alone never carried them. They travel with the watched channels: on
       another machine a video found here is then not found (downloaded, run through its workflow, posted) a second time, also where the
       channel's own seen ids do not name it. */
    static readonly TimeSpan FoundKept = TimeSpan.FromDays(30); // as Channels.KnownKept
    const int FoundMax = 20000; // as Channels.KnownMax
    string FoundFile => LocalState.File(cfg, runner.DataDir, "channel-found.json");

    /// <summary>Null: no file, or this machine's own file is damaged (Channels then starts a new one too). A file held by another program
    /// fails the backup or the restore (IOException), before anything is written: never a backup without the marks, never marks written over.</summary>
    Dictionary<string, long>? Found()
    {
        try { return System.IO.File.Exists(FoundFile) ? JsonSerializer.Deserialize<Dictionary<string, long>>(System.IO.File.ReadAllText(FoundFile)) : null; }
        catch (JsonException) { return null; }
        catch (IOException e) { throw new IOException("File đang được dùng, thử lại sau", e).With("FILE_USE_TRY_AGAIN_LATER"); }
    }

    /// <summary>Adds the file's marks to this machine's: what is here stays, the later time of the two is kept. Only what Channels itself
    /// writes comes in: 16 hex digits, a time not after now and not older than the 30 days a mark is kept, the newest 20 000.</summary>
    void RestoreFound(Dictionary<string, long> marks)
    {
        var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
        var mine = Found() ?? [];
        var added = false;
        foreach (var (mark, time) in marks.Where(m => m.Key is { Length: 16 } k && k.All(c => c is >= '0' and <= '9' or >= 'A' and <= 'F') && m.Value <= now && now - m.Value <= FoundKept.TotalSeconds)
            .OrderByDescending(m => m.Value).Take(FoundMax))
            if (!mine.TryGetValue(mark, out var here) || here < time) { mine[mark] = time; added = true; }
        if (!added) return;
        foreach (var old in mine.OrderBy(m => m.Value).Take(mine.Count - FoundMax).Select(m => m.Key).ToList()) mine.Remove(old);
        Directory.CreateDirectory(System.IO.Path.GetDirectoryName(FoundFile)!);
        SafeFile.Write(FoundFile, JsonSerializer.Serialize(mine));
    }

    // the product book, ledger and bio page live in store.db (Products.cs, Ledger.cs); none of them holds a key or token
    Docs Store => new(System.IO.Path.Combine(runner.DataDir, "store.db"));
    static bool Web(string? url, bool httpsOnly = false) => string.IsNullOrEmpty(url) || Uri.TryCreate(url, UriKind.Absolute, out var u) && (u.Scheme == "https" || !httpsOnly && u.Scheme == "http");

    // as Products.Import: at most 200 000 rows a file, every number within ±10^12 (a bigger one overflows the sums of every later report)
    const int MaxReportRows = 200_000;
    const decimal MaxNumber = 1_000_000_000_000m;
    static ReportRow Capped(ReportRow r) => r with { Clicks = (long)Math.Clamp(r.Clicks, -MaxNumber, MaxNumber), Orders = (long)Math.Clamp(r.Orders, -MaxNumber, MaxNumber), Commission = Math.Clamp(r.Commission, -MaxNumber, MaxNumber) };

    /// <summary>Adds what this machine does not have yet; what is here stays. A line that does not pass the stores' own checks is left out.
    /// One read and one write (one transaction) per collection, not one connection per line.</summary>
    void RestoreBook(BookData book)
    {
        var store = Store;
        var ids = store.List<Product>("products").Select(p => p.Id).ToHashSet();
        store.PutMany("products", (book.Products ?? []).Where(p => p?.Id is { Length: > 0 and <= 40 } id && !string.IsNullOrWhiteSpace(p.Name) && Web(p.Url) && ids.Add(id)).Select(p => (p!.Id!, p!)));
        var links = store.List<MadeLink>("links");
        var newLinks = new List<MadeLink>();
        foreach (var l in book.Links ?? [])
            if (l?.Id is { Length: > 0 and <= 40 } && l.ProductId is { Length: > 0 } && l.Sub is { Length: > 0 } && !links.Any(x => x.Id == l.Id || x.Sub.Equals(l.Sub, StringComparison.OrdinalIgnoreCase)))
            {
                var clean = l with { ProductName = l.ProductName ?? "", Platform = l.Platform ?? "", PostId = l.PostId ?? "", PostLink = Web(l.PostLink) ? l.PostLink ?? "" : "", Template = l.Template ?? "" };
                links.Add(clean); newLinks.Add(clean);
            }
        store.PutMany("links", newLinks.Select(l => (l.Id, l)));
        var reports = new Dictionary<string, ReportDoc>();
        foreach (var d in book.Reports ?? [])
        {
            if (d?.Network?.Trim() is not { Length: > 0 } net || d.Rows is null) continue;
            var key = (net.Length > 60 ? net[..60] : net).ToLowerInvariant(); // as Products.NetKey
            var here = reports.GetValueOrDefault(key) ?? store.Get<ReportDoc>("report", key) ?? new(d.Network, []);
            foreach (var (k, row) in d.Rows.Take(MaxReportRows)) if (row?.Sub is not null) here.Rows.TryAdd(k, Capped(row)); // rows are keyed by their content: the same file twice adds nothing
            reports[key] = here;
        }
        store.PutMany("report", reports.Select(r => (r.Key, r.Value)));
    }

    void RestoreLedger(List<LedgerEntry> entries)
    {
        var store = Store;
        var ids = store.List<LedgerEntry>("ledger").Select(x => x.Id).ToHashSet();
        var add = new List<LedgerEntry>();
        foreach (var e in entries)
        {
            if (e?.Id is not { Length: > 0 and <= 40 } || ids.Count >= Ledger.MaxEntries || ids.Contains(e.Id)) continue;
            LedgerEntry clean;
            try { clean = Ledger.Clean(e); } catch (ArgumentException) { continue; }
            ids.Add(clean.Id); add.Add(clean);
        }
        store.PutMany("ledger", add.Select(c => (c.Id, c)));
    }

    void RestoreNumbers(PostNumbers numbers)
    {
        var readings = new Dictionary<string, PostStats>();
        foreach (var p in numbers.Posts ?? [])
        {
            if (p is null || p.Status != "done" || p.Added || string.IsNullOrEmpty(p.RemoteId) || !SocialStats.Names.ContainsKey(p.Platform ?? "")) continue;
            if (!Web(p.Link, true)) p.Link = "";
            p.Video = ""; // a path on the other machine
            // its first comment failed there, and may have been sent again there since: here it is resent only after the user checked the page (SocialPost.Unsure)
            if (p.CommentStatus == "error" && !p.Unsure)
                p.SetError(I18n.Of("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", $"Không rõ đã đăng được chưa ({p.Error}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", p.Error ?? ""));
            var kept = social.Keep(p); // the same post (platform + its id there) is never listed twice
            if (numbers.Readings?.GetValueOrDefault(p.Id) is { Snaps: not null } s) readings.TryAdd(kept.Id, s);
        }
        if (readings.Count > 0) social.ChangeStats(f => { foreach (var (id, s) in readings) f.Posts.TryAdd(id, s); return true; });
    }

    static string Extension(string path) => System.IO.Path.GetExtension(path).ToLowerInvariant();

    /* a file on this machine, chosen by path: models make backups far too large to upload through the browser */
    static void CheckPath(string path)
    {
        if (!LocalPath.Ok(path) || Extension(path) is not (".zip" or ".json") || !System.IO.File.Exists(path))
            throw new InvalidDataException("Chọn file .zip hoặc .json có trên máy này").With("CHOOSE_ZIP_JSON_FILE_MACHINE");
    }

    /* A backup's JSON carries the SHA-256 of all that stands before it as its last field: ...,"sha256":"<64 hex digits>"}. The hash is of the
       file as written without that field (the bytes up to it, then "}"). A .json backup had no check at all: a byte altered on the way (a bad
       sector, a sync tool, a mail program) was restored as it stood whenever the text still parsed. A file without the field (2.0.0 and
       before, or written by hand) restores as before; 2.0.0 reads a file with it (a field it does not know). */
    const string SumField = ",\"sha256\":\"";
    const int SumLength = 11 + 64 + 2;

    internal static byte[] Signed(byte[] json) =>
        [.. json.AsSpan(0, json.Length - 1), .. System.Text.Encoding.ASCII.GetBytes(SumField + Convert.ToHexStringLower(SHA256.HashData(json)) + "\"}")];

    static InvalidDataException Damaged(string path)
    {
        var name = System.IO.Path.GetFileName(path);
        return new InvalidDataException($"File sao lưu “{name}” bị hỏng hoặc đã bị sửa: chưa nhập gì, dữ liệu trên máy giữ nguyên").With("BACKUP_FILE_DAMAGED", name);
    }

    /// <summary>The backup read from the JSON of the file at path (the file itself, or data.json of a zip), after its checksum when it has one:
    /// one that is cut short, or does not hold the bytes that were written, is refused whole and named, before anything is changed.</summary>
    static Backup Whole(byte[] data, string path)
    {
        var text = data.AsSpan().TrimEnd(" \r\n\t"u8);
        var signed = text.Length > SumLength && text[^SumLength..].StartsWith(System.Text.Encoding.ASCII.GetBytes(SumField)) && text.EndsWith("\"}"u8);
        if (signed && !text[^66..^2].SequenceEqual(System.Text.Encoding.ASCII.GetBytes(Convert.ToHexStringLower(SHA256.HashData([.. text[..^SumLength], (byte)'}'])))))
            throw Damaged(path);
        Backup f;
        try { f = Parse(data); }
        catch (JsonException) when (!IsJson(data)) { throw Damaged(path); } // not JSON to its end: cut short
        // the field is there, not where it was written: the text was changed since
        return f.Sha256 is null || signed ? f : throw Damaged(path);
    }

    static bool IsJson(byte[] data)
    {
        try { var r = new Utf8JsonReader(data); while (r.Read()) { } return true; }
        catch (JsonException) { return false; }
    }

    /// <summary>Runs on the zip at path. One that does not open as a zip (cut short), or whose manifest, data.json or chosen files do not hold
    /// the bytes that were written (BackupFiles.Verify, before anything is changed), is named as damaged.</summary>
    static T Zipped<T>(string path, Func<ZipArchive, T> run)
    {
        ZipArchive zip;
        try { zip = ZipFile.OpenRead(path); }
        catch (InvalidDataException) { throw Damaged(path); }
        using (zip)
            try { return run(zip); }
            catch (InvalidDataException e) when (BackupFiles.IsDamaged(e)) { throw Damaged(path); }
    }

    static Backup Parse(byte[] data)
    {
        var f = JsonSerializer.Deserialize<Backup>(data, Json);
        // null where an item belongs, in a list that is read item by item without a check of its own (the others leave such an item out)
        static bool Holes<T>(IEnumerable<T?>? l) => l?.Any(x => x is null) == true;
        if (f is null || f.App != "VideoTranslator" || f.Agents?.Any(b => b?.Agent is null || Holes(b.Skills) || Holes(b.Memory) || Holes(b.Chat)) == true
            || Holes(f.BotList) || Holes(f.Affiliate) || f.Stats?.Readings?.Values.Any(s => Holes(s?.Snaps)) == true) throw new InvalidDataException("File không đúng định dạng sao lưu của ứng dụng").With("FILE_NOT_APPS_BACKUP_FORMAT");
        if (f.Format != 1) throw new InvalidDataException("File này do bản mới hơn tạo ra").With("FILE_WAS_CREATED_BY_NEWER_VERSION");
        return f;
    }

    static byte[] ReadJson(string path) => new FileInfo(path).Length <= 20_000_000 ? System.IO.File.ReadAllBytes(path) : throw new InvalidDataException("File .json quá lớn").With("JSON_FILE_IS_TOO_LARGE");

    IActionResult Guard(Func<IActionResult> run)
    {
        try { return run(); }
        catch (JsonException) { return I18n.Bad("WRONG_FILE_FORMAT", "File không đúng định dạng"); }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
    }

    /// <summary>What a file carries, for the user to tick from.</summary>
    [HttpPost("inspect"), RequestSizeLimit(4_000)]
    public IActionResult Inspect([FromBody] FileRequest r) => Guard(() =>
    {
        CheckPath(r.Path);
        Backup f;
        var items = new List<object>();
        if (Extension(r.Path) == ".zip")
        {
            (f, var manifest) = Zipped(r.Path, zip => { var m = BackupFiles.Read(zip); return (Whole(BackupFiles.Verify(zip, m, []), r.Path), m); });
            // a downloadable part (offline pack) is installed from Settings > Components, not restored here
            items = [.. manifest.Items.Where(i => i.Group != "part").Select(i => new { i.Id, i.Group, i.Name, nameCode = i.Id switch { "easyocr/all" => "EASYOCR_READS_TEXT_IN_IMAGES", "torch/all" => "DEMUCS_LAMA_MUSIC_SEPARATION_TEXT_REMOVAL", "speaker/all" => "DISTINGUISH_SPEAKERS", _ => (string?)null }, size = i.Files.Sum(x => x.Size), programs = i.Files.Count(x => BackupFiles.Pickle(x.Path)) })];
        }
        else f = Whole(ReadJson(r.Path), r.Path);
        var names = f.Prefs?.Keys.Select(SectionOf).ToHashSet() ?? [];
        if (f.Agents?.Count > 0) names.Add("agents");
        if (f.Agents?.Any(b => b.Memory?.Count > 0 || b.Chat?.Count > 0) == true) names.Add("agentData");
        if (f.Limits is not null || f.AgentLimits is not null) names.Add("limits");
        if (f.Affiliate?.Count > 0) names.Add("affiliate");
        if (f.Bots is not null || f.BotList is not null) names.Add("bots");
        if (f.Secret is not null) names.Add("secrets");
        if (f.ProductBook is not null) names.Add("products");
        if (f.Ledger?.Count > 0) names.Add("ledger");
        if (f.Bio is not null) names.Add("bio");
        if (f.Stats?.Posts?.Count > 0) names.Add("stats");
        if (f.Channels?.Count > 0) names.Add("channels");
        return Ok(new { sections = names, items });
    });

    [HttpPost("import"), RequestSizeLimit(100_000)]
    public IActionResult Import([FromBody] ImportRequest r) => Guard(() =>
    {
        CheckPath(r.Path);
        if (Extension(r.Path) == ".json") return Apply(r, Whole(ReadJson(r.Path), r.Path), null);
        return Zipped(r.Path, zip =>
        {
            var manifest = BackupFiles.Read(zip);
            var chosen = manifest.Items.Where(i => i.Group != "part" && r.Items?.Contains(i.Id) == true).ToList();
            var data = Whole(BackupFiles.Verify(zip, manifest, chosen), r.Path);
            return Apply(r, data, () => files.Restore(zip, chosen, r.Programs));
        });
    });

    IActionResult Apply(ImportRequest r, Backup f, Func<(int Written, int Kept)>? restore)
    {
        bool Want(string s) => r.Sections.Contains(s);
        Secrets? secrets = null;
        if (Want("secrets") && f.Secret is not null && (secrets = Unseal(f.Secret, r.Password ?? "")) is null)
            return I18n.Bad("WRONG_PASSWORD_NOTHING_IMPORTED", "Sai mật khẩu (chưa nhập gì)"); // before anything is changed

        // a file from before there was a list: its bots come in as new ones, so nothing of the bots here is overwritten
        List<Bot> botFile = Want("bots") ? [.. f.BotList ?? []] : [];
        var botSecrets = new Dictionary<string, string[]>(secrets?.BotSecrets ?? []);
        if (Want("bots") && f.Bots is { } legacy)
        {
            // ids from the file's content: the same file imported again (say, with its password this time) changes these bots, it does not add two more
            var tag = Convert.ToHexString(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(legacy)))[..12].ToLowerInvariant();
            foreach (var split in Bots.Split(legacy with { TelegramToken = secrets?.TelegramToken ?? "", DiscordToken = secrets?.DiscordToken ?? "", Key = secrets?.BotKey ?? "" }))
            {
                var b = split with { Id = tag + split.Platform[..1] };
                botFile.Add(b);
                botSecrets[b.Id] = [b.Token, b.Key];
            }
        }
        if (botFile.Count > 0 && !bots.Fits(botFile)) return I18n.Bad("AT_MOST_BOTS", $"Tối đa {Bots.Max} bot", Bots.Max.ToString()); // before anything is changed
        // first: a marks file held by another program stops the restore here, with nothing changed yet. Marks alone do nothing; they
        // are there before the channels below come in, so no check of a restored channel can run without them
        if (Want("channels") && f.ChannelFound is { Count: > 0 } found) RestoreFound(found);

        var notes = new List<string>();
        var noteCodes = new List<object>();
        if (restore?.Invoke() is { } done && done.Written + done.Kept > 0)
        {
            var text = $"Đã chép {done.Written} file giọng/model" + (done.Kept > 0 ? $", giữ nguyên {done.Kept} file đã có trên máy" : "");
            notes.Add(text);
            noteCodes.Add(done.Kept > 0
                ? (object)new object[] { new { code = "COPIED_VOICE_MODEL_FILES", args = new[] { done.Written.ToString() }, text }, new { code = "KEEPING_FILES_ALREADY_MACHINE", args = new[] { done.Kept.ToString() }, text = "" } }
                : new { code = "COPIED_VOICE_MODEL_FILES", args = new[] { done.Written.ToString() }, text });
        }
        var values = (f.Prefs ?? []).Where(v => Want(SectionOf(v.Key))).ToDictionary();
        if (values.TryGetValue("vt-workflow", out var flows))
        {
            // A token or headers field the file has empty (a backup leaves them out) gets, in this order: the value from the file's
            // sealed part, when it was opened with the password; else the value this machine already has in the same block (same flow
            // id, node id and field) when the file's block is aimed at the same place (Place: a file from elsewhere with the ids of a
            // workflow here and another address must not get this machine's Authorization or API key sent there), so restoring a backup
            // without its password onto the same machine never wipes them; else it stays empty (a webhook then answers nothing until the
            // editor gives it a new address, an HTTP block calls without headers until they are typed again). A value the file has (older backups) is kept.
            var here = new Dictionary<string, (string Value, string Place)>();
            if (prefs.Values().GetValueOrDefault("vt-workflow") is { } mine) Rewrite(mine, (at, value, place) => { here[at] = (value, place); return value; });
            if (Rewrite(flows, (at, value, place) => value != "" ? value : secrets?.FlowSecrets?.GetValueOrDefault(at) ?? (here.TryGetValue(at, out var kept) && kept.Place == place ? kept.Value : ""), disable: true) is { } off)
                values["vt-workflow"] = off;
            else values.Remove("vt-workflow");
        }
        prefs.Merge(new(values, secrets?.Keys));
        if (Want("limits"))
        {
            if (f.AgentLimits is not null) agent.SaveLimits(f.AgentLimits);
            if (f.Limits is not null) runner.Limits = f.Limits;
        }
        if ((Want("agents") || Want("agentData")) && f.Agents is not null)
        {
            var bundles = f.Agents.Select(b => b with { Skills = Want("agents") ? b.Skills : null, Memory = Want("agentData") ? b.Memory : null, Chat = Want("agentData") ? b.Chat : null }).ToList();
            var skipped = agent.Import(new(bundles), "", Want("agents") && r.RestoreRights);
            if (skipped > 0)
            {
                var text = $"{skipped} agent bị bỏ qua vì đã đủ số lượng";
                notes.Add(text);
                noteCodes.Add(new { code = "AGENTS_SKIPPED_BECAUSE_LIMIT_REACHED", args = new[] { skipped.ToString() }, text });
            }
        }
        if (Want("affiliate"))
            foreach (var t in f.Affiliate ?? [])
                if (!string.IsNullOrWhiteSpace(t.Name) && t.Template is not null) social.SetTemplate(t);
        if (Want("products") && f.ProductBook is { } book) lock (Products.Gate) RestoreBook(book);
        if (Want("ledger") && f.Ledger is { } ledger) lock (Ledger.Gate) RestoreLedger(ledger);
        // the page here is kept; one from the file must pass the store's own check
        if (Want("bio") && f.Bio is { ValueKind: JsonValueKind.Object } bio && Store.Get<BioDoc>("bio", "main") is null && bio.GetRawText().Length <= BioStore.MaxJson) new BioStore(runner).Put(bio);
        if (Want("stats") && f.Stats is { } numbers) RestoreNumbers(numbers);
        // after the workflows above, so an action that points to one restored with them is kept
        if (Want("channels") && f.Channels is { } watched) channels.Restore(watched);
        const string botOff = "Bot đang tắt: kiểm tra ID Admin và danh sách ở tab Agent rồi bật lại";
        if (botFile.Count > 0)
        {
            // switched off; without "restore rights" no admin, and the listed people only get to chat
            var named = bots.Import(botFile, r.RestoreRights, botSecrets);
            notes.Add(botOff);
            noteCodes.Add(new { code = "BOT_OFF_CHECK_ADMIN_ID_LISTS", text = botOff });
            if (named) // never from a file: whoever wrote it would be the admin here
            {
                const string adminKept = "ID Admin của bot không lấy từ file sao lưu: tự đặt lại ở tab Agent trước khi bật bot";
                notes.Add(adminKept);
                noteCodes.Add(new { code = "BOT_ADMIN_NOT_FROM_BACKUP_SET_AGAIN", text = adminKept });
            }
        }
        foreach (var (platform, fields) in secrets?.Accounts ?? [])
            if (Platforms.Contains(platform)) social.SetAccount(platform, fields);
        return Ok(new { notes, noteCodes });
    }
}
