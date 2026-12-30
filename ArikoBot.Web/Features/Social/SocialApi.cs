using System.Net.Http.Headers;
using System.Net.Http.Json;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

/// <summary>Official APIs only: YouTube Data API v3, Facebook / Instagram Graph API, Threads API. Base URLs are configurable for testing.</summary>
public sealed class SocialApi(SocialStore store, SocialSessions sessions, IConfiguration cfg)
{
    // never follows a redirect: a 307/308 would send the whole request again, with the token in its form, to wherever the answer points
    static readonly HttpClient Http = new(new SocketsHttpHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromHours(3) };
    // for the calls that publish (Final): each on its own new connection. A kept connection that died before the first byte of the answer is
    // a reason for the client to send the request again by itself, and a post or comment must reach the platform once
    static readonly HttpClient Once = new(new SocketsHttpHandler { AllowAutoRedirect = false, PooledConnectionLifetime = TimeSpan.Zero }) { Timeout = TimeSpan.FromHours(3) };
    string Base(string key, string def) => cfg["VideoTranslator:Social:" + key] is { Length: > 0 } v ? v.TrimEnd('/') : def;
    public string GoogleAuth => Base("GoogleAuth", "https://accounts.google.com/o/oauth2/v2/auth");
    string GoogleToken => Base("GoogleToken", "https://oauth2.googleapis.com/token");
    string Google => Base("GoogleApi", "https://www.googleapis.com");
    string Graph => Base("GraphApi", "https://graph.facebook.com");
    string GraphVideo => Base("GraphVideoApi", "https://graph-video.facebook.com");
    string RUpload => Base("RUploadApi", "https://rupload.facebook.com");
    string Threads => Base("ThreadsApi", "https://graph.threads.net") + "/v1.0";
    TimeSpan Poll => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:PollSeconds"], out var s) && s > 0 ? s : 10);

    async Task<JsonNode> Get(string url, string token) => await Read(await Http.SendAsync(Bearer(HttpMethod.Get, url, token)));
    static FormUrlEncodedContent Form((string Key, string Value)[] fields) => new(fields.Select(f => KeyValuePair.Create(f.Key, f.Value)));
    static async Task<string> PostForm(string url, params (string Key, string Value)[] fields) => (string)(await Read(await Http.PostAsync(url, Form(fields))))["id"]!;
    static async Task<string> PublishForm(string url, params (string Key, string Value)[] fields) => Id(await Final(() => Once.PostAsync(url, Form(fields))));

    /// <summary>
    /// The id in the answer of a call that published, read without a cast that can throw: the post is online whatever stands there (a number, nothing,
    /// a list), and an exception after the 2xx made it a plain failure that "post now" sends a second time.
    /// </summary>
    static string Id(JsonNode answer) => answer is JsonObject o && o["id"] is JsonValue v ? v.TryGetValue<string>(out var s) ? s : v.ToString() : null!;

    /// <summary>
    /// The call that puts a post or comment online. Without a clear answer (the network dropped, a time-out, a 5xx) it may have worked:
    /// the error then says to check the page before posting again. A connection never made, a refusal (4xx) or a redirect that asks for
    /// the same request elsewhere (307/308: it was not processed there, and it is not followed) is a plain failure. A 301, 302 or 303 does
    /// not say that: 303 "see other" is the answer of a POST that was processed. Not every 4xx is a refusal: 408, 409 and 429 do not
    /// say that nothing was done, and Meta answers 400 with "is_transient": true for a request that may still have gone through
    /// (also written 1 or "true": read as true, the side on which nothing is sent twice).
    /// </summary>
    static async Task<JsonNode> Final(Func<Task<HttpResponseMessage>> send)
    {
        var status = 0;
        try
        {
            using var r = await send();
            var code = (int)r.StatusCode;
            status = code is 301 or 302 or 303 or 408 or 409 or 429 || code is >= 400 and < 500 && Transient(await r.Content.ReadAsStringAsync()) ? 0 : code;
            return await Read(r);
        }
        catch (Exception e) when (status is 0 or < 300 or >= 500 && e is not HttpRequestException
            { HttpRequestError: HttpRequestError.NameResolutionError or HttpRequestError.ConnectionError or HttpRequestError.SecureConnectionError or HttpRequestError.ProxyTunnelError })
        {
            throw new Exception($"Không rõ đã đăng được chưa ({e.Message}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", e).With("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", e.Message);
        }
    }

    static bool Transient(string body)
    {
        try
        {
            return JsonNode.Parse(body) is JsonObject j && j["error"] is JsonObject e && e["is_transient"] is JsonValue v
                && (v.TryGetValue<bool>(out var yes) ? yes : v.TryGetValue<double>(out var n) ? n != 0 : v.TryGetValue<string>(out var s) && s.Trim().ToLowerInvariant() is "true" or "1");
        }
        catch (JsonException) { return false; }
    }

    /// <summary>
    /// Meta processes a video before it can be published: wait for FINISHED. A container that reads PUBLISHED before the app published it is
    /// online by the platform's word: published again it is a second post, and a refused publication was a plain failure that "post now" sent again.
    /// </summary>
    async Task WaitReady(string url, string field, string token)
    {
        for (var end = DateTime.UtcNow.AddMinutes(15); DateTime.UtcNow < end; await Task.Delay(Poll))
        {
            var state = (string?)(await Get(url, token))[field];
            if (state is "FINISHED") return;
            if (state is "PUBLISHED") throw new Exception($"Không rõ đã đăng được chưa ({state}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.").With("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", state);
            if (state is "ERROR" or "EXPIRED") throw new Exception("Máy chủ không xử lý được video (kiểm tra định dạng, độ dài, dung lượng)").With("SERVER_COULD_NOT_PROCESS_VIDEO_CHECK");
        }
        throw new Exception("Chờ máy chủ xử lý video quá 15 phút").With("SERVER_TOOK_OVER_15_MINUTES_PROCESS");
    }

    async Task<string> Instagram(SocialPost p)
    {
        var fb = store.Account("facebook"); var ig = fb?.GetValueOrDefault("ig_id") ?? throw new Exception("Trang Facebook chưa liên kết Instagram").With("FACEBOOK_PAGE_NOT_LINKED_INSTAGRAM");
        var token = await sessions.Token("facebook");
        var caption = string.Join("\n\n", new[] { p.Title, p.Description }.Where(x => x != ""));
        var made = await Read(await Http.PostAsync($"{Graph}/{ig}/media", new FormUrlEncodedContent(new Dictionary<string, string>
        { ["media_type"] = "REELS", ["upload_type"] = "resumable", ["caption"] = caption, ["access_token"] = token })));
        var id = (string)made["id"]!;
        var target = (string?)made["uri"] ?? $"{RUpload}/ig-api-upload/{id}";
        if (!target.StartsWith(RUpload + "/", StringComparison.OrdinalIgnoreCase)) throw new Exception("Địa chỉ tải lên lạ, không gửi token tới đó: " + target).With("UNEXPECTED_UPLOAD_ADDRESS_NOT_SENDING_TOKEN", target);
        await using (var file = File.OpenRead(p.Video))
        {
            var req = new HttpRequestMessage(HttpMethod.Post, target) { Content = new StreamContent(file) };
            req.Headers.TryAddWithoutValidation("Authorization", "OAuth " + token);
            req.Headers.Add("offset", "0");
            req.Headers.Add("file_size", file.Length.ToString());
            await Read(await Http.SendAsync(req));
        }
        await WaitReady($"{Graph}/{id}?fields=status_code", "status_code", token);
        return await PublishForm($"{Graph}/{ig}/media_publish", ("creation_id", id), ("access_token", token));
    }

    /// <summary>A Threads post or (replyTo) reply.</summary>
    async Task<string> Thread(string text, string videoUrl, string? replyTo)
    {
        var a = store.Account("threads") ?? throw new Exception("Chưa kết nối Threads").With("THREADS_NOT_CONNECTED");
        var token = await sessions.Token("threads");
        var fields = new List<(string, string)> { ("text", text), ("access_token", token), ("media_type", videoUrl == "" ? "TEXT" : "VIDEO") };
        if (videoUrl != "") fields.Add(("video_url", videoUrl));
        if (replyTo is not null) fields.Add(("reply_to_id", replyTo));
        var id = await PostForm($"{Threads}/{a["user_id"]}/threads", fields.ToArray());
        if (videoUrl != "") await WaitReady($"{Threads}/{id}?fields=status", "status", token);
        return await PublishForm($"{Threads}/{a["user_id"]}/threads_publish", ("creation_id", id), ("access_token", token));
    }

    public async Task<(string Id, string Name)> ThreadsUser(string token)
    {
        var me = await Get($"{Threads}/me?fields=id,username", token);
        return ((string)me["id"]!, (string)me["username"]!);
    }

    /* read-only, for post statistics (SocialStats.cs); posting does not use these */
    public string StatsBase(string platform) => platform switch { "youtube" => Google, "threads" => Threads, _ => Graph };

    static async Task<JsonNode> Read(HttpResponseMessage r)
    {
        var body = await r.Content.ReadAsStringAsync();
        if (!r.IsSuccessStatusCode)
        {
            string? msg = null;
            // the words of the refusal where the platforms put them; a list or an object there is shown as it was sent, never an exception of ours
            try { var j = JsonNode.Parse(body) as JsonObject; msg = Words(j?["error"] is JsonObject e ? e["message"] : j?["error_description"] ?? j?["error"]); }
            catch (JsonException e) { Console.Error.WriteLine("social api: the error answer is not JSON: " + e.Message); } // the raw body stands in below, with its tokens hidden
            var detail = SocialSessions.HideTokens(msg ?? body[..Math.Min(body.Length, 300)]);
            throw new Exception($"Máy chủ trả {(int)r.StatusCode}: {detail}").With("SERVER_RETURNED_3", ((int)r.StatusCode).ToString(), detail);
        }
        return body.Length == 0 ? new JsonObject() : JsonNode.Parse(body)!;
    }

    static readonly JsonSerializerOptions Plain = new() { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    static string? Words(JsonNode? n) => n is null ? null : n is JsonValue v && v.TryGetValue<string>(out var s) ? s : n.ToJsonString(Plain) is var t && t.Length > 300 ? t[..300] : t;

    public async Task<JsonNode> Token(Dictionary<string, string> form) => await Read(await Http.PostAsync(GoogleToken, new FormUrlEncodedContent(form)));

    async Task<string> YouTubeAccess()
    {
        _ = store.Account("youtube") ?? throw new Exception("Chưa kết nối YouTube").With("YOUTUBE_NOT_CONNECTED");
        return await sessions.Token("youtube"); // a new access token per use as before; uses at the same moment share one refresh
    }

    static HttpRequestMessage Bearer(HttpMethod m, string url, string token, HttpContent? content = null) =>
        new(m, url) { Content = content, Headers = { Authorization = new AuthenticationHeaderValue("Bearer", token) } };

    /// <summary>Name of the page behind a Page id + token, and its linked Instagram account; throws when they do not work.</summary>
    public async Task<(string Name, string? InstagramId)> FacebookPageInfo(string pageId, string token)
    {
        var page = await Get($"{Graph}/{Uri.EscapeDataString(pageId)}?fields=name,instagram_business_account", token);
        return ((string)page["name"]!, (string?)page["instagram_business_account"]?["id"]);
    }

    public async Task<string> Upload(SocialPost p)
    {
        if (p.Platform == "instagram") return await Instagram(p);
        if (p.Platform == "threads") return await Thread(string.Join("\n\n", new[] { p.Title, p.Description }.Where(x => x != "")), p.VideoUrl, null);
        await using var file = File.OpenRead(p.Video);
        if (p.Platform == "youtube")
        {
            var token = await YouTubeAccess();
            // 2.1 F1: a platform-scheduled post goes up ahead of time and YouTube publishes it at publishAt (RFC 3339 UTC, the time the user asked for).
            // A post whose time passed while it waited (the app was closed, an upload came late) is not scheduled any more: PUBLISH_TIME_IN_PAST, a plain
            // error the user sees — its "post now" clears the flag (PostSchedulingService.Retry) and the video goes up as it is, without a publishAt.
            if (p.PlatformScheduled && p.PublishAt <= DateTimeOffset.Now)
                throw new Exception("Giờ hẹn đăng đã qua, YouTube không xếp lịch được nữa. Chọn giờ khác hoặc bấm Đăng ngay.").With("PUBLISH_TIME_PASSED_BEFORE_UPLOAD");
            var status = new Dictionary<string, object>
            {
                ["privacyStatus"] = p.Privacy, ["selfDeclaredMadeForKids"] = p.MadeForKids, ["containsSyntheticMedia"] = p.Synthetic, // kept: the declaration of an AI video
            };
            if (p.PlatformScheduled) status["publishAt"] = p.PublishAt.ToUniversalTime().ToString("yyyy-MM-ddTHH:mm:ss.fffZ", System.Globalization.CultureInfo.InvariantCulture);
            var meta = JsonContent.Create(new
            {
                snippet = new { title = p.Title, description = p.Description, categoryId = "22" },
                status,
            });
            var start = Bearer(HttpMethod.Post, $"{Google}/upload/youtube/v3/videos?uploadType=resumable&part=snippet,status", token, meta);
            using var opened = await Http.SendAsync(start);
            if (!opened.IsSuccessStatusCode || opened.Headers.Location is not { } location) { await Read(opened); throw new Exception("YouTube không trả địa chỉ tải lên").With("YOUTUBE_DID_NOT_RETURN_UPLOAD_ADDRESS"); }
            var session = new Uri(new Uri(Google), location);
            if (session.GetLeftPart(UriPartial.Authority) != new Uri(Google).GetLeftPart(UriPartial.Authority)) throw new Exception("YouTube không trả địa chỉ tải lên").With("YOUTUBE_DID_NOT_RETURN_UPLOAD_ADDRESS");
            var content = new StreamContent(file) { Headers = { ContentType = new MediaTypeHeaderValue("video/*") } };
            // shortcut: one PUT without resume; add chunked resume if large uploads fail on this connection
            return Id(await Final(() => Once.SendAsync(Bearer(HttpMethod.Put, session.ToString(), token, content))));
        }
        var fb = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED");
        var form = new MultipartFormDataContent
        {
            { new StringContent(await sessions.Token("facebook")), "access_token" }, { new StringContent(p.Title, Encoding.UTF8), "title" },
            { new StringContent(p.Description, Encoding.UTF8), "description" }, { new StreamContent(file), "source", Path.GetFileName(p.Video) },
        };
        // shortcut: non-resumable upload (Graph limit about 1 GB); switch to upload_phase chunks for longer videos
        return Id(await Final(() => Once.PostAsync($"{GraphVideo}/{Uri.EscapeDataString(fb["page_id"])}/videos", form)));
    }

    public async Task Comment(SocialPost p)
    {
        if (p.Platform == "youtube")
        {
            var body = JsonContent.Create(new { snippet = new { videoId = p.RemoteId, topLevelComment = new { snippet = new { textOriginal = p.Comment } } } });
            var access = await YouTubeAccess();
            await Final(() => Once.SendAsync(Bearer(HttpMethod.Post, $"{Google}/youtube/v3/commentThreads?part=snippet", access, body)));
            return;
        }
        if (p.Platform == "threads") { await Thread(p.Comment, "", p.RemoteId); return; }
        _ = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED"); // also serves Instagram
        var token = await sessions.Token("facebook");
        await Final(() => Once.PostAsync($"{Graph}/{Uri.EscapeDataString(p.RemoteId!)}/comments",
            new FormUrlEncodedContent(new Dictionary<string, string> { ["message"] = p.Comment, ["access_token"] = token })));
    }

    /* links of posts: kept after publishing, and read back from a link the user pastes */
    public static readonly Dictionary<string, string[]> Hosts = new()
    {
        ["youtube"] = ["youtube.com", "www.youtube.com", "m.youtube.com", "youtu.be"],
        ["facebook"] = ["facebook.com", "www.facebook.com", "m.facebook.com", "web.facebook.com"],
        ["instagram"] = ["instagram.com", "www.instagram.com"],
        ["threads"] = ["threads.net", "www.threads.net", "threads.com", "www.threads.com"],
    };
    const int LookupPages = 5, PageSize = 100; // the link of a Meta/Threads post is looked up among the last 500 posts (per list)

    /// <summary>The address if it is https on one of the platform's hosts; it is only parsed, never fetched.</summary>
    public static Uri? PostUrl(string platform, string url) =>
        Uri.TryCreate(url.Trim(), UriKind.Absolute, out var u) && u.Scheme == "https" && Hosts.TryGetValue(platform, out var hosts) && hosts.Contains(u.Host.ToLowerInvariant()) ? u : null;

    static string YouTubeLink(string id) => "https://www.youtube.com/watch?v=" + Uri.EscapeDataString(id);
    static string Https(string? link) =>
        Uri.TryCreate(link?.StartsWith('/') == true ? "https://www.facebook.com" + link : link, UriKind.Absolute, out var u) && u.Scheme == "https" ? u.AbsoluteUri : ""; // Facebook video links come relative

    public static string? YouTubeId(Uri u)
    {
        var parts = u.AbsolutePath.Trim('/').Split('/');
        string? id = u.Host.Equals("youtu.be", StringComparison.OrdinalIgnoreCase) ? parts[0]
            : parts[0] is "shorts" or "live" && parts.Length > 1 ? parts[1]
            : parts[0] == "watch" ? Microsoft.AspNetCore.WebUtilities.QueryHelpers.ParseQuery(u.Query).GetValueOrDefault("v").ToString() : null;
        return id is not null && System.Text.RegularExpressions.Regex.IsMatch(id, "^[A-Za-z0-9_-]{11}$") ? id : null;
    }

    /// <summary>What identifies a post in its link: the last path part, or the id in the query of watch?v= / permalink.php.</summary>
    public static string PostKey(Uri u)
    {
        var path = u.AbsolutePath.TrimEnd('/');
        var last = path[(path.LastIndexOf('/') + 1)..];
        if (last == "watch" || last.EndsWith(".php"))
        {
            var q = Microsoft.AspNetCore.WebUtilities.QueryHelpers.ParseQuery(u.Query);
            last = q.TryGetValue("v", out var v) ? v.ToString() : q.TryGetValue("story_fbid", out var s) ? s.ToString() : q.TryGetValue("fbid", out var f) ? f.ToString() : "";
        }
        return last.Length >= 5 ? last : "";
    }

    async Task<(string Api, string Owner, string Token)> Owner(string platform)
    {
        if (platform == "threads") { var t = store.Account("threads") ?? throw new Exception("Chưa kết nối Threads").With("THREADS_NOT_CONNECTED"); return (Threads, t["user_id"], await sessions.Token("threads")); }
        var fb = store.Account("facebook") ?? throw new Exception("Chưa kết nối Facebook Page").With("FACEBOOK_PAGE_NOT_CONNECTED");
        var owner = platform == "facebook" ? fb["page_id"] : fb.GetValueOrDefault("ig_id") ?? throw new Exception("Trang Facebook chưa liên kết Instagram").With("FACEBOOK_PAGE_NOT_LINKED_INSTAGRAM");
        return (Graph, owner, await sessions.Token("facebook"));
    }
    static string LinkField(string platform) => platform == "facebook" ? "permalink_url" : "permalink";

    /// <summary>Permanent address of a published post: YouTube from its id, the others read once from the platform.</summary>
    public async Task<string> Permalink(SocialPost p)
    {
        if (p.Platform == "youtube") return YouTubeLink(p.RemoteId!);
        var (api, _, token) = await Owner(p.Platform);
        return Https((string?)(await Get($"{api}/{Uri.EscapeDataString(p.RemoteId!)}?fields={LinkField(p.Platform)}", token))[LinkField(p.Platform)]);
    }

    /// <summary>The platform's id and link of the post at u. Meta and Threads only find posts of the connected page/account.</summary>
    public async Task<(string Id, string Link)> FindPost(string platform, Uri u)
    {
        if (platform == "youtube")
            return YouTubeId(u) is { } yt ? (yt, YouTubeLink(yt)) : throw new ArgumentException("Không đọc được mã video YouTube trong link").With("NO_YOUTUBE_VIDEO_ID_IN_LINK");
        var key = PostKey(u);
        var (api, owner, token) = await Owner(platform);
        var field = LinkField(platform);
        foreach (var edge in platform switch { "facebook" => new[] { "videos", "posts" }, "instagram" => new[] { "media" }, _ => new[] { "threads" } })
        {
            string? next = $"{api}/{Uri.EscapeDataString(owner)}/{edge}?fields=id,{field}&limit={PageSize}";
            for (var page = 0; key != "" && page < LookupPages && next is not null; page++)
            {
                var j = await Get(next, token);
                foreach (var item in j["data"] as JsonArray ?? [])
                {
                    var id = (string?)item?["id"]; var link = Https((string?)item?[field]);
                    if (id is not null && (id == key || id.EndsWith("_" + key) || (link != "" && PostKey(new Uri(link)) == key))) return (id, link);
                }
                next = (string?)j["paging"]?["next"];
                if (next is not null && !next.StartsWith(api + "/", StringComparison.OrdinalIgnoreCase)) next = null; // the token only goes to the platform
            }
        }
        throw new ArgumentException("Không thấy bài này trong các bài gần đây của trang/tài khoản đã kết nối. Chỉ bình luận được bài của kênh/trang đã kết nối.").With("POST_NOT_FOUND_ONLY_CONNECTED_ACCOUNT");
    }
}
