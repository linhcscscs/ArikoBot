using System.Text.Json;
using System.Text.RegularExpressions;

public partial class Bots
{
    async Task<string> Answer(Bot s, (BotUser User, bool Admin) from, string text, CancellationToken ct)
    {
        try
        {
            var reply = await agent.Ask(s.Agent, text.Length > 4000 ? text[..4000] : text, (config, prompt, stop) =>
                Crawler.ChatUsage(new CrawlAi(s.Provider, config.Model is { Length: > 0 } m ? m : s.Model, s.Url, Open(s.Key), ""), prompt, config.MaxTokens, stop), ct,
                // writing notes is the admin's alone: a note ends up in the admin's own prompts
                from.Admin ? null : a => a with { CanRemember = false, CanSearch = a.CanSearch && from.User.ReadNotes, Sections = [.. (a.Sections ?? []).Intersect(from.User.Sections ?? [])], AutoModel = a.AutoModel && from.User.StrongModel },
                from.Admin ? "" : $"{from.User.Platform}:{from.User.Id}", from.Admin || from.User.ReadNotes, s.Skills);
            return reply.Answer is { Length: > 0 } a ? a : "(không có câu trả lời)";
        }
        catch (Exception e) when (e is InvalidOperationException or KeyNotFoundException) { return e.Message; }
        catch (Exception e) when (!ct.IsCancellationRequested) { log.LogWarning("bot: the model failed: {Error}", e.Message); return "AI lỗi, thử lại sau."; }
    }

    /// <summary>!status: how much is running. The names only for those who may read the job list.</summary>
    string Status((BotUser User, bool Admin) from)
    {
        var jobs = runner.Jobs.Values.Where(j => !j.Guest && j.Status is "running" or "queued").ToList();
        int running = jobs.Count(j => j.Status == "running"), queued = jobs.Count - running;
        var line = $"Đang chạy: {running}, đang chờ: {queued}.";
        return from.Admin || (from.User.Sections ?? []).Contains("jobs") ? string.Join("\n", jobs.Take(10).Select(j => $"{j.Stem}: {j.Status}").Prepend(line)) : line;
    }

    string Help((BotUser User, bool Admin) from)
    {
        const string commands = "Lệnh: !help, !id, !status. Câu khác được gửi cho agent.";
        if (from.Admin) return commands + "\n" + "Bạn là admin của bot này." + "\n" + Say("BOT_ADMIN_HELP");
        var extra = (from.User.Sections ?? []).Concat(from.User.ReadNotes ? ["notes"] : []).Concat(from.User.StrongModel ? ["strong model"] : []).ToList();
        var list = string.Join(", ", extra);
        return commands + "\n" + (list == "" ? "Bạn được trò chuyện với agent." : $"Bạn được trò chuyện với agent. Quyền thêm: {list}.");
    }

    /// <summary>
    /// One message someone wrote. The fixed commands are answered here; only other text of someone allowed reaches the model.
    /// aside: where an answer for this person's eyes only goes (a Telegram group: their private chat); null = reply.
    /// unkept: the bot's place in the updates could not be written down (Keep), so nothing is run or sent to the model: the person is told.
    /// </summary>
    async Task Handle(string id, string sender, string name, string[] roles, string guild, string text, Func<string, Task> reply, CancellationToken ct, Func<string, Task>? aside = null, bool unkept = false)
    {
        aside ??= reply;
        // read now, not from the start of the poll: a removed user loses access at once
        if (Find(id) is not { } bot) return;
        var state = Of(id);
        var from = Who(bot, sender, roles, guild);
        var command = text.Trim();
        var level = from is not { } f ? "stranger" : f.Admin ? "admin" : "user";
        // commands and refusals are written down; what people chat about is not
        void Write(string result) => Note(id, sender, name, level, command.StartsWith('!') ? command : "", result);
        if (from is null) (state.Stranger, Stranger, StrangerPlatform) = (sender, sender, bot.Platform);
        if (command.Equals("!id", StringComparison.OrdinalIgnoreCase)) { Write("ok"); await reply($"ID của bạn: {sender}"); return; }
        if (from is not { } who)
        {
            // a stranger is told their id once and nothing else happens
            bool first;
            lock (state.Told) first = state.Told.Count < 1000 && state.Told.Add(sender);
            Write("refused");
            if (first) await reply($"Bạn chưa được phép dùng bot này. ID của bạn: {sender} (chủ máy thêm vào ở tab Agent).");
            return;
        }
        // written down before it is run, or not run: run all the same and the app killed, Telegram gives the message again and it runs a second time
        if (unkept) { Write("refused"); await reply(Say("BOT_PLACE_NOT_WRITTEN")); return; }
        if (!command.StartsWith('!'))
        {
            var answer = await Answer(bot, who, text, ct);
            // the model takes its time: whoever was removed meanwhile, or lost the admin's place or the notes, does not get what was written for who they were
            if (Find(id) is not { } now || Who(now, sender, roles, guild) is not { } still || who.Admin && !still.Admin || who.User.ReadNotes && !still.User.ReadNotes) { Write("refused"); return; }
            await aside(answer);
            return;
        }
        (string Reply, string Result) done;
        try { done = Command(who, command); }
        catch (Exception e) when (e is IOException or JsonException or InvalidOperationException) { log.LogWarning("bot: a command failed: {Error}", e.Message); done = (Say("BOT_COMMAND_FAILED"), "failed"); }
        Write(done.Result);
        await aside(done.Reply);
    }

    /* ---------------- commands ---------------- */

    static readonly string[] AdminCommands = ["!jobs", "!stop", "!run", "!retry"];
    FlowEngine Flows => sp.GetRequiredService<FlowEngine>(); // it needs the bots itself, so it is looked up when a command comes

    /// <summary>
    /// A line starting with "!". The admin's commands go through the same calls as the app's own buttons, so they are refused
    /// for the same reasons; anyone else is refused in one line. An unknown command gets the help line.
    /// </summary>
    (string Reply, string Result) Command((BotUser User, bool Admin) who, string line)
    {
        var parts = line.Split(' ', 2, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        var name = parts[0].ToLowerInvariant();
        var arg = parts.Length > 1 ? parts[1] : "";
        if (name == "!help") return (Help(who), "ok");
        if (name == "!status") return (Status(who), "ok");
        if (!AdminCommands.Contains(name)) return (Help(who), "unknown");
        if (!who.Admin) return (Say("BOT_ADMIN_ONLY"), "refused");
        return name switch { "!jobs" => (Jobs(), "ok"), "!stop" => Stop(arg), "!run" => Run(arg), _ => Retry(arg) };
    }

    /// <summary>!jobs: the newest jobs, workflow runs and posts still to go or failed, each with its id.</summary>
    string Jobs()
    {
        var lines = runner.Jobs.Values.Where(j => !j.Guest).OrderByDescending(j => j.Created).Take(10).Select(j => $"{j.Id} {j.Status} {Cut(j.Stem, 60)}")
            .Concat(Flows.Runs(null).Take(5).Select(r => $"{r.Id} workflow {r.Status} {Cut(r.Name, 60)}"))
            .Concat(social.Posts().Where(p => p.Status is "scheduled" or "uploading" or "error" or "missed").OrderByDescending(p => p.PublishAt).Take(5).Select(p => $"{p.Id} post {p.Status} {Cut(p.Title, 60)}"))
            .ToList();
        return lines.Count == 0 ? Say("BOT_NOTHING_TO_LIST") : string.Join("\n", lines);
    }

    /// <summary>!stop: as the app's cancel button, a job or a workflow run that is waiting or running.</summary>
    (string, string) Stop(string id)
    {
        if (runner.Jobs.TryGetValue(id, out var job) && !job.Guest)
        {
            if (job.Status is not ("queued" or "running")) return (Say("BOT_NOT_RUNNING"), "refused");
            job.Cancel.Cancel();
            return (Say("BOT_STOPPING", id), "ok");
        }
        if (Flows.Runs(null).Any(r => r.Id == id)) return Flows.Stop(id) ? (Say("BOT_STOPPING", id), "ok") : (Say("BOT_NOT_RUNNING"), "refused");
        return (Say("BOT_NO_SUCH_ID", Cut(id, 40)), "failed");
    }

    /// <summary>
    /// !run: a saved workflow by its name (or id), started as the Run button starts it, with the same queue limit and the same question: after a run that
    /// was cut once its post block had begun (FlowEngine.CutAfterPosting) it answers with the command that says "sure", "!retry &lt;that run&gt; sure".
    /// </summary>
    (string, string) Run(string name)
    {
        var all = Flows.Flows();
        var flow = all.FirstOrDefault(f => string.Equals(f.Name, name, StringComparison.OrdinalIgnoreCase)) ?? all.FirstOrDefault(f => f.Id == name);
        if (name == "" || flow is null) return (Say("BOT_NO_WORKFLOW", Cut(name, 60)), "failed");
        return Flows.CutAfterPosting(flow) is { } cut ? (Say("BOT_RUN_MAYBE_POSTED", cut.Id, cut.Id), "refused") : Again(flow);
    }

    (string, string) Again(Flow flow, bool sure = false) => Flows.Start(flow, null, null, "manual", sure) is { } run
        ? (Say("BOT_STARTED_RUN", flow.Name ?? "", run.Id), "ok") : (Say("TOO_MANY_RUNS_WORKFLOW_WAITING"), "refused");

    /// <summary>
    /// !retry: what the app itself can try again: a failed workflow run (run again), a post that failed or was missed (sent now). A job is not: the app has no retry for it.
    /// A post that may already be online (SocialPost.Unsure) only goes with "!retry &lt;id&gt; sure &lt;tries&gt;", after the admin checked the page:
    /// the number is the post's Tries as the bot's notice gave it, so a confirmation of an earlier try is refused (as ?seen= of SocialController.Retry).
    /// </summary>
    (string, string) Retry(string arg)
    {
        var words = arg.Split(' ', 2, StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
        var id = words.Length > 0 ? words[0] : "";
        var sure = words.Length > 1 && words[1].Equals("sure", StringComparison.OrdinalIgnoreCase);
        if (Flows.Runs(null).FirstOrDefault(r => r.Id == id) is { } run)
        {
            if (run.Status != "error") return (Say("BOT_CANNOT_RETRY"), "refused");
            if (Flows.Flows().FirstOrDefault(f => f.Id == run.Flow) is not { } flow) return (Say("BOT_NO_WORKFLOW", Cut(run.Name, 60)), "failed");
            // the whole workflow runs again: a post block that already scheduled posts in this run would schedule them a second time
            // ("!retry <run> sure": the admin looked at the posting schedule and wants the run all the same)
            if (!sure && (flow.Nodes ?? []).Any(n => n.Type == "social" && run.Nodes.TryGetValue(n.Id, out var done) && (done.Status == "ok" || done.Items > 0)))
                return (Say("BOT_RUN_ALREADY_POSTED", run.Id, Cut(flow.Name ?? "", 60)), "refused");
            // the app closed while the post block was at work: how many posts it scheduled is not known
            if (!sure && FlowEngine.MayHavePosted(flow, run)) return (Say("BOT_RUN_MAYBE_POSTED", run.Id, run.Id), "refused");
            return Again(flow, sure); // "sure": as the Run button's, the post block does not leave out a post that is in the schedule
        }
        if (social.Posts().FirstOrDefault(p => p.Id == id) is { } post)
        {
            // as the app's own button: never a post that is online or on its way
            if (post.Status is not ("error" or "missed")) return (Say("BOT_CANNOT_RETRY"), "refused");
            // "sure" names the try it is about; the bare word, or anything that is not a number after it, is refused with the command to type
            var said = arg.Split(' ', StringSplitOptions.RemoveEmptyEntries).Skip(1).ToArray();
            int? seen = said.Length == 2 && Regex.IsMatch(said[1], "^[0-9]{1,9}$") ? int.Parse(said[1]) : null;
            if (said.Length > 0 && said[0].Equals("sure", StringComparison.OrdinalIgnoreCase))
            {
                if (seen is null) return (Say("BOT_RETRY_SURE_NEEDS_TRIES", id, post.Tries.ToString()), "refused");
                sure = true;
            }
            // also a post sent since the copy of the list now on disk was written (SocialStore.StartedSince): the list went back to an older copy
            if ((post.Unsure || social.StartedSince(post)) && !sure) return (Say("BOT_POST_UNSURE_CHECK_PAGE", Cut(post.Title, 60), Sites.GetValueOrDefault(post.Platform, post.Platform), id, post.Tries.ToString()), "refused");
            // the answer is what this change did: the app's own "post now", a delete or the scheduler may have moved the post since it was read above
            bool queued = false, stale = false;
            social.Update(id, x =>
            {
                // the page's rule (SocialController.Retry, ?seen=): the post was sent again since the notice this "sure" answers
                if (sure && seen != x.Tries) { stale = true; return; }
                if (x.Status is not ("error" or "missed") || !sure && (x.Unsure || social.StartedSince(x))) return;
                if (sure) social.SetStarted(id, null);
                x.Status = "scheduled"; x.PublishAt = DateTimeOffset.Now; x.SetError(null);
                queued = true;
            });
            if (stale) return (Say("BOT_POST_TRIED_AGAIN_SINCE", id), "refused");
            return queued ? (Say("BOT_POST_QUEUED_AGAIN", Cut(post.Title, 60)), "ok") : (Say("BOT_CANNOT_RETRY"), "refused");
        }
        if (runner.Jobs.TryGetValue(id, out var job) && !job.Guest) return (Say("BOT_JOB_RETRY_IN_APP"), "refused");
        return (Say("BOT_NO_SUCH_ID", Cut(id, 40)), "failed");
    }

    /* ---------------- command log ---------------- */

    // strangers' lines apart: anyone can write to a bot, and their refusals must not push the commands of the admin and the users out of the log
    static string LogOf(string id, bool strangers = false) => (strangers ? "botlog-strangers:" : "botlog:") + id;

    void Note(string bot, string who, string name, string level, string what, string result)
    {
        var apart = level == "stranger";
        try { Store.Append(LogOf(bot, apart), DateTime.UtcNow.Ticks.ToString("x") + NewId()[..4], new BotLogEntry(DateTimeOffset.Now, who, Cut(name, 64), level, Cut(what, 200), result), apart ? LoggedStrangers : Logged); }
        catch (IOException e) { log.LogWarning("bot: the command log cannot be written: {Error}", e.Message); }
    }

    /// <summary>The command log of one bot, newest first.</summary>
    public List<BotLogEntry> Log(string id)
    {
        Known(id);
        return [.. Store.List<BotLogEntry>(LogOf(id), Logged).Concat(Store.List<BotLogEntry>(LogOf(id, true), LoggedStrangers)).OrderByDescending(l => l.At)];
    }

    /* ---------------- what the app tells ---------------- */

    /// <summary>What the bots say about the app, in its language (vi, en, zh). The Vietnamese line is the one the dictionaries hold under the same code.</summary>
    static readonly Dictionary<string, string[]> Lines = new()
    {
        ["BOT_EVENT_JOB_DONE"] = ["Xong: {0}", "Done: {0}", "完成：{0}"],
        ["BOT_EVENT_JOB_DONE_IN"] = ["Xong: {0} (thư mục {1})", "Done: {0} (folder {1})", "完成：{0}（文件夹 {1}）"],
        ["BOT_EVENT_JOB_FAILED"] = ["Lỗi: {0}", "Failed: {0}", "失败：{0}"],
        ["BOT_EVENT_POST_DONE"] = ["Đã đăng lên {0}: {1}", "Posted to {0}: {1}", "已发布到 {0}：{1}"],
        ["BOT_EVENT_POST_FAILED"] = ["Đăng lên {0} không được: {1}", "Posting to {0} failed: {1}", "发布到 {0} 失败：{1}"],
        ["BOT_ADMIN_HELP"] = ["Lệnh admin: !jobs, !stop <id>, !run <tên workflow>, !retry <id>.", "Admin commands: !jobs, !stop <id>, !run <workflow name>, !retry <id>.", "管理员命令：!jobs、!stop <id>、!run <工作流名称>、!retry <id>。"],
        ["BOT_ADMIN_ONLY"] = ["Chỉ admin của bot dùng được lệnh này.", "Only the bot's admin can use this command.", "只有此机器人的管理员可以使用该命令。"],
        ["BOT_ANSWERED_PRIVATELY"] = ["Đã trả lời trong chat riêng với bạn.", "The answer was sent to you in a private chat.", "已在与您的私聊中回复。"],
        ["BOT_PRIVATE_CHAT_CLOSED"] = ["Bot chưa nhắn riêng được cho bạn, và không trả lời trong nhóm. Mở chat riêng với bot rồi bấm Start; lệnh vừa gửi có chạy hay không thì xem trong app.",
            "The bot cannot write to you privately yet, and it does not answer in a group. Open a private chat with the bot and press Start; see the app for whether the command you just sent ran.",
            "机器人还无法私聊您，也不会在群里回答。请打开与机器人的私聊并点击 Start；刚发送的命令是否已执行，请在应用中查看。"],
        ["BOT_PLACE_NOT_WRITTEN"] = ["Chưa xử lý tin này: app không ghi được file trạng thái của bot trên máy này, nên tin có thể bị xử lý hai lần. Kiểm tra ổ đĩa (đầy, chỉ đọc) rồi gửi lại.",
            "This message was not handled: the app cannot write the bot's state file on this machine, so it could be handled twice. Check the disk (full, read-only), then send it again.",
            "此消息未处理：应用无法写入本机上机器人的状态文件，消息可能会被处理两次。请检查磁盘（已满、只读）后重新发送。"],
        ["BOT_COMMAND_FAILED"] = ["Lệnh không chạy được, xem trong app.", "The command did not work; see the app.", "命令未能执行，请在应用中查看。"],
        ["BOT_NOTHING_TO_LIST"] = ["Không có việc nào.", "Nothing to list.", "没有任务。"],
        ["BOT_NO_SUCH_ID"] = ["Không có id này: {0}", "No such id: {0}", "没有这个 id：{0}"],
        ["BOT_STOPPING"] = ["Đang dừng: {0}", "Stopping: {0}", "正在停止：{0}"],
        ["BOT_NOT_RUNNING"] = ["Việc này không còn chạy.", "That is not running.", "该任务未在运行。"],
        ["BOT_NO_WORKFLOW"] = ["Không thấy workflow: {0}", "No workflow by that name: {0}", "找不到工作流：{0}"],
        ["BOT_STARTED_RUN"] = ["Đã chạy workflow {0}, lượt {1}", "Started workflow {0}, run {1}", "已启动工作流 {0}，运行 {1}"],
        ["TOO_MANY_RUNS_WORKFLOW_WAITING"] = ["Workflow này đang chờ quá nhiều lượt.", "Too many runs of this workflow are waiting.", "该工作流排队的运行过多。"],
        ["BOT_CANNOT_RETRY"] = ["Cái này không ở trạng thái chạy lại được.", "This cannot be tried again in its current state.", "当前状态无法重试。"],
        ["BOT_POST_QUEUED_AGAIN"] = ["Bài sẽ được đăng lại ngay: {0}", "The post goes out again now: {0}", "帖子将立即重新发布：{0}"],
        ["BOT_POST_UNSURE_CHECK_PAGE"] = ["Không rõ “{0}” đã lên {1} chưa. Kiểm tra trên trang trước khi đăng lại để tránh trùng. Chưa có thì gửi: !retry {2} sure {3}",
            "It is not known whether “{0}” went up on {1}. Check the page before posting again to avoid duplicates. If it is not there, send: !retry {2} sure {3}",
            "无法确定“{0}”是否已发布到 {1}。重新发布前请先在页面上检查，避免重复。若没有，请发送：!retry {2} sure {3}"],
        ["BOT_RETRY_SURE_NEEDS_TRIES"] = ["Gõ đủ lệnh, sau khi đã kiểm tra trên trang: !retry {0} sure {1}", "Type the whole command, once you have checked the page: !retry {0} sure {1}", "请在页面上检查后输入完整命令：!retry {0} sure {1}"],
        ["BOT_POST_TRIED_AGAIN_SINCE"] = ["Bài này đã được gửi lại sau lúc bạn xem. Kiểm tra trên trang, rồi gửi lại: !retry {0}",
            "This post was sent again after you looked at it. Check the page, then send again: !retry {0}",
            "在您查看之后，该帖子已再次发送。请先在页面上检查，然后重新发送：!retry {0}"],
        ["BOT_RUN_ALREADY_POSTED"] = ["Lượt {0} đã xếp lịch đăng bài ở khối Đăng bài: chạy lại sẽ đăng trùng. Xem trang Đăng bài; vẫn muốn chạy cả workflow thì gửi: !run {1}",
            "Run {0} already scheduled posts in its Post block: running it again would post them twice. See the Post page; to run the whole workflow anyway, send: !run {1}",
            "运行 {0} 已在发布模块中安排了帖子：再次运行会重复发布。请查看发布页面；如仍要运行整个工作流，请发送：!run {1}"],
        ["BOT_RUN_MAYBE_POSTED"] = ["Lượt {0} bị ngắt giữa khối Đăng bài và có thể đã xếp lịch một số bài. Xem Lịch đăng trước khi chạy lại để tránh đăng trùng. Chưa có bài nào thì gửi: !retry {1} sure",
            "Run {0} was cut in the middle of its Post block and may already have scheduled some posts. Check the Posting schedule before running it again to avoid duplicates. If there are none, send: !retry {1} sure",
            "运行 {0} 在发布模块中途被中断，可能已安排了部分帖子。重新运行前请先查看发布排期，避免重复。如果没有，请发送：!retry {1} sure"],
        ["BOT_JOB_RETRY_IN_APP"] = ["Việc dịch chỉ chạy lại được trong app.", "A translation job can only be started again in the app.", "翻译任务只能在应用中重新开始。"],
    };

    string Say(string code, params string[] args)
    {
        var lang = prefs.Values().GetValueOrDefault("vt-lang");
        var line = Lines[code][lang == "en" ? 1 : lang == "zh" ? 2 : 0];
        for (int i = 0; i < args.Length; i++) line = line.Replace("{" + i + "}", args[i]);
        return line;
    }

    static readonly Dictionary<string, string> Sites = new() { ["youtube"] = "YouTube", ["facebook"] = "Facebook", ["instagram"] = "Instagram", ["threads"] = "Threads" };

    /// <summary>
    /// Tells every switched-on bot whose table names this event, off the caller's thread. Only to where the bot may write on its
    /// own; a notice that cannot go out is written to the app's log, nothing more.
    /// </summary>
    void Tell(string kind, Func<string> text) => _ = Task.Run(async () =>
    {
        try
        {
            foreach (var bot in All().Where(b => b.Enabled))
                foreach (var to in (bot.Events ?? []).Where(e => e.Event == kind).Select(e => e.To).Distinct())
                    try { if (Reaches(bot, to)) { var (_, token) = WithToken(bot); await Deliver(bot, token, to, text(), CancellationToken.None); } }
                    catch (Exception e) { log.LogWarning("bot {Bot}: a notice was not sent: {Error}", bot.Id, e.Message); }
        }
        catch (IOException e) { log.LogWarning("bots: the store cannot be read: {Error}", e.Message); }
    });

    /// <summary>The hooks in JobRunner and SocialScheduler. A cancelled job is not a failure; a visitor's job is not the owner's. Only the export folder's own name, never a path.</summary>
    void Listen()
    {
        runner.Ended += job =>
        {
            if (job.Guest || job.ErrorCode == "CANCELLED") return;
            var name = job.Stem is { Length: > 0 } stem ? stem : job.Id;
            if (job.Status == "done")
                Tell("job_done", () => Path.GetFileName(Path.GetDirectoryName(job.Exported.FirstOrDefault() ?? "")) is { Length: > 0 } folder ? Say("BOT_EVENT_JOB_DONE_IN", name, folder) : Say("BOT_EVENT_JOB_DONE", name));
            else Tell("job_failed", () => Say("BOT_EVENT_JOB_FAILED", name));
        };
        scheduler.Ended += (post, ok) => Tell(ok ? "post_done" : "post_failed",
            () => Say(ok ? "BOT_EVENT_POST_DONE" : "BOT_EVENT_POST_FAILED", Sites.GetValueOrDefault(post.Platform, Cut(post.Platform, 20)), Cut(post.Title, 80)));
    }
}
