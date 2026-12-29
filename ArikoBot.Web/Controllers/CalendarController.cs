using Microsoft.AspNetCore.Mvc;

public record MoveRequest(DateTimeOffset? PublishAt, bool Again = false); // Again: as PostRequest.Again

/// <summary>The content calendar: the posts of a time range, and moving a scheduled post. Publishing itself stays in SocialScheduler.</summary>
[ApiController, Route("api/calendar"), LocalOnly, HeldFile]
public class CalendarController(SocialStore store) : ControllerBase
{
    /// <summary>Posts whose time is in [from, to), oldest first, without the video path or the comment texts.
    /// sessionRisk as in GET /api/social/posts: "reconnect" | "expires" | null.</summary>
    [HttpGet("posts")]
    public IActionResult Posts(DateTimeOffset from, DateTimeOffset to, [FromServices] SocialSessions sessions)
    {
        if (to <= from) return I18n.Bad("CAL_RANGE_INVALID", "Khoảng thời gian không hợp lệ");
        var risk = sessions.Risk();
        return Ok(store.Posts().Where(p => p.PublishAt >= from && p.PublishAt < to).OrderBy(p => p.PublishAt).Select(p => new
        {
            id = p.Id, platform = p.Platform, title = p.Title, description = p.Description, publishAt = p.PublishAt, status = p.Status,
            commentStatus = p.CommentStatus, link = p.Link, remoteId = p.RemoteId, added = p.Added, sessionRisk = risk(p),
        }));
    }

    /// <summary>
    /// Gives a scheduled post another time. Anything else (posting, posted, failed, missed) stays where it is. Onto the time of the same post
    /// (SocialController.Double, the Post page's rule) it answers the same 409 POST_ALREADY_SCHEDULED and does not move, unless again:true.
    /// </summary>
    [HttpPost("posts/{id}/move")]
    public IActionResult Move(string id, MoveRequest r)
    {
        if (r.PublishAt is not { } at) return I18n.Bad("CAL_ENTER_TIME", "Nhập giờ đăng mới");
        if (at < DateTimeOffset.Now.AddMinutes(-5)) return I18n.Bad("POST_TIME_HAS_PASSED", "Giờ đăng đã qua");
        var post = store.Posts().Find(p => p.Id == id);
        if (post is null) return NotFound();
        var moved = false; // the check runs inside the store's lock, so the scheduler cannot start the upload in between
        lock (SocialController.Scheduling) // the look for the same post and the move are one step, as Schedule's look and its write
        {
            if (!r.Again && store.Posts() is var have && have.Find(p => p.Id == id) is { Status: "scheduled" } mine && SocialController.Double(have, mine, at) is { } old) return SocialController.Doubled(old);
            store.Update(id, x => { if (x.Status == "scheduled") { x.PublishAt = at; moved = true; } });
        }
        return moved ? Ok(new { id, publishAt = at, status = "scheduled" }) : I18n.Conflict("CAL_ONLY_SCHEDULED_CAN_MOVE", "Chỉ bài đang hẹn giờ mới đổi giờ được");
    }
}
