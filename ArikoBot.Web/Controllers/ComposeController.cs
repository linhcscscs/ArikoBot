using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

/// <summary>2.1 F3 "compose": videos rendered from HTML templates by the machine's own headless browser (Compose.cs) — the
/// template list for the page, a one-frame PNG preview and the render itself. Everything is local: the browser runs with a
/// proxy that refuses the network, and the results are served from the Export folder.</summary>
[ApiController, Route("api/compose"), LocalOnly]
public class ComposeController(JobRunner runner, Downloader downloader, SetupService setup, IWebHostEnvironment env, IConfiguration cfg) : ControllerBase
{
    public record PreviewRequest(string? Template, string? Html, JsonElement? Data, string? Resolution, double? At);
    public record RenderRequest(string? Template, string? Html, JsonElement? Data, string? Resolution, int? Fps, double? Seconds, string? Audio, string? Name);

    string Dir => Compose.TemplatesDir(env.ContentRootPath);

    /// <summary>What the page offers: the shipped templates with their {{…}} names and default lengths, and the whitelists a render must stay inside.</summary>
    [HttpGet("templates")]
    public IActionResult Templates() => Ok(new
    {
        templates = Compose.Templates(Dir),
        sizes = Compose.Sizes.Select(s => $"{s.W}x{s.H}"),
        fps = Compose.FpsChoices,
        maxSeconds = Compose.MaxSeconds,
    });

    /// <summary>One frame of the page as a PNG (the preview button): the same substitution, the same browser as a render.</summary>
    [HttpPost("preview"), RequestSizeLimit(2_100_000)]
    public async Task<IActionResult> Preview(PreviewRequest r, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        try
        {
            var (html, data) = Source(r.Template, r.Html, r.Data);
            var (w, h) = Compose.ParseSize(r.Resolution);
            return File(await Compose.PreviewPng(html, data, w, h, r.At ?? 0, cfg["VideoTranslator:ComposeBrowser"], ct), "image/png");
        }
        catch (Exception e) when (e is not OperationCanceledException) { return Fail(e); }
    }

    /// <summary>Renders the MP4 into the Export folder's "compose". Synchronous on purpose: at 720p it is seconds per rendered
    /// second (the S5 spike measured ~8 s for 2 s @ 30 fps), so a workflow block or a button can simply wait for the answer.</summary>
    [HttpPost("render"), RequestSizeLimit(2_100_000)]
    public async Task<IActionResult> Render(RenderRequest r, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var started = Environment.TickCount64;
        try
        {
            var (html, data) = Source(r.Template, r.Html, r.Data);
            var (w, h) = Compose.ParseSize(r.Resolution);
            var seconds = r.Seconds is > 0 ? r.Seconds.Value : Compose.DefaultSeconds(html);
            var opts = new RenderOpts(w, h, r.Fps ?? 30, seconds, await downloader.FfmpegAsync(), Path.Combine(runner.ExportRoot, "compose"))
            { Audio = EmptyToNull(r.Audio), Browser = cfg["VideoTranslator:ComposeBrowser"], Name = r.Name };
            var video = await Compose.RenderHtml(html, data, opts, ct);
            return Ok(new { video, name = Path.GetFileName(video), bytes = new FileInfo(video).Length, ms = Environment.TickCount64 - started });
        }
        catch (Exception e) when (e is not OperationCanceledException) { return Fail(e); }
    }

    /// <summary>A rendered file for the page's player: a plain file name of the compose folder, nothing else reaches the disk.</summary>
    [HttpGet("video/{name}")]
    public IActionResult Video(string name)
    {
        var dir = Path.GetFullPath(Path.Combine(runner.ExportRoot, "compose"));
        var file = Path.GetFullPath(Path.Combine(dir, name));
        if (!LocalPath.Under(file, dir) || Path.GetExtension(file) != ".mp4" || !System.IO.File.Exists(file)) return NotFound();
        return PhysicalFile(file, "video/mp4", enableRangeProcessing: true);
    }

    /// <summary>The page to render: HTML pasted in the request, or a shipped template by id; the data is the JSON object the {{…}} are filled from.</summary>
    (string Html, JsonElement Data) Source(string? template, string? html, JsonElement? data) =>
        (!string.IsNullOrWhiteSpace(html) ? html
            : !string.IsNullOrWhiteSpace(template) ? Compose.Template(Dir, template.Trim())
            : "", data is { ValueKind: JsonValueKind.Object } d ? d : default);

    static string? EmptyToNull(string? s) => string.IsNullOrWhiteSpace(s) ? null : s.Trim().Trim('"');

    /// <summary>What the caller asked wrong (or a page without a clock) is a 400 with its code; what the machine could not do is a 500.</summary>
    static IActionResult Fail(Exception e)
    {
        var t = I18n.From(e);
        return t.Code switch
        {
            "COMPOSE_BAD_SIZE" or "COMPOSE_BAD_FPS" or "COMPOSE_BAD_DURATION" or "COMPOSE_HTML_TOO_LARGE"
                or "COMPOSE_NEED_TEMPLATE_OR_HTML" or "COMPOSE_TEMPLATE_NOT_FOUND" or "COMPOSE_NO_SEEK"
                or "NO_VIDEO_FILE_OR_LINK" or "UNSUPPORTED_FILE_TYPE" => I18n.Bad(t),
            _ => I18n.Reply(500, t),
        };
    }
}
