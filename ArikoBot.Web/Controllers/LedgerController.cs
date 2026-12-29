using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

public record BioHtml(string? Html);

/// <summary>The income/expense book. JSON bodies only, so no other web page can write to it.</summary>
[ApiController, Route("api/ledger"), LocalOnly]
public class LedgerController(JobRunner runner) : ControllerBase
{
    readonly Ledger ledger = new(runner); // no state of its own: the lock is static, the data is in store.db

    IActionResult Guard(Func<IActionResult> run)
    {
        try { return run(); }
        catch (KeyNotFoundException e) { return I18n.NotFound(e); }
        catch (InvalidOperationException e) { return I18n.Conflict(I18n.From(e)); } // RECORD_CHANGED_ELSEWHERE (Stamp)
        catch (Exception e) when (e is ArgumentException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
    }

    [HttpGet("")] public IActionResult List() => Guard(() => Ok(ledger.AllStamped()));

    /// <summary>Adds an entry (empty id) or changes the one with this id. Amount is a decimal string such as "1234567.5".</summary>
    [HttpPost("")] public IActionResult Save(LedgerEntry e) => Guard(() => Ok(ledger.Save(e)));

    [HttpDelete("{id}")] public IActionResult Delete(string id) => Guard(() => { ledger.Delete(id); return NoContent(); });

    /// <summary>Adds many entries at once (a CSV read by the page); one bad line refuses all of them.</summary>
    [HttpPost("import")] public IActionResult Import(List<LedgerEntry> list) => Guard(() => Ok(new { added = ledger.Import(list) }));
}

/// <summary>The link-in-bio page: its definition (so it can be edited later) and saving the finished page into the export folder.</summary>
[ApiController, Route("api/bio"), LocalOnly]
public class BioController(JobRunner runner) : ControllerBase
{
    readonly BioStore bio = new(runner);

    IActionResult Guard(Func<IActionResult> run)
    {
        try { return run(); }
        catch (Exception e) when (e is ArgumentException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
    }

    /// <summary>The saved definition as it was sent, or null.</summary>
    [HttpGet("")] public IActionResult Get() => Guard(() => Content(bio.Get() ?? "null", "application/json"));

    [HttpPut("")] public IActionResult Put(JsonElement def) => Guard(() => { bio.Put(def); return NoContent(); });

    /// <summary>Writes the finished index.html to exports/bio/index.html.</summary>
    [HttpPost("save")] public IActionResult Save(BioHtml r) => Guard(() => Ok(new { path = bio.SaveHtml(r.Html) }));
}
