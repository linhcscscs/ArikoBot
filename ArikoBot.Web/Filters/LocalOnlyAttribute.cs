using System.Collections.Frozen;
using Microsoft.AspNetCore.Mvc.Filters;

/// <summary>Only the person at this machine may use the social accounts: loopback address AND loopback host name (DNS rebinding),
/// and not a request a tunnel or proxy on this machine passed on.</summary>
public sealed class LocalOnlyAttribute : ActionFilterAttribute
{
    // what tunnels and reverse proxies add to a request they pass on (cloudflared, ngrok, Tailscale, Caddy, Apache, a configured nginx);
    // a browser, the app's own window and the pipeline never send them
    private static readonly FrozenSet<string> _passedOn = FrozenSet.ToFrozenSet(["X-Forwarded-For", "X-Forwarded-Host", "X-Forwarded-Proto", "Forwarded", "Via", "X-Real-IP", "CF-Connecting-IP", "CF-Ray", "True-Client-IP", "X-Original-Host"], StringComparer.OrdinalIgnoreCase);

    /// <summary>The request came through a tunnel or proxy. Such a program connects from loopback and may rewrite Host to 127.0.0.1:
    /// whoever sent the request is not at this machine, whatever its address and Host say.</summary>
    public static bool Passed(HttpRequest r) => r.Headers.Keys.Any(_passedOn.Contains);

    /// <summary>From the person at this machine: loopback address, loopback host name, not passed on.</summary>
    public static bool Here(HttpContext c) => c.Connection.RemoteIpAddress is { } ip && System.Net.IPAddress.IsLoopback(ip)
        && c.Request.Host.Host is "127.0.0.1" or "localhost" or "[::1]" && !Passed(c.Request);

    public override void OnActionExecuting(ActionExecutingContext c)
    {
        if (!Here(c.HttpContext))
            c.Result = I18n.Forbidden("ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED", "Chỉ dùng được trên chính máy chạy ứng dụng (mở bằng http://127.0.0.1).");
    }
}
