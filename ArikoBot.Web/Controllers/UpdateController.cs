using Microsoft.AspNetCore.Mvc;

/// <summary>Version, checking and applying updates. Bodies are JSON so that another web page cannot post them.</summary>
[ApiController, LocalOnly, Route("api/update")]
public class UpdateController(Updater updater) : ControllerBase
{
    public record Change(bool? Auto, double? Days, string? Token);
    public record Action(string Do, double? Days, string? Id);

    object Dto() => new
    {
        current = updater.Installed?.Version, updater.State, updater.Message, messageCode = updater.MessageInfo.Code, messageArgs = updater.MessageInfo.Args,
        updater.Latest, released = updater.Released,
        updater.Changed, updater.Size, updater.Percent, updater.Modules, updater.Prompt, updater.Snoozed, checkedAt = updater.Checked,
        auto = updater.Settings.Auto, days = updater.Settings.Days, hasToken = updater.HasToken,
    };

    [HttpGet] public IActionResult Get() => Ok(Dto());

    [HttpPut, RequestSizeLimit(2_000)]
    public IActionResult Put([FromBody] Change f)
    {
        try { updater.Save(f.Auto, f.Days, f.Token); }
        catch (IOException e) { return I18n.Reply(500, I18n.From(e)); } // update.json could not be read: nothing was overwritten
        return Ok(Dto());
    }

    [HttpPost, RequestSizeLimit(1_000)]
    public async Task<IActionResult> Post([FromBody] Action f)
    {
        switch (f.Do)
        {
            case "check": await updater.CheckAsync(); break;
            case "download": _ = updater.DownloadUpdateAsync(); await Task.Delay(100); break; // the page polls the progress
            case "apply":
                if (updater.State != "ready") return I18n.Conflict("NO_DOWNLOAD_AVAILABLE", "Chưa có bản tải về");
                updater.Apply();
                break;
            case "add":
                if (!updater.Add(f.Id ?? "")) return I18n.Conflict("COULD_NOT_ADD_PART_CHECK_UPDATES", "Không thêm được phần này: hãy bấm kiểm tra cập nhật lại.");
                break;
            case "snooze":
                try { updater.Snooze(f.Days ?? 1); }
                catch (IOException e) { return I18n.Reply(500, I18n.From(e)); }
                break;
            default: return I18n.Bad("NO_SUCH_COMMAND", "Không có lệnh này");
        }
        return Ok(Dto());
    }
}
