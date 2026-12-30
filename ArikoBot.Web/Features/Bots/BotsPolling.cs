using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

public partial class Bots
{
    /* ---------------- Telegram managed bots ---------------- */

    /// <summary>
    /// The link that opens Telegram's own "create a bot" screen with this manager (core.telegram.org/api/links, managed bot creation links:
    /// t.me/newbot/manager[/suggested_username]?name=). The manager's poll loop takes the one bot made in the next 30 minutes.
    /// </summary>
    public async Task<object> NewBotLink(string id, string? name, string? username, CancellationToken ct)
    {
        var (bot, token) = WithToken(Known(id));
        if (bot.Platform != "telegram" || !bot.Manager) throw new Exception("Bật “Bot quản lý” cho bot Telegram này rồi lưu trước.").With("TURN_ON_MANAGER_FOR_THIS_BOT_FIRST");
        if (!Ready(bot)) throw new Exception("Bật bot quản lý và lưu trước, để nó nhận được bot mới.").With("SWITCH_MANAGER_ON_SO_IT_RECEIVES");
        // Managed takes only a bot this manager's admin made: without an admin every new bot would be refused, with nothing shown
        if (!IsId(bot.Admin)) throw new Exception("Điền ID Admin cho bot quản lý rồi Lưu: chỉ bot do admin tạo mới được nhận.").With("MANAGER_NEEDS_ADMIN_ID_FIRST");
        var me = (await Send(new(HttpMethod.Get, TelegramUrl(token) + "getMe"), ct))?["result"];
        if (me?["can_manage_bots"]?.GetValueKind() != JsonValueKind.True) throw new Exception("Telegram báo bot này chưa được quản lý bot khác: bật trong @BotFather.").With("TELEGRAM_SAYS_BOT_CANNOT_MANAGE_BOTS");
        var wanted = Cut(username, 32).TrimStart('@');
        if (wanted != "" && !wanted.EndsWith("bot", StringComparison.OrdinalIgnoreCase)) wanted += "bot"; // what Telegram's own app does
        if (wanted != "" && !Regex.IsMatch(wanted, "^[A-Za-z][A-Za-z0-9_]{4,31}$")) throw new Exception("Username của bot: chữ Latin, số và _, 5–32 ký tự, kết thúc bằng bot.").With("BOT_USERNAME_LATIN_DIGITS_UNDERSCORE");
        Of(id).Expect = DateTime.UtcNow.AddMinutes(30);
        var title = Cut(name, 64);
        return new
        {
            link = $"https://t.me/newbot/{Uri.EscapeDataString(me["username"]?.ToString() ?? "")}" + (wanted == "" ? "" : "/" + wanted) + (title == "" ? "" : "?name=" + Uri.EscapeDataString(title)),
            minutes = 30,
        };
    }

    /// <summary>
    /// Telegram's managed_bot update: a bot was made through this manager's link, or the token or owner of one changed. A new one is
    /// taken only while the app waits for it (once per link); it comes in switched off, with no admin, its token sealed. Written to the log.
    /// </summary>
    async Task Managed(string id, string url, JsonNode update, CancellationToken ct)
    {
        string account = update["bot"]?["id"]?.ToString() ?? "", creator = update["user"]?["id"]?.ToString() ?? "";
        var creatorName = update["user"]?["username"]?.ToString() ?? update["user"]?["first_name"]?.ToString() ?? "";
        if (!IsId(account) || Find(id) is not { } manager) return;
        var level = Who(manager, creator, [], "") is not { } w ? "stranger" : w.Admin ? "admin" : "user";
        var what = "managed_bot @" + Cut(update["bot"]?["username"]?.ToString(), 40);
        var known = All().FirstOrDefault(b => b.ManagedBy == id && b.Account == account);
        var state = Of(id);
        // the link is public (t.me/newbot/<manager>): only a bot the manager's own admin made is taken, and a refused one leaves the wait open
        if (known is null && (state.Expect < DateTime.UtcNow || level != "admin")) { Note(id, creator, creatorName, level, what, "refused"); return; }
        try
        {
            var token = (await Send(new(HttpMethod.Post, url + "getManagedBotToken") { Content = JsonContent.Create(new { user_id = long.Parse(account) }) }, ct))?["result"]?.ToString();
            if (string.IsNullOrWhiteSpace(token)) throw new HttpRequestException("no token");
            if (known is null) state.Expect = default; // one link, one bot
            Save(known ?? new Bot("", "telegram", Cut(update["bot"]?["first_name"]?.ToString() ?? update["bot"]?["username"]?.ToString(), 40), ManagedBy: id, Account: account), token, null, trusted: true, existing: known is not null);
            Note(id, creator, creatorName, level, what, "ok");
        }
        catch (Exception e) when (!ct.IsCancellationRequested) { log.LogWarning("bot: a managed bot was not taken: {Error}", e.Message); Note(id, creator, creatorName, level, what, "failed"); }
    }

    /// <summary>A bot made by a manager: Telegram revokes its token and gives a new one (replaceManagedBotToken), stored at once.</summary>
    public async Task<Bot> ReplaceToken(string id, CancellationToken ct)
    {
        var bot = Known(id);
        if (bot.ManagedBy == "" || !IsId(bot.Account)) throw new Exception("Bot này không do bot quản lý tạo nên không đổi token ở đây được.").With("BOT_NOT_MADE_BY_MANAGER");
        var (_, token) = Find(bot.ManagedBy) is { } manager ? WithToken(manager) : throw new Exception("Không còn bot quản lý đã tạo bot này.").With("MANAGER_OF_THIS_BOT_IS_GONE");
        var fresh = (await Send(new(HttpMethod.Post, TelegramUrl(token) + "replaceManagedBotToken") { Content = JsonContent.Create(new { user_id = long.Parse(bot.Account) }) }, ct))?["result"]?.ToString();
        return string.IsNullOrWhiteSpace(fresh) ? throw new HttpRequestException("no token") : Save(bot, fresh, null, existing: true);
    }

    static bool Ready(Bot b) => b.Enabled && b.Token != "" && (b.Platform != "discord" || (b.Channels ?? []).Any(c => c.Pull));

    /// <summary>
    /// A bot before this one in the list that is on with the same token. One bot account is read by one bot here: read by two, each would get
    /// every message and a command (!run, !retry) would be carried out once per bot.
    /// </summary>
    Bot? Twin(Bot b, string token)
    {
        var before = Before(b, token);
        // Discord is read per channel: a bot beside another with the same token still reads the channels no earlier one reads (Discord loop)
        return b.Platform != "discord" || b.Channels!.Where(c => c.Pull).All(c => Reads(before, c.Id)) ? before.FirstOrDefault() : null;
    }
    List<Bot> Before(Bot b, string token) => [.. All().TakeWhile(o => o.Id != b.Id).Where(o => o.Platform == b.Platform && Ready(o) && Open(o.Token) == token)];
    static bool Reads(List<Bot> bots, string channel) => bots.Any(o => (o.Channels ?? []).Any(c => c.Pull && c.Id == channel));

    /// <summary>The bot while it should be running, with its token; null ends its loop.</summary>
    (Bot Bot, string Token)? Running(string id)
    {
        try { return Find(id) is { } b && Ready(b) && Open(b.Token) is { Length: > 0 } token && Twin(b, token) is null ? (b, token) : null; }
        catch (IOException) { return null; }
    }

    /* The next Telegram update to ask for: "bot id:mark of its token" -> [offset, unix seconds], in the folder where SocialStore keeps started-posts.json
       (outside the data folder, which may come back as an older copy), else in the data folder. Telegram gives an update again until a higher offset
       is asked for: with the offset only in memory, a command of the last 300 seconds ran a second time after the app was closed or killed. */
    // older updates are not answered anyway, and Telegram numbers anew after a quiet week (VideoTranslator:Bots:OffsetKeptSeconds: for the tests)
    TimeSpan OffsetKept => TimeSpan.FromSeconds(botOptions?.Value.OffsetKeptSeconds is > 0 and var opt ? opt
        : (double.TryParse(cfg["VideoTranslator:Bots:OffsetKeptSeconds"], out var s) && s > 0 ? s : 3600));
    readonly object offsetGate = new();
    string OffsetFile(bool local)
    {
        const string name = "bot-offsets.json";
        if (!local) return Path.Combine(runner.DataDir, name);
        if (cfg["VideoTranslator:LocalStateDir"] is { Length: > 0 } set) return Path.Combine(set, name);
        var user = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        if (user == "") return Path.Combine(runner.DataDir, name);
        // the same folder name as SocialStore.StartedFile
        return Path.Combine(user, "VideoTranslator", "state-" + LocalState.Name(runner.DataDir), name);
    }
    static string Mark(string id, string token) => id + ":" + Hash(token);
    static string Hash(string token) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(token)))[..16];
    static Dictionary<string, long[]> Offsets(string file)
    {
        try { return File.Exists(file) ? JsonSerializer.Deserialize<Dictionary<string, long[]>>(File.ReadAllText(file)) ?? [] : []; }
        catch (JsonException) { return []; }
        // held by another program (an antivirus, a sync tool): not read as "no place written down". The bot would ask Telegram for everything it
        // still holds and run a command of the last minutes again, and the next write would hold this bot's place only, the others' gone
        catch (UnauthorizedAccessException e) { throw new IOException(e.Message, e); }
    }

    /// <summary>Where this bot account was in its updates when the app last wrote it down; 0 (whatever Telegram still holds) when that is long ago.
    /// IOException while a file cannot be read: the bot waits.</summary>
    long Kept(string token)
    {
        // the account's place, written by any bot saved with this token: one bot hands the account to another (Twin) while its last command is
        // still being answered, and asked from 0 the other got that command a second time
        long kept = 0;
        lock (offsetGate)
            foreach (var file in new[] { OffsetFile(true), OffsetFile(false) }.Distinct())
                foreach (var (mark, o) in Offsets(file))
                    if (mark.EndsWith(":" + Hash(token)) && o is { Length: > 1 } && DateTimeOffset.UtcNow.ToUnixTimeSeconds() - o[1] < OffsetKept.TotalSeconds) kept = Math.Max(kept, o[0]);
        return kept;
    }

    /// <summary>Writes the offset down, before the update below it is acted on; null forgets the bot. False when no file could be written.</summary>
    bool Keep(string id, string token, long? offset)
    {
        lock (offsetGate)
            foreach (var file in new[] { OffsetFile(true), OffsetFile(false) }.Distinct())
                try
                {
                    var all = Offsets(file);
                    var now = DateTimeOffset.UtcNow.ToUnixTimeSeconds();
                    foreach (var old in all.Where(kv => kv.Key.StartsWith(id + ":") || kv.Value is not { Length: > 1 } || now - kv.Value[1] > OffsetKept.TotalSeconds).Select(kv => kv.Key).ToList()) all.Remove(old);
                    if (offset is { } next) all[Mark(id, token)] = [next, now];
                    else if (!File.Exists(file)) continue;
                    Directory.CreateDirectory(Path.GetDirectoryName(file)!);
                    SafeFile.Write(file, JsonSerializer.Serialize(all));
                    if (offset is not null) return true;
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { log.LogWarning("bot: its place in the updates cannot be written: {Error}", e.Message); }
        return offset is null;
    }

    async Task Telegram(string id, CancellationToken ct)
    {
        long offset = 0;
        var seen = "";
        var moved = DateTimeOffset.UtcNow; // when the place in the updates last changed
        var state = Of(id);
        while (Running(id) is var (bot, token))
        {
            var url = TelegramUrl(token);
            try
            {
                if (token != seen) (offset, seen, moved) = (Kept(token), token, DateTimeOffset.UtcNow); // another bot account counts its updates anew
                // a manager also hears of the bots made through its link
                var kinds = bot.Manager ? "%5B%22message%22%2C%22managed_bot%22%5D" : "%5B%22message%22%5D";
                var updates = await Send(new(HttpMethod.Get, url + $"getUpdates?timeout=20&offset={offset}&allowed_updates={kinds}"), ct);
                state.State = I18n.Of("RUNNING_2", "đang chạy");
                var news = updates!["result"]!.AsArray();
                // the rule of Kept for the place held in memory: nothing came for as long as a written place counts, and Telegram may number anew, below
                // it. This very call confirmed everything under the place, so asking for whatever Telegram holds (0) brings nothing back a second time
                if (news.Count == 0 && offset != 0 && DateTimeOffset.UtcNow - moved > OffsetKept) offset = 0;
                foreach (var u in news)
                {
                    // below the place already reached: handled before. Given again (twice in one answer, or after a higher place was asked for), its command would run again
                    if ((long)u!["update_id"]! < offset) continue;
                    (offset, moved) = ((long)u!["update_id"]! + 1, DateTimeOffset.UtcNow);
                    if (u["managed_bot"] is JsonObject made) { if (bot.Manager) { Keep(id, token, offset); await Managed(id, url, made, ct); } continue; }
                    var m = u["message"];
                    // messages left over from long ago are not answered when the app starts
                    if (m?["text"]?.ToString() is not { Length: > 0 } text || (long)m["date"]! < DateTimeOffset.UtcNow.ToUnixTimeSeconds() - 300) continue;
                    var chat = m["chat"]!["id"]!.ToString();
                    // before anything is done: closed or killed from here on, the app does not get this message a second time
                    var kept = Keep(id, token, offset);
                    // written "as the group" or "as a channel": nobody's message, whatever id it carries
                    if (m["sender_chat"] is not null || IsShared("telegram", m["from"]?["id"]?.ToString())) continue;
                    // written in a topic of a group (a forum): the answer goes to that topic, not to General. A reply in a group without topics carries a
                    // thread id too, and Telegram refuses an answer that names it: only is_topic_message says it is a topic
                    long? topic = m["is_topic_message"] is JsonValue inTopic && inTopic.TryGetValue(out bool yes) && yes && m["message_thread_id"] is JsonValue thread && thread.TryGetValue(out long n) ? n : null;
                    async Task Reply(string t)
                    {
                        foreach (var part in Parts(t, 4000))
                        {
                            var body = new JsonObject { ["chat_id"] = long.Parse(chat), ["text"] = part };
                            if (topic is { } at) body["message_thread_id"] = at;
                            await Send(new(HttpMethod.Post, url + "sendMessage") { Content = JsonContent.Create(body) }, ct);
                        }
                    }
                    // the person, not the group: a group would let every member in
                    if (m["from"]?["id"]?.ToString() is not { } sender) continue;
                    // and what that person may read (notes, the job list) is not for the group's other members: it goes to their private chat, whose id is their own
                    async Task Aside(string t)
                    {
                        try
                        {
                            foreach (var part in Parts(t, 4000))
                                await Send(new(HttpMethod.Post, url + "sendMessage") { Content = JsonContent.Create(new { chat_id = long.Parse(sender), text = part }) }, ct);
                        }
                        // the person never opened a chat with the bot: Telegram refuses, and the group is told only that
                        catch (Exception) when (!ct.IsCancellationRequested) { await Reply(Say("BOT_PRIVATE_CHAT_CLOSED")); return; }
                        await Reply(Say("BOT_ANSWERED_PRIVATELY"));
                    }
                    await Handle(id, sender, m["from"]?["username"]?.ToString() ?? m["from"]?["first_name"]?.ToString() ?? "", [], "", text, Reply, ct, chat == sender ? null : Aside, !kept);
                }
                await Task.Delay(500, ct);
            }
            catch (Exception e) when (!ct.IsCancellationRequested) { state.State = Failed(id, "Telegram", state.State, e); await Task.Delay(10_000, ct); }
        }
        state.State = new("");
    }

    /// <summary>
    /// The status line of a bot whose loop failed: the app's own sentence when the error carries one (a refused token, the status the server
    /// answered), else a sentence for its kind. The system's text (a socket or HTTP error in the system's language, a parser's message)
    /// goes to the log, once per change of the line, never to the page.
    /// </summary>
    I18nText Failed(string id, string platform, I18nText shown, Exception e)
    {
        var line = e.Data["i18n.code"] is string ? I18n.From(e)
            : e is HttpRequestException or TaskCanceledException or TimeoutException or System.Net.Sockets.SocketException ? I18n.Of("BOT_CANNOT_REACH_SERVER", $"không kết nối được tới {platform}, đang thử lại", platform)
            : e is JsonException or NullReferenceException or InvalidOperationException or FormatException ? I18n.Of("BOT_ANSWER_NOT_READABLE", $"{platform} trả lời không đọc được, đang thử lại", platform)
            : I18n.Of("BOT_STOPPED_ON_ERROR", "gặp lỗi, đang thử lại");
        if (shown.Code != line.Code) log.LogWarning("bot {Bot} ({Platform}): {Kind}: {Error}", id, platform, e.GetType().Name, e.Message);
        return line;
    }

    async Task Discord(string id, CancellationToken ct)
    {
        var after = new Dictionary<string, string>(); // per channel, the last message seen
        var state = Of(id);
        while (Running(id) is var (bot, token))
        {
            var before = Before(bot, token);
            var pull = bot.Channels!.Where(c => c.Pull && !Reads(before, c.Id)).ToList();
            foreach (var gone in after.Keys.Where(k => pull.All(c => c.Id != k)).ToList()) after.Remove(gone);
            I18nText? failed = null;
            foreach (var channel in pull)
            {
                var path = $"/channels/{channel.Id}/messages";
                try
                {
                    // start from now: what was written before is left alone
                    if (!after.TryGetValue(channel.Id, out var last))
                        after[channel.Id] = last = (await Send(Discord(token, HttpMethod.Get, path + "?limit=1"), ct))!.AsArray().FirstOrDefault()?["id"]?.ToString() ?? "0";
                    var messages = (await Send(Discord(token, HttpMethod.Get, path + $"?limit=20&after={last}"), ct))!.AsArray();
                    foreach (var m in messages.OrderBy(m => ulong.Parse(m!["id"]!.ToString())))
                    {
                        // at or below the last one seen: given again, not written again; its command would run a second time
                        if (ulong.Parse(m!["id"]!.ToString()) <= (ulong.TryParse(after[channel.Id], out var had) ? had : 0)) continue;
                        after[channel.Id] = m!["id"]!.ToString();
                        if (m["author"]?["bot"]?.GetValue<bool>() == true || m["content"]?.ToString() is not { Length: > 0 } text) continue;
                        var sender = m["author"]!["id"]!.ToString();
                        async Task Reply(string t)
                        {
                            foreach (var part in Parts(t, 1900))
                                await Send(Discord(token, HttpMethod.Post, path, new { content = part, allowed_mentions = new { parse = Array.Empty<string>() } }), ct);
                        }
                        var name = m["author"]?["global_name"]?.ToString() ?? m["author"]?["username"]?.ToString() ?? "";
                        await Handle(id, sender, name, await Roles(bot, token, channel.GuildId, sender, ct), channel.GuildId, text, Reply, ct);
                    }
                }
                catch (Exception e) when (!ct.IsCancellationRequested) { failed = Failed(id, "Discord", state.State, e); }
            }
            state.State = failed ?? I18n.Of("RUNNING_2", "đang chạy");
            await Task.Delay(failed is not null ? 10_000 : cfg["VideoTranslator:DiscordApi"] is null ? 3000 : 300, ct);
        }
        state.State = new("");
    }

    /// <summary>One loop per enabled bot; a loop ends by itself when its bot is switched off or deleted, and is started again here.</summary>
    protected override async Task ExecuteAsync(CancellationToken ct)
    {
        await Task.Yield();
        Listen();
        var loops = new Dictionary<string, Task>();
        while (!ct.IsCancellationRequested)
        {
            try
            {
                var all = All();
                // switched off since: the line that said why it did not run goes with it
                foreach (var b in all.Where(b => !Ready(b) && Of(b.Id).State.Code == "BOT_SAME_TOKEN_NOT_RUNNING")) Of(b.Id).State = new("");
                foreach (var b in all.Where(Ready))
                    if (!loops.TryGetValue(b.Id, out var loop) || loop.IsCompleted)
                    {
                        // not started beside the bot that already reads this account; its state line says why
                        if (Open(b.Token) is { Length: > 0 } token && Twin(b, token) is { } twin)
                        {
                            Of(b.Id).State = I18n.Of("BOT_SAME_TOKEN_NOT_RUNNING", $"không chạy: bot “{twin.Name}” đang dùng cùng token, một tài khoản bot chỉ chạy ở một bot", twin.Name);
                            continue;
                        }
                        loops[b.Id] = Task.Run(() => b.Platform == "discord" ? Discord(b.Id, ct) : Telegram(b.Id, ct), ct);
                    }
            }
            // any error: with BackgroundServiceExceptionBehavior.Ignore an escaping one would end every bot for the session, silently
            catch (Exception e) when (!ct.IsCancellationRequested) { log.LogWarning("bots: the store cannot be read: {Error}", e.Message); }
            await Task.Delay(cfg["VideoTranslator:DiscordApi"] is null ? 2000 : 300, ct);
        }
    }
}
