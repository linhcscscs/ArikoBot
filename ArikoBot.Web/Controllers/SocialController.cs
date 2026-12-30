using Microsoft.AspNetCore.Mvc;

/// <summary>
/// The Post page, the Connect page and the affiliate templates over HTTP. The rules live in the feature's services:
/// PostSchedulingService (the checks, the schedule, the same-post refusal, retry and comments) and SocialOAuthService
/// (the PKCE sign-in and the account connections); this controller only routes, binds and answers.
/// </summary>
[ApiController, Route("api/social"), LocalOnly, HeldFile]
public sealed class SocialController : ControllerBase
{
    private readonly SocialStore _store;
    private readonly JobRunner _runner;
    private readonly PostSchedulingService _posts;

    // DI activates this one: every parameter is a registered singleton (the greediest constructor it can fill)
    public SocialController(SocialStore store, SocialApi api, SocialScheduler scheduler, JobRunner runner, PostSchedulingService posts) : this(store, runner, posts) { }

    // Flows.cs constructs the page directly with its own services (outside this refactor); the scheduling gate is the feature's one, shared.
    // Internal, not public: DI must see exactly one applicable constructor (the one above, with the singleton injected).
    internal SocialController(SocialStore store, SocialApi api, SocialScheduler scheduler, JobRunner runner) : this(store, runner, new PostSchedulingService(store, api, scheduler, runner)) { }

    private SocialController(SocialStore store, JobRunner runner, PostSchedulingService posts) { _store = store; _runner = runner; _posts = posts; }

    // the calendar's move (CalendarController, outside this refactor) locks and compares through these names
    internal static Lock Scheduling => PostSchedulingService.Gate;
    internal static SocialPost? Double(List<SocialPost> have, SocialPost p, DateTimeOffset at, bool unasked = false) => PostSchedulingService.Double(have, p, at, unasked);
    internal static IActionResult Doubled(SocialPost old) => PostSchedulingService.Doubled(old);

    string CallbackUrl => $"{Request.Scheme}://{Request.Host}/api/social/youtube/callback";

    [HttpGet("accounts")]
    public IActionResult Accounts([FromServices] SocialSessions sessions)
    {
        var y = _store.Account("youtube"); var f = _store.Account("facebook");
        return Ok(new { youtube = y?.ContainsKey("refresh_token") == true, facebook = f?.GetValueOrDefault("name"), instagram = f?.ContainsKey("ig_id") == true,
            threads = _store.Account("threads")?.GetValueOrDefault("name"),
            sessions = new { youtube = y?.ContainsKey("refresh_token") == true ? sessions.Status("youtube") : null, facebook = sessions.Status("facebook"), threads = sessions.Status("threads") } });
    }

    /// <summary>The other machines running on this data folder now (OneDrive, a shared folder): { others: [computer names] }; the pages warn, posting goes on.</summary>
    [HttpGet("machines")]
    public IActionResult Machines() => Ok(new { others = _store.OtherMachines() });

    /// <summary>"Refresh now" on the Connect page: renews or checks the sign-in at once; answers its new state (never a token).</summary>
    [HttpPost("accounts/{platform}/refresh")]
    public async Task<IActionResult> RefreshNow(string platform, [FromServices] SocialSessions sessions) =>
        await sessions.RefreshNow(platform) is { } s ? Ok(s) : I18n.Bad("NOT_CONNECTED_CONNECTIONS_TAB", $"Chưa kết nối {platform} (trang Kết nối tài khoản)", platform);

    /// <summary>Saves the user's own OAuth client and returns the Google consent page address.</summary>
    [HttpPost("youtube")]
    public IActionResult YouTube(YouTubeClient c, [FromServices] SocialOAuthService oauth) => oauth.StartYouTube(c, CallbackUrl);

    [HttpGet("youtube/callback")]
    public async Task<IActionResult> Callback(string? code, string? state, string? error, [FromServices] SocialOAuthService oauth)
    {
        var text = await oauth.CompleteYouTube(code, state, error, CallbackUrl);
        return Content($"<meta charset=utf-8><p style=\"font-family:sans-serif\">{System.Net.WebUtility.HtmlEncode(text)}</p>", "text/html");
    }

    [HttpPost("facebook")]
    public Task<IActionResult> Facebook(FacebookPage p, [FromServices] SocialOAuthService oauth) => oauth.ConnectFacebook(p);

    [HttpPost("threads")]
    public Task<IActionResult> Threads(ThreadsToken t, [FromServices] SocialOAuthService oauth) => oauth.ConnectThreads(t);

    [HttpDelete("accounts/{platform}")]
    public IActionResult Disconnect(string platform) { _store.SetAccount(platform, null); return NoContent(); }

    [HttpGet("posts")]
    public IActionResult Posts([FromServices] SocialSessions sessions)
    {
        var risk = sessions.Risk(); // sessionRisk: a scheduled post whose account cannot post at its time
        return Ok(_store.Posts().Select(p => { p.SessionRisk = risk(p); return p; }).OrderByDescending(p => p.PublishAt));
    }

    /// <summary>Videos produced by earlier jobs, newest first, for the "what to post" list.</summary>
    [HttpGet("videos")]
    public IActionResult Videos() => Ok(_runner.Jobs.Values.Where(j => !j.Guest && j.Status == "done" && j.Files.ContainsKey("video"))
        .OrderByDescending(j => j.Created).Select(j => new { id = j.Id, name = j.Files["video"], created = j.Created }));

    /// <summary>Schedules a post; the same post within 10 minutes answers 409 POST_ALREADY_SCHEDULED unless again:true (PostSchedulingService.Schedule).</summary>
    [HttpPost("posts")]
    public IActionResult Schedule(PostRequest r) => _posts.Schedule(r);

    /// <summary>2.1 F1: YouTube uploads at once and publishes at publishAt (PostSchedulingService.PublishNow).</summary>
    [HttpPost("publish")]
    public IActionResult PublishNow(PostRequest r) => _posts.PublishNow(r);

    /// <summary>The workflow's post block and the Excel import: the checks of Schedule with nobody to ask (PostSchedulingService.Add).</summary>
    [NonAction]
    public IActionResult Add(PostRequest r) => _posts.Add(r);

    /// <summary>"Post now" for a missed or failed post; ?sure= and ?seen= as PostSchedulingService.Retry reads them.</summary>
    [HttpPost("posts/{id}/retry")]
    public IActionResult Retry(string id, [FromQuery] bool sure = false, [FromQuery] int? seen = null) => _posts.Retry(id, sure, seen);

    [HttpDelete("posts/{id}")]
    public IActionResult Delete(string id) => _store.Remove(id) ? NoContent() : I18n.Conflict("POSTING_CANNOT_DELETE", "Đang đăng, không xoá được");

    /// <summary>A new comment under a post that is online (PostSchedulingService.CommentNow).</summary>
    [HttpPost("posts/{id}/comment")]
    public Task<IActionResult> CommentNow(string id, CommentRequest r, [FromQuery] bool sure = false, [FromQuery] int? seen = null) => _posts.CommentNow(id, r, sure, seen);

    /// <summary>Adds a post already online, found by its link, and comments under it (PostSchedulingService.CommentByLink).</summary>
    [HttpPost("comment")]
    public Task<IActionResult> CommentByLink(CommentByLinkRequest r, [FromQuery] bool sure = false, [FromQuery] int? seen = null) => _posts.CommentByLink(r, sure, seen);

    [HttpGet("comment-defaults")]
    public IActionResult GetCommentDefaults() => Ok(_store.Defaults());

    [HttpPost("comment-defaults")]
    public IActionResult SaveCommentDefaults(CommentDefaults d) => _posts.SaveCommentDefaults(d);

    [HttpGet("affiliate")]
    public IActionResult Templates() => Ok(_store.Templates());

    [HttpPost("affiliate")]
    public IActionResult Save(AffiliateTemplate t)
    {
        if (string.IsNullOrWhiteSpace(t.Name) || string.IsNullOrWhiteSpace(t.Template)) return I18n.Bad("ENTER_NAME_LINK_TEMPLATE", "Nhập tên và mẫu link");
        _store.SetTemplate(new(t.Name.Trim(), t.Template.Trim(), (t.Disclosure ?? "").Trim()));
        return NoContent();
    }

    [HttpDelete("affiliate/{name}")]
    public IActionResult RemoveTemplate(string name) { _store.RemoveTemplate(name); return NoContent(); }

    [HttpPost("affiliate/link")]
    public IActionResult Link(AffiliateRequest r)
    {
        var t = _store.Templates().Find(x => x.Name == r.Template);
        if (t is null) return I18n.Bad("CHOOSE_A_LINK_TEMPLATE", "Chọn mẫu link");
        try { return Ok(new { link = SocialStore.Affiliate(t.Template, r.Url ?? "", r.Sub ?? ""), disclosure = t.Disclosure }); }
        catch (Exception e) when (e is ArgumentException or UriFormatException) { return I18n.Bad(e); }
    }
}
