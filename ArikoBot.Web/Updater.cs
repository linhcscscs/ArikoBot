using System.Security.Cryptography;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.DataProtection;
using System.Diagnostics;

// an installed copy depends only on this, the file names and Setup's /UPDATE arguments: everything else may change between releases
public record ReleaseModule(string Hash, long Size, string[] Files, bool Optional = false);
public record ReleaseManifest(string Version, Dictionary<string, ReleaseModule> Modules, int Format = 1);
public record InstalledVersion(string Version, Dictionary<string, string> Modules);
/// <summary>Auto only means "look every Days days and offer the update": nothing is installed without a click.</summary>
public record UpdateSettings(bool Auto = false, string Token = "", double Days = 1, DateTimeOffset? Checked = null, DateTimeOffset? Snoozed = null, bool Found = false);

/// <summary>
/// Looks at the latest GitHub Release, downloads only the modules whose content changed and hands them to
/// ArikoBot-Setup.exe /UPDATE, which swaps the files once this program has stopped.
/// </summary>
public class Updater(JobRunner runner, SetupService setup, IDataProtectionProvider dp, IHostApplicationLifetime host, IConfiguration cfg, ILogger<Updater> log) : BackgroundService
{
    const string Repo = "linhcscscs/ArikoBot";
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };
    // the token stays on the API request: .NET drops the Authorization header when it follows a redirect
    static readonly HttpClient Http = new() { Timeout = TimeSpan.FromMinutes(30) };
    readonly IDataProtector protector = dp.CreateProtector("VideoTranslator.Update");
    readonly SemaphoreSlim gate = new(1);
    Dictionary<string, (string Url, long Size, string Sha)> assets = [];
    ReleaseManifest? latest;

    public string State { get; private set; } = "idle"; // idle | checking | current | available | downloading | ready | applying | error
    public I18nText MessageInfo { get; private set; } = new("");
    public string Message => MessageInfo.Text;
    public string? Latest { get; private set; }
    public DateTimeOffset? Released { get; private set; }
    public int Percent { get; private set; }
    public string[] Changed { get; private set; } = [];
    public long Size { get; private set; }

    // for tests only, and only towards this machine: the token can never be sent elsewhere
    string Api => cfg["VideoTranslator:UpdateApi"] is { } u && u.StartsWith("http://127.0.0.1:") ? u : "https://api.github.com";
    string SettingsFile => Path.Combine(runner.DataDir, "update.json");
    public InstalledVersion? Installed => Read<InstalledVersion>(Path.Combine(runner.Root, "installed.json"));
    public UpdateSettings Settings => Read<UpdateSettings>(SettingsFile) ?? new();

    static T? Read<T>(string file) where T : class
    {
        try { return File.Exists(file) ? JsonSerializer.Deserialize<T>(File.ReadAllText(file), Json) : null; }
        catch (Exception e) when (e is IOException or JsonException) { return null; }
    }

    void Change(Func<UpdateSettings, UpdateSettings> change)
    {
        lock (protector)
        {
            var next = change(SafeFile.Load<UpdateSettings>(SettingsFile, Json) ?? new()); // not Settings: an unreadable file must not lose the token
            Directory.CreateDirectory(runner.DataDir);
            SafeFile.Write(SettingsFile, JsonSerializer.Serialize(next, Json));
        }
    }

    static double Clamp(double days) => Math.Clamp(days, 0.01, 365);

    /// <summary>null keeps the stored value; token "" removes it.</summary>
    public void Save(bool? auto, double? days, string? token) => Change(s => s with
    {
        Auto = auto ?? s.Auto, Days = Clamp(days ?? s.Days),
        Token = token is null ? s.Token : token.Trim() == "" ? "" : protector.Protect(token.Trim()),
    });

    public void Snooze(double days) => Change(s => s with { Snoozed = DateTimeOffset.UtcNow.AddDays(Clamp(days)) });

    public bool Snoozed => Settings.Snoozed > DateTimeOffset.UtcNow;
    public DateTimeOffset? Checked => Settings.Checked;
    bool Found => State is "available" or "ready" && Changed.Length > 0;
    /// <summary>The page opens the update table by itself.</summary>
    public bool Prompt => Settings.Auto && Found && !Snoozed;

    /// <summary>Every module of the release beside what is installed here.</summary>
    public object[] Modules => latest is null || Installed is not { } installed ? [] : [.. latest.Modules.Select(m => (object)new
    {
        id = m.Key, m.Value.Size, installed = installed.Modules.ContainsKey(m.Key), optional = m.Value.Optional,
        same = installed.Modules.GetValueOrDefault(m.Key) == m.Value.Hash, update = Changed.Contains(m.Key),
    })];

    /// <summary>The token typed into the installer, if any.</summary>
    string? InstallerToken()
    {
        var file = cfg["VideoTranslator:KeyFile"] ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "VideoTranslator", "github.key");
        try { return OperatingSystem.IsWindows() ? System.Text.Encoding.UTF8.GetString(ProtectedData.Unprotect(Convert.FromBase64String(File.ReadAllText(file)), null, DataProtectionScope.CurrentUser)) : null; }
        catch (Exception e) when (e is IOException or FormatException or CryptographicException or UnauthorizedAccessException) { return null; }
    }

    public bool HasToken => Settings.Token != "" || InstallerToken() is not null;

    string? Token()
    {
        if (Settings.Token is { Length: > 0 } t)
            try { return protector.Unprotect(t); } catch (CryptographicException) { return null; }
        return InstallerToken() ?? Environment.GetEnvironmentVariable("GITHUB_TOKEN") ?? Environment.GetEnvironmentVariable("GH_TOKEN");
    }

    HttpRequestMessage Request(string url, string accept)
    {
        if (!url.StartsWith(Api + "/")) throw new InvalidDataException("Địa chỉ tải không thuộc GitHub").With("DOWNLOAD_ADDRESS_NOT_GITHUB");
        var r = new HttpRequestMessage(HttpMethod.Get, url);
        r.Headers.UserAgent.ParseAdd("VideoTranslator-Updater");
        r.Headers.Accept.ParseAdd(accept);
        if (Token() is { Length: > 0 } token) r.Headers.Authorization = new("Bearer", token);
        return r;
    }

    /// <summary>Installed modules whose content differs, and required ones that are new. Optional modules only if they are installed.</summary>
    public static string[] Outdated(InstalledVersion installed, ReleaseManifest release)
    {
        if (Older(release.Version, installed.Version)) return []; // the latest release is behind this copy (a newer build, or a withdrawn release): never offered as an update
        var changed = release.Modules.Where(m => installed.Modules.TryGetValue(m.Key, out var hash) ? hash != m.Value.Hash : !m.Value.Optional).Select(m => m.Key).ToList();
        // a new runtime replaces python-rt as a whole, so the libraries living inside it come again
        if (changed.Contains("runtime") && release.Modules.ContainsKey("app") && !changed.Contains("app")) changed.Add("app");
        if (changed.Contains("runtime") && installed.Modules.ContainsKey("gpu") && release.Modules.ContainsKey("gpu") && !changed.Contains("gpu")) changed.Add("gpu");
        return [.. changed];
    }

    /// <summary>Both are versions (v1.8.0, 2.0.1-beta) and the first is lower; "dev" or anything else compares as not older.</summary>
    static bool Older(string release, string installed)
    {
        static Version? Of(string v) => Version.TryParse(Regex.Match(v ?? "", @"^v?(\d+(\.\d+){1,3})").Groups[1].Value, out var x) ? x : null;
        return Of(release) is { } r && Of(installed) is { } i && r < i;
    }

    /// <summary>Puts an optional module that is not installed yet (from the release last looked up) into the next download.</summary>
    public bool Add(string id)
    {
        if (!gate.Wait(0)) return false;
        try
        {
            if (latest is null || Installed is not { } installed || installed.Modules.ContainsKey(id) || Older(latest.Version, installed.Version)
                || !latest.Modules.TryGetValue(id, out var module) || !module.Optional) return false;
            Changed = [.. Changed.Append(id).Distinct()];
            Size = Changed.Sum(m => latest.Modules[m].Size);
            State = "available"; MessageInfo = new("");
            return true;
        }
        finally { gate.Release(); }
    }

    public async Task CheckAsync(CancellationToken ct = default)
    {
        if (State == "applying" || !await gate.WaitAsync(0, ct)) return; // the app is closing for the Setup: nothing may change the state now
        if (State == "applying") { gate.Release(); return; }
        // a finished, verified download stays usable unless this look finds a different release
        (string? Latest, DateTimeOffset? Released, Dictionary<string, (string Url, long Size, string Sha)> Assets, ReleaseManifest? Manifest, string[] Changed, long Size) ready =
            State == "ready" ? (Latest, Released, assets, latest, Changed, Size) : default;
        try
        {
            State = "checking"; MessageInfo = new("");
            latest = null; Changed = []; Size = 0; // a check that fails must not leave the older offer, which "download" would mix with the new release's files
            using var reply = await Http.SendAsync(Request($"{Api}/repos/{Repo}/releases/latest", "application/vnd.github+json"), ct);
            if ((int)reply.StatusCode is 401 or 403 or 404) throw new Exception("GitHub từ chối hoặc chưa có bản phát hành: repo riêng tư nên cần token có quyền đọc.").With("GITHUB_REFUSED_THERE_NO_RELEASE_YET");
            reply.EnsureSuccessStatusCode();
            using var doc = JsonDocument.Parse(await reply.Content.ReadAsStringAsync(ct));
            var release = doc.RootElement;
            Latest = release.GetProperty("tag_name").GetString();
            Released = release.GetProperty("published_at").GetDateTimeOffset();
            assets = release.GetProperty("assets").EnumerateArray()
                // exact names only: a release can never make us write outside the download folder
                .Where(a => Regex.IsMatch(a.GetProperty("name").GetString()!, @"^(release\.json|(ArikoBot|VideoTranslator)-Setup\.exe|[a-z]{1,20}\.zip\.\d{3})$"))
                .ToDictionary(a => a.GetProperty("name").GetString()!, a => (a.GetProperty("url").GetString()!, a.GetProperty("size").GetInt64(),
                    a.TryGetProperty("digest", out var d) ? d.GetString() ?? "" : ""));
            var installed = Installed;
            if (installed is null) { State = "current"; MessageInfo = I18n.Of("COPY_WAS_NOT_INSTALLED_INSTALLER_SO", "Bản này không cài bằng bộ cài nên không tự cập nhật được."); Changed = []; return; }
            if (!assets.ContainsKey("release.json")) throw new Exception($"Bản phát hành {Latest} không có release.json (bản cũ): hãy cài lại bằng bộ cài.").With("RELEASE_HAS_NO_RELEASE_JSON_OLD", Latest ?? "");
            // into a folder of its own: the tag folder may hold a finished download, and a newer release.json beside its older parts would mix them
            var file = await DownloadAsync("release.json", Path.Combine(runner.DataDir, "update", "check"), ct);
            var manifest = JsonSerializer.Deserialize<ReleaseManifest>(await File.ReadAllTextAsync(file, ct), Json);
            if (manifest!.Format > 1) throw new Exception($"Bản {Latest} đổi cách đóng gói: hãy cài lại bằng bộ cài mới.").With("VERSION_CHANGES_PACKAGING_REINSTALL_USING_NEW", Latest ?? "");
            latest = manifest;
            Changed = Outdated(installed, latest);
            Size = Changed.Sum(m => latest!.Modules[m].Size);
            if (ready.Latest == Latest && Same(ready.Manifest, ready.Changed, ready.Assets)) { Changed = ready.Changed; Size = ready.Size; State = "ready"; } // with the optional parts added before the download
            else State = Changed.Length == 0 ? "current" : "available";
        }
        catch (Exception e) when (e is not OperationCanceledException)
        {
            MessageInfo = I18n.From(e); log.LogWarning(e, "update check failed");
            if (ready.Manifest is null) State = "error";
            else { (Latest, Released, assets, latest, Changed, Size) = ready; State = "ready"; } // nothing different was found: the download still holds
        }
        finally
        {
            // a failed look also counts, so an offline machine does not ask GitHub every minute
            try { Change(s => s with { Checked = DateTimeOffset.UtcNow, Found = State == "error" ? s.Found : Found }); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { log.LogWarning(e, "could not store the time of the update check"); }
            finally { gate.Release(); } // or no later check could ever start
        }
    }

    /// <summary>The modules just found are those downloaded before, with the same content and files, and every downloaded file
    /// (their parts, release.json, the Setup) has the same sha256 digest in both asset lists: a tag published again with other files is not it.</summary>
    static string SetupAsset(Dictionary<string, (string Url, long Size, string Sha)> a) =>
        a.ContainsKey("ArikoBot-Setup.exe") ? "ArikoBot-Setup.exe" : "VideoTranslator-Setup.exe";

    bool Same(ReleaseManifest? before, string[] had, Dictionary<string, (string Url, long Size, string Sha)>? hadAssets) =>
        before is not null && latest is not null && hadAssets is not null && Changed.Length > 0 && Changed.All(had.Contains)
        && had.All(m => before.Modules.TryGetValue(m, out var a) && latest.Modules.TryGetValue(m, out var b) && a.Hash == b.Hash && a.Files.SequenceEqual(b.Files))
        && had.SelectMany(m => before.Modules[m].Files).Append("release.json").Append(SetupAsset(assets))
            .All(f => hadAssets.TryGetValue(f, out var x) && assets.TryGetValue(f, out var y) && x.Sha.StartsWith("sha256:") && x.Sha == y.Sha);

    string Folder => Path.Combine(runner.DataDir, "update", Regex.Replace(Latest ?? "latest", @"[^\w.\-]", "_"));

    async Task<string> DownloadAsync(string name, string folder, CancellationToken ct)
    {
        var (url, size, digest) = assets.TryGetValue(name, out var a) ? a : throw new Exception("Bản phát hành thiếu file " + name).With("THE_RELEASE_IS_MISSING_FILE", name);
        if (!digest.StartsWith("sha256:")) throw new Exception("GitHub không cho mã kiểm tra của " + name).With("GITHUB_DID_NOT_PROVIDE_CHECKSUM", name);
        Directory.CreateDirectory(folder);
        var file = Path.Combine(folder, name);
        async Task<bool> Intact(string path)
        {
            await using var s = File.OpenRead(path);
            return Convert.ToHexString(await SHA256.HashDataAsync(s, ct)).Equals(digest[7..], StringComparison.OrdinalIgnoreCase);
        }
        if (File.Exists(file) && await Intact(file)) return file; // kept from an interrupted run
        using var reply = await Http.SendAsync(Request(url, "application/octet-stream"), HttpCompletionOption.ResponseHeadersRead, ct);
        reply.EnsureSuccessStatusCode();
        await using (var to = File.Create(file + ".part"))
        await using (var from = await reply.Content.ReadAsStreamAsync(ct))
        {
            var buffer = new byte[1 << 16];
            long got = 0;
            for (int n; (n = await from.ReadAsync(buffer, ct)) > 0;)
            {
                if ((got += n) > size) throw new InvalidDataException("File lớn hơn dự kiến: " + name).With("FILE_IS_LARGER_THAN_EXPECTED", name);
                await to.WriteAsync(buffer.AsMemory(0, n), ct);
            }
        }
        if (!await Intact(file + ".part")) throw new InvalidDataException("Sai mã kiểm tra: " + name).With("CHECKSUM_MISMATCH", name);
        File.Move(file + ".part", file, true);
        return file;
    }

    public async Task DownloadUpdateAsync(CancellationToken ct = default)
    {
        if (State is not ("available" or "error") || latest is null || Changed.Length == 0 || !await gate.WaitAsync(0, ct)) return;
        try
        {
            State = "downloading"; Percent = 0; MessageInfo = new("");
            var names = new List<string> { "release.json", SetupAsset(assets) };
            names.AddRange(Changed.SelectMany(m => latest.Modules[m].Files));
            // Setup extracts every package lying beside it: nothing but this update may be there
            if (Directory.Exists(Folder))
                foreach (var old in Directory.GetFiles(Folder).Where(f => !names.Contains(Path.GetFileName(f)))) File.Delete(old);
            for (int i = 0; i < names.Count; i++) { await DownloadAsync(names[i], Folder, ct); Percent = (i + 1) * 100 / names.Count; }
            State = "ready";
        }
        catch (Exception e) when (e is not OperationCanceledException) { State = "error"; MessageInfo = I18n.From(e); log.LogWarning(e, "update download failed"); }
        finally { gate.Release(); }
    }

    /// <summary>Starts the installer on the downloaded files and stops this program.</summary>
    public void Apply()
    {
        var exe = Path.Combine(Folder, "ArikoBot-Setup.exe");
        if (!File.Exists(exe)) exe = Path.Combine(Folder, "VideoTranslator-Setup.exe");
        lock (gate) // a second "apply" (double click, the page and the Rust window) finds "applying" and gets 409: one Setup only
        {
            if (State != "ready" || !File.Exists(exe)) throw new InvalidOperationException("Chưa có bản tải về").With("NO_DOWNLOAD_AVAILABLE");
            State = "applying";
        }
        var window = cfg["VideoTranslator:NoBrowser"] is not null; // the desktop shell started us
        try
        {
            Process.Start(new ProcessStartInfo(exe, ["/UPDATE", "/D=" + runner.Root.TrimEnd('\\'), "/WAIT=" + Environment.ProcessId, "/RELAUNCH=" + (window ? "desktop" : "web")])
                { UseShellExecute = false, WorkingDirectory = Folder });
        }
        catch (Exception) { State = "ready"; throw; } // not started: may be tried again
        foreach (var j in runner.Jobs.Values) j.Cancel.Cancel();
        host.StopApplication();
    }

    protected override async Task ExecuteAsync(CancellationToken ct)
    {
        while (setup.State == "installing") await Task.Delay(1000, ct);
        // an update found before the app was closed is looked up again, so it is offered without waiting for the next turn
        var again = Settings.Found;
        do
        {
            try
            {
                var s = Settings;
                if (s.Auto && Installed is not null && State is not ("downloading" or "ready" or "applying")
                    && (again || s.Checked is null || DateTimeOffset.UtcNow - s.Checked >= TimeSpan.FromDays(Clamp(s.Days))))
                {
                    again = false;
                    await CheckAsync(ct);
                }
            }
            catch (Exception e) when (e is not OperationCanceledException) { log.LogWarning(e, "update check failed"); } // next minute again
            await Task.Delay(TimeSpan.FromMinutes(1), ct);
        } while (!ct.IsCancellationRequested);
    }
}
