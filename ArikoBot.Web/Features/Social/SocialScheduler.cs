/// <summary>Posts due items while the app is running. A post more than MissedAfter late is not sent by itself.</summary>
public sealed class SocialScheduler(SocialStore store, SocialApi api, IConfiguration cfg) : BackgroundService
{
    static readonly TimeSpan MissedAfter = TimeSpan.FromHours(6);
    /// <summary>A post went online (true) or failed or was missed (false): the bots tell whom they were asked to (Bots.cs).</summary>
    public event Action<SocialPost, bool>? Ended;
    private CancellationToken _stopping;

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        _stopping = stop;
        var every = TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:PollSeconds"], out var s) && s > 0 ? s : 20);
        var started = false;
        while (!stop.IsCancellationRequested)
        {
            try
            {
                // inside the try: posts.json may be unreadable for a moment, and that must not end the scheduler
                if (!started)
                {
                    foreach (var p in store.Posts().Where(p => p.Status == "uploading")) // interrupted: it may already be online
                    {
                        var cut = false;
                        store.Update(p.Id, x => { if (x.Status == "uploading") { x.Status = "error"; x.SetError(I18n.Of("APP_CLOSED_WHILE_POSTING_CHECK_PAGE", "App tắt giữa lúc đăng. Kiểm tra trên trang trước khi đăng lại để tránh trùng.")); cut = true; } });
                        if (cut) Ended?.Invoke(p, false); // a failed post as any other: the bots' post_failed
                    }
                    // closed while a first comment was being sent (its state is written only after the answer): the comment may be online
                    foreach (var p in store.Posts().Where(CutComment))
                        store.Update(p.Id, x => { if (CutComment(x)) { x.CommentStatus = "error"; x.SetError(I18n.Of("APP_CLOSED_WHILE_POSTING_CHECK_PAGE", "App tắt giữa lúc đăng. Kiểm tra trên trang trước khi đăng lại để tránh trùng.")); } });
                    started = true;
                }
                // a failure written by version 1.x: once per post, since the new code is Unsure. At every round, not only the first: an older
                // copy of the list (a sync tool, a copy by hand) may come back while the app runs
                foreach (var p in store.Posts().Where(FromOld))
                    store.Update(p.Id, x => { if (FromOld(x)) x.SetError(I18n.Of("PUBLISH_RESULT_UNKNOWN_CHECK_PAGE", $"Không rõ đã đăng được chưa ({x.Error}). Kiểm tra trên trang trước khi đăng lại để tránh trùng.", x.Error!)); });
                foreach (var p in store.Posts().Where(Due).OrderBy(p => p.PublishAt))
                {
                    if (DateTimeOffset.Now - p.PublishAt <= MissedAfter) { await Publish(p.Id); continue; }
                    var missed = false;
                    store.Update(p.Id, x =>
                    {
                        if (!Due(x) || DateTimeOffset.Now - x.PublishAt <= MissedAfter) return;
                        // an older copy of the list (SocialStore.StartedSince): not "missed", whose button posts without a question
                        if (store.StartedSince(x)) { x.Status = "error"; x.SetError(SocialStore.Restored()); } else x.Status = "missed";
                        missed = true;
                    });
                    if (missed) Ended?.Invoke(p, false);
                }
            }
            catch (Exception e) { Console.Error.WriteLine("social scheduler: " + e.Message); }
            Beat();
            try { await Task.Delay(every, stop); } catch (OperationCanceledException) { break; } // the app is closing: leave the loop at once
        }
    }

    private DateTimeOffset _beaten;
    private string _told = "";
    /// <summary>Every minute: this machine's beat in the data folder (SocialStore.Beat), and a line in the log once for each new set of other
    /// machines seen on it. Posting goes on: the owner decides; the Post page and the calendar show the same warning.</summary>
    void Beat()
    {
        if (DateTimeOffset.UtcNow - _beaten < TimeSpan.FromMinutes(1)) return;
        _beaten = DateTimeOffset.UtcNow;
        try
        {
            store.Beat();
            var others = string.Join(", ", store.OtherMachines());
            if (others != "" && others != _told) { var t = SocialStore.OtherMachine(others); Console.Error.WriteLine("social scheduler: " + t.Code + ": " + t.Text); }
            _told = others;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social scheduler: machines: " + e.Message); }
    }

    // PlatformScheduled (2.1 F1) is due at once: the upload goes up now and YouTube makes the video public at its time (SocialApi.Upload sends status.publishAt)
    static bool Due(SocialPost p) => p.Status == "scheduled" && (p.PlatformScheduled || p.PublishAt <= DateTimeOffset.Now);

    static bool CutComment(SocialPost p) => p.Status == "done" && !string.IsNullOrEmpty(p.Comment) && string.IsNullOrEmpty(p.CommentStatus);

    /// <summary>
    /// A failed post, or a failed first comment, that version 1.x left: it had no "result unknown" (a time-out or a 5xx after the upload was a plain
    /// error) and did not count tries. This version counts a try before anything is sent, so its own failures have Tries > 0 and stay as they are.
    /// </summary>
    static bool FromOld(SocialPost p) => p.Tries == 0 && !p.Unsure && !string.IsNullOrEmpty(p.Error) && (p.Status == "error" || p.Status == "done" && p.CommentStatus == "error");

    /// <summary>
    /// Writes down what the platform already did. Another program may hold posts.json at that moment: tried until it is written or
    /// the app closes, because a lost result leaves the post "uploading" for ever, or as an error that invites posting it twice.
    /// </summary>
    async Task Record(string id, Action<SocialPost> f)
    {
        for (var told = false; ; told = true)
            try { store.Update(id, f); return; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException)
            {
                if (!told) Console.Error.WriteLine("social scheduler: posts.json is in use, trying again: " + e.Message);
                await Task.Delay(TimeSpan.FromSeconds(1), _stopping);
            }
    }

    async Task Publish(string id)
    {
        SocialPost? p = null, back = null;
        // Due again, not only "scheduled": the list was read before the posts ahead of this one went up, and it may have been moved since
        store.Update(id, x =>
        {
            if (!Due(x)) return;
            // sent already, by what this machine noted outside the data folder: the list went back to an older copy. Only the user sends it again, after checking the page
            if (store.StartedSince(x)) { x.Status = "error"; x.SetError(SocialStore.Restored()); back = x; }
            else { x.Status = "uploading"; x.Tries++; x.SetError(null); p = x; }
        });
        if (back is not null) { Ended?.Invoke(back, false); return; }
        if (p is null) return; // deleted or changed meanwhile
        // after the list says "uploading" (an app closed right here is "check the page" at the next start), before anything is sent
        try { store.SetStarted(id, p.Tries); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("social scheduler: the list of started posts cannot be written: " + e.Message); }
        string remote;
        try { remote = await api.Upload(p); }
        catch (Exception e) { await Record(id, x => { x.Status = "error"; x.SetError(I18n.From(e)); }); Ended?.Invoke(p, false); return; }
        p.RemoteId = remote;
        await Record(id, x => { x.RemoteId = remote; x.Status = "done"; }); // outside the try: the post is online, failing to write that is not a failed post
        try { p.Link = await api.Permalink(p); if (p.Link != "") await Record(id, x => x.Link = p.Link); }
        catch (Exception e) { Console.Error.WriteLine("social link: " + e.Message); } // the post is online: a missing link keeps the id and never fails it
        Ended?.Invoke(p, true);
        if (p.Comment != "") await TryComment(p);
    }

    public async Task TryComment(SocialPost p)
    {
        // online, but the platform's answer held no id (SocialApi.Id): there is no post to put the comment under. Sent all the same, Threads
        // took it as a new post (no reply_to_id). Nothing is sent, so it is no try either
        if (string.IsNullOrEmpty(p.RemoteId))
        {
            await Record(p.Id, x => { x.CommentStatus = "error"; x.SetError(I18n.Of("POST_ONLINE_NO_ID_COMMENT_NOT_SENT", "Bài đã đăng nhưng nền tảng không trả mã bài nên bình luận chưa được gửi. Hãy bình luận trực tiếp trên trang.")); });
            return;
        }
        await Record(p.Id, x => x.Tries++);
        try { await api.Comment(p); }
        catch (Exception e)
        {
            // an unknown result keeps its own code (SocialPost.Unsure): the comment may be online, so it is never re-sent without the user's "sure"
            var t = I18n.From(e) is { Code: "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE" } unknown ? unknown : I18n.Of("VIDEO_POSTED_COMMENT_FAILED", "Video đã đăng, bình luận lỗi: " + e.Message, e.Message);
            await Record(p.Id, x => { x.CommentStatus = "error"; x.SetError(t); });
            return;
        }
        await Record(p.Id, x => { x.CommentStatus = "done"; x.SetError(null); });
    }
}
