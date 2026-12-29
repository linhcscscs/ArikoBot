using System.Net;
using System.Net.NetworkInformation;
using System.Text.RegularExpressions;

/// <summary>
/// The app has no login, so a web page in the user's browser must not be able to drive it: a change sent by another
/// site is refused (a form upload needs no CORS permission), and so is a request from this machine under a foreign
/// host name (DNS rebinding). Programs that send no Origin header are not browsers and pass, unless a Referer names another
/// site (a browser too old to send Origin on a form post).
/// Opened to the network (--urls), the same trick works from another device: a page of the internet whose name resolves to this
/// machine's LAN address. So a request from elsewhere must name us by an address, by this machine's name or by a name the owner listed.
/// A GET can do things too (/api/pick opens a dialog, others start Python), so the API is closed to requests a browser
/// marks as coming from another site, e.g. an &lt;img&gt; there. Google's redirect and webhooks carry their own secret.
/// </summary>
public static class SameOrigin
{
    static readonly string[] OpenToOtherSites = ["/api/social/youtube/callback", "/api/hooks/"];

    public static bool Allowed(string method, string host, string hostName, string? origin, bool fromThisMachine, string? fetchSite = null, string path = "", string? referer = null)
    {
        if (fromThisMachine && hostName is not ("127.0.0.1" or "localhost" or "[::1]")) return false;
        // same-site = another port of this host (a page on localhost:3000), no better than another site
        if (fetchSite is "cross-site" or "same-site" && path.StartsWith("/api/", StringComparison.OrdinalIgnoreCase)
            && !OpenToOtherSites.Any(p => path.StartsWith(p, StringComparison.OrdinalIgnoreCase))) return false;
        if (HttpMethods.IsGet(method) || HttpMethods.IsHead(method)) return true;
        if (string.IsNullOrEmpty(origin)) return string.IsNullOrEmpty(referer) || Same(referer, host);
        return Same(origin, host);
    }

    /// <summary>
    /// The Host of a request from another device. An IP address written out cannot be made to point elsewhere by anybody's DNS, so any
    /// is taken (also the one a router forwards from); a name must be localhost or one of <paramref name="names"/>: this machine's, or the owner's own.
    /// </summary>
    public static bool OwnHost(string hostName, IReadOnlyCollection<string> names)
    {
        if (hostName.StartsWith('[')) return hostName.EndsWith(']') && IPAddress.TryParse(hostName[1..^1], out var six) && six.AddressFamily == System.Net.Sockets.AddressFamily.InterNetworkV6;
        if (Regex.IsMatch(hostName, @"^\d{1,3}(\.\d{1,3}){3}$")) return IPAddress.TryParse(hostName, out _);
        var name = hostName.EndsWith('.') ? hostName[..^1] : hostName; // "pc." is the same name, fully written
        return name.Equals("localhost", StringComparison.OrdinalIgnoreCase) || names.Contains(name, StringComparer.OrdinalIgnoreCase);
    }

    /// <summary>
    /// What this machine is called on its networks: its name alone, with .local (mDNS), with Windows' own DNS suffix and with the suffix of each
    /// connection (what a home router's DNS serves, "pc.lan"); and the names of VideoTranslator:AllowedHosts (separated by , ; or space), for an
    /// owner who reaches the app under a name of their own. Read again every half minute: a laptop changes networks.
    /// </summary>
    static IReadOnlyCollection<string> Names(IConfiguration cfg)
    {
        var (at, known) = names;
        if (DateTime.UtcNow - at < TimeSpan.FromSeconds(30)) return known;
        var all = new HashSet<string>((cfg["VideoTranslator:AllowedHosts"] ?? "").Split([',', ';', ' '], StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries), StringComparer.OrdinalIgnoreCase);
        var suffixes = new List<string> { "local" };
        try
        {
            suffixes.Add(IPGlobalProperties.GetIPGlobalProperties().DomainName);
            suffixes.AddRange(NetworkInterface.GetAllNetworkInterfaces().Where(n => n.OperationalStatus == OperationalStatus.Up).Select(n => n.GetIPProperties().DnsSuffix));
        }
        catch (NetworkInformationException) { /* the plain name and .local still work */ }
        var own = new List<string> { Environment.MachineName };
        try { own.Add(Dns.GetHostName()); } catch (System.Net.Sockets.SocketException) { }
        foreach (var full in own.Where(n => n.Length > 0))
        {
            var label = full.Split('.')[0];
            all.Add(full); all.Add(label);
            foreach (var s in suffixes.Where(s => !string.IsNullOrWhiteSpace(s))) all.Add(label + "." + s.Trim('.'));
        }
        names = (DateTime.UtcNow, all);
        return all;
    }
    static (DateTime At, IReadOnlyCollection<string> Known) names = (default, []);

    static bool Same(string address, string host) =>
        Uri.TryCreate(address, UriKind.Absolute, out var from) && from.Authority.Equals(host, StringComparison.OrdinalIgnoreCase);

    public static void UseSameOrigin(this IApplicationBuilder app) => app.Use((c, next) =>
    {
        var cfg = c.RequestServices.GetRequiredService<IConfiguration>();
        // a result file is the type it is sent as, never one the browser guesses from its content.
        c.Response.Headers.XContentTypeOptions = "nosniff";
        var ip = c.Connection.RemoteIpAddress;
        // no other site may show the app in a frame and trick a click onto Delete or Post (clickjacking)
        c.Response.Headers.XFrameOptions = "DENY";
        c.Response.Headers.ContentSecurityPolicy = "frame-ancestors 'none'";
        var here = ip is null || IPAddress.IsLoopback(ip);
        if (!here && !OwnHost(c.Request.Host.Host, Names(cfg)))
        {
            // said in words: the owner who opens the app under a name of their own must learn which setting takes it
            c.Response.StatusCode = StatusCodes.Status403Forbidden;
            c.Response.Headers["X-I18n-Code"] = "HOST_NAME_NOT_THIS_MACHINE";
            c.Response.ContentType = "text/plain; charset=utf-8";
            return c.Response.WriteAsync("Tên máy chủ trong địa chỉ không phải của máy này. Mở bằng địa chỉ IP hoặc tên máy, hoặc thêm tên vào VideoTranslator:AllowedHosts trong settings.user.json.");
        }
        if (Allowed(c.Request.Method, c.Request.Host.Value ?? "", c.Request.Host.Host, c.Request.Headers.Origin, here,
            c.Request.Headers["Sec-Fetch-Site"], c.Request.Path.Value ?? "", c.Request.Headers.Referer)) return next(c);
        c.Response.StatusCode = StatusCodes.Status403Forbidden;
        return Task.CompletedTask;
    });
}
