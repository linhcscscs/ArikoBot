using Microsoft.AspNetCore.Mvc;

[ApiController, Route("api/crawl"), LocalOnly]
public class CrawlController(JobRunner runner, Crawler crawler, PrefStore prefs) : ControllerBase
{
    [HttpPost, RequestSizeLimit(200_000)]
    public IActionResult Start(CrawlRequest r)
    {
        var urls = (r.Urls ?? []).Select(u => u.Trim()).Where(u => u != "").Distinct().ToArray();
        if (urls.Length is 0 or > Crawler.MaxPagesLimit || urls.Any(u => !Crawler.IsWebUrl(u, out _)))
            return I18n.Bad("ENTER_1_LINKS_ONE_HTTP_S", $"Nhập 1–{Crawler.MaxPagesLimit} link, mỗi dòng một link http(s)://", Crawler.MaxPagesLimit.ToString());
        if (r.Ai is { } ai)
        {
            if (!Crawler.Providers.ContainsKey(ai.Provider ?? "")) return I18n.Bad("INVALID_AI_PROVIDER", "Nhà cung cấp AI không hợp lệ");
            if (string.IsNullOrWhiteSpace(ai.Instruction) || ai.Instruction.Length > 10000) return I18n.Bad("ENTER_REQUEST_AI_MAX_10000_CHARACTERS", "Nhập yêu cầu cho AI (tối đa 10000 ký tự)");
            if (!Crawler.IsAiUrl(ai.Url))
                return I18n.Bad("AI_BASE_URL_MUST_HTTPS_LOCALHOST", "Base URL của AI phải là https (hoặc localhost)");
            r = r with { Ai = ai with { Key = prefs.KeyFor(HttpContext, ai.Provider, ai.Url, ai.Key) } };
        }
        var job = runner.StartCrawl(Guid.NewGuid().ToString("N")[..12], r with { Urls = urls }, crawler);
        return Ok(new { job.Id });
    }
}
