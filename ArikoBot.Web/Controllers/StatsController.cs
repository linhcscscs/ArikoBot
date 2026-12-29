using Microsoft.AspNetCore.Mvc;

/// <summary>Numbers of the posts this app published (SocialStats.cs): read, update now, switch on/off.</summary>
[ApiController, Route("api/social/stats"), LocalOnly]
public class StatsController(SocialStats stats) : ControllerBase
{
    [HttpGet]
    public IActionResult Get() => Ok(stats.View());

    /// <summary>"Update now": reads every published post that has no reading in the last minutes; answers how many were read.</summary>
    [HttpPost("refresh")]
    public async Task<IActionResult> Refresh()
    {
        if (!stats.TryManual(out var left)) return I18n.TooMany("STATS_UPDATE_COOLDOWN", $"Vừa cập nhật, thử lại sau {left} giây", left.ToString());
        try { return Ok(new { read = await stats.Round(true) }); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { stats.ManualFailed(); return I18n.Bad("COULD_NOT_SAVE", "Không lưu được: " + e.Message, e.Message); }
    }

    [HttpPost("settings")]
    public IActionResult Settings(StatsSettings s)
    {
        try { if (s.Enabled is { } on) stats.SetEnabled(on); } // a request without the switch leaves it as it is
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return I18n.Bad("COULD_NOT_SAVE", "Không lưu được: " + e.Message, e.Message); }
        return NoContent();
    }
}
