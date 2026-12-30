using System.ComponentModel.DataAnnotations;

public sealed class CaptureOptions
{
    public const string SectionName = "VideoTranslator:Capture";

    public string? Exe { get; set; }

    [Range(1, 102400)]
    public long MinFreeDiskMb { get; set; } = 512;

    [Range(0.1, 300)]
    public double DiskPollSeconds { get; set; } = 2;

    [Range(1, 300)]
    public int CommandTimeoutSeconds { get; set; } = 30;

    public long MinFreeDiskBytes => MinFreeDiskMb * 1024L * 1024L;
}

public sealed record CaptureTarget(string Kind, int? Index = null, ulong? Hwnd = null);

public sealed record CaptureRegion(int X, int Y, int Width, int Height);

public sealed record CaptureAudioOptions(bool System = false, uint? AppPid = null, string? Mic = null);

public sealed record CaptureScreenshotRequest(
    CaptureTarget? Target = null,
    CaptureRegion? Region = null,
    bool Cursor = false,
    bool Border = false,
    string? Format = "png",
    int? MaxWidth = null,
    string? ExportDir = null,
    string? Name = null);

public sealed record CaptureStartRequest(
    CaptureTarget? Target = null,
    CaptureRegion? Region = null,
    int Fps = 30,
    CaptureAudioOptions? Audio = null,
    bool Cursor = true,
    bool Border = false,
    bool RecordCursorLog = false,
    string? ExportDir = null,
    string? Name = null);

public sealed record CaptureThumbnailResult(byte[] Bytes, string ContentType);

public sealed class CaptureException(int statusCode, I18nText errorInfo, Exception? inner = null)
    : Exception(errorInfo.Text, inner)
{
    public int StatusCode { get; } = statusCode;
    public I18nText ErrorInfo { get; } = errorInfo;
}

public static class CaptureErrors
{
    public static I18nText NotEnoughDiskSpace => JobRunner.NoSpace;

    public static I18nText MissingEngine(string name = "capture.exe") =>
        I18n.Of("MISSING_PART", $"Thiếu phần “{name}”: tải ở Hệ thống → Máy & dữ liệu → Thành phần rồi chạy lại.", name);

    public static I18nText InvalidOption => I18n.Of("INVALID_OPTION", "Tuỳ chọn không hợp lệ");

    public static I18nText WrongFileFormat => I18n.Of("WRONG_FILE_FORMAT", "File không đúng định dạng");

    public static I18nText InvalidExportDir => I18n.Of("INVALID_EXPORT_DIR", "export_dir không hợp lệ");

    public static I18nText Stopped => I18n.Of("STOPPED", "Đã dừng.");

    public static I18nText GenericError => I18n.Of("ERROR_2", "Lỗi");

    public static I18nText ImageCannotBeRead => I18n.Of("THE_IMAGE_CANNOT_BE_READ", "Ảnh không đọc được");

    public static I18nText TimedOut(string exe, int seconds)
    {
        var secs = seconds.ToString();
        return I18n.Of("PROGRAM_DID_NOT_ANSWER_AFTER_SECONDS", $"{exe} không trả lời sau {secs} giây", exe, secs);
    }
}
