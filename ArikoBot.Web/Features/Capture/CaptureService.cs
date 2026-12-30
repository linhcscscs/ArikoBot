using System.Collections.Frozen;
using System.Diagnostics;
using System.Globalization;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.Extensions.Options;

/// <summary>
/// Manages the local Rust capture daemon (<c>capture.exe serve</c>) over JSON lines.
/// <list type="bullet">
///   <item>Child process is attached to the Windows Job Object via <see cref="LineWorker.Start"/> (<see cref="Proc.Start"/>).</item>
///   <item>Enforces a safe minimum free disk threshold before starting capture and while recording.</item>
/// </list>
/// </summary>
public sealed class CaptureService : BackgroundService
{
    private static readonly FrozenSet<string> _allowedImageFormats =
        FrozenSet.ToFrozenSet(["png", "jpg", "jpeg", "webp"], StringComparer.OrdinalIgnoreCase);

    private readonly JobRunner _runner;
    private readonly IConfiguration _cfg;
    private readonly IOptions<CaptureOptions> _options;
    private readonly ILogger<CaptureService> _logger;
    private readonly LineWorker _worker;
    private readonly Lock _stateLock = new();

    private bool _recording;
    private string? _recordingDir;
    private bool _autoStoppedForDisk;

    public CaptureService(
        JobRunner runner,
        IConfiguration cfg,
        IOptions<CaptureOptions> options,
        ILogger<CaptureService> logger)
    {
        _runner = runner;
        _cfg = cfg;
        _options = options;
        _logger = logger;
        _worker = new LineWorker(
            () => LineWorker.Start(BuildStartInfo()),
            stopped: CaptureErrors.Stopped.Text,
            desync: CaptureErrors.Stopped.Text,
            stoppedCode: CaptureErrors.Stopped.Code,
            desyncCode: CaptureErrors.Stopped.Code);
    }

    public int CommandTimeoutSeconds => _options.Value.CommandTimeoutSeconds;

    /// <summary>Resolves <c>capture.exe</c> from config, app directory, or local Rust build output.</summary>
    public string? Exe => new[]
    {
        _options.Value.Exe,
        _cfg["VideoTranslator:CaptureExe"],
        Path.Combine(AppContext.BaseDirectory, "capture.exe"),
        Path.Combine(_runner.Root, "capture.exe"),
        Path.Combine(_runner.Root, "rust", "target", "release", "capture.exe"),
        Path.Combine(_runner.Root, "rust", "target", "debug", "capture.exe"),
    }.FirstOrDefault(p => !string.IsNullOrWhiteSpace(p) && File.Exists(p));

    public Task<JsonObject> ListSourcesAsync(CancellationToken ct) =>
        SendCommandAsync(new JsonObject { ["cmd"] = "list" }, ct);

    public async Task<CaptureThumbnailResult> GetThumbnailAsync(string kind, string id, int? maxWidth, CancellationToken ct)
    {
        var target = ParseTargetFromRoute(kind, id);
        var clampedWidth = Math.Clamp(maxWidth ?? 320, 16, 1920);
        var req = new JsonObject
        {
            ["cmd"] = "thumbnail",
            ["target"] = ToTargetJson(target),
            ["maxWidth"] = clampedWidth,
        };

        var data = await SendCommandAsync(req, ct);
        var base64 = data["base64"]?.GetValue<string>();
        if (string.IsNullOrWhiteSpace(base64))
            throw new CaptureException(502, CaptureErrors.ImageCannotBeRead);

        byte[] bytes;
        try
        {
            bytes = Convert.FromBase64String(base64);
        }
        catch (FormatException ex)
        {
            throw new CaptureException(502, CaptureErrors.ImageCannotBeRead, ex);
        }

        var mime = data["mime"]?.GetValue<string>();
        var contentType = mime is "image/png" or "image/jpeg" or "image/webp" ? mime : "image/png";
        return new CaptureThumbnailResult(bytes, contentType);
    }

    public async Task<JsonObject> ScreenshotAsync(CaptureScreenshotRequest request, CancellationToken ct)
    {
        var target = ValidateTarget(request.Target ?? new CaptureTarget("monitor", Index: 0));
        ValidateRegion(request.Region);

        var format = (request.Format ?? "png").Trim().ToLowerInvariant();
        if (!_allowedImageFormats.Contains(format))
            throw new CaptureException(400, CaptureErrors.WrongFileFormat);
        var ext = format == "jpeg" ? "jpg" : format;

        if (request.MaxWidth is <= 0 or > 16384)
            throw new CaptureException(400, CaptureErrors.InvalidOption);

        var outDir = ResolveExportDir(request.ExportDir);
        EnsureDiskSpace(outDir);
        Directory.CreateDirectory(outDir);

        var stem = BuildFileStem(request.Name, "shot");
        var outPath = JobRunner.Free(outDir, $"{stem}.{ext}");

        var payload = new JsonObject
        {
            ["cmd"] = "shot",
            ["target"] = ToTargetJson(target),
            ["cursor"] = request.Cursor,
            ["border"] = request.Border,
            ["format"] = format,
            ["out"] = outPath,
        };
        if (request.Region is { } r) payload["region"] = ToRegionJson(r);
        if (request.MaxWidth is { } mw) payload["maxWidth"] = mw;

        return await SendCommandAsync(payload, ct);
    }

    public async Task<JsonObject> StartRecordingAsync(CaptureStartRequest request, CancellationToken ct)
    {
        var target = ValidateTarget(request.Target ?? new CaptureTarget("monitor", Index: 0));
        ValidateRegion(request.Region);

        if (request.Fps is < 1 or > 120)
            throw new CaptureException(400, CaptureErrors.InvalidOption);

        var outDir = ResolveExportDir(request.ExportDir);
        EnsureDiskSpace(outDir);
        Directory.CreateDirectory(outDir);

        var stem = BuildFileStem(request.Name, "rec");
        var outPath = JobRunner.Free(outDir, $"{stem}.mp4");

        var payload = new JsonObject
        {
            ["cmd"] = "start",
            ["target"] = ToTargetJson(target),
            ["fps"] = request.Fps,
            ["cursor"] = request.Cursor,
            ["border"] = request.Border,
            ["recordCursorLog"] = request.RecordCursorLog,
            ["out"] = outPath,
        };
        if (request.Region is { } r) payload["region"] = ToRegionJson(r);
        if (request.Audio is { } a)
        {
            var audioObj = new JsonObject { ["system"] = a.System };
            if (a.AppPid is { } pid) audioObj["appPid"] = pid;
            if (!string.IsNullOrWhiteSpace(a.Mic)) audioObj["mic"] = a.Mic.Trim();
            payload["audio"] = audioObj;
        }

        var data = await SendCommandAsync(payload, ct);
        lock (_stateLock)
        {
            _recording = true;
            _recordingDir = outDir;
            _autoStoppedForDisk = false;
        }
        return data;
    }

    public Task<JsonObject> PauseRecordingAsync(CancellationToken ct) =>
        SendCommandAsync(new JsonObject { ["cmd"] = "pause" }, ct);

    public Task<JsonObject> ResumeRecordingAsync(CancellationToken ct) =>
        SendCommandAsync(new JsonObject { ["cmd"] = "resume" }, ct);

    public async Task<JsonObject> StopRecordingAsync(CancellationToken ct)
    {
        var data = await SendCommandAsync(new JsonObject { ["cmd"] = "stop" }, ct);
        lock (_stateLock)
        {
            _recording = false;
            _recordingDir = null;
        }
        return data;
    }

    public async Task<JsonObject> StatusAsync(CancellationToken ct)
    {
        if (Exe is null)
        {
            return new JsonObject
            {
                ["state"] = "idle",
                ["missing"] = true,
            };
        }

        var data = await SendCommandAsync(new JsonObject { ["cmd"] = "status" }, ct);
        var state = data["state"]?.GetValue<string>() ?? "idle";
        bool diskStopped;
        lock (_stateLock)
        {
            _recording = state is "recording" or "paused";
            if (!_recording) _recordingDir = null;
            diskStopped = _autoStoppedForDisk;
        }
        if (diskStopped && !_recording)
        {
            data["diskLow"] = true;
            data["warning"] = CaptureErrors.NotEnoughDiskSpace.Text;
        }
        return data;
    }

    protected override async Task ExecuteAsync(CancellationToken stoppingToken)
    {
        var interval = TimeSpan.FromSeconds(Math.Max(0.1, _options.Value.DiskPollSeconds));
        using var timer = new PeriodicTimer(interval);
        try
        {
            while (await timer.WaitForNextTickAsync(stoppingToken))
            {
                string? activeDir;
                lock (_stateLock)
                {
                    activeDir = _recording ? _recordingDir : null;
                }
                if (activeDir is null) continue;

                var free = _runner.FreeSpace(activeDir);
                if (free >= _options.Value.MinFreeDiskBytes) continue;

                _logger.LogWarning(
                    "Capture disk space below threshold ({FreeBytes} < {MinBytes}); stopping recording cleanly.",
                    free,
                    _options.Value.MinFreeDiskBytes);

                await StopForLowDiskAsync(stoppingToken);
            }
        }
        catch (OperationCanceledException) when (stoppingToken.IsCancellationRequested)
        {
            _logger.LogDebug("Capture disk space monitor stopped.");
        }
    }

    private async Task StopForLowDiskAsync(CancellationToken ct)
    {
        try
        {
            await SendCommandAsync(new JsonObject { ["cmd"] = "stop" }, ct);
        }
        catch (Exception ex) when (ex is not OperationCanceledException)
        {
            _logger.LogWarning(ex, "Capture daemon stop on low disk failed; resetting worker.");
            _worker.Stop();
        }
        finally
        {
            lock (_stateLock)
            {
                _recording = false;
                _recordingDir = null;
                _autoStoppedForDisk = true;
            }
        }
    }

    public override void Dispose()
    {
        _worker.Dispose();
        base.Dispose();
    }

    private ProcessStartInfo BuildStartInfo()
    {
        var exe = Exe ?? throw new CaptureException(503, CaptureErrors.MissingEngine());
        var ext = Path.GetExtension(exe);
        ProcessStartInfo psi;
        if (string.Equals(ext, ".cmd", StringComparison.OrdinalIgnoreCase)
            || string.Equals(ext, ".bat", StringComparison.OrdinalIgnoreCase))
        {
            psi = new ProcessStartInfo("cmd.exe");
            psi.ArgumentList.Add("/d");
            psi.ArgumentList.Add("/c");
            psi.ArgumentList.Add(exe);
            psi.ArgumentList.Add("serve");
        }
        else
        {
            psi = new ProcessStartInfo(exe);
            psi.ArgumentList.Add("serve");
        }
        psi.WorkingDirectory = Path.GetDirectoryName(exe) ?? _runner.Root;
        return psi;
    }

    private async Task<JsonObject> SendCommandAsync(JsonObject request, CancellationToken ct)
    {
        JsonObject reply;
        try
        {
            var timeout = TimeSpan.FromSeconds(_options.Value.CommandTimeoutSeconds);
            reply = await _worker.AskJson(request, timeout, ct);
        }
        catch (CaptureException)
        {
            throw;
        }
        catch (TimeoutException ex)
        {
            throw new CaptureException(503, CaptureErrors.TimedOut("capture.exe", _options.Value.CommandTimeoutSeconds), ex);
        }
        catch (IOException ex)
        {
            throw new CaptureException(503, JobRunner.IsDiskFull(ex) ? CaptureErrors.NotEnoughDiskSpace : I18n.From(ex), ex);
        }
        catch (Exception ex) when (ex is InvalidOperationException or System.ComponentModel.Win32Exception)
        {
            throw new CaptureException(503, I18n.From(ex), ex);
        }

        var ok = reply["ok"]?.GetValue<bool>() == true;
        if (!ok)
        {
            var code = reply["code"]?.GetValue<string>() ?? "";
            var message = reply["error"]?.GetValue<string>() ?? "";
            throw MapDaemonError(code, message);
        }

        return reply["data"] as JsonObject ?? new JsonObject();
    }

    private static CaptureException MapDaemonError(string code, string message)
    {
        if (string.Equals(code, "capture_bad_format", StringComparison.OrdinalIgnoreCase))
            return new CaptureException(400, CaptureErrors.WrongFileFormat);
        if (string.Equals(code, "capture_bad_request", StringComparison.OrdinalIgnoreCase))
            return new CaptureException(400, CaptureErrors.InvalidOption);
        if (string.Equals(code, "capture_already_recording", StringComparison.OrdinalIgnoreCase)
            || string.Equals(code, "capture_not_recording", StringComparison.OrdinalIgnoreCase))
            return new CaptureException(409, string.IsNullOrWhiteSpace(message) ? CaptureErrors.GenericError : new I18nText(message));

        var text = string.IsNullOrWhiteSpace(message) ? CaptureErrors.GenericError : new I18nText(message);
        return new CaptureException(400, text);
    }

    private void EnsureDiskSpace(string dir)
    {
        var free = _runner.FreeSpace(dir);
        if (free < _options.Value.MinFreeDiskBytes)
            throw new CaptureException(507, CaptureErrors.NotEnoughDiskSpace);
    }

    private string ResolveExportDir(string? exportDir)
    {
        if (string.IsNullOrWhiteSpace(exportDir))
            return Path.Combine(_runner.ExportRoot, "capture");

        var trimmed = exportDir.Trim();
        if (!LocalPath.ValidExportDir(trimmed))
            throw new CaptureException(400, CaptureErrors.InvalidExportDir);

        if (Path.IsPathFullyQualified(trimmed))
            return Path.GetFullPath(trimmed);

        var combined = Path.GetFullPath(Path.Combine(_runner.ExportRoot, trimmed));
        if (!LocalPath.Under(combined, _runner.ExportRoot))
            throw new CaptureException(400, CaptureErrors.InvalidExportDir);

        return combined;
    }

    private static CaptureTarget ParseTargetFromRoute(string kind, string id)
    {
        var normalizedKind = (kind ?? "").Trim().ToLowerInvariant();
        if (normalizedKind == "monitor")
        {
            if (!int.TryParse(id, NumberStyles.None, CultureInfo.InvariantCulture, out var index) || index < 0)
                throw new CaptureException(400, CaptureErrors.InvalidOption);
            return new CaptureTarget("monitor", Index: index);
        }
        if (normalizedKind == "window")
        {
            if (!ulong.TryParse(id, NumberStyles.None, CultureInfo.InvariantCulture, out var hwnd) || hwnd == 0)
                throw new CaptureException(400, CaptureErrors.InvalidOption);
            return new CaptureTarget("window", Hwnd: hwnd);
        }
        throw new CaptureException(400, CaptureErrors.InvalidOption);
    }

    private static CaptureTarget ValidateTarget(CaptureTarget target)
    {
        var kind = (target.Kind ?? "").Trim().ToLowerInvariant();
        if (kind == "monitor")
        {
            var index = target.Index ?? 0;
            if (index < 0) throw new CaptureException(400, CaptureErrors.InvalidOption);
            return new CaptureTarget("monitor", Index: index);
        }
        if (kind == "window")
        {
            if (target.Hwnd is not > 0) throw new CaptureException(400, CaptureErrors.InvalidOption);
            return new CaptureTarget("window", Hwnd: target.Hwnd);
        }
        throw new CaptureException(400, CaptureErrors.InvalidOption);
    }

    private static void ValidateRegion(CaptureRegion? region)
    {
        if (region is null) return;
        if (region.X < 0 || region.Y < 0 || region.Width <= 0 || region.Height <= 0)
            throw new CaptureException(400, CaptureErrors.InvalidOption);
    }

    private static JsonObject ToTargetJson(CaptureTarget target) =>
        target.Kind == "window"
            ? new JsonObject { ["kind"] = "window", ["hwnd"] = target.Hwnd!.Value }
            : new JsonObject { ["kind"] = "monitor", ["index"] = target.Index ?? 0 };

    private static JsonObject ToRegionJson(CaptureRegion r) => new()
    {
        ["x"] = r.X,
        ["y"] = r.Y,
        ["width"] = r.Width,
        ["height"] = r.Height,
    };

    private static string BuildFileStem(string? name, string prefix)
    {
        if (!string.IsNullOrWhiteSpace(name))
        {
            var cleaned = Regex.Replace(name.Trim(), @"[^\w.\- ]+", "_").Trim(' ', '.');
            if (cleaned.Length > 80) cleaned = cleaned[..80].Trim(' ', '.');
            if (cleaned.Length > 0) return cleaned;
        }
        return $"{prefix}-{DateTime.Now:yyyyMMdd-HHmmss}";
    }
}
