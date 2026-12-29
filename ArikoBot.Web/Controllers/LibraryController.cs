using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;

namespace VideoTranslator.Controllers;

/// <summary>
/// Voice library: browse the public Piper voice catalog (rhasspy/piper-voices on Hugging Face), listen to samples, download into
/// models/voices and manage what is installed (rename, label, delete, add your own .onnx). Voices run fully offline once downloaded.
/// Only files listed in the catalog are ever fetched; nothing user-supplied goes into a URL.
/// </summary>
[ApiController, Route("api/library")]
public class LibraryController(JobRunner runner, IConfiguration cfg) : ControllerBase
{
    const string PiperVoices = "https://huggingface.co/rhasspy/piper-voices/resolve/main/";
    string Base => cfg["VideoTranslator:Library:BaseUrl"] is { Length: > 0 } b ? b.TrimEnd('/') + "/" : PiperVoices; // a local fake in tests
    static readonly HttpClient Http = new() { Timeout = TimeSpan.FromMinutes(30) };
    static readonly Regex Name = new(@"^[A-Za-z0-9][\w.\-]{0,80}$");
    static readonly SemaphoreSlim CatLock = new(1, 1);
    static JsonElement? cat; static DateTime catAt;
    public record Dl(string Status, int Pct, string? Error,
        [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? ErrorCode = null,
        [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string[]? ErrorArgs = null);
    static readonly ConcurrentDictionary<string, Dl> Downloads = new();

    string Dir => Path.Combine(runner.Root, "models", "voices");
    string CatFile => Path.Combine(runner.Root, "models", "piper-voices.json");

    async Task<JsonElement> Catalog()
    {
        await CatLock.WaitAsync();
        try
        {
            if (cat is { } c && DateTime.UtcNow - catAt < TimeSpan.FromHours(12)) return c;
            try
            {
                var json = await Http.GetStringAsync(Base + "voices.json");
                // read before it is kept: a captive portal's page (200, HTML) written over the copy left no catalog until the network was right
                var got = JsonDocument.Parse(json).RootElement.Clone();
                if (got.ValueKind != JsonValueKind.Object || !got.EnumerateObject().Any() || got.EnumerateObject().Any(v => v.Value.ValueKind != JsonValueKind.Object || !v.Value.TryGetProperty("files", out _)))
                    throw new InvalidDataException("not a voice catalog");
                Directory.CreateDirectory(Path.GetDirectoryName(CatFile)!);
                SafeFile.Write(CatFile, json);
                cat = got; catAt = DateTime.UtcNow;
                return got;
            }
            catch when (System.IO.File.Exists(CatFile)) { } // offline: use the last copy
            cat = JsonDocument.Parse(await System.IO.File.ReadAllTextAsync(CatFile)).RootElement.Clone(); catAt = DateTime.UtcNow;
            return cat.Value;
        }
        finally { CatLock.Release(); }
    }

    bool Installed(string key) => System.IO.File.Exists(Path.Combine(Dir, key + ".onnx"));

    [HttpGet("catalog")]
    public async Task<IActionResult> GetCatalog()
    {
        try
        {
            var c = await Catalog();
            var list = c.EnumerateObject().Select(p => p.Value).Select(v =>
            {
                var lang = v.GetProperty("language");
                long size = v.GetProperty("files").EnumerateObject().Where(f => f.Name.EndsWith(".onnx")).Select(f => f.Value.GetProperty("size_bytes").GetInt64()).FirstOrDefault();
                var key = v.GetProperty("key").GetString()!;
                return new
                {
                    key, name = v.GetProperty("name").GetString(), lang = lang.GetProperty("family").GetString(), region = lang.GetProperty("code").GetString(),
                    langName = lang.GetProperty("name_english").GetString(), langNative = lang.GetProperty("name_native").GetString(),
                    quality = v.GetProperty("quality").GetString(), speakers = v.GetProperty("num_speakers").GetInt32(), sizeMb = Math.Round(size / 1048576.0, 1), installed = Installed(key),
                };
            }).OrderBy(x => x.langName).ThenBy(x => x.name).ToList();
            return Ok(list);
        }
        catch (Exception e) { return I18n.Reply(502, "COULD_NOT_GET_VOICE_LIST_CHECK", "Không lấy được danh sách giọng (kiểm tra mạng): " + e.Message, e.Message); }
    }

    /// <summary>Sample clip for a catalog voice, proxied so the page needs no direct access to the host.</summary>
    [HttpGet("sample/{key}")]
    public async Task<IActionResult> Sample(string key)
    {
        if (!Name.IsMatch(key) || await Entry(key) is not { } v) return NotFound();
        var dir = FileDir(v);
        try
        {
            var r = await Http.GetAsync($"{Base}{dir}/samples/speaker_0.mp3", HttpCompletionOption.ResponseHeadersRead);
            if (!r.IsSuccessStatusCode) { r.Dispose(); return I18n.NotFound("THIS_VOICE_HAS_NO_PREVIEW", "Giọng này không có bản nghe thử"); }
            return File(await r.Content.ReadAsStreamAsync(), "audio/mpeg");
        }
        catch (Exception e) { return StatusCode(502, e.Message); }
    }

    async Task<JsonElement?> Entry(string key) => (await Catalog()).TryGetProperty(key, out var v) ? v : null;

    static string FileDir(JsonElement v) => Path.GetDirectoryName(v.GetProperty("files").EnumerateObject().First(f => f.Name.EndsWith(".onnx")).Name)!.Replace('\\', '/');

    [HttpPost("download/{key}"), LocalOnly]
    public async Task<IActionResult> Download(string key)
    {
        if (!Name.IsMatch(key) || await Entry(key) is not { } v) return I18n.NotFound("VOICE_NOT_LIST", "Không có giọng này trong danh sách");
        if (Installed(key)) return Ok(new Dl("done", 100, null));
        var files = v.GetProperty("files").EnumerateObject().Where(f => f.Name.EndsWith(".onnx") || f.Name.EndsWith(".onnx.json"))
            .Select(f => (path: f.Name, size: f.Value.GetProperty("size_bytes").GetInt64(), md5: f.Value.GetProperty("md5_digest").GetString()!)).ToList();
        if (files.Any(f => !Regex.IsMatch(f.path, @"^[\w./\-]+$") || f.path.Contains(".."))) return I18n.Bad("INVALID_VOICE_LIST", "Danh sách giọng không hợp lệ");
        // claimed in one step: two clicks would write the same .part, and the loser's cleanup would delete the winner's voice
        var mine = false;
        var state = Downloads.AddOrUpdate(key, _ => { mine = true; return new Dl("running", 0, null); }, (_, cur) => (mine = cur.Status != "running") ? new Dl("running", 0, null) : cur);
        if (!mine) return Ok(state);
        _ = Task.Run(async () =>
        {
            try
            {
                Directory.CreateDirectory(Dir);
                long total = files.Sum(f => f.size), done = 0;
                foreach (var f in files.OrderByDescending(f => f.size)) // .onnx first; the .json last marks the voice complete
                {
                    var tmp = Path.Combine(Dir, key + ".part");
                    using (var r = await Http.GetAsync(Base + f.path, HttpCompletionOption.ResponseHeadersRead))
                    {
                        r.EnsureSuccessStatusCode();
                        await using var src = await r.Content.ReadAsStreamAsync();
                        await using var dst = System.IO.File.Create(tmp);
                        var buf = new byte[81920]; int n;
                        while ((n = await src.ReadAsync(buf)) > 0) { await dst.WriteAsync(buf.AsMemory(0, n)); done += n; Downloads[key] = new Dl("running", (int)(done * 100 / Math.Max(total, 1)), null); }
                    }
                    using (var fs = System.IO.File.OpenRead(tmp))
                        if (!Convert.ToHexString(await MD5.HashDataAsync(fs)).Equals(f.md5, StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException("File tải về bị lỗi (sai checksum)").With("DOWNLOADED_FILE_CORRUPT_WRONG_CHECKSUM");
                    System.IO.File.Move(tmp, Path.Combine(Dir, Path.GetFileName(f.path)), true);
                }
                SafeFile.Write(MetaPath(key), JsonSerializer.Serialize(new Meta(key, "Tải từ rhasspy/piper-voices")));
                Downloads[key] = new Dl("done", 100, null);
            }
            catch (Exception e)
            {
                var err = I18n.From(e);
                Downloads[key] = new Dl("error", 0, err.Text, err.Code, err.Args);
                try { System.IO.File.Delete(Path.Combine(Dir, key + ".part")); System.IO.File.Delete(Path.Combine(Dir, key + ".onnx")); } catch { }
            }
        });
        return Ok(state);
    }

    [HttpGet("download/{key}")]
    public IActionResult DownloadState(string key) => Downloads.TryGetValue(key, out var d) ? Ok(d) : Installed(key) ? Ok(new Dl("done", 100, null)) : NotFound();

    // ---- installed voices: list / add / edit / delete ----
    public record Meta(string? Label, string? Note);
    string MetaPath(string n) => Path.Combine(Dir, n + ".meta.json");

    [HttpGet("installed")]
    public IActionResult List() => Ok(!Directory.Exists(Dir) ? [] : Directory.GetFiles(Dir, "*.onnx").Order().Select(p =>
    {
        var n = Path.GetFileNameWithoutExtension(p);
        Meta? m = null; try { m = JsonSerializer.Deserialize<Meta>(System.IO.File.ReadAllText(MetaPath(n)), new JsonSerializerOptions(JsonSerializerDefaults.Web)); } catch { }
        // needsInfo: no .meta.json yet = file copied in by hand; busy: still being copied (cannot be opened exclusively)
        var noteCode = m?.Note == "Tải từ rhasspy/piper-voices" ? "DOWNLOAD_FROM_RHASSPY_PIPER_VOICES" : null;
        return new { name = n, label = m?.Label, note = m?.Note, noteCode, sizeMb = Math.Round(new FileInfo(p).Length / 1048576.0, 1), hasConfig = System.IO.File.Exists(p + ".json"),
                     needsInfo = !System.IO.File.Exists(MetaPath(n)), busy = Busy(p) };
    }).ToList());

    static bool Busy(string p) { try { using var _ = System.IO.File.Open(p, FileMode.Open, FileAccess.Read, FileShare.None); return false; } catch (IOException) { return true; } }

    /// <summary>Add your own Piper voice: the .onnx and (required by Piper) its .onnx.json.</summary>
    [HttpPost("installed"), LocalOnly, DisableRequestSizeLimit]
    public async Task<IActionResult> Add([FromForm] IFormFile model, [FromForm] IFormFile config, [FromForm] string? name, [FromForm] string? label)
    {
        var n = string.IsNullOrWhiteSpace(name) ? Path.GetFileNameWithoutExtension(model?.FileName ?? "") : name.Trim();
        if (model is null || config is null || model.Length == 0 || config.Length == 0) return I18n.Bad("BOTH_ONNX_ONNX_JSON_FILES_REQUIRED", "Cần cả file .onnx và .onnx.json");
        if (!Name.IsMatch(n)) return I18n.Bad("INVALID_VOICE_NAME_LETTERS_DIGITS", "Tên giọng không hợp lệ (chữ, số, . _ - )");
        if (Installed(n)) return I18n.Conflict("VOICE_NAME_ALREADY_EXISTS", "Đã có giọng trùng tên");
        try { using var _ = JsonDocument.Parse(config.OpenReadStream()); } catch (JsonException) { return I18n.Bad("ONNX_JSON_FILE_NOT_VALID_JSON", "File .onnx.json không phải JSON hợp lệ"); }
        Directory.CreateDirectory(Dir);
        await using (var fs = System.IO.File.Create(Path.Combine(Dir, n + ".onnx.json"))) await config.CopyToAsync(fs);
        await using (var fs = System.IO.File.Create(Path.Combine(Dir, n + ".onnx"))) await model.CopyToAsync(fs);
        SafeFile.Write(MetaPath(n), JsonSerializer.Serialize(new Meta(label?.Trim(), null)));
        return Ok(new { name = n });
    }

    /// <summary>Edit: change the display label / note, and optionally rename the voice (files move together).</summary>
    [HttpPut("installed/{name}"), LocalOnly]
    public async Task<IActionResult> Edit(string name, [FromBody] EditBody b)
    {
        if (!Name.IsMatch(name) || !Installed(name)) return NotFound();
        var n = string.IsNullOrWhiteSpace(b.Rename) ? name : b.Rename.Trim();
        if (n != name)
        {
            if (!Name.IsMatch(n)) return I18n.Bad("INVALID_VOICE_NAME", "Tên giọng không hợp lệ");
            if (Installed(n)) return I18n.Conflict("VOICE_NAME_ALREADY_EXISTS", "Đã có giọng trùng tên");
            // n has no .onnx (Installed): a .onnx.json or label still under n is what is left of a voice deleted by hand, and goes;
            // left in the way, it stopped the rename half way (500) and paired this model with that voice's config
            foreach (var ext in new[] { ".onnx", ".onnx.json", ".meta.json" })
                if (System.IO.File.Exists(Path.Combine(Dir, name + ext))) System.IO.File.Move(Path.Combine(Dir, name + ext), Path.Combine(Dir, n + ext), true);
                else System.IO.File.Delete(Path.Combine(Dir, n + ext));
        }
        SafeFile.Write(MetaPath(n), JsonSerializer.Serialize(new Meta(b.Label?.Trim(), b.Note?.Trim())));
        return Ok(new { name = n });
    }
    public record EditBody(string? Rename, string? Label, string? Note);

    [HttpDelete("installed/{name}"), LocalOnly]
    public IActionResult Remove(string name)
    {
        if (!Name.IsMatch(name) || !Installed(name)) return NotFound();
        // still downloading: its .onnx.json and label would come after the delete, and the download would say "done"
        if (Downloads.TryGetValue(name, out var d) && d.Status == "running") return InUse();
        // every file opened first, for us alone but deleting: one held by another program refuses the whole voice before any of it goes
        var files = new[] { ".onnx", ".onnx.json", ".meta.json" }.Select(ext => Path.Combine(Dir, name + ext)).Where(System.IO.File.Exists).ToList();
        var open = new List<FileStream>();
        try
        {
            foreach (var f in files) open.Add(new FileStream(f, FileMode.Open, FileAccess.ReadWrite, FileShare.Delete));
            foreach (var f in files) System.IO.File.Delete(f);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return InUse(); }
        finally { foreach (var s in open) s.Dispose(); }
        Downloads.TryRemove(name, out _);
        return NoContent();
    }

    static I18nResult InUse() => I18n.Conflict("FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau");

    /// <summary>Preview an installed voice that also exists in the catalog (same key).</summary>
    [HttpGet("installed/{name}/sample")]
    public Task<IActionResult> InstalledSample(string name) => Sample(name);
}
