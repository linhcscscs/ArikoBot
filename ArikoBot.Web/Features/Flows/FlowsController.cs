using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.AspNetCore.Mvc;

[ApiController, LocalOnly, HeldFile]
public class FlowsController(FlowEngine engine) : ControllerBase
{
    /// <summary>Run by hand. The JSON body is required: another web page cannot send one without being asked first.</summary>
    [HttpPost("api/flows/{id}/run")]
    public IActionResult Run(string id, [FromBody] JsonObject body)
    {
        var flow = engine.Flows().FirstOrDefault(f => f.Id == id);
        if (flow is null) return I18n.NotFound("THIS_WORKFLOW_WAS_NOT_FOUND", "Không thấy workflow này.");
        // {"sure": true}: the user looked at the posting schedule and wants the run all the same
        var said = body["sure"] is JsonValue sure && sure.TryGetValue(out bool yes) && yes;
        if (!said && engine.CutAfterPosting(flow) is not null)
            return I18n.Conflict("LAST_RUN_CUT_MAY_HAVE_SCHEDULED_POSTS", "Lượt chạy trước bị ngắt giữa chừng và có thể đã xếp lịch đăng bài. Xem Lịch đăng trước khi chạy lại để tránh đăng trùng.");
        var run = engine.Start(flow, null, null, "manual", again: said);
        return run is null ? I18n.TooMany("TOO_MANY_RUNS_WORKFLOW_WAITING", "Workflow này đang chờ quá nhiều lượt.") : Ok(new { run.Id });
    }

    [HttpGet("api/flows/runs")]
    public IActionResult Runs(string? flow) => Ok(engine.Runs(flow));

    [HttpPost("api/flows/runs/{id}/stop")]
    public IActionResult Stop(string id, [FromBody] JsonObject body) => engine.Stop(id) ? NoContent() : NotFound();

    /// <summary>For other programs on this machine. The long random token is the password.</summary>
    [HttpPost("api/hooks/{token}"), HttpGet("api/hooks/{token}"), RequestSizeLimit(100_000)]
    public async Task<IActionResult> Hook(string token)
    {
        if (token.Length < 24) return NotFound();
        var found = (from f in engine.Flows()
                     where f.Enabled
                     from n in f.Nodes ?? []
                     where n?.Type == "t_webhook" && n.Config?["token"]?.ToString() == token // n null: an empty entry in the stored list
                     select (Flow: f, Node: n)).FirstOrDefault();
        if (found.Flow is null) return NotFound();
        // the caller's name for this call (HookKeys.cs): sent again, it answers with the first run
        var key = Request.Headers["Idempotency-Key"].FirstOrDefault() is { Length: > 0 } named ? named : Request.Query["idempotency-key"].FirstOrDefault();
        if (key?.Length > FlowEngine.HookKeyMax) return BadRequest();
        var item = new JsonObject();
        foreach (var q in Request.Query) item[q.Key] = q.Value.ToString();
        using var reader = new StreamReader(Request.Body);
        var text = await reader.ReadToEndAsync();
        if (text != "")
        {
            JsonNode? json;
            try { json = JsonNode.Parse(text); } catch (JsonException) { json = null; }
            if (json is JsonObject o) foreach (var (k, v) in o) item[k] = v?.DeepClone();
            else item["body"] = json?.DeepClone() ?? (JsonNode)text;
        }
        var (run, earlier) = engine.StartHook(found.Flow, found.Node.Id, item, key);
        if (earlier is not null) return Ok(new { Id = earlier, Earlier = true });
        return run is null ? StatusCode(429) : Accepted(new { run.Id });
    }
}