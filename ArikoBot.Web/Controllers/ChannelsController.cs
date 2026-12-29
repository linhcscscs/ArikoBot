using System.Text.Json.Nodes;
using Microsoft.AspNetCore.Mvc;

/// <summary>"Theo dõi kênh": the watched channels, the new videos found on them, a check or a download by hand. This machine only.</summary>
[ApiController, Route("api/channels"), LocalOnly]
public class ChannelsController(Channels channels, JobRunner runner, FlowEngine flows, SetupService setup) : ControllerBase
{
    public record ChannelRequest(string? Url, string? Name, int? EveryMinutes, string? Action, bool? Enabled, bool? FragmentVideos = null);

    [HttpGet]
    public IActionResult List()
    {
        var (list, videos) = channels.Snapshot();
        Dictionary<string, FlowRun> runs = [];
        try { runs = flows.Runs(null).ToDictionary(r => r.Id); } catch (IOException) { } // the run history is held: the list still shows, its runs at the next poll
        return Ok(new
        {
            channels = list,
            videos = videos.Select(v =>
            {
                var j = v.Job is null ? null : runner.Jobs.GetValueOrDefault(v.Job);
                var file = j?.Files.GetValueOrDefault("video");
                return new
                {
                    v.Id, v.Channel, v.Url, v.Title, v.Found, v.Run, v.Error, v.ErrorCode, v.ErrorArgs,
                    job = j is null ? null : new { j.Id, j.Status, j.Step, j.StepCode, j.StepArgs, j.Error, j.ErrorCode, j.ErrorArgs, file, path = file is null ? null : Path.Combine(runner.DataDir, j.Id, "out", file) },
                    runStatus = v.Run is null ? null : runs.GetValueOrDefault(v.Run)?.Status,
                };
            }),
            flows = flows.Flows().Select(f => new { f.Id, f.Name }),
            perCheck = Channels.ActionsPerCheck, minMinutes = Channels.MinMinutes,
        });
    }

    /// <summary>The first link in what was pasted (a share text too); a YouTube channel address becomes its Videos tab.</summary>
    static Uri? Link(string? text) => DownloadLinks.Find(text ?? "").FirstOrDefault() is { } l ? Channels.ListUrl(new Uri(l)) : null;
    static string Name(string? n) { var t = (n ?? "").Trim(); return t.Length > 100 ? t[..100] : t; }

    [HttpPost, RequestSizeLimit(20_000)]
    public IActionResult Add(ChannelRequest r)
    {
        if (Refusal(r, out var url) is { } bad) return bad;
        if (channels.Add(url!, Name(r.Name), r.EveryMinutes ?? 60, r.Action ?? "", r.Enabled ?? true, out var added, r.FragmentVideos ?? false) is { } no) return Refused(no);
        return Ok(new { added!.Id, added.Url });
    }

    static I18nResult Refused(I18nText no) => no.Code == "CHANNEL_ALREADY_IN_LIST" ? I18n.Conflict(no) : I18n.Bad(no);

    /// <summary>The request's own checks (a link in the text, a known action); url is the link Add would store.</summary>
    IActionResult? Refusal(ChannelRequest r, out Uri? url)
    {
        if ((url = Link(r.Url)) is null) return I18n.Bad("NO_LINK_FOUND_IN_TEXT", "Không thấy link http(s):// nào trong nội dung đã dán");
        return channels.CheckAction(r.Action ?? "") is { } bad ? I18n.Bad(bad) : null;
    }

    /// <summary>Every check of Add, adding nothing (Excel's check); the refusal, or null.</summary>
    internal IActionResult? Check(ChannelRequest r, out Uri? url) =>
        Refusal(r, out url) ?? (channels.CanAdd(url!) is { } no ? Refused(no) : null);

    [HttpPut("{id}"), RequestSizeLimit(20_000)]
    public IActionResult Edit(string id, ChannelRequest r)
    {
        Uri? url = null;
        if (r.Url is not null && (url = Link(r.Url)) is null) return I18n.Bad("NO_LINK_FOUND_IN_TEXT", "Không thấy link http(s):// nào trong nội dung đã dán");
        if (r.Action is not null && channels.CheckAction(r.Action) is { } bad) return I18n.Bad(bad);
        return channels.Edit(id, url, r.Name is null ? null : Name(r.Name), r.EveryMinutes, r.Action, r.Enabled, r.FragmentVideos) is { } no
            ? I18n.Reply(no.Code == "CHANNEL_ALREADY_IN_LIST" ? 409 : 404, no) : NoContent();
    }

    [HttpDelete("{id}")]
    public IActionResult Delete(string id) => channels.Delete(id) ? NoContent() : NotFoundChannel();

    /// <summary>Checks now and answers with what it found. The JSON body is required: another web page cannot send one unasked.</summary>
    [HttpPost("{id}/check")]
    public async Task<IActionResult> Check(string id, [FromBody] JsonObject body, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!channels.Exists(id)) return NotFoundChannel();
        if (channels.Busy(id)) return I18n.Conflict("CHANNEL_CHECK_RUNNING", "Kênh này đang được kiểm tra");
        if (channels.Wait(id) is { } wait)
        {
            var s = ((int)Math.Ceiling(wait.TotalSeconds)).ToString();
            return I18n.TooMany("CHANNEL_CHECKED_RECENTLY", $"Vừa kiểm tra kênh này, thử lại sau {s} giây", s);
        }
        try { return Ok(new { found = await channels.Check(id, ct) }); }
        catch (Exception e) when (!ct.IsCancellationRequested) { return I18n.Reply(I18n.From(e).Code == "CHANNEL_CHECK_RUNNING" ? 409 : 400, I18n.From(e)); }
    }

    [HttpPost("videos/{id}/download")]
    public IActionResult Download(string id, [FromBody] JsonObject body)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        try { return channels.Download(id) is { } v ? Ok(new { job = v.Job }) : I18n.NotFound("CHANNEL_VIDEO_NOT_FOUND", "Không thấy video này trong danh sách"); }
        catch (Exception e) when (I18n.From(e).Code == "DOWNLOAD_QUEUE_FULL") { return I18n.TooMany(e); }
    }

    static I18nResult NotFoundChannel() => I18n.NotFound("CHANNEL_NOT_FOUND", "Không thấy kênh này.");
}
