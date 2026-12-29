using System.Diagnostics;
using Microsoft.AspNetCore.Mvc;

/// <summary>The experimental Rust window (ui-native/), opened from the settings beside the web interface.</summary>
[ApiController, LocalOnly, Route("api/native")]
public class NativeController(JobRunner runner, IConfiguration cfg, Downloader downloader) : ControllerBase
{
    string? Exe => new[]
    {
        cfg["VideoTranslator:NativeExe"],
        Path.Combine(runner.Root, "ui-native.exe"),
        Path.Combine(runner.Root, "ui-native", "target", "release", "ui-native.exe"),
    }.FirstOrDefault(System.IO.File.Exists);

    static Process? window; // one at a time

    static bool Running => window is { HasExited: false };

    [HttpGet] public IActionResult Get() => Ok(new { found = Exe is not null, running = Running });

    public record Request(bool Calm, bool Desktop = false);

    [HttpPost, RequestSizeLimit(100)]
    public async Task<IActionResult> Open([FromBody] Request how)
    {
        if (Exe is not { } exe) return I18n.Conflict("RUST_INTERFACE_NOT_FOUND", "Chưa có giao diện Rust trên máy này.");
        if (Running) return Ok(new { });
        var psi = new ProcessStartInfo(exe) { UseShellExecute = false };
        // the address this request came in on: the window talks to the same server
        psi.Environment["VT_URL"] = $"http://127.0.0.1:{HttpContext.Connection.LocalPort}";
        psi.Environment["VT_FFMPEG"] = await downloader.FfmpegAsync();
        if (how.Calm) psi.Environment["VT_NO_INTRO"] = "1"; // the user asked the system for less motion
        if (how.Desktop) psi.Environment["VT_HOSTED"] = "1"; // the desktop window comes back by itself: open no browser
        var p = window = Process.Start(psi)!;
        // no usable graphics device and the like end it at once: say so, the web interface stays as it is
        await Task.WhenAny(p.WaitForExitAsync(), Task.Delay(2500));
        return p.HasExited ? I18n.Conflict("RUST_INTERFACE_DID_NOT_OPEN", "Giao diện Rust không mở được. Giao diện hiện tại vẫn dùng bình thường.") : Ok(new { });
    }
}
