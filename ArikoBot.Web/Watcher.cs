using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

public record WatchConfig(bool Enabled, string Folder, JsonElement Settings);

/// <summary>Watch folder: a video dropped into it is translated with the saved settings. Only files that arrive after it is switched on.</summary>
public class Watcher(JobRunner runner, SetupService setup, PrefStore prefs) : BackgroundService
{
    static readonly string[] Video = [".mp4", ".mkv", ".mov", ".avi", ".webm", ".m4v", ".flv", ".wmv"];
    record State(WatchConfig Config, HashSet<string> Seen)
    {
        public Dictionary<string, DateTimeOffset> Missing { get; init; } = []; // seen key -> first scan it was not there (LocalPath.Forget)
        // SHA-256 of each file started with these settings, oldest first: the same bytes under a new time (a sync tool, an unzip over the
        // folder) or a new name (a second download) are not a new video, and are not translated (and paid for, with an AI engine) again
        public List<string> Bytes { get; init; } = [];
    }
    static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);
    readonly Lock _lock = new();
    readonly Dictionary<string, long> _sizes = [];    // size at the previous scan: a file still being copied keeps growing
    State? _state;
    bool _unlisted;                                    // watch.json came without its list of known files: what is in the folder now is known
    string Store => Path.Combine(runner.DataDir, "watch.json");

    State Current()
    {
        if (_state is not null) return _state;
        // a file that cannot be read (a field of another type) is kept as watch.json.bad: the next save must not replace the saved folder with nothing
        // settings or seen missing (a hand edit, a sync conflict): the folder is still the saved one, and the page can open
        try
        {
            if (SafeFile.Load<State>(Store, Web) is { Config: { } c } s)
            {
                _unlisted = s.Seen is null; // read as "nothing known", every video in the folder would be translated again
                return _state = new(c with { Folder = c.Folder ?? "", Settings = c.Settings.ValueKind == JsonValueKind.Object ? c.Settings : JsonSerializer.SerializeToElement(new { }) }, s.Seen ?? []) { Missing = s.Missing ?? [], Bytes = s.Bytes ?? [] };
            }
        }
        // one held by another program (antivirus, a sync tool) throws and is read again next time: taken as empty, the page would show no folder and a save would write over it
        catch (IOException e) when (e.InnerException is JsonException) { Console.Error.WriteLine("watch folder: " + e.Message); }
        return _state = new(new(false, "", JsonSerializer.SerializeToElement(new { })), []);
    }

    public WatchConfig Config { get { lock (_lock) return Current().Config; } }
    readonly List<string> started = [];                 // job ids, newest first
    public string[] Started { get { lock (_lock) return [.. started]; } }

    static IEnumerable<FileInfo> Videos(string folder) =>
        new DirectoryInfo(folder).EnumerateFiles().Where(f => Video.Contains(f.Extension.ToLowerInvariant()));
    static string Key(FileInfo f) => $"{f.Name}|{f.Length}|{f.LastWriteTimeUtc.Ticks}";

    public static JsonElement WithoutKey(JsonElement settings) => // never write an API key to disk
        JsonSerializer.SerializeToElement(settings.EnumerateObject().Where(p => p.Name != "refine_key").ToDictionary(p => p.Name, p => p.Value));

    public void Set(WatchConfig c)
    {
        lock (_lock)
        {
            var old = Current();
            var seen = c.Enabled && (!old.Config.Enabled || old.Config.Folder != c.Folder) ? Videos(c.Folder).Select(Key).ToHashSet() : old.Seen;
            // other settings: the same file dropped again is wanted again
            State next = new(c, seen) { Missing = old.Missing, Bytes = old.Config.Settings.GetRawText() == c.Settings.GetRawText() ? old.Bytes : [] };
            Save(next); // first: a watch.json that cannot be written changes nothing (the page is told so)
            _state = next;
        }
    }

    void Save(State state)
    {
        Directory.CreateDirectory(runner.DataDir);
        SafeFile.Write(Store, JsonSerializer.Serialize(state, Web));
    }

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        while (!stop.IsCancellationRequested)
        {
            try { if (setup.State == "ready") Scan(); }
            catch (Exception e) { Console.Error.WriteLine("watch folder: " + e.Message); } // whatever it is, the next scan tries again
            await Task.Delay(TimeSpan.FromSeconds(10), stop).ContinueWith(_ => { }, CancellationToken.None);
        }
    }

    void Scan()
    {
        lock (_lock)
        {
            var (c, seen) = Current();
            if (!c.Enabled || !Directory.Exists(c.Folder)) return;
            var f = c.Settings.Deserialize<JobsController.JobSettings>(Web)!;
            var keyed = f.Refine is not { Length: > 0 };
            var videos = Videos(c.Folder).ToList();
            // a file gone for a day is forgotten (written with the next file that is seen)
            LocalPath.Forget(seen, _state!.Missing, videos.Select(Key).ToHashSet());
            if (_unlisted)
            {
                if (videos.Count == 0) return; // a network folder that is away for a moment may show as empty
                seen.UnionWith(videos.Select(Key));
                Save(_state!);
                _unlisted = false;
                return;
            }
            foreach (var file in videos)
            {
                var key = Key(file);
                // our own results (name.vi.mp4) must not be translated again
                if (seen.Contains(key) || file.Name.Contains($".{f.Tgt}.", StringComparison.OrdinalIgnoreCase)) continue;
                if (!LocalPath.Settled(file, _sizes)) continue;
                // the key is never in watch.json: the one saved for this provider and address, read when a file is about to start. A
                // prefs.json another program holds (an antivirus, a sync tool) stops the scan (IOException) and the file waits for the next:
                // read as "no key saved", the job started without the key, failed, and the file was known and never translated
                if (!keyed) f.RefineKey = prefs.Read(strict: true).Keys.GetValueOrDefault($"{f.Refine}|{f.RefineUrl ?? ""}") ?? "";
                keyed = true;
                string bytes;
                try { using var read = file.OpenRead(); bytes = Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(read)); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { continue; } // taken again by its writer: the next scans
                _sizes.Remove(file.FullName);
                var again = _state!.Bytes.Contains(bytes);
                seen.Add(key);
                if (!again) _state.Bytes.Add(bytes);
                if (_state.Bytes.Count > 5000) _state.Bytes.RemoveAt(0);
                try { Save(_state!); }
                catch { seen.Remove(key); if (!again) _state.Bytes.Remove(bytes); throw; } // watch.json not written (read-only, locked, disk full): the next scan tries this file again
                if (again) continue;
                if (JobsController.Validate(f) is not null) continue;
                var job = runner.Start(file.FullName, Guid.NewGuid().ToString("N")[..12],
                    JobsController.Opts(f, f.Tts is "piper" or "xtts" or "vieneu" or "vieneu-rust" or "api" ? f.Voice : null, null) with { Review = false });
                started.Insert(0, job.Id);
                if (started.Count > 50) started.RemoveAt(50);
            }
        }
    }
}

[ApiController, Route("api/watch"), LocalOnly]
public class WatchController(Watcher watcher, JobRunner runner) : ControllerBase
{
    [HttpGet]
    public IActionResult Get() => Ok(new { watcher.Config.Enabled, watcher.Config.Folder, watcher.Config.Settings,
        jobs = watcher.Started.Select(id => runner.Jobs.GetValueOrDefault(id)).Where(j => j is not null).Select(j => new { j!.Id, name = j.Stem, j.Status, j.Step, j.StepCode, j.StepArgs, j.Error, j.ErrorCode, j.ErrorArgs }) });

    [HttpPut, RequestSizeLimit(200_000)]
    public IActionResult Put(WatchConfig c)
    {
        if (!c.Enabled)
        {
            try { watcher.Set(watcher.Config with { Enabled = false }); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
            return Ok();
        }
        var folder = (c.Folder ?? "").Trim();
        if (!LocalPath.Ok(folder) || !Directory.Exists(folder)) return I18n.Bad("ENTER_FULL_PATH_EXISTING_FOLDER", "Nhập đường dẫn đầy đủ tới một thư mục có sẵn");
        if (c.Settings.ValueKind != JsonValueKind.Object) return I18n.Bad("CHOOSE_SETTINGS", "Chọn thiết lập");
        JobsController.JobSettings f;
        try { f = c.Settings.Deserialize<JobsController.JobSettings>(new JsonSerializerOptions(JsonSerializerDefaults.Web))!; }
        catch (JsonException) { return I18n.Bad("INVALID_SETTINGS", "Thiết lập không hợp lệ"); }
        if (JobsController.Validate(f) is { } bad) return I18n.Bad(bad);
        if (f.Dub && f.Tts is "piper" or "xtts" or "vieneu" && string.IsNullOrEmpty(f.Voice)) return I18n.Bad("DUBBING_SETTINGS_NEED_VOICE_NAME", "Thiết lập lồng tiếng cần tên giọng");
        static string Full(string p) => Path.GetFullPath(p).TrimEnd('\\', '/');
        if (!string.IsNullOrEmpty(f.ExportDir) && string.Equals(Full(Path.Combine(runner.ExportRoot, f.ExportDir)), Full(folder), StringComparison.OrdinalIgnoreCase))
            return I18n.Bad("EXPORT_FOLDER_MUST_DIFFER_FROM_WATCHED", "Thư mục xuất phải khác thư mục theo dõi");
        if (string.IsNullOrEmpty(f.ExportDir) && runner.AutoExport && string.Equals(Full(runner.ExportRoot), Full(folder), StringComparison.OrdinalIgnoreCase))
            return I18n.Bad("EXPORT_FOLDER_MUST_DIFFER_FROM_WATCHED", "Thư mục xuất phải khác thư mục theo dõi");
        try { watcher.Set(new(true, Full(folder), Watcher.WithoutKey(c.Settings))); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
        return Ok();
    }
}
