using Microsoft.AspNetCore.Mvc.Filters;

/// <summary>
/// A file of the posting list held by another program (a sync tool, a backup, an editor) for longer than SafeFile tries: the request answers
/// 503 with the app's sentence instead of an empty 500. Nothing was stored (one write for all, SocialStore), so the same request sent again works.
/// </summary>
public sealed class HeldFileAttribute : ExceptionFilterAttribute
{
    public override void OnException(ExceptionContext c)
    {
        if (c.Exception is not (IOException or UnauthorizedAccessException)) return;
        c.Result = I18n.Reply(503, "FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau");
        c.ExceptionHandled = true;
    }
}
