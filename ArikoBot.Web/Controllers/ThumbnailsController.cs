using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;

/// <summary>The cover picture of a finished job, made in the browser (ThumbnailPage.jsx) and kept beside the job's results as out/thumbnail.png|jpg.</summary>
[ApiController, LocalOnly]
public class ThumbnailsController(JobRunner runner) : ControllerBase
{
    const int MaxBytes = 8_000_000;
    const ulong MaxPixels = 4096UL * 4096;
    // one save at a time: a PNG and a JPEG saved at once each deleted the other's cover, and the job was left with none
    static readonly SemaphoreSlim Saving = new(1, 1);

    string? Stored(string id) => new[] { "thumbnail.png", "thumbnail.jpg" }.FirstOrDefault(n => System.IO.File.Exists(Path.Combine(runner.DataDir, id, "out", n)));

    [HttpGet("/api/jobs/{id}/thumbnail")]
    public IActionResult Get(string id)
    {
        if (!Regex.IsMatch(id, "^[0-9a-f]{12}$") || !runner.Jobs.ContainsKey(id) || Stored(id) is not { } name) return NotFound();
        return PhysicalFile(Path.Combine(runner.DataDir, id, "out", name), name.EndsWith(".png") ? "image/png" : "image/jpeg");
    }

    [HttpPost("/api/jobs/{id}/thumbnail"), RequestSizeLimit(MaxBytes + 100_000)]
    public async Task<IActionResult> Save(string id, [FromForm] IFormFile file)
    {
        if (!Regex.IsMatch(id, "^[0-9a-f]{12}$") || !runner.Jobs.TryGetValue(id, out var j) || j.Status != "done")
            return I18n.NotFound("THUMBNAIL_JOB_NOT_FOUND", "Không tìm thấy job đã xong để lưu ảnh bìa");
        if (file is null || file.Length is 0 or > MaxBytes) return I18n.Bad("THUMBNAIL_MUST_PNG_JPG_IMAGE", "Ảnh bìa phải là ảnh PNG hoặc JPG (tối đa 8 MB)");
        using var buf = new MemoryStream((int)file.Length);
        await file.CopyToAsync(buf);
        var ext = VtCore.ImageFormat(buf.GetBuffer().AsSpan(0, (int)buf.Length), MaxPixels) is var fmt and ("png" or "jpg") ? fmt : null; // by content, never by the name the client sent
        if (ext is null) return I18n.Bad("THUMBNAIL_MUST_PNG_JPG_IMAGE", "Ảnh bìa phải là ảnh PNG hoặc JPG (tối đa 8 MB)");
        var dir = Path.Combine(runner.DataDir, id, "out");
        Directory.CreateDirectory(dir);
        var name = "thumbnail." + ext;
        // the new picture is complete on disk before the old one goes: a failure in between keeps the old cover
        var tmp = Path.Combine(dir, $"{name}.{Guid.NewGuid():N}.tmp");
        await Saving.WaitAsync();
        try
        {
            try
            {
                await System.IO.File.WriteAllBytesAsync(tmp, buf.ToArray());
                System.IO.File.Move(tmp, Path.Combine(dir, name), true);
            }
            finally { System.IO.File.Delete(tmp); } // nothing to delete after the move
            System.IO.File.Delete(Path.Combine(dir, ext == "png" ? "thumbnail.jpg" : "thumbnail.png")); // the cover of the other type, if any
            j.Files["thumbnail"] = name; // the job's file list (and its download link) now has it
            Remember(id, name);
        }
        finally { Saving.Release(); }
        return Ok(new { name, url = $"/api/jobs/{id}/files/{name}", path = Path.GetFullPath(Path.Combine(dir, name)) });
    }

    /// <summary>job.json is the history on disk; add the file to its list so it is still listed after a restart (JobRunner reads Files as a plain dictionary).</summary>
    void Remember(string id, string name)
    {
        var f = Path.Combine(runner.DataDir, id, "job.json");
        try
        {
            if (JsonNode.Parse(System.IO.File.ReadAllText(f)) is not JsonObject o) return;
            if (o["Files"] is not JsonObject files) o["Files"] = files = new JsonObject();
            files["thumbnail"] = name;
            SafeFile.Write(f, o.ToJsonString());
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException) { } // the picture is saved; only the list after a restart is missing
    }
}
