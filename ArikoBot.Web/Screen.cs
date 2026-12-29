using System.Diagnostics;
using System.Text.Json;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;

public partial class JobRunner
{
    /// <summary>A long-running Python helper that is asked one line at a time, under the same resource limits as jobs.</summary>
    public Process StartWorker(string module)
    {
        var psi = NewPsi();
        LimitEnvironment(psi);
        foreach (var a in new[] { "-u", "-m", module }) psi.ArgumentList.Add(a);
        return LineWorker.Start(psi, LimitProcess);
    }
}

/// <summary>Keeps a Python helper running so that models are loaded once; closed when not used for a while.</summary>
public abstract class PythonWorker(JobRunner runner, string module) : LineWorker(
    () => runner.StartWorker(module),
    stopped: "Tiến trình dịch đã dừng",
    idleAfter: TimeSpan.FromMinutes(5),
    stoppedCode: "THE_TRANSLATION_PROCESS_STOPPED")
{
    /// <summary>Null when a frame is already being read: the caller drops this one, a newer one follows.</summary>
    // the first frame of a language loads the models, and may download them
    public Task<string?> Ask(string line, CancellationToken ct) => TryAsk(line, TimeSpan.FromMinutes(5), ct);
}

public class ScreenTranslator(JobRunner runner) : PythonWorker(runner, "arikobot.screen");
public class VoiceTranslator(JobRunner runner) : PythonWorker(runner, "arikobot.voice");

[ApiController, LocalOnly, Route("api/screen")]
public class ScreenController(ScreenTranslator screen, SetupService setup, PrefStore prefs) : ControllerBase
{
    public record Frame(string Image, string Src, string Tgt, string? Refine, string? Model, string? Url, string? Key);

    [HttpPost, RequestSizeLimit(8_000_000)]
    public async Task<IActionResult> Translate([FromBody] Frame f, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!Regex.IsMatch(f.Src ?? "", "^[a-z]{2}$") || !Regex.IsMatch(f.Tgt ?? "", "^[a-z]{2}$")) return I18n.Bad("INVALID_LANGUAGE", "Ngôn ngữ không hợp lệ");
        if (!string.IsNullOrEmpty(f.Refine) && !Crawler.Providers.ContainsKey(f.Refine)) return I18n.Bad("INVALID_AI_PROVIDER", "Nhà cung cấp AI không hợp lệ");
        if (!Crawler.IsAiUrl(f.Url)) return I18n.Bad("AI_ADDRESS_MUST_HTTPS_MACHINE", "Địa chỉ AI phải là https hoặc máy này");
        var line = JsonSerializer.Serialize(new
        {
            image = f.Image, src = f.Src, tgt = f.Tgt,
            refine = string.IsNullOrEmpty(f.Refine) ? null : new { provider = f.Refine, model = f.Model, url = f.Url, key = prefs.KeyFor(HttpContext, f.Refine, f.Url, f.Key) },
        });
        try
        {
            if (await screen.Ask(line, ct) is not { } answer) return I18n.TooMany("STILL_WORKING_PREVIOUS_FRAME", "Đang xử lý khung trước");
            return Content(answer, "application/json");
        }
        catch (Exception e) when (!ct.IsCancellationRequested) { return I18n.Reply(502, "COULD_NOT_TRANSLATE_THE_SCREEN", "Không dịch được màn hình: " + e.Message, e.Message); }
    }

    [HttpDelete]
    public IActionResult Stop()
    {
        screen.Stop();
        return NoContent();
    }
}

[ApiController, LocalOnly, Route("api/live")]
public class LiveController(VoiceTranslator voice, SetupService setup, PrefStore prefs) : ControllerBase
{
    public record Sentence(string Audio, string? Src, string Tgt, string Size, string? Refine, string? Model, string? Url, string? Key);

    [HttpPost, RequestSizeLimit(2_000_000)]
    public async Task<IActionResult> Translate([FromBody] Sentence f, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!Regex.IsMatch(f.Src ?? "", "^([a-z]{2})?$") || !Regex.IsMatch(f.Tgt ?? "", "^[a-z]{2}$")) return I18n.Bad("INVALID_LANGUAGE", "Ngôn ngữ không hợp lệ");
        if (f.Size is not ("tiny" or "base" or "small")) return I18n.Bad("INVALID_MODEL", "Model không hợp lệ");
        if (!string.IsNullOrEmpty(f.Refine) && !Crawler.Providers.ContainsKey(f.Refine)) return I18n.Bad("INVALID_AI_PROVIDER", "Nhà cung cấp AI không hợp lệ");
        if (!Crawler.IsAiUrl(f.Url)) return I18n.Bad("AI_ADDRESS_MUST_HTTPS_MACHINE", "Địa chỉ AI phải là https hoặc máy này");
        var line = JsonSerializer.Serialize(new
        {
            audio = f.Audio ?? "", src = f.Src ?? "", tgt = f.Tgt, model = f.Size,
            refine = string.IsNullOrEmpty(f.Refine) ? null : new { provider = f.Refine, model = f.Model, url = f.Url, key = prefs.KeyFor(HttpContext, f.Refine, f.Url, f.Key) },
        });
        try
        {
            if (await voice.Ask(line, ct) is not { } answer) return I18n.TooMany("STILL_WORKING_PREVIOUS_SENTENCE", "Đang xử lý câu trước");
            return Content(answer, "application/json");
        }
        catch (Exception e) when (!ct.IsCancellationRequested) { return I18n.Reply(502, "COULD_NOT_TRANSLATE_THE_VOICE", "Không dịch được giọng nói: " + e.Message, e.Message); }
    }

    [HttpDelete]
    public IActionResult Stop()
    {
        voice.Stop();
        return NoContent();
    }
}
