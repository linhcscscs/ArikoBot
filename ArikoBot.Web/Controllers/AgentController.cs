using Microsoft.AspNetCore.Mvc;

/// <summary>Agents, their limits and data, import and export, and asking them. Bodies are JSON so that another web page cannot post them.</summary>
[ApiController, LocalOnly, Route("api/agent")]
public class AgentController(Agent agent, PrefStore prefs, JobRunner runner) : ControllerBase
{
    /// <summary>Context: where the user is, sent only when they ticked it in the chat window.</summary>
    public record Question(string Text, string Provider, string? Model, string? Url, string? Key, PageContext? Context = null);
    public record PageContext(string? Page, string? Job);
    public record Decision(bool Do);

    /// <summary>Only a page id and the job picked on it, both checked: nothing typed on a page reaches the model this way.</summary>
    string Seen(PageContext? c)
    {
        if (c is null || !System.Text.RegularExpressions.Regex.IsMatch(c.Page ?? "", "^[a-z][a-z0-9_-]{1,30}$")) return "";
        var line = $"The user is on the app page \"{c.Page}\".";
        if (System.Text.RegularExpressions.Regex.IsMatch(c.Job ?? "", "^[0-9a-f]{12}$") && runner.Jobs.TryGetValue(c.Job!, out var j) && !j.Guest)
            line += $"\nThe job picked there (id {c.Job}, for actions that take a job): {Agent.JobLine(j)}";
        return line;
    }

    [HttpGet] public IActionResult Overview() => Ok(agent.Overview());

    [HttpPut("limits"), RequestSizeLimit(2_000)]
    public IActionResult Limits([FromBody] AgentLimits limits)
    {
        try { agent.SaveLimits(limits); }
        catch (InvalidOperationException e) when (e.Data["i18n.code"] is string) { return I18n.Conflict(I18n.From(e)); } // changed in another window since it was read
        return Ok(agent.Overview());
    }

    [HttpPost("agents"), RequestSizeLimit(2_000)]
    public IActionResult Save([FromBody] AgentConfig config)
    {
        try { return agent.Save(config) is { } saved ? Ok(saved) : I18n.Conflict("MAXIMUM_NUMBER_AGENTS_REACHED_CHANGE_GLOBAL", "Đã đủ số agent cho phép (đổi ở phần giới hạn chung)"); }
        catch (KeyNotFoundException e) { return I18n.NotFound(e); } // deleted in another window
        catch (InvalidOperationException e) when (e.Data["i18n.code"] is string) { return I18n.Conflict(I18n.From(e)); } // changed there since it was read
    }

    [HttpDelete("agents/{id}")]
    public IActionResult Remove(string id)
    {
        agent.Remove(id);
        return Ok(agent.Overview());
    }

    [HttpGet("agents/{id}")]
    public IActionResult Get(string id) => agent.Get(id) is { } data ? Ok(data) : I18n.NotFound("NO_SUCH_AGENT", "Không có agent này");

    [HttpPost("agents/{id}/ask"), RequestSizeLimit(20_000)]
    public async Task<IActionResult> Ask(string id, [FromBody] Question q, CancellationToken ct)
    {
        if (string.IsNullOrWhiteSpace(q.Text)) return I18n.Bad("NO_QUESTION_YET", "Chưa có câu hỏi");
        if (!Crawler.Providers.ContainsKey(q.Provider ?? "")) return I18n.Bad("CHOOSE_AI_PROVIDER_GENERAL_SETTINGS_LOCAL", "Chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file (Ollama chạy trên máy cũng được)");
        if (!Crawler.IsAiUrl(q.Url)) return I18n.Bad("AI_ADDRESS_MUST_HTTPS_MACHINE", "Địa chỉ AI phải là https hoặc máy này");
        var key = prefs.KeyFor(HttpContext, q.Provider, q.Url, q.Key);
        try
        {
            // the app's own chat (LocalOnly) is the only caller that hands the agent the action catalogue
            var (answer, used, answerInfo, proposal, refused) = await agent.Ask(id, q.Text.Trim(), (config, prompt, stop) =>
                Crawler.ChatUsage(new CrawlAi(q.Provider, config.Model is { Length: > 0 } m ? m : q.Model, q.Url, key, ""), prompt, config.MaxTokens, stop), ct,
                actions: new AgentActions(HttpContext), seen: Seen(q.Context));
            return Ok(new { answer, used, answerCode = answerInfo?.Code, answerArgs = answerInfo?.Args, proposal,
                refused = refused.Select(r => new { code = r.Code, text = r.Text, args = r.Args }) });
        }
        catch (KeyNotFoundException e) { return I18n.NotFound(e); }
        catch (InvalidOperationException e) { return I18n.TooMany(e); }
        catch (Exception e) when (!ct.IsCancellationRequested) { return I18n.Reply(502, "AI_ERROR", "AI lỗi: " + e.Message, e.Message); }
    }

    /// <summary>The newest proposals of this agent's chat, newest first.</summary>
    [HttpGet("agents/{id}/actions")]
    public IActionResult Actions(string id) => agent.Get(id) is null ? I18n.NotFound("NO_SUCH_AGENT", "Không có agent này") : Ok(agent.Actions(id));

    /// <summary>The user's answer to one proposal: {"do": true} runs it once, {"do": false} drops it. A JSON body, so another page cannot send it.</summary>
    [HttpPost("agents/{id}/actions/{pid}"), RequestSizeLimit(1_000)]
    public async Task<IActionResult> Decide(string id, string pid, [FromBody] Decision d)
    {
        var (done, refused) = await agent.Decide(id, pid, d.Do, new AgentActions(HttpContext));
        return refused ?? (IActionResult)Ok(done);
    }

    [HttpPost("agents/{id}/skills"), RequestSizeLimit(20_000)]
    public IActionResult Skill(string id, [FromBody] AgentSkill skill)
    {
        if (agent.Get(id) is null) return I18n.NotFound("NO_SUCH_AGENT", "Không có agent này");
        agent.SaveSkill(id, skill);
        return Ok(agent.Get(id));
    }

    [HttpDelete("agents/{id}/{what}/{row}")]
    public IActionResult Delete(string id, string what, string row)
    {
        if (what is not ("skill" or "memory" or "chat")) return NotFound();
        agent.Delete(id, what, row);
        return Ok(agent.Get(id));
    }

    [HttpGet("export")] public IActionResult Export([FromQuery] string? id) => Ok(agent.Export(id));

    [HttpPost("import"), RequestSizeLimit(5_000_000)]
    public IActionResult Import([FromBody] AgentData data, [FromQuery] string? into)
    {
        if (data.Format > 1) return I18n.Bad("FILE_WAS_CREATED_BY_NEWER_VERSION", "File này do bản mới hơn tạo ra");
        // an empty item ("null") in any of the lists
        static bool Holes<T>(List<T>? list) where T : class => list?.Contains(null!) == true;
        if (Holes(data.Skills) || data.Agents?.Any(b => b?.Agent is null || Holes(b.Skills) || Holes(b.Memory) || Holes(b.Chat)) == true) return I18n.Bad("WRONG_FILE_FORMAT", "File không đúng định dạng");
        return Ok(new { skipped = agent.Import(data, into ?? "") });
    }
}
