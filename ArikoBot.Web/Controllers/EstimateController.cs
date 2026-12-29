using Microsoft.AspNetCore.Mvc;

[ApiController, LocalOnly, Route("api/estimate")]
public class EstimateController(JobRunner runner) : ControllerBase
{
    /// <summary>GET /api/estimate?minutes=12.5&amp;model=small&amp;dub=true&amp;tts=sapi&amp;ocr=false -> { seconds: number|null, jobs: n }. Null = fewer than 2 measured jobs of this kind.</summary>
    [HttpGet]
    public IActionResult Get(double minutes, string model = "small", bool dub = false, string tts = "", bool ocr = false)
    {
        var past = Estimate.Load(runner.DataDir);
        return Ok(new { seconds = Estimate.Seconds(past, model, dub, tts, ocr, minutes), jobs = past.Count(p => p.Status == "done" && p.Steps is { Count: > 0 }) });
    }
}
