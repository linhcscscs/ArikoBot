using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.Mvc.Filters;

public record YouTubeClient(string ClientId, string ClientSecret);
public record FacebookPage(string PageId, string Token);
public record ThreadsToken(string Token);
public record AffiliateRequest(string Template, string Url, string? Sub);
public record PostRequest(string[] Platforms, string? JobId, string? LocalPath, string Title, string? Description, string? Comment, string? Privacy,
    bool MadeForKids, bool Synthetic, DateTimeOffset? PublishAt, string? VideoUrl = null, Dictionary<string, string>? Comments = null,
    // a text of its own per platform; a platform not named (or named with an empty title) takes Title / Description
    Dictionary<string, string?>? Titles = null, Dictionary<string, string?>? Descriptions = null,
    bool Again = false); // Again: the user was told the same post is in the schedule already and wants one more
public record CommentRequest(string? Comment);
public record CommentByLinkRequest(string? Platform, string? Url, string? Comment);

/// <summary>Only the person at this machine may use the social accounts: loopback address AND loopback host name (DNS rebinding),
/// and not a request a tunnel or proxy on this machine passed on.</summary>
public class LocalOnlyAttribute : ActionFilterAttribute
{
    // what tunnels and reverse proxies add to a request they pass on (cloudflared, ngrok, Tailscale, Caddy, Apache, a configured nginx);
    // a browser, the app's own window and the pipeline never send them
    static readonly string[] PassedOn = ["X-Forwarded-For", "X-Forwarded-Host", "X-Forwarded-Proto", "Forwarded", "Via", "X-Real-IP", "CF-Connecting-IP", "CF-Ray", "True-Client-IP", "X-Original-Host"];

    /// <summary>The request came through a tunnel or proxy. Such a program connects from loopback and may rewrite Host to 127.0.0.1:
    /// whoever sent the request is not at this machine, whatever its address and Host say.</summary>
    public static bool Passed(HttpRequest r) => PassedOn.Any(r.Headers.ContainsKey);

    /// <summary>From the person at this machine: loopback address, loopback host name, not passed on.</summary>
    public static bool Here(HttpContext c) => c.Connection.RemoteIpAddress is { } ip && System.Net.IPAddress.IsLoopback(ip)
        && c.Request.Host.Host is "127.0.0.1" or "localhost" or "[::1]" && !Passed(c.Request);

    public override void OnActionExecuting(ActionExecutingContext c)
    {
        if (!Here(c.HttpContext))
            c.Result = I18n.Forbidden("ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED", "Chỉ dùng được trên chính máy chạy ứng dụng (mở bằng http://127.0.0.1).");
    }
}

/// <summary>
/// A file of the posting list held by another program (a sync tool, a backup, an editor) for longer than SafeFile tries: the request answers
/// 503 with the app's sentence instead of an empty 500. Nothing was stored (one write for all, SocialStore), so the same request sent again works.
/// </summary>
public class HeldFileAttribute : ExceptionFilterAttribute
{
    public override void OnException(ExceptionContext c)
    {
        if (c.Exception is not (IOException or UnauthorizedAccessException)) return;
        c.Result = I18n.Reply(503, "FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau");
        c.ExceptionHandled = true;
    }
}

[ApiController, Route("api/social"), LocalOnly, HeldFile]
public class SocialController(SocialStore store, SocialApi api, SocialScheduler scheduler, JobRunner runner) : ControllerBase
{
    // OAuth state -> PKCE verifier. A sign-in is finished within minutes or not at all: the address Google sends back (with the state) stays in the browser's history
    static readonly ConcurrentDictionary<string, (string Verifier, DateTime At)> Pending = new();
    static readonly TimeSpan PendingKept = TimeSpan.FromMinutes(20);
    const int MaxPending = 5;
    static readonly ConcurrentDictionary<string, bool> Commenting = new(); // post ids whose comment is being sent again
    internal static readonly object Scheduling = new(); // Schedule looks for the same post and adds in one step; the calendar's move looks and moves in it
    static readonly string[] VideoExt = [".mp4", ".mov", ".mkv", ".webm", ".avi", ".m4v"];
    static readonly string[] Known = ["youtube", "facebook", "instagram", "threads"];
    string CallbackUrl => $"{Request.Scheme}://{Request.Host}/api/social/youtube/callback";

    IActionResult? NotConnected(string p)
    {
        var a = store.Account(p == "instagram" ? "facebook" : p);
        return a is null || (p == "youtube" && !a.ContainsKey("refresh_token")) || (p == "instagram" && !a.ContainsKey("ig_id"))
            ? I18n.Bad("NOT_CONNECTED_CONNECTIONS_TAB", $"Chưa kết nối {p} (trang Kết nối tài khoản)", p) : null;
    }
    static IActionResult? TooLong(string platform, string comment) => (platform == "threads" ? PostText.Size(comment, PostText.For("threads")!) > 500 : comment.Length > 2000)
        ? I18n.Bad("COMMENT_MAX_2000_CHARACTERS_THREADS_500", "Bình luận tối đa 2000 ký tự (Threads 500)") : null;

    /// <summary>
    /// The text of a post against the platform's own limit (PostText.Limits, counted as the Post page counts it): the description, or for a platform
    /// without a title field the title and the description as they are joined when posting. Threads keeps its own sentence (in Plan).
    /// </summary>
    static IActionResult? TextTooLong(string platform, string title, string description)
    {
        if (platform == "threads" || PostText.For(platform) is not { } l) return null;
        var used = PostText.Size(l.HasTitle ? description : string.Join("\n\n", new[] { title, description }.Where(x => x != "")), l);
        if (used <= l.Description) return null;
        string max = l.Description.ToString(), has = used.ToString();
        return !l.HasTitle ? I18n.Bad("POST_TEXT_TOO_LONG", $"Bài cho {l.Name} (tiêu đề + mô tả) tối đa {max} ký tự, đang có {has}", l.Name, max, has)
            : l.Bytes ? I18n.Bad("POST_DESCRIPTION_TOO_LONG_BYTES", $"Mô tả cho {l.Name} tối đa {max} byte, đang có {has}", l.Name, max, has)
            : I18n.Bad("POST_DESCRIPTION_TOO_LONG", $"Mô tả cho {l.Name} tối đa {max} ký tự, đang có {has}", l.Name, max, has);
    }

    [HttpGet("accounts")]
    public IActionResult Accounts([FromServices] SocialSessions sessions)
    {
        var y = store.Account("youtube"); var f = store.Account("facebook");
        return Ok(new { youtube = y?.ContainsKey("refresh_token") == true, facebook = f?.GetValueOrDefault("name"), instagram = f?.ContainsKey("ig_id") == true,
            threads = store.Account("threads")?.GetValueOrDefault("name"),
            sessions = new { youtube = y?.ContainsKey("refresh_token") == true ? sessions.Status("youtube") : null, facebook = sessions.Status("facebook"), threads = sessions.Status("threads") } });
    }

    /// <summary>The other machines running on this data folder now (OneDrive, a shared folder): { others: [computer names] }; the pages warn, posting goes on.</summary>
    [HttpGet("machines")]
    public IActionResult Machines() => Ok(new { others = store.OtherMachines() });

    /// <summary>"Refresh now" on the Connect page: renews or checks the sign-in at once; answers its new state (never a token).</summary>
    [HttpPost("accounts/{platform}/refresh")]
    public async Task<IActionResult> RefreshNow(string platform, [FromServices] SocialSessions sessions) =>
        await sessions.RefreshNow(platform) is { } s ? Ok(s) : I18n.Bad("NOT_CONNECTED_CONNECTIONS_TAB", $"Chưa kết nối {platform} (trang Kết nối tài khoản)", platform);

    /// <summary>Saves the user's own OAuth client and returns the Google consent page address.</summary>
    [HttpPost("youtube")]
    public IActionResult YouTube(YouTubeClient c)
    {
        if (string.IsNullOrWhiteSpace(c.ClientId) || string.IsNullOrWhiteSpace(c.ClientSecret)) return I18n.Bad("ENTER_CLIENT_ID_CLIENT_SECRET", "Nhập Client ID và Client secret");
        // the sign-in already stored stays until the new consent succeeds (the same client only: another client's token is useless)
        var a = store.Account("youtube") is { } old && old.GetValueOrDefault("client_id") == c.ClientId.Trim() ? old : [];
        a["client_id"] = c.ClientId.Trim(); a["client_secret"] = c.ClientSecret.Trim();
        store.SetAccount("youtube", a);
        var state = Convert.ToHexString(RandomNumberGenerator.GetBytes(16));
        var verifier = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
        Pending[state] = (verifier, DateTime.UtcNow);
        foreach (var stale in Pending.OrderByDescending(p => p.Value.At).Where((p, i) => i >= MaxPending || DateTime.UtcNow - p.Value.At > PendingKept).ToList()) Pending.TryRemove(stale.Key, out _);
        var challenge = Convert.ToBase64String(SHA256.HashData(Encoding.ASCII.GetBytes(verifier))).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        var q = new Dictionary<string, string>
        {
            ["client_id"] = c.ClientId.Trim(), ["redirect_uri"] = CallbackUrl, ["response_type"] = "code", ["access_type"] = "offline", ["prompt"] = "consent",
            ["scope"] = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.force-ssl",
            ["state"] = state, ["code_challenge"] = challenge, ["code_challenge_method"] = "S256",
        };
        return Ok(new { url = api.GoogleAuth + "?" + string.Join('&', q.Select(kv => kv.Key + "=" + Uri.EscapeDataString(kv.Value))) });
    }

    [HttpGet("youtube/callback")]
    public async Task<IActionResult> Callback(string? code, string? state, string? error, [FromServices] SocialSessions sessions)
    {
        ContentResult Page(string text) => Content($"<meta charset=utf-8><p style=\"font-family:sans-serif\">{System.Net.WebUtility.HtmlEncode(text)}</p>", "text/html");
        if (state is null || !Pending.TryRemove(state, out var begun) || DateTime.UtcNow - begun.At > PendingKept) return Page("Phiên đăng nhập không hợp lệ. Bấm Kết nối lại trong ứng dụng.");
        var a = store.Account("youtube");
        if (code is null || a is null) return Page("Google báo: " + (error ?? "không có mã đăng nhập"));
        try
        {
            var t = await api.Token(new() { ["grant_type"] = "authorization_code", ["code"] = code, ["code_verifier"] = begun.Verifier, ["redirect_uri"] = CallbackUrl,
                ["client_id"] = a["client_id"], ["client_secret"] = a["client_secret"] });
            a["refresh_token"] = (string?)t["refresh_token"] ?? throw new Exception("Google không trả refresh token").With("GOOGLE_DID_NOT_RETURN_REFRESH_TOKEN");
            sessions.Connected("youtube", a, t);
            store.SetAccount("youtube", a);
        }
        catch (Exception e) { return Page("Không đăng nhập được: " + e.Message); }
        return Page("Đã kết nối YouTube. Đóng tab này và quay lại ứng dụng.");
    }

    [HttpPost("facebook")]
    public async Task<IActionResult> Facebook(FacebookPage p, [FromServices] SocialSessions sessions)
    {
        if (!System.Text.RegularExpressions.Regex.IsMatch(p.PageId ?? "", @"^\d{3,30}$") || string.IsNullOrWhiteSpace(p.Token)) return I18n.Bad("PAGE_ID_STRING_DIGITS_TOKEN_CANNOT", "Page ID là dãy số; token không được trống");
        try
        {
            var (name, ig) = await api.FacebookPageInfo(p.PageId!, p.Token.Trim());
            var account = new Dictionary<string, string> { ["page_id"] = p.PageId!, ["token"] = p.Token.Trim(), ["name"] = name };
            if (ig is not null) account["ig_id"] = ig;
            sessions.Connected("facebook", account);
            store.SetAccount("facebook", account);
            return Ok(new { name, instagram = ig is not null });
        }
        catch (Exception e) { return I18n.Bad(e); }
    }

    [HttpPost("threads")]
    public async Task<IActionResult> Threads(ThreadsToken t, [FromServices] SocialSessions sessions)
    {
        if (string.IsNullOrWhiteSpace(t.Token)) return I18n.Bad("ENTER_TOKEN", "Nhập token");
        try
        {
            var (id, name) = await api.ThreadsUser(t.Token.Trim());
            var account = new Dictionary<string, string> { ["user_id"] = id, ["token"] = t.Token.Trim(), ["name"] = name };
            sessions.Connected("threads", account);
            store.SetAccount("threads", account);
            return Ok(new { name });
        }
        catch (Exception e) { return I18n.Bad(e); }
    }

    [HttpDelete("accounts/{platform}")]
    public IActionResult Disconnect(string platform) { store.SetAccount(platform, null); return NoContent(); }

    [HttpGet("posts")]
    public IActionResult Posts([FromServices] SocialSessions sessions)
    {
        var risk = sessions.Risk(); // sessionRisk: a scheduled post whose account cannot post at its time
        return Ok(store.Posts().Select(p => { p.SessionRisk = risk(p); return p; }).OrderByDescending(p => p.PublishAt));
    }

    /// <summary>Videos produced by earlier jobs, newest first, for the "what to post" list.</summary>
    [HttpGet("videos")]
    public IActionResult Videos() => Ok(runner.Jobs.Values.Where(j => !j.Guest && j.Status == "done" && j.Files.ContainsKey("video"))
        .OrderByDescending(j => j.Created).Select(j => new { id = j.Id, name = j.Files["video"], created = j.Created }));

    /// <summary>
    /// The Post page and the window. The same post twice (a second press, a second tab, the window beside the web page) is refused: a post of the same
    /// platform, video and title that is scheduled, being posted or online, asked for within 10 minutes of this one's time, answers 409
    /// POST_ALREADY_SCHEDULED (args: platform name, title, its time, its id) and nothing is added, unless the request says again:true. "Post now" counts
    /// as asked for at this moment, and a post keeps the time it was asked for after it went online: "now" pressed twice within 10 minutes is refused too.
    /// The look and the write are one locked step: requests that come together schedule one. A post that failed or was missed is no double,
    /// except one whose result is unknown (SocialPost.Unsure): it may be online.
    /// </summary>
    [HttpPost("posts")]
    public IActionResult Schedule(PostRequest r)
    {
        if (Plan(r, out var posts) is { } no) return no;
        lock (Scheduling)
        {
            if (!r.Again && store.Posts() is var have && posts.Select(p => Double(have, p, p.PublishAt)).FirstOrDefault(x => x is not null) is { } old) return Doubled(old);
            store.Add(posts);
        }
        return Accepted();
    }

    /// <summary>
    /// 2.1 F1 "hẹn giờ công khai" for YouTube: the video is uploaded at once and the platform publishes it at publishAt (SocialApi.Upload sends status.publishAt
    /// with the privacy and the synthetic declaration as asked). The time is required and must still lie ahead (PUBLISH_TIME_IN_PAST). Everything else follows
    /// Schedule, its double check included: the same post asked again stays one upload (POST_ALREADY_SCHEDULED), a result that is unknown is never sent twice
    /// by itself, and "post now" (Retry) clears the flag and posts the video then. YouTube only: no other platform here schedules.
    /// </summary>
    [HttpPost("publish")]
    public IActionResult PublishNow(PostRequest r)
    {
        var platforms = (r.Platforms ?? []).Distinct().ToArray();
        if (platforms.Length == 0) platforms = ["youtube"]; // the page may leave it implied: this endpoint is YouTube's schedule
        if (platforms.Any(p => !Known.Contains(p))) return I18n.Bad("CHOOSE_WHERE_TO_POST", "Chọn nơi đăng");
        if (platforms.Any(p => p != "youtube")) return I18n.Bad("SCHEDULE_ON_PLATFORM_YOUTUBE_ONLY", "Chỉ YouTube nhận bài hẹn giờ ngay khi tải lên");
        // a minute ahead at least: between the check here and the upload the scheduler starts, minutes may pass, and YouTube refuses a publishAt of the past
        if (r.PublishAt is not { } at || at <= DateTimeOffset.Now.AddMinutes(1)) return I18n.Bad("PUBLISH_TIME_IN_PAST", "Giờ hẹn đăng phải còn ở tương lai (ít nhất một phút nữa)");
        r = r with { Platforms = platforms, PublishAt = at };
        if (Plan(r, out var posts) is { } no) return no;
        foreach (var p in posts) p.PlatformScheduled = true;
        lock (Scheduling) // the look and the write in one step, as Schedule: requests that come together upload one video
        {
            if (!r.Again && store.Posts() is var have && posts.Select(p => Double(have, p, p.PublishAt)).FirstOrDefault(x => x is not null) is { } old) return Doubled(old);
            store.Add(posts);
        }
        return Accepted();
    }

    /// <summary>
    /// The post in the list that p, at the time at, would be a second copy of (the rule of Schedule); p itself, when it is in the list, is not its own double.
    /// The video file counts only where it is posted: Threads takes text and an address, so a file named in one request and not in the other is the same post.
    /// unasked: the caller has nobody to ask and refuses (Add, Excel's check). There a Threads post, which no file tells apart, with another text or
    /// another address is another post: a refusal would lose it (each item of a triggered run under one title, the rows of a sheet).
    /// </summary>
    internal static SocialPost? Double(List<SocialPost> have, SocialPost p, DateTimeOffset at, bool unasked = false) => have.Find(x => x.Id != p.Id && x.Platform == p.Platform && SameTitle(x.Title, p.Title)
        && (x.Status is "scheduled" or "uploading" or "done" || x.Unsure) && (x.PublishAt - at).Duration() <= TimeSpan.FromMinutes(10) && (p.Platform == "threads" || SameFile(x.Video, p.Video))
        && (!unasked || p.Platform != "threads" || (x.Description ?? "") == p.Description && (x.VideoUrl ?? "") == p.VideoUrl));

    internal static IActionResult Doubled(SocialPost old)
    {
        string name = PostText.For(old.Platform)?.Name ?? old.Platform, time = old.PublishAt.ToLocalTime().ToString("yyyy-MM-ddTHH:mm:sszzz");
        return I18n.Conflict("POST_ALREADY_SCHEDULED", $"Bài này đã có trong lịch đăng: {name} · {old.Title}, lúc {time}", name, old.Title, time, old.Id);
    }

    /// <summary>
    /// The same file however its path is written: / or \, a "." folder, a doubled separator, capitals ("" = no file, Threads), and by whatever road
    /// it is reached: a folder link (junction, symbolic link), a subst drive, a short name. For that the file is opened and Windows is asked where it
    /// really is; a file that is gone or cannot be opened is compared by its path as written.
    /// </summary>
    static bool SameFile(string a, string b)
    {
        static string Full(string p) { try { return p == "" ? p : Path.GetFullPath(p); } catch (Exception e) when (e is ArgumentException or NotSupportedException or PathTooLongException) { return p; } }
        string x = Full(a), y = Full(b);
        return string.Equals(x, y, StringComparison.OrdinalIgnoreCase) || x != "" && y != "" && Real(x) is { } rx && string.Equals(rx, Real(y), StringComparison.OrdinalIgnoreCase);
    }

    [System.Runtime.InteropServices.DllImport("kernel32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)]
    static extern uint GetFinalPathNameByHandle(Microsoft.Win32.SafeHandles.SafeFileHandle file, StringBuilder path, uint size, uint flags);

    /// <summary>Where Windows says the file is once every link on the way is followed; null when it cannot be opened (gone, in use by a writer) or not on Windows.</summary>
    static string? Real(string path)
    {
        if (!OperatingSystem.IsWindows()) return null;
        try
        {
            using var file = System.IO.File.OpenHandle(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            var name = new StringBuilder(1024);
            var length = GetFinalPathNameByHandle(file, name, (uint)name.Capacity, 0);
            return length > 0 && length < name.Capacity ? name.ToString() : null;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or ArgumentException or NotSupportedException) { return null; }
    }

    /// <summary>The same title however it was typed: marks composed or apart (NFC/NFD), characters nobody sees, one space or several. Capitals count: other letters are another title.</summary>
    internal static bool SameTitle(string a, string b) => a == b || TitleKey(a) == TitleKey(b);

    internal static string TitleKey(string t)
    {
        try { t = t.Normalize(); } catch (ArgumentException) { } // half a surrogate pair: compared as it is
        return System.Text.RegularExpressions.Regex.Replace(System.Text.RegularExpressions.Regex.Replace(t, "[\u200B-\u200D\u2060\uFEFF]", ""), @"\s+", " ").Trim();
    }

    /// <summary>
    /// The Excel import and the workflow's post block. Nobody is there to be asked, so the same post (Double, the rule of Schedule) is refused with
    /// POST_ALREADY_SCHEDULED and nothing is added, unless the caller says again: a run the user started by hand posts what its workflow says.
    /// The look and the store step are in the lock of Schedule and of the calendar's move: none of them looks at the list while another one is between its look and its write.
    /// </summary>
    [NonAction]
    public IActionResult Add(PostRequest r)
    {
        if (Plan(r, out var posts) is { } no) return no;
        lock (Scheduling)
        {
            if (!r.Again && store.Posts() is var have && posts.Select(p => Double(have, p, p.PublishAt, true)).FirstOrDefault(x => x is not null) is { } old) return Doubled(old);
            store.Add(posts); // one write for all platforms: a workflow block that tries again after an error never doubles the ones written
        }
        return Accepted();
    }

    /// <summary>The checks of Add and the posts it would store (one per platform), storing nothing; the refusal, or null. Excel's check uses it alone.</summary>
    internal IActionResult? Plan(PostRequest r, out List<SocialPost> posts)
    {
        posts = [];
        string? video = null;
        if (!string.IsNullOrEmpty(r.JobId))
        {
            if (runner.Jobs.TryGetValue(r.JobId, out var j) && !j.Guest && j.Files.TryGetValue("video", out var name)) video = Path.Combine(runner.DataDir, j.Id, "out", name);
        }
        else if (r.LocalPath is { Length: > 0 } lp)
        {
            lp = lp.Trim().Trim('"');
            if (LocalPath.Ok(lp) && !lp.Split('\\', '/').Contains("..") && VideoExt.Contains(Path.GetExtension(lp).ToLowerInvariant())) video = lp;
        }
        var platforms = (r.Platforms ?? []).Distinct().ToArray();
        if (platforms.Length == 0 || platforms.Any(p => !Known.Contains(p))) return I18n.Bad("CHOOSE_WHERE_TO_POST", "Chọn nơi đăng");
        string CommentOf(string p) => (r.Comments?.GetValueOrDefault(p) ?? "").Trim() is { Length: > 0 } own ? own : (r.Comment ?? "").Trim(); // an empty override = the common text
        var needsFile = platforms.Any(p => p != "threads"); // Threads takes text and public addresses only
        if (needsFile && (video is null || !System.IO.File.Exists(video))) return I18n.Bad("VIDEO_FILE_NOT_FOUND_CHOOSE_FROM", "Không thấy file video (chọn từ danh sách hoặc nhập đường dẫn đầy đủ)");
        // every platform is checked with the text it will carry before anything is stored: one refused, none scheduled
        string TitleOf(string p) => (r.Titles?.GetValueOrDefault(p) ?? "").Trim() is { Length: > 0 } own ? own : (r.Title ?? "").Trim();
        string DescriptionOf(string p) => (r.Descriptions is { } d && d.TryGetValue(p, out var own) ? own ?? "" : r.Description ?? "").Trim(); // named, even empty = its own text
        if (platforms.Select(TitleOf).Any(t => t.Length is 0 or > 100 || t.IndexOfAny(['<', '>']) >= 0)) return I18n.Bad("TITLE_1_100_CHARACTERS_NO", "Tiêu đề: 1–100 ký tự, không có < >");
        if (platforms.Any(p => PostText.For(p)?.NoAngle == true && DescriptionOf(p).IndexOfAny(['<', '>']) >= 0))
            return I18n.Bad("YOUTUBE_DESCRIPTION_NO_ANGLE_BRACKETS", "Mô tả cho YouTube không được có < >");
        foreach (var p in platforms) if (NotConnected(p) is { } no) return no;
        var videoUrl = platforms.Contains("threads") ? (r.VideoUrl ?? "").Trim() : "";
        if (videoUrl != "" && !(Uri.TryCreate(videoUrl, UriKind.Absolute, out var vu) && vu.Scheme == "https")) return I18n.Bad("VIDEO_LINK_THREADS_MUST_HTTPS", "Link video cho Threads phải là https://");
        if (platforms.Contains("threads") && PostText.For("threads") is { } th && (PostText.Size(TitleOf("threads") + "\n\n" + DescriptionOf("threads"), th) > th.Description || PostText.Size(CommentOf("threads"), th) > th.Description))
            return I18n.Bad("THREADS_LIMITS_POSTS_TITLE_DESCRIPTION_COMMENTS", "Threads giới hạn 500 ký tự cho bài (tiêu đề + mô tả) và cho bình luận");
        foreach (var p in platforms) if ((TooLong(p, CommentOf(p)) ?? TextTooLong(p, TitleOf(p), DescriptionOf(p))) is { } bad) return bad;
        var privacy = r.Privacy is "private" or "unlisted" ? r.Privacy : "public";
        var at = r.PublishAt ?? DateTimeOffset.Now;
        if (at < DateTimeOffset.Now.AddMinutes(-5)) return I18n.Bad("POST_TIME_HAS_PASSED", "Giờ đăng đã qua");
        posts = [.. platforms.Select(p => new SocialPost
        {
            Id = Guid.NewGuid().ToString("N")[..12], Platform = p, Video = video ?? "", VideoUrl = videoUrl, Title = TitleOf(p), Description = DescriptionOf(p),
            Comment = CommentOf(p), Privacy = privacy, MadeForKids = r.MadeForKids, Synthetic = r.Synthetic, PublishAt = at,
        })];
        return null;
    }

    /// <summary>
    /// "Post now" for a missed or failed post: the user asked for it, so it goes back into the queue. A post that may already be
    /// online (SocialPost.Unsure) needs ?sure=true, given once the user checked the page: an older client gets its "check the page" 409.
    /// ?seen= the post's "tries" as the client showed it: 409 POST_TRIED_AGAIN_SINCE_RELOAD when it was sent again since (a stale tab
    /// confirming an older try). Without seen, sure=true alone works as before.
    /// </summary>
    [HttpPost("posts/{id}/retry")]
    public IActionResult Retry(string id, [FromQuery] bool sure = false, [FromQuery] int? seen = null)
    {
        IActionResult? refused = null;
        SocialPost? comment = null;
        bool found;
        // checked and changed in one locked step (as Bots.Retry): two "sure" clicks close together, or the web page and the window, never send twice
        try
        {
            found = store.Update(id, x =>
            {
                // before the comment branch too: a first comment whose answer was lost may be online, so it is not sent twice either
                if (Unchecked(x, sure, seen) is { } no) refused = no;
                else if (x.Status == "done" && x.CommentStatus == "error") // never upload twice
                {
                    // a second click while the first is on its way must not publish the comment twice; freed only after its result is written
                    // no result from here on, as a first comment on its way: the app closed before the answer, it is "check the page" at the next start
                    // (SocialScheduler, CutComment). Left as the failure it was, a plain retry sent a comment that may be online a second time
                    if (Commenting.TryAdd(id, true)) { comment = x; x.CommentStatus = ""; }
                }
                else if (x.Status is not ("error" or "missed")) refused = I18n.Conflict("POST_NOT_STATE_CAN_REPOSTED", "Bài này không ở trạng thái đăng lại được");
                // the list went back to an older copy and this post was sent since (SocialStore.StartedSince): it becomes a "check the page" post, sent again only with sure
                else if (!sure && store.StartedSince(x)) { x.Status = "error"; x.SetError(SocialStore.Restored()); refused = I18n.Conflict(SocialStore.Restored()); }
                else
                {
                    // the mark cannot be taken away (the folder outside the data folder is read-only, the file is held): the post stays as it is and
                    // can be confirmed again once it can be written. Queued all the same it would only come back as "check the page"
                    try { if (sure) store.SetStarted(id, null); }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                    {
                        refused = I18n.Reply(503, "POST_STATE_NOT_WRITABLE", "Chưa ghi được file trạng thái trên máy này nên bài chưa được xếp lại. Thử lại sau.");
                        return;
                    }
                    // "post now": its time is this moment, so a YouTube post scheduled on the platform (2.1 F1) loses the schedule and goes up as it is
                    x.Status = "scheduled"; x.PublishAt = DateTimeOffset.Now; x.PlatformScheduled = false; x.SetError(null);
                }
            });
        }
        catch { if (comment is not null) Commenting.TryRemove(id, out _); throw; }
        if (!found) return NotFound();
        if (comment is not null) _ = scheduler.TryComment(comment).ContinueWith(_ => Commenting.TryRemove(id, out bool _));
        return refused ?? Accepted();
    }

    /// <summary>The refusal for a post that may be online already (SocialPost.Unsure) when the client does not say "sure", or says it for an older try (seen); else null.</summary>
    static IActionResult? Unchecked(SocialPost x, bool sure, int? seen) =>
        seen is { } s && s != x.Tries ? I18n.Conflict("POST_TRIED_AGAIN_SINCE_RELOAD", "Bài này đã được gửi lại sau lúc bạn xem. Tải lại danh sách và kiểm tra trên trang trước khi đăng lại.")
        : x.Unsure && !sure ? I18n.Conflict(new I18nText(x.Error ?? "", x.ErrorCode, x.ErrorArgs)) : null;

    [HttpDelete("posts/{id}")]
    public IActionResult Delete(string id) => store.Remove(id) ? NoContent() : I18n.Conflict("POSTING_CANNOT_DELETE", "Đang đăng, không xoá được");

    /// <summary>
    /// A new comment under a post that is online; answers the post, whose commentStatus/error tell how it went. A post whose last comment may be
    /// online already (its result is unknown) takes another one only with ?sure=true, and ?seen= as Retry reads them: else its "check the page" 409.
    /// </summary>
    [HttpPost("posts/{id}/comment")]
    public async Task<IActionResult> CommentNow(string id, CommentRequest r, [FromQuery] bool sure = false, [FromQuery] int? seen = null)
    {
        var post = store.Posts().Find(p => p.Id == id);
        if (post is null) return NotFound();
        if (post.Status != "done" || string.IsNullOrEmpty(post.RemoteId)) return I18n.Conflict("POST_NOT_ONLINE_YET_CANNOT_COMMENT", "Bài chưa đăng xong, chưa bình luận được");
        var text = (r.Comment ?? "").Trim();
        if (text == "") return I18n.Bad("ENTER_COMMENT", "Nhập bình luận");
        return TooLong(post.Platform, text) ?? NotConnected(post.Platform) ?? await Send(post, text, sure, seen);
    }

    /// <summary>Adds a post that is already online, found by its link, to the list; comments under it when a comment is given.</summary>
    [HttpPost("comment")]
    public async Task<IActionResult> CommentByLink(CommentByLinkRequest r, [FromQuery] bool sure = false, [FromQuery] int? seen = null)
    {
        var platform = r.Platform ?? "";
        if (!Known.Contains(platform)) return I18n.Bad("CHOOSE_WHERE_TO_POST", "Chọn nơi đăng");
        if (SocialApi.PostUrl(platform, r.Url ?? "") is not { } url) return I18n.Bad("POST_LINK_MUST_BE_HTTPS_OF_PLATFORM", $"Link bài phải là https:// của {platform}", platform);
        var text = (r.Comment ?? "").Trim();
        if ((TooLong(platform, text) ?? NotConnected(platform)) is { } bad) return bad;
        (string Id, string Link) found;
        try { found = await api.FindPost(platform, url); }
        catch (Exception e) { return I18n.Bad(e); }
        var post = store.Keep(new SocialPost
        {
            Id = Guid.NewGuid().ToString("N")[..12], Platform = platform, Status = "done", RemoteId = found.Id, Link = found.Link != "" ? found.Link : url.AbsoluteUri,
            Added = true, PublishAt = DateTimeOffset.Now,
        });
        return text == "" ? Ok(post) : await Send(post, text, sure, seen); // a post already in the list may be an unsure one
    }

    async Task<IActionResult> Send(SocialPost post, string text, bool sure, int? seen)
    {
        if (!Commenting.TryAdd(post.Id, true)) return I18n.Conflict("COMMENT_ALREADY_BEING_SENT", "Bình luận đang được gửi");
        try
        {
            // looked at and changed in one locked step, as Retry: two "sure" presses close together send one comment (the second meets Commenting or a newer try)
            IActionResult? refused = null;
            store.Update(post.Id, x =>
            {
                // a comment and no result yet: the post's first comment is on its way (the scheduler sends it without Commenting), a second one beside it would double it
                if (x.Comment != "" && x.CommentStatus == "") refused = I18n.Conflict("COMMENT_ALREADY_BEING_SENT", "Bình luận đang được gửi");
                else if ((refused = Unchecked(x, sure, seen)) is null) { x.Comment = text; x.CommentStatus = ""; }
            });
            if (refused is not null) return refused;
            post.Comment = text;
            await scheduler.TryComment(post);
        }
        finally { Commenting.TryRemove(post.Id, out _); }
        return Ok(store.Posts().Find(p => p.Id == post.Id));
    }

    [HttpGet("comment-defaults")]
    public IActionResult GetCommentDefaults() => Ok(store.Defaults());

    [HttpPost("comment-defaults")]
    public IActionResult SaveCommentDefaults(CommentDefaults d)
    {
        var own = (d.Platforms ?? []).ToDictionary(kv => kv.Key, kv => (kv.Value ?? "").Trim());
        if (own.Keys.Any(p => !Known.Contains(p))) return I18n.Bad("CHOOSE_WHERE_TO_POST", "Chọn nơi đăng");
        var common = (d.Comment ?? "").Trim();
        if ((TooLong("", common) ?? own.Select(kv => TooLong(kv.Key, kv.Value)).FirstOrDefault(x => x is not null)) is { } bad) return bad;
        store.SetDefaults(new() { Comment = common, Platforms = own.Where(kv => kv.Value != "").ToDictionary() });
        return NoContent();
    }

    [HttpGet("affiliate")]
    public IActionResult Templates() => Ok(store.Templates());

    [HttpPost("affiliate")]
    public IActionResult Save(AffiliateTemplate t)
    {
        if (string.IsNullOrWhiteSpace(t.Name) || string.IsNullOrWhiteSpace(t.Template)) return I18n.Bad("ENTER_NAME_LINK_TEMPLATE", "Nhập tên và mẫu link");
        store.SetTemplate(new(t.Name.Trim(), t.Template.Trim(), (t.Disclosure ?? "").Trim()));
        return NoContent();
    }

    [HttpDelete("affiliate/{name}")]
    public IActionResult RemoveTemplate(string name) { store.RemoveTemplate(name); return NoContent(); }

    [HttpPost("affiliate/link")]
    public IActionResult Link(AffiliateRequest r)
    {
        var t = store.Templates().Find(x => x.Name == r.Template);
        if (t is null) return I18n.Bad("CHOOSE_A_LINK_TEMPLATE", "Chọn mẫu link");
        try { return Ok(new { link = SocialStore.Affiliate(t.Template, r.Url ?? "", r.Sub ?? ""), disclosure = t.Disclosure }); }
        catch (Exception e) when (e is ArgumentException or UriFormatException) { return I18n.Bad(e); }
    }
}
