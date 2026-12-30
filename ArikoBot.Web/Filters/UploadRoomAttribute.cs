using Microsoft.AspNetCore.Mvc.Filters;

/// <summary>
/// An upload is on disk three times at its peak: ASP.NET's copy of the form (in TEMP), the job folder's .raw and our clean copy beside
/// it (JobRunner.TakeUpload). One whose announced length cannot fit is refused before its body is read, as a direct download is (Downloader).
/// </summary>
public sealed class UploadRoomAttribute : Attribute, IResourceFilter
{
    public void OnResourceExecuting(ResourceExecutingContext c)
    {
        if (c.HttpContext.Request.ContentLength is not long length) return;
        var runner = c.HttpContext.RequestServices.GetRequiredService<JobRunner>();
        var temp = Environment.GetEnvironmentVariable("ASPNETCORE_TEMP") is { Length: > 0 } t ? t : Path.GetTempPath();
        var together = string.Equals(Path.GetPathRoot(Path.GetFullPath(temp)), Path.GetPathRoot(Path.GetFullPath(runner.DataDir)), StringComparison.OrdinalIgnoreCase);
        if (together ? runner.FreeSpace(runner.DataDir) < 3 * length : runner.FreeSpace(runner.DataDir) < 2 * length || runner.FreeSpace(temp) < length)
            c.Result = I18n.Reply(507, JobRunner.NoSpace);
    }

    public void OnResourceExecuted(ResourceExecutedContext c) { }
}
