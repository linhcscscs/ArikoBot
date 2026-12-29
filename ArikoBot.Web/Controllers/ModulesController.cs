using Microsoft.AspNetCore.Mvc;

/// <summary>Parts that may be missing from an install (optional packages, or a damaged one), and downloading them; also quitting the app.</summary>
[ApiController, LocalOnly]
public class ModulesController(JobRunner runner, SetupService setup, IHostApplicationLifetime host) : ControllerBase
{
    public record Install(string Id, bool Agree = false);

    [HttpGet("/api/modules")]
    public async Task<IActionResult> List()
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        try { return Ok(await runner.ModulesAsync()); }
        catch (Exception e) when (e is InvalidOperationException or TimeoutException) { return I18n.Reply(500, I18n.From(e)); }
    }

    // bodies are JSON on purpose: another web page cannot send that here without a CORS permission we never give
    [HttpPost("/api/modules"), RequestSizeLimit(1_000)]
    public async Task<IActionResult> Add([FromBody] Install f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var all = await runner.ModulesAsync();
        var module = all.FirstOrDefault(m => m.Id == f.Id);
        if (module is null) return I18n.NotFound("NO_SUCH_COMPONENT", "Không có thành phần này");
        if (module.Installed) return I18n.Conflict("ALREADY_INSTALLED", "Đã cài rồi");
        // a part it requires comes along: its licence too
        if (JobRunner.WithRequired(module, all).Any(m => m.License != "") && !f.Agree) return I18n.Bad("MUST_ACCEPT_LICENSE_BEFORE_DOWNLOADING", "Cần đồng ý giấy phép trước khi tải");
        return Ok(new { id = runner.StartModule(Guid.NewGuid().ToString("N")[..12], module, all).Id });
    }

    // DELETE is never a "simple" request either: another web page cannot send it
    [HttpDelete("/api/modules/{id}")]
    public async Task<IActionResult> Remove(string id)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (runner.Jobs.Values.Any(j => j.Status is "queued" or "running")) return I18n.Conflict("JOB_RUNNING_WAIT_FINISH_BEFORE_DELETING", "Đang có việc chạy: đợi xong rồi hãy xoá");
        var all = await runner.ModulesAsync();
        var module = all.FirstOrDefault(m => m.Id == id);
        if (module is null) return I18n.NotFound("NO_SUCH_COMPONENT", "Không có thành phần này");
        if (!module.Removable) return I18n.Bad("COMPONENT_NOT_INSTALLED_CANNOT_REMOVED", "Thành phần này chưa cài hoặc không xoá được");
        if (all.FirstOrDefault(m => m.Installed && m.Requires.Contains(id)) is { } user)
            return I18n.Conflict("PART_NEEDED_BY_REMOVE_THAT_FIRST", $"Phần “{user.Name}” đang cần phần này: gỡ phần đó trước", user.Name);
        return Ok(new { id = runner.RemoveModule(Guid.NewGuid().ToString("N")[..12], module).Id });
    }

    public record PathBody(string Path);

    /// <summary>"Try again" in the delete-by-hand box: what can be deleted now goes, the rest stays listed.</summary>
    [HttpPost("/api/modules/cleanup"), RequestSizeLimit(1_000)]
    public IActionResult Cleanup([FromBody] PathBody _) => Ok(runner.RetryCleanup());

    /// <summary>Shows a to-delete-by-hand file in Explorer; only paths on that list.</summary>
    [HttpPost("/api/modules/cleanup/open"), RequestSizeLimit(10_000)]
    public IActionResult Open([FromBody] PathBody f)
    {
        if (runner.Leftover(f.Path ?? "") is not { } path) return I18n.NotFound("NOT_ON_DELETE_BY_HAND_LIST", "Đường dẫn này không có trong danh sách cần xoá tay");
        if (!OperatingSystem.IsWindows()) return Ok(new { path });
        // /select marks the file in its folder; a folder of its own just opens
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", System.IO.File.Exists(path) ? $"/select,\"{path}\"" : $"\"{path}\"") { UseShellExecute = false })?.Dispose();
        return Ok(new { path });
    }

    /// <summary>Offline pack (OfflinePacks.cs): the part's pinned wheels, the parts it runs on and their models, in one .zip in the export folder. A job.</summary>
    [HttpPost("/api/modules/pack"), RequestSizeLimit(1_000)]
    public async Task<IActionResult> Pack([FromBody] Install f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var all = await runner.ModulesAsync();
        var module = all.FirstOrDefault(m => m.Id == f.Id);
        if (module is null) return I18n.NotFound("NO_SUCH_COMPONENT", "Không có thành phần này");
        if (JobRunner.WithAllRequired(module, all).FirstOrDefault(m => !JobRunner.Packable(m)) is { } loose)
            return I18n.Bad("PART_CANNOT_BE_PACKED_OFFLINE", $"Phần “{loose.Name}” không đóng gói ngoại tuyến được: thư viện của nó chưa ghim phiên bản", loose.Name);
        return Ok(new { id = runner.StartPackExport(Guid.NewGuid().ToString("N")[..12], module, all).Id });
    }

    /// <summary>Trust: the user's yes to installing a pack this installation did not make (its wheels and models run here). Absent = no.</summary>
    public record PackFile(string Path, bool Agree = false, bool Trust = false);

    /// <summary>Installs the missing parts an offline pack holds, without the network. Checked here: format, paths, pins, the parts they run on, licences,
    /// and, last, a pack not made here needs Trust; every hash is checked by the job before pip runs.</summary>
    [HttpPost("/api/modules/unpack"), RequestSizeLimit(10_000)]
    public async Task<IActionResult> Unpack([FromBody] PackFile f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!LocalPath.Ok(f.Path ?? "") || !System.IO.Path.GetExtension(f.Path).Equals(".zip", StringComparison.OrdinalIgnoreCase) || !System.IO.File.Exists(f.Path))
            return I18n.Bad("CHOOSE_PACK_ZIP_FILE_MACHINE", "Chọn file gói .zip có trên máy này");
        var all = await runner.ModulesAsync();
        List<Module> todo;
        string manifest;
        bool madeHere;
        try
        {
            using var zip = System.IO.Compression.ZipFile.OpenRead(f.Path);
            var packed = BackupFiles.Read(zip).Items.Where(i => i.Group == "part").ToList();
            if (packed.Count == 0) return I18n.Bad("FILE_IS_NOT_OFFLINE_PACK", "File này không phải gói ngoại tuyến");
            // all or nothing: one part made for other pins refuses the whole pack
            foreach (var item in packed)
                if (all.FirstOrDefault(m => "part/" + m.Id == item.Id) is not { } m || !JobRunner.Packable(m) || !(item.Specs ?? []).SequenceEqual(JobRunner.SpecsOf(m)))
                    return I18n.Bad("PACK_MADE_FOR_ANOTHER_VERSION", $"Gói “{item.Name}” làm cho phiên bản khác của ứng dụng: chưa cài gì", item.Name);
            todo = [.. all.Where(m => packed.Any(i => i.Id == "part/" + m.Id)).SelectMany(m => JobRunner.WithRequired(m, all)).Where(m => !m.Installed).DistinctBy(m => m.Id)];
            if (todo.Count == 0) return I18n.Conflict("ALREADY_INSTALLED", "Đã cài rồi");
            if (todo.FirstOrDefault(m => !packed.Any(i => i.Id == "part/" + m.Id)) is { } lack)
                return I18n.Bad("PACK_LACKS_REQUIRED_PART", $"Gói thiếu phần “{lack.Name}” mà phần trong gói cần: chưa cài gì", lack.Name);
            manifest = BackupFiles.ManifestHash(zip);
            madeHere = runner.MadeHere(zip);
        }
        catch (System.Text.Json.JsonException) { return I18n.Bad("WRONG_FILE_FORMAT", "File không đúng định dạng"); }
        catch (Exception e) when (e is InvalidDataException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
        // the same rule as a download: a part with a licence is only installed once it is accepted
        if (todo.Any(m => m.License != "") && !f.Agree) return I18n.Bad("MUST_ACCEPT_LICENSE_BEFORE_DOWNLOADING", "Cần đồng ý giấy phép trước khi tải");
        // nothing proves where another machine's wheels come from: the user must say yes, and an older client or a script that does not ask gets this
        if (!madeHere && !f.Trust)
            return I18n.Reply(409, "PACK_NOT_MADE_HERE", "Gói này không do máy này tạo ra. Gói có chương trình sẽ chạy trên máy này: chỉ cài gói bạn tự tạo hoặc nhận từ người bạn tin. Chưa cài gì");
        return Ok(new { id = runner.StartPackImport(Guid.NewGuid().ToString("N")[..12], System.IO.Path.GetFullPath(f.Path), todo, manifest).Id });
    }

    // modules.json held by another program: 503 "try again later" (the page then asks nothing), never "not answered yet"
    [HttpGet("/api/modules/chosen"), HeldFile]
    public IActionResult Chosen() => Ok(new { chosen = runner.Chosen });

    [HttpPost("/api/modules/chosen"), RequestSizeLimit(1_000), HeldFile]
    public IActionResult Forget([FromBody] Install _)
    {
        runner.Choose(null);
        return Ok(new { chosen = runner.Chosen });
    }

    [HttpPost("/api/quit"), RequestSizeLimit(1_000)]
    public IActionResult Quit([FromBody] Install _)
    {
        foreach (var j in runner.Jobs.Values) j.Cancel.Cancel(); // no orphaned Python or ffmpeg
        host.StopApplication();
        return Accepted();
    }
}
