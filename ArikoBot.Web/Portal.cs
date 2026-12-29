using System.Collections.Concurrent;
using System.Diagnostics;
using System.Security.Cryptography;
using System.Security.Cryptography.X509Certificates;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.DataProtection;
using Microsoft.AspNetCore.Http.Features;
using Microsoft.AspNetCore.Mvc;

public partial class JobRunner
{
    /// <summary>Rewrites a visitor's sound or video file (arikobot/untrusted.py). False when it is not what its name says.</summary>
    public async Task<bool> CleanUpload(string source, string target, CancellationToken ct)
    {
        var psi = NewPsi();
        foreach (var a in new[] { "-m", "arikobot.untrusted", source, target }) psi.ArgumentList.Add(a);
        return (await Proc.RunAsync(psi, ct)).Code == 0 && new FileInfo(target) is { Exists: true, Length: > 0 };
    }

    /// <summary>
    /// An upload as it arrived (raw, deleted here) becomes our own copy of its pictures and sound beside it, named as wanted
    /// but with the extension of what it holds. Null, with nothing kept, when it is no media we know.
    /// </summary>
    public async Task<string?> TakeUpload(string raw, string wanted, CancellationToken ct)
    {
        string source = raw, target = "";
        try
        {
            if (MediaKind(raw, Path.GetExtension(wanted)) is not { } kind) return null;
            target = Path.Combine(Path.GetDirectoryName(wanted)!, Path.GetFileNameWithoutExtension(wanted) + (kind.Ext == ".m4v" ? ".mp4" : kind.Ext));
            // untrusted.py takes what rust/vtcore names, and RF64/BW64 as WAV; the two kinds it does not are kept as they came (MediaKind says why that is safe)
            if (kind.Demuxer is "flv" or "asf") { File.Move(raw, target); return target; }
            File.Move(raw, source = raw + kind.Ext); // the check is made again there, by this extension
            if (await CleanUpload(source, target, ct)) return target;
            File.Delete(target);
            return null;
        }
        finally { File.Delete(source); }
    }

    static readonly string[] MediaKinds = [".mp4", ".mkv", ".webm", ".mov", ".avi", ".m4v", ".mp3", ".m4a", ".wav", ".flac", ".ogg", ".ts", ".aac"];

    /// <summary>
    /// What a file on this machine holds, by its first bytes: the extension of that kind (the name's own when the content agrees:
    /// an .mp4 that is really a Matroska file is one all the same) and the ffmpeg demuxer for it. Null when it is no media we know.
    /// ffmpeg decides by itself what a file is, and a playlist or manifest under a video's name has it open the files it lists.
    /// </summary>
    public static (string Ext, string Demuxer)? MediaKind(string file, string? named = null)
    {
        var head = new byte[MediaHead];
        int got;
        try { using var peek = File.OpenRead(file); got = ReadHead(peek, head); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
        return MediaKind(head.AsSpan(0, got), named ?? Path.GetExtension(file));
    }

    public const int MediaHead = 64 * 1024; // an MPEG-TS packet is 188 bytes, an MP3 may start after junk

    /// <summary>
    /// The bytes a file is judged by: its first ones, or the ones after its ID3v2 tag. A tag holds words and a cover picture of any
    /// size and says nothing of what follows it, and what follows it is what the file is (rust/vtcore wants the sound itself).
    /// </summary>
    public static int ReadHead(Stream file, byte[] head)
    {
        var got = file.ReadAtLeast(head, head.Length, false);
        // "ID3", version, flags, the size in four bytes of 7 bits; a footer repeats the 10 bytes of the header
        if (got < 10 || !head.AsSpan().StartsWith("ID3"u8) || ((head[6] | head[7] | head[8] | head[9]) & 0x80) != 0) return got;
        long sound = 10 + (head[6] << 21 | head[7] << 14 | head[8] << 7 | head[9]) + ((head[5] & 0x10) != 0 ? 10 : 0);
        if (sound >= file.Length) return got;
        file.Position = sound;
        return file.ReadAtLeast(head, head.Length, false);
    }

    /// <summary>The same from the first MediaHead bytes and the extension the file is named with.</summary>
    public static (string Ext, string Demuxer)? MediaKind(ReadOnlySpan<byte> h, string named)
    {
        foreach (var ext in MediaKinds.Prepend(named.ToLowerInvariant()))
            if (ext != ".mp3" && VtCore.MediaFormat(h, ext) is { } demuxer) return (ext, demuxer);
        // two kinds the pages take that rust/vtcore does not name; both start with bytes no list of files can start with
        if (h.Length > 9 && h.StartsWith("FLV\u0001"u8) && h[5..9].SequenceEqual((byte[])[0, 0, 0, 9])) return (".flv", "flv");
        if (h.StartsWith((byte[])[0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C])) return (".wmv", "asf");
        if (Wave64(h)) return (".wav", "wav");
        // MP3 last: it is found by a frame anywhere in the first bytes, which a file of another kind may hold too
        return VtCore.MediaFormat(h, ".mp3") is { } mp3 ? (".mp3", mp3) : null;
    }

    /// <summary>A WAV past 4 GB (recorders, ffmpeg -rf64): RF64 or BW64 in place of RIFF, read by ffmpeg's own wav demuxer.</summary>
    public static bool Wave64(ReadOnlySpan<byte> h) => h.Length >= 12 && (h.StartsWith("RF64"u8) || h.StartsWith("BW64"u8)) && h[8..12].SequenceEqual("WAVE"u8);

    /// <summary>
    /// The ffmpeg demuxer for a file named with this extension when its first bytes agree, null when they do not: what rust/vtcore
    /// names, and RF64/BW64 under .wav. Every check of a name against the content asks here (a download, a visitor's upload, a
    /// voice sample), so that all of them take the files MediaKind and untrusted.py take.
    /// </summary>
    public static string? MediaFormat(ReadOnlySpan<byte> h, string ext) =>
        VtCore.MediaFormat(h, ext) ?? (ext.Trim().Equals(".wav", StringComparison.OrdinalIgnoreCase) && Wave64(h) ? "wav" : null);

    /// <summary>ffmpeg's arguments to open such a file as the kind it is and nothing else; null when it is no media we know.</summary>
    public static string[]? MediaInput(string file) => MediaKind(file) is { } kind ? ["-protocol_whitelist", "file", "-f", kind.Demuxer, "-i", file] : null;

    public static Exception NotMedia() => new InvalidDataException("Loại file không được hỗ trợ").With("UNSUPPORTED_FILE_TYPE");
}

public record PortalGuest(string Id, string Name, string Hash, DateTime Created);
public record PortalSettings(bool Enabled = false, int Port = 8443, string CertPath = "", string CertPassword = "", int MaxUploadMb = 500, int JobsPerDay = 10,
    int KeepHours = 24, string Model = "small", PortalGuest[]? Guests = null, Dictionary<string, string>? Jobs = null); // Jobs: job id -> guest id

/// <summary>
/// The service for people elsewhere: a second web server on its own port that knows nothing but signing in with an invite
/// code, uploading a video or pictures, and fetching one's own results. The application itself stays on this machine.
/// With a certificate it serves HTTPS to the network; without one it listens on 127.0.0.1 only, for a tunnel or proxy
/// that adds HTTPS. Plain HTTP is never offered to the network.
/// </summary>
public class Portal(JobRunner runner, SetupService setup, IDataProtectionProvider dp, ILogger<Portal> log, IConfiguration cfg) : IHostedService
{
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };
    static readonly Regex Lang = new("^(vi|en|zh|ja|ko|fr|de|es|ru|th|id|pt|it)$");
    const int MaxActive = 3, MaxImages = 30, MaxImageBytes = 15_000_000;
    readonly IDataProtector sessions = dp.CreateProtector("VideoTranslator.Portal");
    readonly object gate = new();
    readonly ConcurrentDictionary<string, (int Count, DateTime Since)> failures = new();
    readonly ConcurrentDictionary<string, byte> uploading = new();
    readonly ConcurrentDictionary<string, List<DateTime>> used = new();
    WebApplication? server;
    Timer? sweep, again;

    public string State { get; private set; } = "";
    public I18nText ErrorInfo { get; private set; } = new("");
    public string Error => ErrorInfo.Text;

    string File_ => Path.Combine(runner.DataDir, "portal.json");

    public PortalSettings Settings => Read() ?? new();

    /// <summary>Null: the file is there and cannot be read now.</summary>
    PortalSettings? Read()
    {
        lock (gate)
            try { return File.Exists(File_) ? Checked(JsonSerializer.Deserialize<PortalSettings>(File.ReadAllText(File_), Json) ?? new()) : new(); }
            catch (Exception e) when (e is IOException or JsonException) { return null; }
    }

    void Change(Func<PortalSettings, PortalSettings> change)
    {
        lock (gate)
        {
            // not Settings: an unreadable file must not come back as "no guests" and be written over
            var next = change(Checked(SafeFile.Load<PortalSettings>(File_, Json) ?? new()));
            Directory.CreateDirectory(runner.DataDir);
            SafeFile.Write(File_, JsonSerializer.Serialize(next, Json));
        }
    }

    /* What the owner took away, kept OUTSIDE the data folder (LocalState, beside SocialStore's started-posts.json). The data folder may sit in
       OneDrive or come back from a backup: a portal.json that went back to an older copy would give a revoked guest the access again, by the
       old cookie and by the old code. A guest named here is not in Settings whatever portal.json says. Ids are never used twice.
       Off: the owner closed the service on this machine; an older copy that says Enabled does not open it to the network again. */
    public record Kept(HashSet<string>? Revoked = null, bool Off = false);
    Kept? kept; // read once: only this process writes the file
    string keptFile = ""; // where it was read, and where it is written: the same place
    bool unread; // the place could not be found out at the last try

    /// <summary>
    /// IOException FILE_USE_TRY_AGAIN_LATER while the folder's name cannot be read (LocalState.Name: the file "local-state" held by another
    /// program): the place made from the data folder's path is then a guess, empty for a data folder that was moved, and "nothing there" read
    /// as "nobody revoked" let a revoked guest in again by an older portal.json; the next write put that empty list over the real one.
    /// Nothing is kept from such a try: the next one asks again. Read() answers null on it, so there are no guests and no service meanwhile.
    /// </summary>
    Kept Local()
    {
        lock (gate)
        {
            if (kept is not null) return kept;
            var file = LocalState.File(cfg, runner.DataDir, "portal-state.json", out unread);
            if (unread) throw new IOException("File đang được dùng, thử lại sau").With("FILE_USE_TRY_AGAIN_LATER");
            try { kept = File.Exists(file) ? JsonSerializer.Deserialize<Kept>(File.ReadAllText(file), Json) : null; }
            catch (JsonException) { }
            keptFile = file;
            return kept ??= new();
        }
    }

    void Keep(Func<Kept, Kept> change)
    {
        lock (gate)
        {
            var next = change(Local());
            Directory.CreateDirectory(Path.GetDirectoryName(keptFile)!);
            SafeFile.Write(keptFile, JsonSerializer.Serialize(next, Json));
            kept = next;
        }
    }

    PortalSettings Checked(PortalSettings s)
    {
        if (Local().Off && s.Enabled) s = s with { Enabled = false };
        return Local().Revoked is { Count: > 0 } gone && s.Guests?.Any(g => gone.Contains(g.Id)) == true ? s with { Guests = [.. s.Guests.Where(g => !gone.Contains(g.Id))] } : s;
    }

    // ---- the owner's side -------------------------------------------------------------------------------------------

    /// <summary>The stamp of what the owner sets (Stamp): not the guests or their jobs, which change without the owner.</summary>
    public static string Seen(PortalSettings s) => Stamp.Of(Owned(s));
    static object Owned(PortalSettings s) => new { s.Enabled, s.Port, s.CertPath, s.CertPassword, s.MaxUploadMb, s.JobsPerDay, s.KeepHours, s.Model };

    /// <summary>A certificate password given as null is kept. seen: the stamp the page read; InvalidOperationException RECORD_CHANGED_ELSEWHERE
    /// when the settings changed since (another window switched the service off: this one's older copy must not switch it on again). Null: saved as before.</summary>
    public async Task Configure(PortalSettings next, string? certPassword, string? seen = null)
    {
        if (Read() is { } now) Stamp.Check(seen, Owned(now)); // before the closed mark below: a refused save changes nothing
        if (!next.Enabled && !Local().Off) Keep(k => k with { Off = true }); // before portal.json: a stop in between leaves it closed
        Change(old => { Stamp.Check(seen, Owned(old)); return old with
        {
            Enabled = next.Enabled, Port = Math.Clamp(next.Port, 1024, 65535), CertPath = (next.CertPath ?? "").Trim().Trim('"'),
            CertPassword = certPassword is null ? old.CertPassword : certPassword == "" ? "" : sessions.Protect(certPassword),
            MaxUploadMb = Math.Clamp(next.MaxUploadMb, 1, 4000), JobsPerDay = Math.Clamp(next.JobsPerDay, 1, 1000),
            KeepHours = Math.Clamp(next.KeepHours, 1, 720), Model = next.Model is "tiny" or "base" or "small" or "medium" or "large-v3" or "turbo" ? next.Model : "small",
        }; });
        if (next.Enabled && Local().Off) Keep(k => k with { Off = false });
        await Restart();
    }

    static string Hash(string code) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(Regex.Replace(code.ToUpperInvariant(), "[^A-Z0-9]", ""))));

    /// <summary>The code is returned once and only its hash is kept.</summary>
    public string Invite(string name)
    {
        var code = RandomNumberGenerator.GetString("ABCDEFGHJKLMNPQRSTUVWXYZ23456789", 16);
        code = string.Join('-', code.Chunk(4).Select(c => new string(c)));
        name = name.Trim();
        Change(s => s with { Guests = [.. s.Guests ?? [], new(Guid.NewGuid().ToString("N")[..10], name.Length > 40 ? name[..40] : name, Hash(code), DateTime.Now)] });
        return code;
    }

    /// <summary>Takes the access away at once, with that person's jobs and files.</summary>
    public void Revoke(string id)
    {
        if (Settings.Guests?.Any(g => g.Id == id) == true) Keep(k => k with { Revoked = [.. k.Revoked ?? [], id] }); // first: a stop in between leaves the guest out
        Change(s => s with { Guests = [.. (s.Guests ?? []).Where(g => g.Id != id)] });
        foreach (var (job, owner) in Settings.Jobs ?? []) if (owner == id) Drop(job);
    }

    readonly object dropping = new();

    // one at a time: a second Delete pressed meanwhile would find the job out of the list, and a folder half deleted by the first
    void Drop(string jid)
    {
        lock (dropping)
        {
            if (runner.Jobs.TryGetValue(jid, out var job) && job.Status is "queued" or "running") { job.Cancel.Cancel(); return; } // the next sweep removes it
            // out of the list first: the save at the end of a job that has just ended would write its folder again (JobsController.Remove)
            if (job is not null && !runner.Forget(job)) return;
            var dir = Path.Combine(runner.DataDir, jid);
            try { if (Directory.Exists(dir)) Directory.Delete(dir, true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { if (job is not null) runner.PutBack(job); return; }
            Change(s => s with { Jobs = (s.Jobs ?? []).Where(j => j.Key != jid).ToDictionary() });
        }
    }

    /// <summary>Results are kept for a while, then removed.</summary>
    void Sweep()
    {
        if (Read() is not { } s) return; // unreadable now: "no jobs listed, kept 24 hours" would be a guess
        // a visitor's job that portal.json does not list (the file went back to an older copy): nobody can see or remove it, and it would stay for ever
        foreach (var job in runner.Jobs.Values.Where(j => j.Guest && s.Jobs?.ContainsKey(j.Id) != true && j.Status is not ("queued" or "running") && j.Created < DateTime.Now.AddHours(-s.KeepHours)).ToList())
            Drop(job.Id);
        foreach (var (jid, owner) in s.Jobs ?? [])
        {
            var gone = s.Guests?.Any(g => g.Id == owner) != true;
            if (!runner.Jobs.TryGetValue(jid, out var job)) { if (!uploading.ContainsKey(owner)) Drop(jid); }
            else
            {
                job.Guest = true; // a job cut off by a restart has no job.json and is rebuilt as the owner's: this record says whose it is
                if (job.Status is not ("queued" or "running") && (gone || job.Created < DateTime.Now.AddHours(-s.KeepHours))) Drop(jid);
            }
        }
    }

    // ---- the server -------------------------------------------------------------------------------------------------

    public async Task StartAsync(CancellationToken ct)
    {
        await Restart();
        sweep = new Timer(_ => { try { Sweep(); } catch (Exception e) { log.LogWarning(e, "portal sweep"); } }, null, TimeSpan.FromMinutes(1), TimeSpan.FromMinutes(10));
    }

    public async Task StopAsync(CancellationToken ct)
    {
        sweep?.Dispose();
        again?.Dispose();
        await Close();
    }

    async Task Close()
    {
        if (server is null) return;
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        try { await server.StopAsync(limit.Token); await server.DisposeAsync(); }
        catch (OperationCanceledException) { }
        server = null;
    }

    readonly SemaphoreSlim restarting = new(1);

    async Task Restart()
    {
        await restarting.WaitAsync();
        try
        {
            await Close();
            State = "";
            ErrorInfo = new("");
            var s = Settings;
            again?.Dispose();
            // what the owner took away could not be read (Local): closed for now, not for good. Asked again soon, the name file is seldom held long
            if (unread) { ErrorInfo = I18n.Of("FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau"); again = new Timer(_ => _ = Restart(), null, TimeSpan.FromSeconds(5), Timeout.InfiniteTimeSpan); return; }
            if (!s.Enabled) return;
            try
            {
                // a network path would hand Windows' login to that host
                if (s.CertPath != "" && !LocalPath.Ok(s.CertPath)) throw new IOException("Đường dẫn chứng chỉ phải là đường dẫn đầy đủ trên máy này (không nhận UNC).").With("CERTIFICATE_PATH_MUST_BE_FULL_LOCAL_PATH");
                var cert = s.CertPath == "" ? null : X509CertificateLoader.LoadPkcs12FromFile(s.CertPath, s.CertPassword == "" ? null : sessions.Unprotect(s.CertPassword));
                server = Build(s, cert);
                await server.StartAsync();
                State = cert is null ? $"http://127.0.0.1:{s.Port}" : $"https://0.0.0.0:{s.Port}";
            }
            catch (Exception e)
            {
                ErrorInfo = I18n.From(e);
                if (server is not null) { await server.DisposeAsync(); server = null; }
            }
        }
        finally { restarting.Release(); }
    }

    static byte[] Page(string name)
    {
        using var from = typeof(Portal).Assembly.GetManifestResourceStream("portal." + name)!;
        using var to = new MemoryStream();
        from.CopyTo(to);
        return to.ToArray();
    }

    static IResult Fail(string code, int status = 400) => Results.Json(new { error = code }, statusCode: status);

    WebApplication Build(PortalSettings s, X509Certificate2? cert)
    {
        var b = WebApplication.CreateSlimBuilder();
        if (cert is not null) b.WebHost.UseKestrelHttpsConfiguration();
        b.WebHost.ConfigureKestrel(k =>
        {
            k.Limits.MaxRequestBodySize = 16_000; // only the upload raises it, after the sign-in
            if (cert is null) k.ListenLocalhost(s.Port); else k.ListenAnyIP(s.Port, o => o.UseHttps(cert));
        });
        b.Services.Configure<FormOptions>(o => o.MultipartBodyLengthLimit = long.MaxValue);
        var app = b.Build();

        app.Use(async (c, next) =>
        {
            var h = c.Response.Headers;
            h.ContentSecurityPolicy = "default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; form-action 'self'; frame-ancestors 'none'";
            h.XContentTypeOptions = "nosniff";
            h["Referrer-Policy"] = "no-referrer";
            h.CacheControl = "no-store";
            // a header another site cannot send without this server's consent, which it never gives
            if (!HttpMethods.IsGet(c.Request.Method) && c.Request.Headers["X-Portal"] != "1") { c.Response.StatusCode = 403; return; }
            await next();
        });
        foreach (var (path, name, type) in new[] { ("/", "index.html", "text/html; charset=utf-8"), ("/app.js", "app.js", "text/javascript; charset=utf-8"), ("/style.css", "style.css", "text/css; charset=utf-8") })
            app.MapGet(path, () => Results.Bytes(Page(name), type));
        app.MapPost("/api/login", Login);
        app.MapPost("/api/logout", (HttpContext c) => { c.Response.Cookies.Delete("portal"); return Results.NoContent(); });
        app.MapGet("/api/me", (HttpContext c) => Who(c) is { } g ? Results.Json(Mine(g)) : Fail("signin", 401));
        // the second parameter matters: with HttpContext alone, a Task-returning lambda is a RequestDelegate and its result is thrown away
        app.MapPost("/api/video", (HttpContext c, CancellationToken _) => Upload(c, video: true));
        app.MapPost("/api/images", (HttpContext c, CancellationToken _) => Upload(c, video: false));
        app.MapDelete("/api/jobs/{id}", (HttpContext c, string id) =>
        {
            if (Who(c) is not { } g) return Fail("signin", 401);
            if (!Owns(g, id)) return Fail("none", 404);
            Drop(id);
            return Results.NoContent();
        });
        app.MapGet("/api/jobs/{id}/files/{name}", (HttpContext c, string id, string name) =>
        {
            if (Who(c) is not { } g) return Fail("signin", 401);
            if (!Owns(g, id) || !runner.Jobs.TryGetValue(id, out var job) || !job.Files.ContainsValue(name)) return Fail("none", 404);
            // a .cbz is a zip: named so, a phone can open it. Everything is a download, nothing is shown by the browser.
            return Results.File(Path.Combine(runner.DataDir, id, "out", name), "application/octet-stream", name.EndsWith(".cbz") ? name[..^4] + ".zip" : name, enableRangeProcessing: true);
        });
        return app;
    }

    bool Owns(PortalGuest g, string jid) => Settings.Jobs?.GetValueOrDefault(jid) == g.Id;

    object Mine(PortalGuest g)
    {
        var s = Settings;
        var jobs = (s.Jobs ?? []).Where(j => j.Value == g.Id).Select(j => runner.Jobs.GetValueOrDefault(j.Key)).OfType<Job>().OrderByDescending(j => j.Created)
            // no step text and no error text: they can name folders of this machine
            .Select(j => new { id = j.Id, name = j.Stem, tgt = j.Tgt, status = j.Status, percent = j.Percent, files = j.Files.Values.ToArray() }).ToArray();
        return new { name = g.Name, maxMb = s.MaxUploadMb, left = Math.Max(0, s.JobsPerDay - Today(g.Id)), keepHours = s.KeepHours, jobs };
    }

    int Today(string guest)
    {
        var list = used.GetOrAdd(guest, _ => []);
        lock (list) { list.RemoveAll(t => t < DateTime.UtcNow.AddDays(-1)); return list.Count; }
    }

    PortalGuest? Who(HttpContext c)
    {
        try
        {
            var parts = sessions.Unprotect(c.Request.Cookies["portal"] ?? "").Split('|');
            return DateTime.UtcNow.Ticks < long.Parse(parts[1]) ? Settings.Guests?.FirstOrDefault(g => g.Id == parts[0]) : null;
        }
        catch (Exception e) when (e is CryptographicException or FormatException or IndexOutOfRangeException) { return null; }
    }

    /// <summary>The caller's address. A proxy or tunnel on this machine passes it on in a header; nobody else is believed.</summary>
    static string From(HttpContext c)
    {
        var ip = c.Connection.RemoteIpAddress;
        if (ip is not null && System.Net.IPAddress.IsLoopback(ip))
        {
            var passed = c.Request.Headers["X-Forwarded-For"].LastOrDefault()?.Split(',')[^1].Trim() ?? c.Request.Headers["CF-Connecting-IP"].FirstOrDefault();
            if (!string.IsNullOrEmpty(passed)) return passed;
        }
        return ip?.ToString() ?? "";
    }

    public record SignIn(string Code);

    IResult Login(HttpContext c, SignIn body)
    {
        var from = From(c);
        var now = DateTime.UtcNow;
        if (failures.Count > 10_000) foreach (var old in failures.Where(x => now - x.Value.Since > TimeSpan.FromMinutes(15)).ToList()) failures.TryRemove(old.Key, out _);
        // still full of fresh entries (many addresses, or a forged X-Forwarded-For): drop the oldest, never lock every new guest out
        if (failures.Count > 20_000) foreach (var old in failures.OrderBy(x => x.Value.Since).Take(failures.Count - 10_000).ToList()) failures.TryRemove(old.Key, out _);
        var f = failures.GetValueOrDefault(from);
        if (now - f.Since > TimeSpan.FromMinutes(15)) f = (0, now);
        if (f.Count >= 10) return Fail("later", 429);
        var hash = Hash(body.Code ?? "");
        if (Settings.Guests?.FirstOrDefault(g => g.Hash == hash) is not { } guest)
        {
            failures[from] = (f.Count + 1, f.Since);
            return Fail("code", 401);
        }
        var local = c.Request.Host.Host is "127.0.0.1" or "localhost";
        c.Response.Cookies.Append("portal", sessions.Protect($"{guest.Id}|{now.AddDays(30).Ticks}"),
            new CookieOptions { HttpOnly = true, SameSite = SameSiteMode.Strict, Secure = !local, MaxAge = TimeSpan.FromDays(30) });
        return Results.NoContent();
    }

    async Task<IResult> Upload(HttpContext c, bool video)
    {
        if (Who(c) is not { } guest) return Fail("signin", 401);
        var s = Settings;
        if (setup.State != "ready") return Fail("starting", 503);
        if (Today(guest.Id) >= s.JobsPerDay) return Fail("daily", 429);
        bool Busy(string jid) => runner.Jobs.TryGetValue(jid, out var j) && j.Status is "queued" or "running";
        if ((s.Jobs ?? []).Count(j => Busy(j.Key)) >= MaxActive || (s.Jobs ?? []).Any(j => j.Value == guest.Id && Busy(j.Key))) return Fail("busy", 429);
        if (!uploading.TryAdd(guest.Id, 0)) return Fail("busy", 429);
        var jid = Guid.NewGuid().ToString("N")[..12];
        var started = false;
        try
        {
            c.Features.Get<IHttpMaxRequestBodySizeFeature>()!.MaxRequestBodySize = s.MaxUploadMb * 1_000_000L;
            IFormCollection form;
            try { form = await c.Request.ReadFormAsync(c.RequestAborted); }
            catch (Exception e) when (e is BadHttpRequestException or InvalidDataException or IOException) { return Fail("large", 413); }
            string src = form["src"].ToString(), tgt = form["tgt"].ToString();
            if (!Lang.IsMatch(tgt) || (src != "" && !Lang.IsMatch(src))) return Fail("lang");
            var files = form.Files.ToArray();
            if (files.Length == 0 || files.Length > (video ? 1 : MaxImages)) return Fail("files");
            var kind = form["kind"].ToString() is "photo" or "document" ? form["kind"].ToString() : "comic";

            var names = new List<string>();
            var dir = Path.Combine(runner.DataDir, jid, "in");
            foreach (var file in files)
            {
                var head = new byte[64 * 1024];
                int got;
                await using (var peek = file.OpenReadStream()) got = video ? JobRunner.ReadHead(peek, head) : await peek.ReadAtLeastAsync(head, head.Length, false);
                var name = SafeName(file.FileName);
                var ext = Path.GetExtension(name).ToLowerInvariant();
                if (video ? !IsMedia(head.AsSpan(0, got), ext) : file.Length > MaxImageBytes || !IsImage(head.AsSpan(0, got), ext)) return Fail("type");
                while (names.Contains(name, StringComparer.OrdinalIgnoreCase)) name = "_" + name;
                names.Add(name);
                Directory.CreateDirectory(dir);
                await using var to = File.Create(Path.Combine(dir, name));
                await file.CopyToAsync(to, c.RequestAborted);
            }

            var input = "";
            if (video) // the pipeline only ever sees our own copy, never the file as it arrived
            {
                var ext = Path.GetExtension(names[0]).ToLowerInvariant();
                var raw = Path.Combine(dir, ".raw" + ext);
                File.Move(Path.Combine(dir, names[0]), raw);
                input = Path.Combine(dir, Path.GetFileNameWithoutExtension(names[0]) + (ext == ".m4v" ? ".mp4" : ext));
                if (!await runner.CleanUpload(raw, input, c.RequestAborted)) return Fail("type");
                File.Delete(raw);
            }
            // revoked while the file came in (Checked leaves a revoked guest out): no job for that visitor. Asked under the lock that writes portal.json
            var still = false;
            Change(x => (still = x.Guests?.Any(g => g.Id == guest.Id) == true) ? x with { Jobs = new Dictionary<string, string>(x.Jobs ?? []) { [jid] = guest.Id } } : x);
            if (!still) return Fail("signin", 401);
            var job = video
                ? runner.Start(input, jid, new(tgt, src == "" ? null : src, s.Model, form["burn"] == "1", false, false, true, "sapi", null, null, true, "erase", true, null, null, "srt", false), guest: true)
                : runner.StartComic(jid, dir, new(tgt, src == "" ? "ja" : src, "auto", "auto", true, null, null, Kind: kind), guest: true);
            job.Guest = true; // kept out of the owner's history, posting list, agent and export folders
            started = true;
            var list = used.GetOrAdd(guest.Id, _ => []);
            lock (list) list.Add(DateTime.UtcNow);
            return Results.Json(new { id = jid });
        }
        finally
        {
            uploading.TryRemove(guest.Id, out _);
            if (!started) try { Directory.Delete(Path.Combine(runner.DataDir, jid), true); } catch (IOException) { }
        }
    }

    /// <summary>The visitor's file name without anything that means something to a file system or a command line.</summary>
    static string SafeName(string given) => VtCore.SafeName(given);

    /// <summary>
    /// By the first bytes, not the name: ffmpeg follows what a file contains, and a playlist dressed up as a video could
    /// make it read files of this machine.
    /// </summary>
    public static bool IsMedia(ReadOnlySpan<byte> h, string ext) => JobRunner.MediaFormat(h, ext) is not null;

    /// <summary>A picture of a sensible size: a small file can declare a picture that would not fit in memory.</summary>
    public static bool IsImage(ReadOnlySpan<byte> h, string ext) => ext.ToLowerInvariant() is ".png" or ".jpg" or ".jpeg" or ".webp" && VtCore.IsImage(h, ext);
}

/// <summary>The owner's switches and invitations. Only from this machine.</summary>
[ApiController, LocalOnly, Route("api/portal")]
public class PortalController(Portal portal) : ControllerBase
{
    public record Change(PortalSettings Settings, string? CertPassword, string? Seen = null);
    public record NewGuest(string Name);

    [HttpGet]
    public IActionResult Get()
    {
        var s = portal.Settings;
        return Ok(new
        {
            settings = new { s.Enabled, s.Port, s.CertPath, s.MaxUploadMb, s.JobsPerDay, s.KeepHours, s.Model }, seen = Portal.Seen(s), // sent back with PUT, see Stamp
            hasPassword = s.CertPassword != "", state = portal.State, error = portal.Error, errorCode = portal.ErrorInfo.Code, errorArgs = portal.ErrorInfo.Args,
            guests = (s.Guests ?? []).Select(g => new { g.Id, g.Name, g.Created }),
        });
    }

    [HttpPut]
    public async Task<IActionResult> Put([FromBody] Change c)
    {
        try { await portal.Configure(c.Settings, c.CertPassword, c.Seen); }
        catch (IOException e) { return Unsaved(e); }
        catch (InvalidOperationException e) when (e.Data["i18n.code"] is "RECORD_CHANGED_ELSEWHERE") { return I18n.Conflict(I18n.From(e)); } // changed in another window since it was read
        return Get();
    }

    [HttpPost("guests")]
    public IActionResult Invite([FromBody] NewGuest g)
    {
        if (string.IsNullOrWhiteSpace(g.Name)) return I18n.Bad("GIVE_NAME_SO_KNOW_WHOSE_CODE", "Đặt tên để biết mã này của ai");
        try { return Ok(new { code = portal.Invite(g.Name) }); }
        catch (IOException e) { return Unsaved(e); }
    }

    // portal.json could not be read: nothing was overwritten
    static IActionResult Unsaved(IOException e) => I18n.Reply(500, I18n.From(e));

    [HttpDelete("guests/{id}")]
    public IActionResult Revoke(string id)
    {
        try { portal.Revoke(id); }
        catch (IOException e) { return Unsaved(e); }
        return NoContent();
    }
}
