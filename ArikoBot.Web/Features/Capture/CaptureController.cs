using System.Text.Json.Nodes;
using Microsoft.AspNetCore.Mvc;

[ApiController, LocalOnly, Route("api/capture")]
public sealed class CaptureController(CaptureService capture) : ControllerBase
{
    [HttpGet("sources")]
    public Task<IActionResult> Sources(CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.ListSourcesAsync(ct)));

    [HttpGet("thumbnail/{kind}/{id}")]
    public Task<IActionResult> Thumbnail(string kind, string id, [FromQuery] int? maxWidth, CancellationToken ct) =>
        ExecuteAsync(async () =>
        {
            var thumb = await capture.GetThumbnailAsync(kind, id, maxWidth, ct);
            return File(thumb.Bytes, thumb.ContentType);
        });

    [HttpPost("screenshot"), RequestSizeLimit(50_000)]
    public Task<IActionResult> Screenshot([FromBody] CaptureScreenshotRequest request, CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.ScreenshotAsync(request, ct)));

    [HttpPost("start"), RequestSizeLimit(50_000)]
    public Task<IActionResult> Start([FromBody] CaptureStartRequest request, CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.StartRecordingAsync(request, ct)));

    /// <summary>The JSON body is required: another web page cannot send one without being asked first.</summary>
    [HttpPost("pause"), RequestSizeLimit(10_000)]
    public Task<IActionResult> Pause([FromBody] JsonObject body, CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.PauseRecordingAsync(ct)));

    [HttpPost("resume"), RequestSizeLimit(10_000)]
    public Task<IActionResult> Resume([FromBody] JsonObject body, CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.ResumeRecordingAsync(ct)));

    [HttpPost("stop"), RequestSizeLimit(10_000)]
    public Task<IActionResult> Stop([FromBody] JsonObject body, CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.StopRecordingAsync(ct)));

    [HttpGet("status")]
    public Task<IActionResult> Status(CancellationToken ct) =>
        ExecuteAsync(async () => Ok(await capture.StatusAsync(ct)));

    private async Task<IActionResult> ExecuteAsync(Func<Task<IActionResult>> action)
    {
        try
        {
            return await action();
        }
        catch (CaptureException ex)
        {
            return I18n.Reply(ex.StatusCode, ex.ErrorInfo);
        }
        catch (TimeoutException)
        {
            return I18n.Reply(503, CaptureErrors.TimedOut("capture.exe", capture.CommandTimeoutSeconds));
        }
        catch (Exception ex) when (ex is InvalidOperationException or IOException or System.ComponentModel.Win32Exception)
        {
            return I18n.Reply(503, JobRunner.IsDiskFull(ex) ? CaptureErrors.NotEnoughDiskSpace : I18n.From(ex));
        }
    }
}
