using Microsoft.AspNetCore.Mvc;

/// <summary>Resource limits and what graphics card the machine has. PUT is JSON, so another web page cannot send it.</summary>
[ApiController, LocalOnly, Route("api/limits")]
public class LimitsController(JobRunner runner) : ControllerBase
{
    static bool Driver(string dll) => OperatingSystem.IsWindows() && System.IO.File.Exists(Path.Combine(Environment.SystemDirectory, dll));

    object Dto() => new { limits = runner.Limits, cores = Environment.ProcessorCount, nvidia = Driver("nvcuda.dll"), amd = Driver("amfrt64.dll") };

    [HttpGet] public IActionResult Get() => Ok(Dto());

    [HttpPut, RequestSizeLimit(1_000)]
    public IActionResult Put([FromBody] ResourceLimits limits)
    {
        runner.Limits = limits;
        return Ok(Dto());
    }
}
