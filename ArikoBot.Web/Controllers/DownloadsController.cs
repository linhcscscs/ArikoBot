using Microsoft.AspNetCore.Mvc;

/// <summary>
/// "Tải video": links (or the share text of a video app) in, one download job per link out, kept without translating.
/// This machine only: it fetches what it is given and hands back full paths.
/// </summary>
[ApiController, Route("api/downloads"), LocalOnly]
public class DownloadsController(JobRunner runner, Downloader downloader, SetupService setup, PrefStore prefs) : ControllerBase
{
    public record TextRequest(string? Text, string[]? Urls);
    public record CookiesRequest(string? Path);

    static string All(TextRequest r) => string.Join('\n', [r.Text ?? "", .. r.Urls ?? []]);

    /// <summary>The links found in the text, or the coded reason there are none / too many.</summary>
    static (List<string> Links, IActionResult? Bad) Read(TextRequest r)
    {
        var links = DownloadLinks.Find(All(r));
        if (links.Count == 0) return (links, I18n.Bad("NO_LINK_FOUND_IN_TEXT", "Không thấy link http(s):// nào trong nội dung đã dán"));
        if (links.Count > DownloadLinks.Max) return (links, I18n.Bad("AT_MOST_LINKS_AT_ONCE", $"Tối đa {DownloadLinks.Max} link mỗi lần", DownloadLinks.Max.ToString()));
        return (links, null);
    }

    [HttpPost("links"), RequestSizeLimit(200_000)]
    public IActionResult Links(TextRequest r)
    {
        var (links, bad) = Read(r);
        return bad ?? Ok(new { links });
    }

    /// <summary>Looks at every link without downloading: what site, title, length, playlist or not; a product page lists the videos it names.</summary>
    [HttpPost("probe"), RequestSizeLimit(200_000)]
    public async Task<IActionResult> Probe(TextRequest r, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var (links, bad) = Read(r);
        if (bad is not null) return bad;
        using var slots = new SemaphoreSlim(3);
        var items = await Task.WhenAll(links.Select(async link =>
        {
            await slots.WaitAsync(ct);
            try { return (await downloader.ProbeAsync(new Uri(link), ct)).Select(Row).ToArray(); }
            catch (Exception e) when (!ct.IsCancellationRequested) { var err = I18n.From(e); return new object[] { new { link, url = link, error = err.Text, errorCode = err.Code, errorArgs = err.Args } }; }
            finally { slots.Release(); }
        }));
        return Ok(new { items = items.SelectMany(x => x) });
    }

    static object Row(ProbeItem p) => new { link = p.Link, url = p.Url, page = p.Page, site = p.Site, title = p.Title, duration = p.Duration, thumbnail = p.Thumbnail, playlist = p.Playlist, via = p.Via };

    /// <summary>One job per link: each has its own status, cancel (DELETE /api/jobs/ID) and place in the history.</summary>
    [HttpPost, RequestSizeLimit(200_000)]
    public IActionResult Start(TextRequest r)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var (links, bad) = Read(r);
        if (bad is not null) return bad;
        // all or none: a paste half started would leave the user guessing which links went
        if (links.Count > runner.DownloadRoom)
            return I18n.TooMany("DOWNLOAD_QUEUE_FULL", $"Đã có {runner.DownloadLimit} lượt tải đang chờ hoặc đang chạy, thử lại sau", runner.DownloadLimit.ToString());
        try { return Ok(new { ids = links.Select(l => runner.StartDownload(Guid.NewGuid().ToString("N")[..12], new Uri(l)).Id).ToList() }); }
        catch (Exception e) when (I18n.From(e).Code == "DOWNLOAD_QUEUE_FULL") { return I18n.TooMany(e); } // filled by a channel meanwhile
    }

    [HttpGet]
    public IActionResult List() => Ok(runner.Downloads());

    /// <summary>The cookies.txt yt-dlp gets for sites that want a login; the app keeps only its path.</summary>
    [HttpGet("cookies")]
    public IActionResult Cookies() => Ok(new { path = prefs.Values().GetValueOrDefault(Downloader.CookiesPref) ?? "" });

    [HttpPut("cookies")]
    public IActionResult SetCookies(CookiesRequest r)
    {
        var path = (r.Path ?? "").Trim().Trim('"');
        if (path != "" && Downloader.CheckCookies(path) is { } bad) return I18n.Bad(bad);
        prefs.Merge(new(new() { [Downloader.CookiesPref] = path == "" ? "" : System.IO.Path.GetFullPath(path) }, null));
        return NoContent();
    }
}
