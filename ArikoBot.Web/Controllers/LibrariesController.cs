using Microsoft.AspNetCore.Mvc;

/// <summary>Checking the Python libraries and choosing where they come from. Bodies are JSON so that another web page cannot post them.</summary>
[ApiController, LocalOnly, Route("api/libraries")]
public class LibrariesController(JobRunner runner, SetupService setup) : ControllerBase
{
    public record Use(string Mode);

    [HttpGet]
    public async Task<IActionResult> Get([FromQuery] string? mode)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var current = runner.UsesMachine ? "machine" : "app";
        var machine = (mode ?? current) == "machine";
        try
        {
            var (exe, pre) = !machine ? (runner.CustomPython ? runner.Python : runner.AppPython, Array.Empty<string>()) : runner.UsesMachine ? (runner.EnvPython, []) : SetupService.FindPython();
            return Ok(new { current, mode = machine ? "machine" : "app", custom = runner.CustomPython, packages = await runner.CheckPackagesAsync(exe, pre) });
        }
        catch (Exception e) { return I18n.Reply(500, I18n.From(e)); }
    }

    [HttpPost, RequestSizeLimit(1_000)]
    public IActionResult Post([FromBody] Use f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (f.Mode is not ("app" or "machine")) return I18n.Bad("NO_SUCH_OPTION", "Không có lựa chọn này");
        if (runner.CustomPython) return I18n.Conflict("PYTHON_SPECIFIED_CONFIGURATION", "Python đã được chỉ định trong cấu hình");
        if (runner.Jobs.Values.Any(j => j.Status is "queued" or "running")) return I18n.Conflict("JOB_RUNNING_WAIT_FINISH_BEFORE_CHANGING", "Đang có việc chạy: đợi xong rồi hãy đổi");
        return Ok(new { id = runner.StartLibraries(Guid.NewGuid().ToString("N")[..12], f.Mode == "machine", setup).Id });
    }
}
