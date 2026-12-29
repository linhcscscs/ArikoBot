using Microsoft.AspNetCore.Mvc;

public record ProductLinkRequest(string ProductId, string? Template, string? Url, string? Platform, string? PostId, string? PostLink, string? Sub);
public record LinkPostRequest(string? Platform, string? PostId, string? PostLink);
public record ReportPathRequest(string? Path, string? Network);
public record ReportImportRequest(string? Path, string? Network, ColIdx Map, string? Currency);

[ApiController, Route("api/products"), LocalOnly]
public class ProductsController(JobRunner runner, SocialStore social) : ControllerBase
{
    readonly Products products = new(runner); // holds no state of its own: the lock is static, the data is in store.db

    IActionResult Guard(Func<IActionResult> run)
    {
        try { return run(); }
        catch (KeyNotFoundException e) { return I18n.NotFound(e); }
        catch (InvalidOperationException e) { return I18n.Conflict(I18n.From(e)); }
        catch (Exception e) when (e is ArgumentException or InvalidDataException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
    }

    [HttpGet("")] public IActionResult List() => Guard(() => Ok(products.All()));

    /// <summary>Adds a product, or changes the one with this id.</summary>
    [HttpPost("")] public IActionResult Save(Product p) => Guard(() => Ok(products.Save(p)));

    [HttpDelete("{id}")] public IActionResult Delete(string id) => Guard(() => { products.Delete(id); return NoContent(); });

    /// <summary>Makes the tracking link of a product with a saved template and records it (sub id generated unless given).</summary>
    [HttpPost("link")]
    public IActionResult Link(ProductLinkRequest r) => Guard(() =>
    {
        var t = social.Templates().Find(x => x.Name == r.Template);
        if (t is null) return I18n.Bad("CHOOSE_A_LINK_TEMPLATE", "Chọn mẫu link");
        var p = products.All().Find(x => x.Id == r.ProductId) ?? throw new KeyNotFoundException("Không có sản phẩm này").With("PRODUCTS_NOT_FOUND");
        var url = string.IsNullOrWhiteSpace(r.Url) ? p.Url! : r.Url;
        SocialStore.Affiliate(t.Template, url, "x"); // a bad product link fails before anything is recorded
        var l = products.MakeLink(p.Id!, r.Platform ?? "", r.PostId ?? "", r.PostLink ?? "", t.Name, r.Sub);
        return Ok(new { id = l.Id, sub = l.Sub, link = SocialStore.Affiliate(t.Template, url, l.Sub), disclosure = t.Disclosure });
    });

    [HttpGet("links")] public IActionResult Links() => Guard(() => Ok(products.Links()));

    /// <summary>The post a link went into, known once the post exists.</summary>
    [HttpPut("links/{id}")] public IActionResult SetPost(string id, LinkPostRequest r) => Guard(() => Ok(products.SetPost(id, r.Platform, r.PostId, r.PostLink)));

    [HttpDelete("links/{id}")] public IActionResult DeleteLink(string id) => Guard(() => { products.DeleteLink(id); return NoContent(); });

    /// <summary>Header names, five sample rows and the guessed (or remembered) column of each figure.</summary>
    [HttpPost("report/preview")] public IActionResult Preview(ReportPathRequest r) => Guard(() => Ok(products.Preview(r.Path, r.Network)));

    [HttpPost("report/import")] public IActionResult Import(ReportImportRequest r) => Guard(() => Ok(products.Import(r.Path, r.Network, r.Map, r.Currency)));

    [HttpGet("report")] public IActionResult Report(string? from, string? to) => Guard(() => Ok(products.Report(from, to)));

    [HttpGet("report/networks")] public IActionResult Networks() => Guard(() => Ok(products.Networks()));

    // a "/" in the name comes as %2F, the one escape ASP.NET leaves in a route value
    [HttpDelete("report/{network}")] public IActionResult ClearReport(string network) => Guard(() => { products.ClearReport(network.Replace("%2F", "/", StringComparison.OrdinalIgnoreCase)); return NoContent(); });
}
