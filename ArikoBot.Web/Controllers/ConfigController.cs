using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.AspNetCore.Mvc;

/// <summary>The folders chosen in the installer, changeable afterwards. Applied at once and kept in settings.user.json.</summary>
[ApiController, Route("api/config")]
public class ConfigController(JobRunner runner, IConfiguration cfg) : ControllerBase
{
    public record Folders(string? ExportRoot, string? ImportRoot, bool AutoExport);

    string Store => cfg["VideoTranslator:SettingsFile"] ?? Path.Combine(AppContext.BaseDirectory, "settings.user.json");

    /// <summary>Where the folders are on the owner's disk (user name, drive layout) is told to this machine only; the keys stay, empty, for the page.</summary>
    [HttpGet]
    public IActionResult Get() => Ok(new { exportRoot = Here ? runner.ExportRoot : "", importRoot = Here ? runner.ImportRoot : "", dataDir = Here ? runner.DataDir : "", autoExport = runner.AutoExport, language = cfg["VideoTranslator:Language"], schema = Migrate.Schema, schemaBackup = Migrate.Backup });

    bool Here => HttpContext.Connection.RemoteIpAddress is { } ip && System.Net.IPAddress.IsLoopback(ip) && !LocalOnlyAttribute.Passed(Request);

    static bool Bad(string dir) => !LocalPath.Ok(dir) || dir.Split('\\', '/').Contains("..");

    [HttpPut, LocalOnly, RequestSizeLimit(4_000)]
    public IActionResult Put(Folders f)
    {
        var export = (f.ExportRoot ?? "").Trim();
        var import = (f.ImportRoot ?? "").Trim();
        if (export != "" && Bad(export) || import != "" && Bad(import)) return I18n.Bad("FULL_PATH_MACHINE_REQUIRED_NO_UNC", "Cần đường dẫn đầy đủ trên máy này (không UNC, không ..)");
        try
        {
            foreach (var d in new[] { export, import }.Where(d => d != "")) Directory.CreateDirectory(d);
            var root = System.IO.File.Exists(Store) ? JsonNode.Parse(System.IO.File.ReadAllText(Store))!.AsObject() : [];
            if (root["VideoTranslator"] is not JsonObject section) root["VideoTranslator"] = section = [];
            void Set(string key, string? value) // empty = back to the default
            {
                if (value is null) section.Remove(key); else section[key] = value;
                cfg["VideoTranslator:" + key] = value;
            }
            Set("ExportRoot", export == "" ? null : Path.GetFullPath(export));
            Set("ImportRoot", import == "" ? null : Path.GetFullPath(import));
            Set("AutoExport", f.AutoExport ? "true" : null);
            SafeFile.Write(Store, root.ToJsonString(new JsonSerializerOptions { WriteIndented = true }));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException or InvalidOperationException)
        {
            return I18n.Bad("COULD_NOT_SAVE", "Không lưu được: " + e.Message, e.Message);
        }
        return Get();
    }
}
