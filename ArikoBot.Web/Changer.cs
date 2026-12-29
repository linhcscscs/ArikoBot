using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.AspNetCore.Mvc;

/*
 * Voice changer: rust/voice (VoiceMod's engine) as a helper process. "voice serve" handles the live microphone, sounds
 * and shortcuts; "voice convert" changes a file. This class only finds it, talks to it and prepares files for it.
 */
public class VoiceEngine : BackgroundService
{
    readonly JobRunner runner;
    readonly PrefStore prefs;
    readonly Downloader downloader;
    readonly IConfiguration cfg;
    readonly LineWorker serve;

    public VoiceEngine(JobRunner runner, PrefStore prefs, Downloader downloader, IConfiguration cfg)
    {
        this.runner = runner; this.prefs = prefs; this.downloader = downloader; this.cfg = cfg;
        serve = new(() => LineWorker.Start(Command("serve")),
            stopped: "Phần đổi giọng đã dừng.",
            desync: "Phần đổi giọng trả lời lệch.",
            stoppedCode: "THE_VOICE_ENGINE_HAS_STOPPED",
            desyncCode: "VOICE_ENGINE_SENT_UNEXPECTED_REPLY");
    }

    /// <summary>Beside the app when installed; in a source checkout, where cargo put it.</summary>
    public string? Exe => new[]
    {
        cfg["VideoTranslator:VoiceExe"],
        Path.Combine(AppContext.BaseDirectory, "voice.exe"),
        Path.Combine(runner.Root, "voice.exe"),
        Path.Combine(runner.Root, "rust", "target", "release", "voice.exe"),
    }.FirstOrDefault(File.Exists);

    /// <summary>What the engine and the Python pipeline need to run voice.exe.</summary>
    public static void Environment(ProcessStartInfo psi, JobRunner runner, string exe)
    {
        psi.Environment["VT_VOICE"] = exe;
        // AI voices use the onnxruntime that already comes with Python
        var ort = Path.Combine(Path.GetDirectoryName(Path.GetDirectoryName(runner.Python))!, "Lib", "site-packages", "onnxruntime", "capi", "onnxruntime.dll");
        if (!File.Exists(ort)) ort = Path.Combine(Path.GetDirectoryName(runner.Python)!, "Lib", "site-packages", "onnxruntime", "capi", "onnxruntime.dll");
        if (File.Exists(ort)) psi.Environment["ORT_DYLIB_PATH"] = ort;
    }

    ProcessStartInfo Command(params string[] args)
    {
        var exe = Exe ?? throw new InvalidOperationException("Chưa có phần Đổi giọng: vào Hệ thống → Máy & dữ liệu, bấm kiểm tra cập nhật rồi bấm Thêm ở dòng Đổi giọng (hoặc chạy lại bộ cài).").With("VOICE_CHANGER_NOT_INSTALLED_SETTINGS_CHECK");
        var psi = new ProcessStartInfo(exe, args)
        {
            RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true, UseShellExecute = false, CreateNoWindow = true,
            StandardOutputEncoding = System.Text.Encoding.UTF8, StandardErrorEncoding = System.Text.Encoding.UTF8,
        };
        Environment(psi, runner, exe);
        return psi;
    }

    /// <summary>One request, one reply. The engine starts on first use and gets the saved shortcuts.</summary>
    public Task<JsonObject> Ask(JsonObject request, CancellationToken ct, int seconds = 30) =>
        serve.AskJson(request, TimeSpan.FromSeconds(seconds), ct,
            request["cmd"]?.ToString() == "hotkeys" ? null : SendHotkeys);

    Task SendHotkeys(Func<JsonObject, Task<JsonObject>> send) =>
        Saved()?["hotkeys"] is JsonArray { Count: > 0 } keys
            ? send(new() { ["cmd"] = "hotkeys", ["list"] = new JsonArray(keys.Where(Local).Select(k => k!.DeepClone()).ToArray()) })
            : Task.CompletedTask;

    static bool Local(JsonNode? key) => key is JsonObject o &&
        o.Where(p => p.Key is "path" or "dir").All(p => p.Value?.ToString() is not { Length: > 0 } v || LocalPath.Ok(v));

    public JsonNode? Saved()
    {
        try { return JsonNode.Parse(prefs.Values().GetValueOrDefault("vt-changer") ?? "null"); }
        catch (JsonException) { return null; }
    }

    // shortcuts must work right after the app starts, before anyone opens the page
    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        try { if (Exe is not null && Saved()?["hotkeys"] is JsonArray { Count: > 0 }) await Ask(new() { ["cmd"] = "status" }, stop); }
        catch (Exception e) when (e is not OperationCanceledException) { Console.Error.WriteLine("voice shortcuts: " + e.Message); }
    }

    public override void Dispose()
    {
        serve.Dispose();
        base.Dispose();
    }

    static async Task Run(ProcessStartInfo psi, CancellationToken ct)
    {
        var run = await Proc.RunAsync(psi, ct);
        if (run.Code != 0) throw run.LastError is { } last ? new Exception(last) : new Exception("Không đổi giọng được.").With("COULD_NOT_CHANGE_THE_VOICE");
    }

    static readonly string[] Pictures = [".mp4", ".mkv", ".mov", ".avi", ".webm", ".m4v", ".flv", ".wmv"];
    public static readonly string[] Inputs = [.. Pictures, ".mp3", ".wav", ".m4a", ".flac", ".ogg", ".aac"];

    /// <summary>A file on this machine with a changed voice, written to outDir. A video keeps its picture.</summary>
    public async Task<string> Convert(string input, JsonNode how, string outDir, CancellationToken ct)
    {
        if (!LocalPath.Ok(input) || !File.Exists(input) || !Inputs.Contains(Path.GetExtension(input).ToLowerInvariant()))
            throw new Exception("Không thấy file âm thanh hoặc video: " + input).With("AUDIO_VIDEO_FILE_NOT_FOUND", input);
        // opened as the kind its first bytes say and nothing else: a list of files under a video's name would have ffmpeg open what it lists
        var open = JobRunner.MediaInput(input) ?? throw JobRunner.NotMedia();
        var video = Pictures.Contains(Path.GetExtension(input).ToLowerInvariant());
        Directory.CreateDirectory(outDir);
        var work = Directory.CreateTempSubdirectory("vt-voice-").FullName;
        try
        {
            var ffmpeg = await downloader.FfmpegAsync();
            var source = Path.Combine(work, "in.wav");
            await Run(new(ffmpeg, ["-y", .. open, "-vn", "-ac", "1", source]), ct);
            var changed = Path.Combine(work, "out.wav");
            var convert = Command("convert", source, changed, how.ToJsonString());
            convert.RedirectStandardInput = false;
            await Run(convert, ct);
            var made = video ? Path.Combine(work, "out.mp4") : changed;
            if (video)
            {
                // an .mp4 takes an h264/hevc picture as it is; any other (VP8/VP9 of a .webm) is encoded again, even sides for yuv420p
                var probe = await Proc.RunAsync(new ProcessStartInfo(ffmpeg, ["-hide_banner", .. open]), ct);
                string[] picture = System.Text.RegularExpressions.Regex.IsMatch(probe.Error, @"Video: (h264|hevc)\b") ? ["-c:v", "copy"]
                    : ["-vf", "scale=trunc(iw/2)*2:trunc(ih/2)*2", "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p"];
                await Run(new(ffmpeg, ["-y", .. open, "-i", changed, "-map", "0:v:0", "-map", "1:a", .. picture, "-c:a", "aac", "-shortest", made]), ct);
            }
            // a.mp3 and a.wav both make a.voice.wav: "a.voice (2).wav" then; only a finished file is put there, an earlier one is never touched
            for (;;) // nothing is overwritten: the move fails on a name another run took in the meantime, and the next free one is taken
            {
                var output = JobRunner.Free(outDir, Path.GetFileNameWithoutExtension(input) + ".voice" + (video ? ".mp4" : ".wav"));
                try { File.Move(made, output); return output; }
                catch (IOException) when (File.Exists(output) && File.Exists(made)) { }
            }
        }
        finally
        {
            try { Directory.Delete(work, true); } catch (IOException) { }
        }
    }

    int line;
    readonly SemaphoreSlim speaking = new(1);

    /// <summary>Reads a translated line with this machine's voice, changes it and queues it on the output (a virtual microphone).</summary>
    public async Task Say(string text, string language, JsonNode how, string output, CancellationToken ct)
    {
        await speaking.WaitAsync(ct);
        try
        {
            var job = new Job { Id = "speak", Tgt = language };
            var wav = await runner.Say(job, JobsController.Opts(new() { Tgt = language, Tts = "sapi" }, null, null), text, ct);
            var dir = Path.Combine(runner.DataDir, "speak");
            var read = Path.Combine(dir, "read.wav");
            var ready = Path.Combine(dir, $"line{line++ % 30}.wav"); // the queue holds at most 20
            await File.WriteAllBytesAsync(read, wav, ct);
            var convert = Command("convert", read, ready, how.ToJsonString());
            convert.RedirectStandardInput = false;
            await Run(convert, ct);
            var reply = await Ask(new() { ["cmd"] = "play", ["path"] = ready, ["output"] = output, ["queue"] = true }, ct);
            if (reply["error"] is { } error) throw new Exception(error.ToString());
        }
        finally { speaking.Release(); }
    }
}

[ApiController, LocalOnly, Route("api/changer")]
public class ChangerController(VoiceEngine engine, JobRunner runner) : ControllerBase
{
    public record Line(string Text, string Language, JsonObject? Voice, string? Output);
    public record FileJob(string Path, JsonObject? Voice);

    static readonly HashSet<string> Commands = ["start", "stop", "params", "play", "stopPlay", "import", "download", "installCable", "hotkeys"];

    async Task<IActionResult> Forward(JsonObject request, int seconds = 30)
    {
        try
        {
            var reply = await engine.Ask(request, HttpContext.RequestAborted, seconds);
            return reply["error"] is { } error && request["cmd"]?.ToString() != "status" ? BadRequest(error.ToString()) : Ok(reply);
        }
        catch (Exception e) when (e is InvalidOperationException or IOException or TimeoutException or System.ComponentModel.Win32Exception) { return I18n.Reply(503, I18n.From(e)); }
    }

    [HttpGet("info")]
    public Task<IActionResult> Info() => engine.Exe is null
        ? Task.FromResult<IActionResult>(Ok(new { missing = true }))
        : Forward(new() { ["cmd"] = "info" });

    [HttpGet("status")]
    public Task<IActionResult> Status() => Forward(new() { ["cmd"] = "status" });

    /// <summary>The JSON body is required: another web page cannot send one without being asked first.</summary>
    [HttpPost("{command}"), RequestSizeLimit(100_000)]
    public Task<IActionResult> Send(string command, [FromBody] JsonObject body)
    {
        if (!Commands.Contains(command)) return Task.FromResult<IActionResult>(NotFound());
        // paths name files of this machine only: never a network share, which would sign in to another computer
        foreach (var node in new JsonNode?[] { body }.Concat(body["list"] as JsonArray ?? []))
            foreach (var key in new[] { "path", "dir" })
                if (node?[key]?.ToString() is { Length: > 0 } p && (!LocalPath.Ok(p)))
                    return Task.FromResult<IActionResult>(I18n.Bad("FULL_PATH_COMPUTER_REQUIRED", "Cần đường dẫn đầy đủ trên máy này."));
        body["cmd"] = command;
        return Forward(body, command == "installCable" ? 600 : 30);
    }

    [HttpPost("say"), RequestSizeLimit(20_000)]
    public async Task<IActionResult> Say(Line l)
    {
        if (JobsController.Blank(l.Text) || l.Text.Length > 2000 || !System.Text.RegularExpressions.Regex.IsMatch(l.Language ?? "", "^[a-z]{2,3}$")) return I18n.Bad("SENTENCE_SPEAK_NOT_VALID", "Câu cần đọc không hợp lệ.");
        try { await engine.Say(l.Text, l.Language!, l.Voice ?? [], l.Output ?? "", HttpContext.RequestAborted); return NoContent(); }
        catch (Exception e) when (e is not OperationCanceledException) { return I18n.Bad(e); }
    }

    [HttpPost("convert"), RequestSizeLimit(20_000)]
    public async Task<IActionResult> Convert(FileJob f)
    {
        try
        {
            var made = await engine.Convert(f.Path.Trim().Trim('"'), f.Voice ?? [], System.IO.Path.Combine(runner.ExportRoot, "voice"), HttpContext.RequestAborted);
            return Ok(new { path = made });
        }
        catch (Exception e) when (e is not OperationCanceledException) { return I18n.Bad(e); }
    }
}
