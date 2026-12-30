using System.Collections.Concurrent;
using System.Diagnostics;
using System.Text;
using System.Text.Json.Serialization;
using Microsoft.Extensions.Options;

public record JobOptions(string Tgt, string? Src, string Model, bool Sub, bool Dub, bool Ocr, bool KeepBg, string Tts, string? Voice, string? VoiceRef, bool Expressive, string OcrMode, bool Accents, RefineOptions? Refine, string? ExportDir, string Formats, bool Bilingual, string? ExportName = null, bool Denoise = false, string[]? Agents = null, int Speakers = 1, string SpeakerVoices = "", string SubBg = "", double SubBgOpacity = 0.6, bool Review = false, string? SegmentsFile = null, int SubSize = 0, string SubColor = "", bool SubTop = false, string Glossary = "", bool FitDub = false, string Clip = "", string OcrRegion = "", string Vertical = "", string LogoPos = "", double LogoOpacity = 1, string VoiceFx = "", string TranslateEngine = "local", string AsrEngine = "local", string AsrModel = "", bool Song = false, // the 2.1 subtitle style, added at the end with defaults so Portal's positional call and every old draft.json still read
    string SubFont = "", int SubAlign = 0, int? SubMarginV = null, bool SubBold = false, bool SubItalic = false, double? SubOutline = null, string SubOutlineColor = "", double? SubShadow = null, double SubSpacing = 0, string SubEffect = "", string SubHighlightColor = "");
public record ComicOptions(string Tgt, string Src, string OcrEngine, string Clean, bool Accents, RefineOptions? Refine, string? ExportDir, string? Edits = null, string? ExportName = null, string Glossary = "", string Kind = "comic", string TranslateEngine = "local");
public record ScriptOptions(string Tgt, string Tts, string? Voice, string Roles, double Gap, bool Expressive, string? ExportDir, string? ExportName, bool Emotions = true, double EmotionStrength = 1.0);
public record VoiceTrainOptions(string Name, string? Lang, string Ranges, bool Denoise, bool Isolate, string Model);
public record RefineOptions(string Provider, string? Model, string? Url, string? Key);

public class Job
{
    public string Id { get; init; } = "";
    public string Status { get; set; } = "queued"; // queued | running | done | error
    string _step = "Đang chờ";
    DateTime _stepAt = DateTime.UtcNow;
    public string Step { get => _step; set { if (value == _step) return; CloseStep(); _step = value; StepCode = null; StepArgs = null; Percent = null; _stepAt = DateTime.UtcNow; } }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? StepCode { get; private set; } = "WAITING";
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string[]? StepArgs { get; private set; }
    // seconds spent per step (digits in the name folded, "Agent AI 1/3" = "Agent AI #/#"), for the "about N minutes" estimate; waiting and end markers are not work
    [JsonIgnore] public Dictionary<string, double> Steps { get; } = new();
    [JsonIgnore] public double? InputMinutes { get; set; }
    void CloseStep()
    {
        if (StepCode is "WAITING" or "WAITING_IN_QUEUE" or "START" or "DONE_2" or "ERROR_2" or "CANCELLED") return;
        var key = System.Text.RegularExpressions.Regex.Replace(_step, @"\d+", "#");
        Steps[key] = Math.Round(Steps.GetValueOrDefault(key) + StepSeconds, 1);
    }
    public int? Percent { get; set; }                                     // of the current step, when the step can measure it
    public double StepSeconds => (DateTime.UtcNow - _stepAt).TotalSeconds; // lets the page estimate the time left
    public bool Dub => Options?.Dub == true;
    public bool Review => Options?.Review == true;                        // a draft that can still be edited and rendered
    public string Clip => Options?.Clip ?? "";
    I18nText? _error;
    [JsonIgnore] public I18nText? ErrorInfo { get => _error; private set => _error = value; }
    public string? Error
    {
        get => _error?.Text;
        set => _error = value is null ? null : new(value, _error?.Code, _error?.Args);
    }
    // what a finished job has to say about its result (the pipeline's "note: " line): nothing was spoken in the file, so its subtitles are empty
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? Note { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode
    {
        get => _error?.Code;
        private set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", value, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string[]? ErrorArgs
    {
        get => _error?.Args;
        private set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", _error?.Code, value);
    }
    public void SetStep(I18nText t) { Step = t.Text; StepCode = t.Code; StepArgs = t.Args; }
    public void SetStep(string code, string text, params string[] args) => SetStep(I18n.Of(code, text, args));
    public void SetError(I18nText t) => _error = t;
    public void SetError(string code, string text, params string[] args) => SetError(I18n.Of(code, text, args));
    public void SetError(Exception e) => SetError(JobRunner.IsDiskFull(e) ? JobRunner.NoSpace : I18n.From(e));
    public string Stem { get; set; } = "";   // source name, for the {name} token of the export name pattern
    public string Tgt { get; set; } = "";
    // the page that starts this kind of job again (comic, script, crawl); none: the Video page
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? Kind { get; init; }
    [System.Text.Json.Serialization.JsonIgnore] public string? Video { get; set; }      // kept so a reviewed job can be rendered
    [System.Text.Json.Serialization.JsonIgnore] public JobOptions? Options { get; set; }
    // both are replaced as a whole, never changed in place: status polls read them from other threads
    public Dictionary<string, string> Files { get; set; } = new();
    public List<string> Exported { get; set; } = new(); // full paths of files copied to the export folder
    public DateTime Created { get; init; } = DateTime.Now;
    [System.Text.Json.Serialization.JsonIgnore] public bool Guest { get; set; } // a remote visitor's job (Portal.cs)
    [System.Text.Json.Serialization.JsonIgnore] public CancellationTokenSource Cancel { get; } = new();
}

/// <summary>Runs the Python pipeline (python -m arikobot.cli) as a child process per job.</summary>
public partial class JobRunner(IConfiguration cfg, IWebHostEnvironment env, IServiceProvider sp, IOptions<VideoTranslatorOptions> options)
{
    public ConcurrentDictionary<string, Job> Jobs { get; } = new();
    // Repo root = parent of the web project; override with VideoTranslator:Root / :Python.
    // Packaged app: python/ sits next to the exe, so the exe folder is the root. Dev checkout: the repo root above the web project.
    public bool Packaged => File.Exists(Path.Combine(env.ContentRootPath, "python", "requirements.txt"));
    public string Root => options.Value.Root ?? (Packaged ? env.ContentRootPath : Path.GetFullPath(Path.Combine(env.ContentRootPath, "..")));
    public string DataDir => options.Value.DataDir is { Length: > 0 } d ? d : Path.Combine(Root, "data");
    public string ImportRoot => options.Value.ImportRoot ?? "";
    public string ExportRoot => options.Value.ExportRoot ?? Path.Combine(Root, "exports");
    public bool AutoExport => options.Value.AutoExport; // copy every result to ExportRoot
    public bool CustomPython => options.Value.Python is { Length: > 0 };
    // Plug-and-play build ships its own interpreter with every library already installed (python-rt/); else the .venv.
    public string BundledPython => Path.Combine(Root, "python-rt", "python.exe");
    public bool HasBundledPython => File.Exists(BundledPython);
    public string AppPython => HasBundledPython ? BundledPython : Path.Combine(Root, ".venv", "Scripts", "python.exe");
    public string Python => options.Value.Python ?? (UsesMachine ? EnvPython : AppPython);

    /// <summary>
    /// Test seam, honoured only when the environment variable VT_TEST=1 is set (tests/disk_full_test.js): the free space,
    /// in bytes, VideoTranslator:TestDiskFullAfterBytes says every disk has. A downloaded or exported file that grows past it
    /// fails as on a full disk (DiskFull). Null otherwise.
    /// </summary>
    internal long? TestDiskFree => Environment.GetEnvironmentVariable("VT_TEST") == "1" && long.TryParse(cfg["VideoTranslator:TestDiskFullAfterBytes"], out var n) ? n : null;
    internal static I18nText NoSpace => I18n.Of("NOT_ENOUGH_DISK_SPACE", "Không đủ chỗ trống trên ổ đĩa");
    /// <summary>The free bytes on the disk holding dir (TestDiskFree under the test seam); long.MaxValue when not known (a network share).</summary>
    internal long FreeSpace(string dir)
    {
        if (TestDiskFree is { } free) return free;
        try { return new DriveInfo(Path.GetFullPath(dir)).AvailableFreeSpace; }
        catch (Exception e) when (e is ArgumentException or IOException or UnauthorizedAccessException) { return long.MaxValue; }
    }
    /// <summary>A write that found the disk full (ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL): said in the user's language, not in Windows' words.</summary>
    internal static bool IsDiskFull(Exception e) => e is IOException && (e.HResult & 0xFFFF) is 0x70 or 0x27;
    /// <summary>A child program's error line about a full disk: Python's "[Errno 28] No space left on device", ffmpeg's strerror, Windows' own sentence.</summary>
    internal static bool SaysDiskFull(string line) => line.Contains("No space left on device") || line.Contains("[Errno 28]") || line.Contains("not enough space on the disk");
    /// <summary>What a write on a full disk throws (ERROR_DISK_FULL), for the test seam.</summary>
    internal static IOException DiskFull() => new("There is not enough space on the disk.", unchecked((int)0x80070070));

    public Job Start(string videoPath, string jid, JobOptions o, bool guest = false)
    {
        var job = new Job { Id = jid, Guest = guest, Tgt = o.Tgt, Stem = Path.GetFileNameWithoutExtension(videoPath) };
        Jobs[jid] = job;
        Background(job, async () => { await Require(HardPartsOf(o)); await Run(job, videoPath, o); });
        return job;
    }

    /// <summary>What a job does before Exec's own try (writing its input, building arguments) can fail too: it must not stay "running" for good.</summary>
    void Background(Job job, Func<Task> body) => _ = Task.Run(async () =>
    {
        try { await body(); }
        catch (Exception e) { job.SetError(e); job.SetStep("ERROR_2", "Lỗi"); job.Status = "error"; Save(job); }
    });

    /// <summary>Link job: download (HttpClient / yt-dlp), then the usual pipeline, then export.</summary>
    public Job StartUrl(string jid, Uri url, JobOptions o)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = o.Tgt };
        job.SetStep("WAITING", "Đang chờ");
        Jobs[jid] = job;
        _ = Task.Run(async () =>
        {
            try
            {
                await Require(HardPartsOf(o)); // before a long download
                var dir = Path.Combine(DataDir, jid);
                string video;
                try { video = await sp.GetRequiredService<Downloader>().FetchAsync(url, dir, job.SetStep, job.Cancel.Token); }
                catch { await Downloader.DeleteFolder(dir); throw; } // yt-dlp's .part files, up to gigabytes: the folder holds nothing else yet (Save writes job.json after)
                await Run(job, video, o);
            }
            catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.SetStep("CANCELLED", "Đã huỷ"); job.Status = "error"; Save(job); }
            catch (Exception e) { job.SetError(e); job.SetStep("ERROR_2", "Lỗi"); job.Status = "error"; Save(job); }
        });
        return job;
    }

    /// <summary>The file a job was started on is not there any more; its name only, the folder is the owner's.</summary>
    public static I18nText SourceGoneText(string file) => I18n.Of("SOURCE_FILE_GONE", $"File nguồn không còn ở chỗ cũ (đã bị xoá hoặc chuyển đi): {Path.GetFileName(file)}", Path.GetFileName(file));
    public static Exception SourceGone(string file) => new FileNotFoundException(SourceGoneText(file).Text).With(SourceGoneText(file));

    async Task Run(Job job, string video, JobOptions o)
    {
        job.Status = "running";
        if (job.Stem == "") job.Stem = Path.GetFileNameWithoutExtension(video);
        job.Video = video; job.Options = o;
        // whoever named the file (a watched folder, a workflow's source, a job run again): by what it holds, or the pipeline's ffmpeg would open what a list names
        // deleted or moved since it was named (the source of a draft rendered later, a file taken out of a watched folder): said as that, not as "no media"
        if (!File.Exists(video)) throw SourceGone(video);
        if (MediaKind(video) is null) throw NotMedia();
        if (o.Clip == "") _ = Task.Run(async () => { try { job.InputMinutes = await InputMinutes(video); } catch (Exception) { } }); // best effort: no figure, no estimate
        if (o.Clip != "" && !job.Stem.EndsWith(".trich")) job.Stem += ".trich"; // a trial or excerpt must not overwrite the full export
        var outDir = Path.Combine(DataDir, job.Id, "out");
        var psi = NewPsi();
        foreach (var a in new[] { "-u", "-m", "arikobot.cli", video, "--tgt", o.Tgt, "--model", o.Model, "-o", outDir })
            psi.ArgumentList.Add(a);
        if (o.Src is { Length: > 0 }) { psi.ArgumentList.Add("--src"); psi.ArgumentList.Add(o.Src); }
        if (o.Sub) psi.ArgumentList.Add("--sub");
        if (!o.Sub && !o.Dub && !o.Ocr) psi.ArgumentList.Add("--text"); // text-only: .srt, no video
        if (o.Dub) psi.ArgumentList.Add("--dub");
        if (!o.Accents) psi.ArgumentList.Add("--no-accent");
        psi.ArgumentList.Add("--formats"); psi.ArgumentList.Add(o.Formats);
        if (o.Bilingual) psi.ArgumentList.Add("--bilingual");
        if (o.Denoise) psi.ArgumentList.Add("--denoise");
        if (o.Song) psi.ArgumentList.Add("--song");   // mostly singing: the pipeline skips the speech filter
        if (o.Review) psi.ArgumentList.Add("--review");
        if (o.Clip != "") psi.ArgumentList.Add("--clip=" + o.Clip);
        if (o.Vertical != "") psi.ArgumentList.Add("--vertical=" + o.Vertical);
        if (o.LogoPos != "")
            foreach (var a in new[] { "--logo", LogoFile ?? Path.Combine(AssetsDir, "logo.png"), "--logo-pos", o.LogoPos, "--logo-opacity", o.LogoOpacity.ToString(System.Globalization.CultureInfo.InvariantCulture) })
                psi.ArgumentList.Add(a);
        if (o.SubSize > 0) { psi.ArgumentList.Add("--sub-size"); psi.ArgumentList.Add(o.SubSize.ToString()); }
        if (o.SubColor != "") { psi.ArgumentList.Add("--sub-color"); psi.ArgumentList.Add(o.SubColor); }
        if (o.SubTop) psi.ArgumentList.Add("--sub-top");
        // the 2.1 style card fields; every value came through JobsController.Validate, and the fonts folder is ours, never the client's
        var ci = System.Globalization.CultureInfo.InvariantCulture;
        if (o.SubFont != "") { psi.ArgumentList.Add("--sub-font"); psi.ArgumentList.Add(o.SubFont); }
        if (o.SubAlign != 0) { psi.ArgumentList.Add("--sub-align"); psi.ArgumentList.Add(o.SubAlign.ToString()); }
        if (o.SubMarginV is { } mv) { psi.ArgumentList.Add("--sub-margin-v"); psi.ArgumentList.Add(mv.ToString(ci)); }
        if (o.SubBold) psi.ArgumentList.Add("--sub-bold");
        if (o.SubItalic) psi.ArgumentList.Add("--sub-italic");
        if (o.SubOutline is { } ol) { psi.ArgumentList.Add("--sub-outline"); psi.ArgumentList.Add(ol.ToString(ci)); }
        if (o.SubOutlineColor != "") { psi.ArgumentList.Add("--sub-outline-color"); psi.ArgumentList.Add(o.SubOutlineColor); }
        if (o.SubShadow is { } sh) { psi.ArgumentList.Add("--sub-shadow"); psi.ArgumentList.Add(sh.ToString(ci)); }
        if (o.SubSpacing != 0) { psi.ArgumentList.Add("--sub-spacing"); psi.ArgumentList.Add(o.SubSpacing.ToString(ci)); }
        if (o.SubEffect != "") { psi.ArgumentList.Add("--sub-effect"); psi.ArgumentList.Add(o.SubEffect); }
        if (o.SubHighlightColor != "") { psi.ArgumentList.Add("--sub-highlight-color"); psi.ArgumentList.Add(o.SubHighlightColor); }
        if (o.Sub && Directory.Exists(FontsDir) && Directory.EnumerateFiles(FontsDir).Any(f => Path.GetExtension(f).ToLowerInvariant() is ".ttf" or ".otf" or ".ttc"))
        { psi.ArgumentList.Add("--sub-fonts-dir"); psi.ArgumentList.Add(FontsDir); }
        // Pass --font explicitly from FontStore: the font file for drawing text on images (OCR overlay, not libass)
        if (sp.GetRequiredService<FontStore>().FontFile(o.Tgt) is { } fontPath)
        { psi.ArgumentList.Add("--font"); psi.ArgumentList.Add(fontPath); }
        if (o.FitDub) psi.ArgumentList.Add("--fit");
        if (o.Glossary != "") psi.ArgumentList.Add("--glossary=" + o.Glossary); // "=" form: a value starting with "-" is still a value
        if (o.SegmentsFile is not null) { psi.ArgumentList.Add("--segments"); psi.ArgumentList.Add(o.SegmentsFile); }
        if (o.SubBg != "") { psi.ArgumentList.Add("--sub-bg"); psi.ArgumentList.Add(o.SubBg); psi.ArgumentList.Add("--sub-bg-opacity"); psi.ArgumentList.Add(o.SubBgOpacity.ToString(System.Globalization.CultureInfo.InvariantCulture)); }
        AddRefine(psi, o.Refine);
        AddAiEngines(psi, o.TranslateEngine, o.AsrEngine, o.AsrModel);
        if (o.Agents is { Length: > 0 }) { psi.ArgumentList.Add("--agents"); psi.ArgumentList.Add(System.Text.Json.JsonSerializer.Serialize(o.Agents, AsText)); }
        if (o.Ocr) { psi.ArgumentList.Add("--ocr"); psi.ArgumentList.Add("--ocr-mode"); psi.ArgumentList.Add(o.OcrMode); if (o.OcrRegion != "") psi.ArgumentList.Add("--ocr-region=" + o.OcrRegion); }
        if (o.Dub && o.VoiceFx != "" && sp.GetRequiredService<VoiceEngine>().Exe is { } voiceExe)
        {
            VoiceEngine.Environment(psi, this, voiceExe);
            psi.ArgumentList.Add("--voice-fx=" + o.VoiceFx);
        }
        if (o.Dub)
        {
            if (o.Speakers > 1) { psi.ArgumentList.Add("--speakers"); psi.ArgumentList.Add(o.Speakers.ToString()); psi.ArgumentList.Add("--roles"); psi.ArgumentList.Add(o.SpeakerVoices); }
            if (!o.Expressive) psi.ArgumentList.Add("--flat");
            psi.ArgumentList.Add("--tts"); psi.ArgumentList.Add(o.Tts);
            if (o.Voice is { Length: > 0 }) { psi.ArgumentList.Add("--voice"); psi.ArgumentList.Add(o.Voice); }
            if (o.VoiceRef is { Length: > 0 }) { psi.ArgumentList.Add("--voice-ref"); psi.ArgumentList.Add(o.VoiceRef); }
        }
        if (!o.KeepBg) psi.ArgumentList.Add("--no-bg");
        await Exec(job, psi, outDir, o.Review ? null : o.ExportDir ?? "", o.ExportName); // nothing to export until it is rendered
    }

    /// <summary>Length of a media file in minutes, read from the "Duration:" line ffmpeg prints for -i (the same ffmpeg the pipeline uses).</summary>
    async Task<double?> InputMinutes(string file)
    {
        if (MediaInput(file) is not { } open) return null; // not a file ffmpeg may be left to make something of
        var run = await Proc.RunAsync(new ProcessStartInfo(await sp.GetRequiredService<Downloader>().FfmpegAsync(), ["-hide_banner", .. open]), TimeSpan.FromMinutes(1));
        var m = System.Text.RegularExpressions.Regex.Match(run.Error, @"Duration: (\d+):(\d+):(\d+(?:\.\d+)?)");
        return m.Success ? Math.Round((int.Parse(m.Groups[1].Value) * 3600 + int.Parse(m.Groups[2].Value) * 60 + double.Parse(m.Groups[3].Value, System.Globalization.CultureInfo.InvariantCulture)) / 60, 3) : null;
    }

    /// <summary>Folder for exports: a plain sub-folder name goes under ExportRoot; an absolute local path is used as is (no UNC, no "..").</summary>
    string ExportDestination(string dir)
    {
        if (!Path.IsPathFullyQualified(dir))
        {
            var d = Path.GetFullPath(Path.Combine(ExportRoot, dir));
            return LocalPath.Under(d, ExportRoot) ? d : throw new Exception("export_dir không hợp lệ").With("INVALID_EXPORT_DIR");
        }
        if (!LocalPath.Ok(dir) || dir.Split('\\', '/').Contains("..")) throw new Exception("Đường dẫn xuất không hợp lệ (không nhận UNC hoặc ..)").With("INVALID_EXPORT_PATH_UNC_NOT_ACCEPTED");
        return Path.GetFullPath(dir);
    }

    // the default writes every accented letter as \uXXXX, six characters each: steps within the length limit would overflow the command line
    static readonly System.Text.Json.JsonSerializerOptions AsText = new() { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };

    static readonly System.Text.RegularExpressions.Regex Bad = new(@"[\\/:*?""<>|\x00-\x1f]");

    /// <summary>Export name pattern tokens: {name} source name, {lang} target, {type} video|srt|vtt|ass|txt|cbz|json, {date} yyyyMMdd, {time} HHmmss, {job} id.</summary>
    internal static string ExportName(string pattern, Job job, string key, string ext, string fileName)
    {
        var now = DateTime.Now;
        var s = pattern.Replace("{name}", job.Stem).Replace("{lang}", job.Tgt).Replace("{type}", key).Replace("{date}", now.ToString("yyyyMMdd"))
                       .Replace("{time}", now.ToString("HHmmss")).Replace("{job}", job.Id);
        s = Bad.Replace(s, "_").Trim(' ', '.');
        if (s.Length == 0) return fileName;
        if (s.Length > 150) s = s[..150];
        return (key.StartsWith("bi_") && !pattern.Contains("{type}") ? s + ".bi" : s) + ext;
    }

    /// <summary>Gives the result files the name the user asked for, before anyone downloads them.</summary>
    static void RenameResults(Job job, string outDir, string pattern)
    {
        var renamed = new Dictionary<string, string>(job.Files);
        foreach (var (key, name) in job.Files)
        {
            var wanted = ExportName(pattern, job, key, Path.GetExtension(name), name);
            if (wanted == name) continue;
            var to = Free(outDir, wanted);
            File.Move(Path.Combine(outDir, name), to);
            renamed[key] = Path.GetFileName(to);
        }
        job.Files = renamed;
    }

    internal static string Free(string dir, string name) // "name (2).ext" when taken: nothing is overwritten
    {
        var to = Path.Combine(dir, name);
        for (int n = 2; File.Exists(to); n++)
            to = Path.Combine(dir, $"{Path.GetFileNameWithoutExtension(name)} ({n}){Path.GetExtension(name)}");
        return to;
    }

    void ExportFiles(Job job, string outDir, string exportDir) // copy the results to a folder on this machine
    {
        var dest = ExportDestination(exportDir);
        Directory.CreateDirectory(dest);
        var copied = new List<string>(job.Exported);
        var to = "";
        try
        {
            foreach (var name in job.Files.Values)
            {
                for (;;)
                {
                    to = Free(dest, name);
                    if (TestDiskFree is { } free && new FileInfo(Path.Combine(outDir, name)).Length > free)
                    {
                        using (var half = File.Create(to)) half.Write(new byte[free]);
                        throw DiskFull();
                    }
                    // another job ending at the same moment took that free name first (ERROR_FILE_EXISTS): the next free one, never over it
                    try { File.Copy(Path.Combine(outDir, name), to); break; }
                    catch (IOException e) when ((e.HResult & 0xFFFF) == 0x50) { to = ""; }
                }
                copied.Add(to);
                to = "";
            }
        }
        catch (Exception e)
        {
            // a full disk, a drive pulled out: no half file under a result's name, and none of this round's copies, which
            // the failed job does not list (a later try would add "name (2)"); the results stay in the job's own folder.
            // A file that took the free name in the meantime (ERROR_FILE_EXISTS) is someone else's
            foreach (var f in copied.Skip(job.Exported.Count).Append((e.HResult & 0xFFFF) == 0x50 ? "" : to).Where(f => f != ""))
                try { File.Delete(f); } catch (Exception x) when (x is IOException or UnauthorizedAccessException) { }
            throw;
        }
        job.Exported = copied;
    }

    ProcessStartInfo NewPsi()
    {
        UseAppModels(); // the model folders reach the child through this process's environment
        var psi = new ProcessStartInfo(Python)
        {
            WorkingDirectory = Root, RedirectStandardOutput = true, RedirectStandardError = true,
            UseShellExecute = false, CreateNoWindow = true, StandardOutputEncoding = Encoding.UTF8,
            StandardErrorEncoding = Encoding.UTF8,
        };
        psi.Environment["PYTHONIOENCODING"] = "utf-8";
        psi.Environment["VT_CORE"] = Path.Combine(AppContext.BaseDirectory, "vtcore.dll"); // rust/vtcore, for arikobot/core.py
        if (File.Exists(XttsAgreed)) psi.Environment["COQUI_TOS_AGREED"] = "1";
        return psi;
    }

    static void AddRefine(ProcessStartInfo psi, RefineOptions? rf)
    {
        if (rf is null) return;
        psi.ArgumentList.Add("--refine"); psi.ArgumentList.Add(rf.Provider);
        if (!string.IsNullOrEmpty(rf.Model)) { psi.ArgumentList.Add("--refine-model"); psi.ArgumentList.Add(rf.Model); }
        if (!string.IsNullOrEmpty(rf.Url)) { psi.ArgumentList.Add("--refine-url"); psi.ArgumentList.Add(rf.Url); }
        if (!string.IsNullOrEmpty(rf.Key)) psi.Environment["REFINE_API_KEY"] = rf.Key; // env, not argv: keeps the key out of process listings
    }

    /// <summary>Steps done by the AI account of AddRefine instead of the local models (arikobot/ai_engines.py); "local" adds nothing.</summary>
    static void AddAiEngines(ProcessStartInfo psi, string translate, string asr, string asrModel)
    {
        if (translate == "ai") psi.ArgumentList.Add("--translate-engine=ai");
        if (asr == "api") psi.ArgumentList.Add("--asr-engine=api");
        if (asr == "api" && asrModel != "") psi.ArgumentList.Add("--asr-model=" + asrModel);
    }

    /// <summary>Page collection: runs in this process (no Python), with the same status, history and cancel as other jobs.</summary>
    public Job StartCrawl(string jid, CrawlRequest req, Crawler crawler)
    {
        var job = new Job { Id = jid, Status = "running", Stem = "du-lieu", Kind = "crawl" };
        job.SetStep("START", "Bắt đầu");
        Jobs[jid] = job;
        _ = Task.Run(async () =>
        {
            try
            {
                var rows = await crawler.Run(req, job.SetStep, job.Cancel.Token);
                var outDir = Path.Combine(DataDir, jid, "out");
                Directory.CreateDirectory(outDir);
                await File.WriteAllTextAsync(Path.Combine(outDir, "data.csv"), Crawler.Csv(rows), new UTF8Encoding(true)); // BOM: Excel reads Vietnamese
                await File.WriteAllTextAsync(Path.Combine(outDir, "data.json"), System.Text.Json.JsonSerializer.Serialize(rows, new System.Text.Json.JsonSerializerOptions(System.Text.Json.JsonSerializerDefaults.Web) { WriteIndented = true }));
                job.Files = new() { ["csv"] = "data.csv", ["json"] = "data.json" };
                job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done";
            }
            catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.SetStep("CANCELLED", "Đã huỷ"); job.Status = "error"; }
            catch (Exception e) { job.SetError(e); job.SetStep("ERROR_2", "Lỗi"); job.Status = "error"; }
            Save(job);
        });
        return job;
    }

    public string VoicesDir => Path.Combine(Root, "voices");

    /// <summary>Voice training job: source file -> denoise -> transcribe -> voices/NAME (dataset + reference sample).</summary>
    public Job StartVoice(string jid, string input, VoiceTrainOptions o)
    {
        var job = new Job { Id = jid, Status = "running" };
        Jobs[jid] = job;
        Background(job, async () =>
        {
            await Require(PartsOf(o));
            var psi = NewPsi();
            foreach (var a in new[] { "-u", "-m", "arikobot.cli", input, "--voice-train", o.Name, "--model", o.Model })
                psi.ArgumentList.Add(a);
            if (!string.IsNullOrEmpty(o.Lang)) { psi.ArgumentList.Add("--src"); psi.ArgumentList.Add(o.Lang); }
            if (!string.IsNullOrEmpty(o.Ranges)) { psi.ArgumentList.Add("--ranges"); psi.ArgumentList.Add(o.Ranges); }
            if (!o.Denoise) psi.ArgumentList.Add("--no-denoise");
            if (o.Isolate) psi.ArgumentList.Add("--isolate");
            await Exec(job, psi, Path.Combine(VoicesDir, o.Name), null, null);
        });
        return job;
    }

    /// <summary>Multi-role script reading: "Role: line" turns -> one .wav (each role its own voice) + timeline .srt. Runs fully offline.</summary>
    public Job StartScript(string jid, string scriptText, ScriptOptions o)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = o.Tgt, Stem = "kich-ban", Kind = "script" };
        Jobs[jid] = job;
        Background(job, async () =>
        {
            await Require(PartsOf(o));
            var dir = Path.Combine(DataDir, jid); var outDir = Path.Combine(dir, "out");
            Directory.CreateDirectory(dir);
            var file = Path.Combine(dir, "kich-ban.txt");
            await File.WriteAllTextAsync(file, scriptText);
            var psi = NewPsi();
            foreach (var a in new[] { "-u", "-m", "arikobot.cli", file, "--script", "--tgt", o.Tgt, "--tts", o.Tts, "--roles", o.Roles, "--gap", o.Gap.ToString(System.Globalization.CultureInfo.InvariantCulture), "-o", outDir })
                psi.ArgumentList.Add(a);
            if (!string.IsNullOrEmpty(o.Voice)) { psi.ArgumentList.Add("--voice"); psi.ArgumentList.Add(o.Voice); }
            if (!o.Expressive) psi.ArgumentList.Add("--flat");
            if (!o.Emotions) psi.ArgumentList.Add("--no-emotion");
            psi.ArgumentList.Add("--emotion-strength"); psi.ArgumentList.Add(o.EmotionStrength.ToString(System.Globalization.CultureInfo.InvariantCulture));
            await Exec(job, psi, outDir, o.ExportDir ?? "", o.ExportName);
        });
        return job;
    }

    /// <summary>Download the models for a language pair ahead of time, so later jobs need no network.</summary>
    public Job StartPrefetch(string jid, string src, string tgt, string model)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = tgt, Stem = "tai-model-" + src };
        Jobs[jid] = job;
        Background(job, async () =>
        {
            var outDir = Path.Combine(DataDir, jid, "out");
            Directory.CreateDirectory(outDir);
            var psi = NewPsi();
            foreach (var a in new[] { "-u", "-m", "arikobot.cli", "-", "--prefetch", "--src", src, "--tgt", tgt, "--model", model }) psi.ArgumentList.Add(a);
            await Exec(job, psi, outDir, null);
        });
        return job;
    }

    /// <summary>Comic/manga job: a folder of page images, one image, or a .zip/.cbz.</summary>
    public Job StartComic(string jid, string input, ComicOptions o, bool guest = false)
    {
        var job = new Job { Id = jid, Guest = guest, Status = "running", Tgt = o.Tgt, Stem = Path.GetFileNameWithoutExtension(input.TrimEnd(Path.DirectorySeparatorChar, Path.AltDirectorySeparatorChar)), Kind = "comic" };
        Jobs[jid] = job;
        Background(job, async () =>
        {
            await Require(PartsOf(o));
            var outDir = Path.Combine(DataDir, jid, "out");
            var psi = NewPsi();
            foreach (var a in new[] { "-u", "-m", "arikobot.cli", input, "--comic", "--tgt", o.Tgt, "--src", o.Src, "--ocr-engine", o.OcrEngine, "--clean", o.Clean, "--kind", o.Kind, "-o", outDir })
                psi.ArgumentList.Add(a);
            if (!o.Accents) psi.ArgumentList.Add("--no-accent");
            if (o.Glossary != "") psi.ArgumentList.Add("--glossary=" + o.Glossary);
            if (o.Edits is not null) { psi.ArgumentList.Add("--edits"); psi.ArgumentList.Add(o.Edits); }
            AddRefine(psi, o.Refine);
            AddAiEngines(psi, o.TranslateEngine, "local", "");
            // Pass --font from FontStore for drawing translated text on comic pages
            if (sp.GetRequiredService<FontStore>().FontFile(o.Tgt) is { } fontPath)
            { psi.ArgumentList.Add("--font"); psi.ArgumentList.Add(fontPath); }
            await Exec(job, psi, outDir, o.ExportDir ?? "", o.ExportName);
        });
        return job;
    }

    // shortcut: one global queue; heavy models do not fit side by side on a normal PC. Raise VideoTranslator:MaxJobs on a big machine.

    record JobRecord(string Id, string Status, string? Error, string Stem, string Tgt, DateTime Created, Dictionary<string, string> Files, List<string> Exported, bool Guest = false, string? ErrorCode = null, string[]? ErrorArgs = null,
        Dictionary<string, double>? Steps = null, double? InputMinutes = null, string? Model = null, bool? Dub = null, string? Tts = null, bool? Ocr = null, string? Kind = null);

    public string AssetsDir => Path.Combine(DataDir, "assets");
    public string FontsDir => Path.Combine(DataDir, "fonts");   // the user's imported subtitle fonts; LoadHistory skips folders that are not a job id
    public string? LogoFile => new[] { "logo.png", "logo.jpg" }.Select(n => Path.Combine(AssetsDir, n)).FirstOrDefault(File.Exists);

    record Draft(string Video, JobOptions Options);

    readonly SemaphoreSlim _say = new(1);

    /// <summary>One line read with the job's dubbing voice, as wav bytes, so bad lines are heard before the whole video is rendered.</summary>
    public async Task<byte[]> Say(Job job, JobOptions o, string text, CancellationToken ct)
    {
        await _say.WaitAsync(ct);
        try
        {
            var dir = Path.Combine(DataDir, job.Id, "say");
            var psi = NewPsi();
            foreach (var a in new[] { "-m", "arikobot.cli", "-", "--say=" + text, "--tts", o.Tts, "--tgt", o.Tgt, "-o", dir }) psi.ArgumentList.Add(a);
            if (o.Voice is { Length: > 0 }) { psi.ArgumentList.Add("--voice"); psi.ArgumentList.Add(o.Voice); }
            if (o.VoiceRef is { Length: > 0 }) { psi.ArgumentList.Add("--voice-ref"); psi.ArgumentList.Add(o.VoiceRef); }
            if (!o.Expressive) psi.ArgumentList.Add("--flat");
            if (o.Tts == "api") AddRefine(psi, o.Refine); // the AI account's voice: its key goes in the environment, as for a job
            using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
            limit.CancelAfter(TimeSpan.FromMinutes(3));
            var run = await Proc.RunAsync(psi, limit.Token);
            if (run.Code != 0) throw run.LastError is { } last ? new Exception(last) : new Exception("Không đọc được câu này").With("COULD_NOT_READ_THIS_SENTENCE");
            return await File.ReadAllBytesAsync(Path.Combine(dir, "say.wav"), ct);
        }
        finally { _say.Release(); }
    }

    /// <summary>A job has ended (done or error) and is saved: the bots tell whom they were asked to (Bots.cs).</summary>
    public event Action<Job>? Ended;

    void Save(Job j)
    {
        if (j.Status is "done" or "error") Ended?.Invoke(j);
        // a job deleted while it ended (the delete saw "done" before this ran): writing now would make its folder again, and it would be back after a restart
        lock (j) if (Jobs.TryGetValue(j.Id, out var listed) && listed == j) Write(j);
    }

    /// <summary>Takes a finished job out of the list before its folder is deleted: a save already writing ends first, a later one writes nothing.</summary>
    public bool Forget(Job j) { lock (j) return Jobs.TryRemove(new KeyValuePair<string, Job>(j.Id, j)); }

    /// <summary>A delete that was refused: the job is listed again, with what a save meanwhile did not write.</summary>
    public void PutBack(Job j) { lock (j) { Jobs[j.Id] = j; Write(j); } }

    void Write(Job j)
    {
        try
        {
            var dir = Path.Combine(DataDir, j.Id);
            Directory.CreateDirectory(dir);
            SafeFile.Write(Path.Combine(dir, "job.json"), System.Text.Json.JsonSerializer.Serialize(new JobRecord(j.Id, j.Status, j.Error, j.Stem, j.Tgt, j.Created, j.Files, j.Exported, j.Guest, j.ErrorCode, j.ErrorArgs,
                j.Steps.Count == 0 ? null : new(j.Steps), j.InputMinutes, j.Options?.Model, j.Options?.Dub, j.Options?.Dub == true ? j.Options.Tts : "", j.Options?.Ocr, j.Kind)));
            // a draft stays editable after a restart; the API key and agent steps are not needed to render and are not stored
            if (j.Status == "done" && j.Options is { Review: true } o && j.Video is not null)
                SafeFile.Write(Path.Combine(dir, "draft.json"), System.Text.Json.JsonSerializer.Serialize(new Draft(j.Video, o with { Refine = null, Agents = null })));
        }
        catch (IOException) { } // history is a convenience: never fail a finished job because of it
    }

    static readonly string[] ComicInput = [".png", ".jpg", ".jpeg", ".webp", ".bmp", ".gif", ".tif", ".tiff", ".zip", ".cbz"];
    // a job cut off before its job.json: a comic job left its pages in in/ (none there: a folder on this machine) or the edits.json of a re-render; a guest video in in/ is not one
    static string? LostKind(string dir)
    {
        var input = Path.Combine(dir, "in");
        return File.Exists(Path.Combine(dir, "edits.json")) || Directory.Exists(input) && Directory.EnumerateFiles(input).All(f => ComicInput.Contains(Path.GetExtension(f).ToLowerInvariant())) ? "comic" : null;
    }

    /// <summary>Finished jobs of earlier runs, so the history survives a restart.</summary>
    public void LoadHistory()
    {
        UseAppModels(); // at start, before BackupFiles or ModelsOf read where the models are
        if (!Directory.Exists(DataDir)) return;
        foreach (var dir in Directory.GetDirectories(DataDir))
            try
            {
                var f = Path.Combine(dir, "job.json");
                JobRecord? x = null;
                // a power cut can leave job.json empty or cut short (the rename reached the disk, the text not yet): as good as none
                try { if (File.Exists(f)) x = System.Text.Json.JsonSerializer.Deserialize<JobRecord>(File.ReadAllText(f)); }
                catch (System.Text.Json.JsonException) { }
                if (x is not { Id: not null })
                {
                    // the app stopped before this job ended: without an entry nobody could see or delete what it left (a whole upload)
                    if (!System.Text.RegularExpressions.Regex.IsMatch(Path.GetFileName(dir), "^[0-9a-f]{12}$")) continue;
                    var lost = new Job { Id = Path.GetFileName(dir), Status = "error", Created = Directory.GetCreationTime(dir), Stem = Directory.EnumerateFiles(dir).Where(p => Path.GetFileName(p) != "job.json").Select(Path.GetFileNameWithoutExtension).FirstOrDefault() ?? "", Kind = LostKind(dir) };
                    lost.SetError(I18n.Of("APP_CLOSED_DURING_RUN", "App tắt giữa lúc chạy."));
                    lost.SetStep("ERROR_2", "Lỗi");
                    Jobs[lost.Id] = lost;
                    continue;
                }
                var j = new Job { Id = x.Id, Status = x.Status, Stem = x.Stem, Tgt = x.Tgt, Created = x.Created, Guest = x.Guest, Kind = x.Kind };
                if (x.Error is not null) j.SetError(new I18nText(x.Error, x.ErrorCode, x.ErrorArgs));
                if (x.Status == "done") j.SetStep("DONE_2", "Hoàn tất");
                else if (x.ErrorCode == "CANCELLED" || x.Error == "Đã huỷ") j.SetStep("CANCELLED", "Đã huỷ");
                else j.SetStep("ERROR_2", "Lỗi");
                j.Files = new(x.Files ?? []);
                j.Exported = [.. x.Exported ?? []];
                var draft = Path.Combine(dir, "draft.json");
                try { if (File.Exists(draft) && System.Text.Json.JsonSerializer.Deserialize<Draft>(File.ReadAllText(draft)) is { } d) { j.Video = d.Video; j.Options = d.Options; } }
                catch (System.Text.Json.JsonException) { } // a damaged draft: the job and its results stay, only the editing is lost
                Jobs[x.Id] = j;
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException) { }
    }

    /// <summary>keepOpen: the caller has more to check; a successful run then leaves the job running and unsaved (an error still ends it as usual).</summary>
    async Task Exec(Job job, ProcessStartInfo psi, string outDir, string? exportDir, string? namePattern = null, bool keepOpen = false)
    {
        var held = false;
        try
        {
            job.Status = "queued"; job.SetStep("WAITING_IN_QUEUE", "Đang chờ tới lượt");
            job.Note = null; // of an earlier run of this job (rendered again after its review)
            await TakeSlotAsync(job.Cancel.Token);
            held = true;
            job.Status = "running"; job.SetStep("START", "Bắt đầu");
            LimitEnvironment(psi);
            using var p = Proc.Start(psi);
            LimitProcess(p);
            // cancelling kills python together with whatever it started (ffmpeg, demucs)
            using var kill = job.Cancel.Token.Register(() => { try { p.Kill(entireProcessTree: true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { } });
            var err = new StringBuilder();
            p.ErrorDataReceived += (_, e) => { if (e.Data != null) err.AppendLine(e.Data); };
            p.BeginErrorReadLine();
            string? line;
            while ((line = await p.StandardOutput.ReadLineAsync()) != null)
                if (line.StartsWith("progress: ") && int.TryParse(line.AsSpan(10), out var pct)) job.Percent = pct;
                else if (line.StartsWith("note: ")) job.Note = line[6..].Trim();
                else if (!line.StartsWith("done:") && !line.StartsWith("subtitles:") && line.Length > 0) job.Step = line;
            await p.WaitForExitAsync();
            job.Cancel.Token.ThrowIfCancellationRequested();
            if (p.ExitCode != 0)
            {
                var last = err.ToString().Split('\n').LastOrDefault(l => l.Trim().Length > 0);
                if (last is not null && SaysDiskFull(last)) throw new IOException(NoSpace.Text).With(NoSpace); // Python's OSError, or ffmpeg's last words (cli.run)
                throw new Exception(last ?? $"exit {p.ExitCode}");
            }
            var files = new Dictionary<string, string>(job.Files);
            foreach (var f in Directory.GetFiles(outDir)) // key = srt | vtt | ass | txt | bi_<fmt> | video
            {
                var ext = Path.GetExtension(f).TrimStart('.').ToLowerInvariant();
                if (ext is "png" or "jpg") continue; // comic pages are inside the .cbz
                files[ext == "mp4" ? "video" : f.Contains(".bi.") ? "bi_" + ext : ext] = Path.GetFileName(f);
            }
            job.Files = files;
            if (!string.IsNullOrWhiteSpace(namePattern)) RenameResults(job, outDir, namePattern); // downloads and exports carry the same name
            if (job.Guest) exportDir = null;
            else if (exportDir == "" && AutoExport) exportDir = ExportRoot;
            if (!string.IsNullOrEmpty(exportDir)) ExportFiles(job, outDir, exportDir);
            if (!keepOpen) { job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; }
        }
        catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.Status = "error"; }
        catch (Exception e) { job.SetError(e); job.Status = "error"; }
        finally
        {
            if (held) FreeSlot();
            if (!(keepOpen && job.Status == "running"))
            {
                if (job.Status == "done") job.SetStep("DONE_2", "Hoàn tất");
                else if (job.ErrorCode == "CANCELLED" || job.Error == "Đã huỷ") job.SetStep("CANCELLED", "Đã huỷ");
                else job.SetStep("ERROR_2", "Lỗi");
                Save(job);
            }
        }
    }
}
