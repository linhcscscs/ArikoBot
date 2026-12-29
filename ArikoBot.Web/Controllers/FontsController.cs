using Microsoft.AspNetCore.Mvc;

/// <summary>The subtitle style card's fonts: the machine's families and the user's own in data/fonts/. Listing is open on
/// the LAN like /api/config (a font's name leaks nothing the machine does not already show); writing needs the owner at
/// this machine. The stored files are served back so the live preview can load them as @font-face. A job never sees a
/// path from a request: JobRunner passes its own data/fonts/ to the pipeline when it holds a font.</summary>
[ApiController, Route("api/fonts")]
public class FontsController(FontStore store) : ControllerBase
{
    // where the folder sits on the owner's disk is told to this machine only, as the folders of /api/config are
    bool Here => HttpContext.Connection.RemoteIpAddress is { } ip && System.Net.IPAddress.IsLoopback(ip) && !LocalOnlyAttribute.Passed(Request);

    // the spec's query is ?refresh=1; ASP.NET binds "1" to a bool parameter with a 400 (probe: logs/v/m1-font-store.md F3) — read it plain
    [HttpGet]
    public IActionResult Get([FromQuery] string? refresh) => Ok(new { fonts = store.List(refresh is "1" or "true" or "True" or "TRUE"), customDir = Here ? store.Dir : "" });

    /// <summary>Imports 1–10 uploaded font files ({ added, skipped, fonts }). Refused whole: one bad file writes nothing.</summary>
    [HttpPost, LocalOnly, RequestSizeLimit(30_000_000)]
    public async Task<IActionResult> Upload([FromForm(Name = "files")] List<IFormFile> files)
    {
        var (no, added, skipped) = await store.Import([.. files]);
        if (no is { } bad) return I18n.Bad(bad);
        return Ok(new { added, skipped, fonts = store.List(true) });
    }

    [HttpDelete("{file}"), LocalOnly]
    public IActionResult Remove(string file) => store.Delete(file) is { } no ? no : NoContent();

    /// <summary>An imported font's bytes, for the preview's @font-face.</summary>
    [HttpGet("file/{file}")]
    public IActionResult Serve(string file)
    {
        if (store.ServePath(file) is not { } path) return I18n.NotFound("FONT_NOT_IMPORTED", "Không có file font nhập nào như vậy");
        Response.Headers["Cache-Control"] = "public, max-age=3600";
        return PhysicalFile(path, FontStore.ContentType(file));
    }

    /// <summary>Reveals data/fonts/ in Explorer. The path never comes from the request.</summary>
    [HttpPost("open-folder"), LocalOnly]
    public IActionResult OpenFolder()
    {
        if (!OperatingSystem.IsWindows()) return I18n.Bad("FONT_FOLDER_ONLY_WINDOWS", "Chỉ mở được thư mục font trên Windows");
        try { store.OpenFolder(); }   // a data/fonts blocked by a same-named file throws IOException/UAC here: 4xx, never a 500 (V review F8)
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
        return NoContent();   // spec §4.2: 204, no body
    }
}
