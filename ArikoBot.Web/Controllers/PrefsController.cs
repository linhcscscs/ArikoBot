using Microsoft.AspNetCore.Mvc;

/// <summary>
/// The interface's choices, so they are there after a restart and the same in the desktop window and the browser.
/// Only this machine may read it; no other web page can (no CORS, loopback host only).
/// </summary>
[ApiController, LocalOnly, Route("api/prefs")]
public class PrefsController(PrefStore prefs) : ControllerBase
{
    [HttpGet]
    public IActionResult Get()
    {
        try { return Ok(prefs.Masked()); }
        catch (IOException e) { return I18n.Reply(500, I18n.From(e)); } // held by another program: the page keeps its own copy and sends nothing yet
    }

    /// <summary>The page showed the notice of a damaged store (GET's "notice"): it is not sent again.</summary>
    [HttpDelete("notice")]
    public IActionResult Shown()
    {
        try { prefs.Shown(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return I18n.Reply(500, I18n.From(e)); }
        return NoContent();
    }

    [HttpPut, RequestSizeLimit(4_000_000)]
    public IActionResult Put([FromBody] Prefs change)
    {
        try
        {
            // the rest of the change is saved: the page must not send it again, only learn that the new key was not kept
            if (!prefs.Merge(change)) return I18n.Bad("AT_MOST_KEYS", $"Tối đa {PrefStore.MaxKeys} key API", PrefStore.MaxKeys.ToString());
        }
        catch (IOException e) { return I18n.Reply(500, I18n.From(e)); } // the store could not be read: nothing was overwritten
        return NoContent();
    }

    public record TestRequest(string Account);

    /// <summary>One tiny question through the server's own AI call, with the account's saved key. Answer {result, status}:
    /// result ok | wrong_key | no_quota | unreachable | failed | address | missing; status the provider's HTTP status or 0.</summary>
    [HttpPost("test"), RequestSizeLimit(2_000)]
    public async Task<IActionResult> Test([FromBody] TestRequest r, CancellationToken ct)
    {
        if (prefs.Account(r.Account ?? "") is not { Refine: { } provider } a || !Crawler.Providers.ContainsKey(provider)) return Ok(new { result = "missing", status = 0 });
        if (!Crawler.IsAiUrl(a.Rurl)) return Ok(new { result = "address", status = 0 });
        using var time = CancellationTokenSource.CreateLinkedTokenSource(ct);
        time.CancelAfter(TimeSpan.FromSeconds(30));
        try
        {
            await Crawler.ChatUsage(new(provider, a.Rmodel, a.Rurl, prefs.KeyFor(HttpContext, provider, a.Rurl, null, a.Id), ""), "Reply with the word OK.", 16, time.Token);
            return Ok(new { result = "ok", status = 0 });
        }
        catch (Exception e) when (!ct.IsCancellationRequested)
        {
            // a coded result and the status number only: the provider's own words could repeat the key
            var said = I18n.From(e);
            var status = said is { Code: "SERVER_RETURNED" or "SERVER_RETURNED_3", Args: [var code, ..] } && int.TryParse(code, out var n) ? n : 0;
            var result = status switch { 401 or 403 => "wrong_key", 402 or 429 => "no_quota", 0 when said.Code is null => "unreachable", _ => "failed" };
            return Ok(new { result, status });
        }
    }
}
