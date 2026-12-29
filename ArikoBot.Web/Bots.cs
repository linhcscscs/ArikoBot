using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.DataProtection;

/// <summary>
/// Someone else who may talk to the agent. Platform: "telegram" or "discord"; Name is only a note for the owner.
/// With nothing ticked they can only chat. None of these gives more than the agent itself has.
/// </summary>
public record BotUser(string Platform, string Id, string Name = "", bool ReadNotes = false, bool StrongModel = false, string[]? Sections = null);

/// <summary>A Discord channel of one bot. Push: workflows may send there. Pull: the bot reads it and answers.</summary>
public record BotChannel(string Id, string Name = "", string GuildId = "", string GuildName = "", bool Push = false, bool Pull = false);

/// <summary>What holding a Discord role gives. Level "admin" = full rights, "user" = chatting plus what is ticked.</summary>
public record BotRole(string Id, string Name = "", string GuildId = "", string Level = "user", bool ReadNotes = false, bool StrongModel = false, string[]? Sections = null);

/// <summary>Where one app event is told: Event is job_done, job_failed, post_done or post_failed; To is a push channel (Discord) or the admin / an allowed user (Telegram).</summary>
public record BotEvent(string Event, string To);

/// <summary>One line of a bot's command log: commands and refusals only, never what people chat about. Level: admin, user or stranger.</summary>
public record BotLogEntry(DateTimeOffset At, string Who, string Name, string Level, string What, string Result);

/// <summary>
/// One bot. Token and Key are stored encrypted. Admin is the only id with full rights; set in the app, never from a chat.
/// Skills: null = every skill of its agent, otherwise only these ids. Events: what it tells, off when empty.
/// Manager: a Telegram bot allowed (in BotFather) to create bots; ManagedBy and Account: for a bot created that way, the manager's id here and the new bot's Telegram id.
/// </summary>
public record Bot(string Id, string Platform, string Name = "", bool Enabled = false, string Token = "", string Agent = "main", string Provider = "ollama",
    string Model = "", string Url = "", string Key = "", string Admin = "", BotUser[]? Users = null, BotChannel[]? Channels = null, BotRole[]? Roles = null, string[]? Skills = null,
    BotEvent[]? Events = null, bool Manager = false, string ManagedBy = "", string Account = "");

/// <summary>The first Telegram bot and the first Discord bot as one object: what the app had before there was a list (bots.json, old backups, the old API).</summary>
public record BotSettings(bool Telegram = false, string TelegramToken = "", bool Discord = false, string DiscordToken = "", string DiscordChannel = "",
    string Agent = "main", string Provider = "ollama", string Model = "", string Url = "", string Key = "", BotUser[]? Users = null,
    string TelegramAdmin = "", string DiscordAdmin = "");

/// <summary>
/// Chat with an agent from Telegram or Discord. Every bot is polled from this machine, so nothing has to be reachable
/// from the internet. The agent's limits apply as in the app. Works only while the app is running.
/// </summary>
public class Bots(JobRunner runner, Agent agent, PrefStore prefs, SocialStore social, SocialScheduler scheduler, IServiceProvider sp,
    IDataProtectionProvider dp, IConfiguration cfg, ILogger<Bots> log) : BackgroundService
{
    public const int Max = 20, Logged = 500, LoggedStrangers = 100;
    public static readonly string[] Events = ["job_done", "job_failed", "post_done", "post_failed"];
    public const ulong Administrator = 1UL << 3, ViewChannel = 1UL << 10, SendMessages = 1UL << 11, ReadHistory = 1UL << 16;
    static readonly HttpClient Http = new() { Timeout = TimeSpan.FromSeconds(60) };
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    readonly IDataProtector protector = dp.CreateProtector("VideoTranslator.Bots");
    readonly object gate = new();
    bool migrated;

    /// <summary>What changes while a bot runs: its state line, the last id it refused (for the user to copy), and the strangers already answered once.</summary>
    public class Live
    {
        public I18nText State = new("");
        public string Stranger = "";
        public readonly HashSet<string> Told = [];
        public HashSet<string> Checked = []; // the Discord channels the last check saw, replaced as a whole
        public DateTime Expect;               // until when a manager bot takes a new bot made through its link
    }
    readonly ConcurrentDictionary<string, Live> live = new();
    readonly ConcurrentDictionary<string, (DateTime At, string[] Roles)> members = new(); // who holds which Discord roles, for a minute
    public Live Of(string id) => live.GetOrAdd(id, _ => new());

    public string Stranger { get; private set; } = "";
    public string StrangerPlatform { get; private set; } = ""; // "telegram" or "discord": an id means nothing without it

    // for tests only, and only towards this machine: a bot token can never be sent elsewhere
    string Api(string name, string real) => cfg["VideoTranslator:" + name] is { } u && u.StartsWith("http://127.0.0.1:") ? u : real;
    string TelegramUrl(string token) => $"{Api("TelegramApi", "https://api.telegram.org")}/bot{token}/";
    Docs Store => new(Path.Combine(runner.DataDir, "store.db"));
    string OldFile => Path.Combine(runner.DataDir, "bots.json");

    static string NewId() => Guid.NewGuid().ToString("N")[..10];
    static string Cut(string? s, int max) => (s ?? "").Trim() is var t && t.Length > max ? t[..max] : t;
    public static bool IsId(string? id) => Regex.IsMatch(id ?? "", @"^[0-9]{3,25}$");

    /// <summary>
    /// Telegram's own senders: 777000 (Telegram, and a channel's post forwarded into its group), 1087968824 (an admin writing "as the group"),
    /// 136817688 (someone writing "as a channel"). The same ids in every group, whoever wrote: never a person, so never an admin or a user here.
    /// </summary>
    public static readonly string[] TelegramShared = ["777000", "1087968824", "136817688"];
    public static bool IsShared(string? platform, string? id) => platform == "telegram" && TelegramShared.Contains((id ?? "").Trim());

    /// <summary>Every bot, in the order they were added. IOException when the store is there but cannot be read.</summary>
    public List<Bot> All()
    {
        lock (gate)
        {
            if (!migrated)
            {
                // bots.json of an earlier version becomes two bots, once; the file is kept under another name
                if (File.Exists(OldFile) && Store.List<Bot>("bots").Count == 0 && SafeFile.Load<BotSettings>(OldFile, Json) is { } old)
                {
                    foreach (var b in Split(old)) Store.Put("bots", b.Id, b);
                    File.Move(OldFile, OldFile + ".migrated", true);
                }
                migrated = true;
            }
            return Store.List<Bot>("bots");
        }
    }

    public Bot? Find(string id) => All().FirstOrDefault(b => b.Id == id);

    public static IEnumerable<Bot> Split(BotSettings s)
    {
        var users = (s.Users ?? []).Where(u => u is not null).ToList();
        Bot One(string platform, bool on, string? token, string? admin) => new(NewId(), platform, platform == "discord" ? "Discord" : "Telegram", on, token ?? "",
            s.Agent ?? "main", s.Provider ?? "ollama", s.Model ?? "", s.Url ?? "", s.Key ?? "", admin ?? "", [.. users.Where(u => u.Platform == platform)]);
        if (s.Telegram || !string.IsNullOrEmpty(s.TelegramToken + s.TelegramAdmin) || users.Any(u => u.Platform == "telegram"))
            yield return One("telegram", s.Telegram, s.TelegramToken, s.TelegramAdmin);
        if (s.Discord || !string.IsNullOrEmpty(s.DiscordToken + s.DiscordAdmin + s.DiscordChannel) || users.Any(u => u.Platform == "discord"))
            yield return One("discord", s.Discord, s.DiscordToken, s.DiscordAdmin) with { Channels = IsId(s.DiscordChannel) ? [new(s.DiscordChannel, Push: true, Pull: true)] : null };
    }

    /// <summary>The old single-bot view. An unreadable store shows as nothing here; a save still refuses to write over it.</summary>
    public BotSettings Settings
    {
        get
        {
            List<Bot> all;
            try { all = All(); }
            catch (IOException) { return new(); }
            Bot? t = all.FirstOrDefault(b => b.Platform == "telegram"), d = all.FirstOrDefault(b => b.Platform == "discord"), ai = t ?? d;
            return new(t?.Enabled == true, t?.Token ?? "", d?.Enabled == true, d?.Token ?? "", d?.Channels?.FirstOrDefault()?.Id ?? "",
                ai?.Agent ?? "main", ai?.Provider ?? "ollama", ai?.Model ?? "", ai?.Url ?? "", ai?.Key ?? "", [.. (t?.Users ?? []).Concat(d?.Users ?? [])], t?.Admin ?? "", d?.Admin ?? "");
        }
    }

    public I18nText StateOf(string platform)
    {
        try { return All().FirstOrDefault(b => b.Platform == platform) is { } b ? Of(b.Id).State : new(""); }
        catch (IOException) { return new(""); }
    }

    /// <summary>A stored secret in clear, for the password-protected backup.</summary>
    public string Reveal(string secret) => Open(secret);

    string Open(string secret)
    {
        try { return secret == "" ? "" : protector.Unprotect(secret); }
        catch (System.Security.Cryptography.CryptographicException) { return ""; }
    }

    /// <summary>
    /// Creates (an id not in the store) or changes one bot; its platform never changes. A secret given as null is kept,
    /// "" removes it. The AI key is dropped when it would go to another server. existing: only a change, so a bot deleted meanwhile does not come back.
    /// seen: the stamp the page read with the bot (Stamp); InvalidOperationException RECORD_CHANGED_ELSEWHERE when the bot changed since. Null: saved as before.
    /// </summary>
    public Bot Save(Bot next, string? token, string? key, bool trusted = false, bool existing = false, string? seen = null)
    {
        lock (gate)
        {
            var all = All();
            var old = all.FirstOrDefault(b => b.Id == next.Id);
            if (old is null && existing) throw new KeyNotFoundException("Không có bot này").With("NO_SUCH_BOT");
            if (old is not null) Stamp.Check(seen, old);
            if (old is null && all.Count >= Max) throw new InvalidOperationException($"Tối đa {Max} bot").With("AT_MOST_BOTS", Max.ToString());
            old ??= new(Regex.IsMatch(next.Id ?? "", "^[a-z0-9]{4,40}$") ? next.Id! : NewId(), next.Platform == "discord" ? "discord" : "telegram");
            string Seal(string? given, string kept) => given is null ? kept : given.Trim() == "" ? "" : protector.Protect(given.Trim());
            var moved = (next.Provider ?? "ollama") != old.Provider || (next.Url ?? "") != old.Url;
            var discord = old.Platform == "discord";
            string[] Sections(string[]? given) => [.. Agent.Sections.Intersect(given ?? [])];
            var bot = new Bot(old.Id, old.Platform, Cut(next.Name, 40) is { Length: > 0 } name ? name : discord ? "Discord" : "Telegram", next.Enabled, Seal(token, old.Token),
                next.Agent ?? "main", next.Provider ?? "ollama", next.Model ?? "", next.Url ?? "", Seal(key, moved ? "" : old.Key), IsShared(old.Platform, next.Admin) ? "" : (next.Admin ?? "").Trim(),
                [.. (next.Users ?? []).Where(u => u is not null && IsId(u.Id?.Trim()) && !IsShared(old.Platform, u.Id)).Select(u => new BotUser(old.Platform, u.Id.Trim(), Cut(u.Name, 40), u.ReadNotes, u.StrongModel, Sections(u.Sections))).DistinctBy(u => u.Id)],
                !discord ? null : [.. (next.Channels ?? []).Where(c => c is not null && IsId(c.Id) && (c.Push || c.Pull)).Select(c => c with { Name = Cut(c.Name, 100), GuildId = IsId(c.GuildId) ? c.GuildId : "", GuildName = Cut(c.GuildName, 100) }).DistinctBy(c => c.Id)],
                // no role is admin unless the owner chose exactly that word
                !discord ? null : [.. (next.Roles ?? []).Where(r => r is not null && IsId(r.Id) && IsId(r.GuildId)).Select(r => r with { Name = Cut(r.Name, 100), Level = r.Level == "admin" ? "admin" : "user", Sections = Sections(r.Sections) }).DistinctBy(r => r.Id)],
                next.Skills is null ? null : [.. next.Skills.Where(s => s is not null).Select(s => Cut(s, 40)).Distinct().Take(200)],
                [.. (next.Events ?? []).Where(e => e is not null && Events.Contains(e.Event) && IsId(e.To)).DistinctBy(e => (e.Event, e.To)).Take(40)],
                !discord && next.Manager,
                // which bot made it is known only to the app itself, never taken from a form
                trusted && Regex.IsMatch(next.ManagedBy ?? "", "^[a-z0-9]{4,40}$") ? next.ManagedBy! : old.ManagedBy, trusted && IsId(next.Account) ? next.Account : old.Account);
            Store.Put("bots", bot.Id, bot);
            var state = Of(bot.Id);
            lock (state.Told) state.Told.Clear();
            members.Clear();
            return bot;
        }
    }

    /// <summary>The old save: the first Telegram bot and the first Discord bot (made when there is something to keep), one AI setting for both.</summary>
    public void Save(BotSettings next, string? telegramToken, string? discordToken, string? key)
    {
        lock (gate)
        {
            var all = All();
            void One(string platform, bool on, string? token, string? admin, string? channel)
            {
                var old = all.FirstOrDefault(b => b.Platform == platform);
                if (old is null && !on && string.IsNullOrWhiteSpace(token + admin + channel)) return;
                old ??= new("", platform);
                var bot = old with { Enabled = on, Agent = next.Agent, Provider = next.Provider, Model = next.Model, Url = next.Url, Admin = admin ?? "" };
                var id = Regex.Match(channel ?? "", @"\d{3,25}").Value;
                // the list of channels is left alone unless the one this view shows was changed
                if (platform == "discord" && id != (old.Channels?.FirstOrDefault()?.Id ?? "")) bot = bot with { Channels = id == "" ? [] : [new(id, Push: true, Pull: true)] };
                Save(bot, token, key);
            }
            One("telegram", next.Telegram, telegramToken, next.TelegramAdmin, "");
            One("discord", next.Discord, discordToken, next.DiscordAdmin, next.DiscordChannel);
        }
    }

    /// <summary>Old API: adds or changes one on the first bot of that platform. False when the id is not one (digits only).</summary>
    public bool AddUser(BotUser user)
    {
        var id = (user.Id ?? "").Trim();
        if (user.Platform is not ("telegram" or "discord") || !IsId(id) || IsShared(user.Platform, id)) return false;
        lock (gate)
        {
            var bot = All().FirstOrDefault(b => b.Platform == user.Platform) ?? new("", user.Platform);
            Save(bot with { Users = [.. (bot.Users ?? []).Where(u => u.Id != id), user with { Id = id }] }, null, null);
        }
        return true;
    }

    public void RemoveUser(string platform, string id)
    {
        lock (gate)
            if (All().FirstOrDefault(b => b.Platform == platform) is { } bot) Save(bot with { Users = [.. (bot.Users ?? []).Where(u => u.Id != id)] }, null, null);
    }

    /// <summary>Forgets the bot and its token. leave: a Discord bot first leaves every server it is in (the bot account itself can only be deleted on Discord's site).</summary>
    public async Task Delete(string id, bool leave, CancellationToken ct)
    {
        if (Find(id) is not { } bot) return;
        if (leave && bot.Platform == "discord" && Open(bot.Token) is { Length: > 0 } token)
            // shortcut: the first 200 servers only (one page), page through "after" when a bot is in more
            foreach (var g in (await Send(Discord(token, HttpMethod.Get, "/users/@me/guilds"), ct))!.AsArray())
                if (g?["id"]?.ToString() is { } guild && IsId(guild)) await Send(Discord(token, HttpMethod.Delete, $"/users/@me/guilds/{guild}"), ct);
        lock (gate) { Store.Delete("bots", id); Store.Clear(LogOf(id)); Store.Clear(LogOf(id, true)); }
        live.TryRemove(id, out _);
        Keep(id, "", null);
    }

    /// <summary>For a backup: no secrets in the list; they go apart, in clear, under the backup's password.</summary>
    public (List<Bot> Bots, Dictionary<string, string[]> Secrets) Export()
    {
        var all = All();
        return ([.. all.Select(b => b with { Token = "", Key = "" })], all.ToDictionary(b => b.Id, b => new[] { Open(b.Token), Open(b.Key) }));
    }

    /// <summary>Whether Import can take this file without going over Max: a bot whose id is here is changed, not added.</summary>
    public bool Fits(IEnumerable<Bot> file)
    {
        var here = All().Select(b => b.Id).ToHashSet();
        var count = here.Count;
        // as Save: an id that is not one gets a new one, so it always adds
        return count + file.Count(f => f is not null && f.Platform is "telegram" or "discord" && (!Regex.IsMatch(f.Id ?? "", "^[a-z0-9]{4,40}$") || here.Add(f.Id!))) <= Max;
    }

    /// <summary>
    /// From a backup, added to what is here. Every bot comes back switched off. A file never names the admin, nor maps a role to
    /// admin (whoever wrote it would be admin on this machine once the bot is on): the owner sets them here. Without rights it maps
    /// no role, and the people it lists only get to chat (those already here keep what they have). True when the file named an admin.
    /// </summary>
    public bool Import(IEnumerable<Bot> file, bool rights, Dictionary<string, string[]>? secrets)
    {
        var named = false;
        static string? Kept(string? secret) => string.IsNullOrEmpty(secret) ? null : secret; // an empty one keeps what is here
        foreach (var f in file)
        {
            if (f is null || f.Platform is not ("telegram" or "discord")) continue;
            var old = Find(f.Id ?? "");
            var ok = Crawler.Providers.ContainsKey(f.Provider ?? "") && Crawler.IsAiUrl(f.Url);
            var users = (f.Users ?? []).Where(u => u is not null);
            var secret = secrets?.GetValueOrDefault(f.Id ?? "");
            named |= IsId(f.Admin) && f.Admin != old?.Admin || rights && f.Roles?.Any(r => r?.Level == "admin") == true;
            Save(f with
            {
                Enabled = false, Provider = ok ? f.Provider : "ollama", Url = ok ? f.Url : "",
                Admin = old?.Admin ?? "",
                Users = rights ? [.. users] : [.. (old?.Users ?? []).Concat(users.Where(u => old?.Users?.Any(o => o.Id == u.Id) != true).Select(u => u with { ReadNotes = false, StrongModel = false, Sections = null }))],
                Roles = rights ? [.. (f.Roles ?? []).Where(r => r is not null).Select(r => r.Level == "admin" ? r with { Level = "user" } : r)] : old?.Roles,
            }, Kept(secret?.ElementAtOrDefault(0)), Kept(secret?.ElementAtOrDefault(1)), trusted: true);
        }
        return named;
    }

    HttpRequestMessage Discord(string token, HttpMethod method, string path, object? body = null)
    {
        var r = new HttpRequestMessage(method, Api("DiscordApi", "https://discord.com/api/v10") + path);
        r.Headers.TryAddWithoutValidation("Authorization", "Bot " + token);
        r.Headers.UserAgent.ParseAdd("DiscordBot (https://localhost, 1.0)");
        if (body is not null) r.Content = JsonContent.Create(body);
        return r;
    }

    async Task<JsonNode?> Send(HttpRequestMessage request, CancellationToken ct)
    {
        using (request)
        {
            using var res = await Http.SendAsync(request, ct);
            // never put the address in a message: Telegram's carries the token
            if (!res.IsSuccessStatusCode)
                throw (int)res.StatusCode is 401 or 403 or 404
                    ? new Exception("token hoặc kênh không đúng, hoặc bot chưa có quyền").With("WRONG_TOKEN_CHANNEL_BOT_LACKS_PERMISSION")
                    : new Exception($"máy chủ trả {(int)res.StatusCode}").With("SERVER_RETURNED", ((int)res.StatusCode).ToString());
            return await res.Content.ReadAsStringAsync(ct) is { Length: > 0 } text ? JsonNode.Parse(text) : null; // leaving a server answers with nothing
        }
    }

    static IEnumerable<string> Parts(string text, int max)
    {
        for (int i = 0; i < text.Length; i += max) yield return text.Substring(i, Math.Min(max, text.Length - i));
    }

    async Task Deliver(Bot bot, string token, string to, string text, CancellationToken ct)
    {
        var telegram = bot.Platform == "telegram";
        foreach (var part in Parts(text.Length > 12_000 ? text[..12_000] : text, telegram ? 4000 : 1900))
            await Send(telegram
                ? new(HttpMethod.Post, TelegramUrl(token) + "sendMessage") { Content = JsonContent.Create(new { chat_id = long.Parse(to), text = part }) }
                // words from a model or a workflow must not be able to ping anyone
                : Discord(token, HttpMethod.Post, $"/channels/{to}/messages", new { content = part, allowed_mentions = new { parse = Array.Empty<string>() } }), ct);
    }

    (Bot Bot, string Token) WithToken(Bot? bot, string? typed = null)
    {
        var token = string.IsNullOrWhiteSpace(typed) ? Open(bot?.Token ?? "") : typed.Trim();
        return bot is not null && token != "" ? (bot, token) : throw new Exception("Chưa nhập token bot ở tab Agent.").With("NO_BOT_TOKEN_ENTERED_AGENT_TAB");
    }

    Bot Known(string id) => Find(id) ?? throw new KeyNotFoundException("Không có bot này").With("NO_SUCH_BOT");

    /// <summary>
    /// A message from a workflow. bot: an id or a name; "" = the first enabled bot of that platform (else the first one).
    /// It goes only to someone already allowed to use that bot (Telegram), or to one of its push channels (Discord).
    /// </summary>
    public async Task Notify(string platform, string to, string text, CancellationToken ct, string which = "")
    {
        var telegram = platform != "discord";
        var all = All().Where(b => b.Platform == (telegram ? "telegram" : "discord")).ToList();
        var (bot, token) = WithToken(which == "" ? all.FirstOrDefault(b => b.Enabled) ?? all.FirstOrDefault()
            : all.FirstOrDefault(b => b.Id == which) ?? all.FirstOrDefault(b => b.Name.Equals(which, StringComparison.OrdinalIgnoreCase)));
        var push = (bot.Channels ?? []).Where(c => c.Push).Select(c => c.Id).ToList();
        if (to == "") to = telegram ? bot.Admin : push.FirstOrDefault() ?? "";
        if (!Reaches(bot, to))
            throw new Exception("Chỉ gửi được tới admin, người đã cho phép, hoặc kênh Discord của bot.").With("MESSAGES_GO_ONLY_ADMIN_ALLOWED_USERS");
        if (text.Trim() == "") throw new Exception("Tin nhắn trống.").With("THE_MESSAGE_IS_EMPTY");
        await Deliver(bot, token, to, text, ct);
    }

    /// <summary>Whom a bot may write to on its own: one of its push channels (Discord), its admin or someone it allows (Telegram).</summary>
    static bool Reaches(Bot bot, string to) => IsId(to) && (bot.Platform == "discord" ? (bot.Channels ?? []).Any(c => c.Push && c.Id == to) : to == bot.Admin || (bot.Users ?? []).Any(u => u.Id == to));

    /// <summary>A fixed line to see that sending works: to a Discord channel that is saved or that the last check found, or to the Telegram admin.</summary>
    public async Task Test(string id, string? channel, CancellationToken ct)
    {
        var (bot, token) = WithToken(Known(id));
        var to = bot.Platform == "discord" ? channel : bot.Admin;
        if (!IsId(to) || (bot.Platform == "discord" && !(bot.Channels ?? []).Any(c => c.Id == to) && !Of(id).Checked.Contains(to!))) throw new Exception("Chỉ gửi được tới admin, người đã cho phép, hoặc kênh Discord của bot.").With("MESSAGES_GO_ONLY_ADMIN_ALLOWED_USERS");
        await Deliver(bot, token, to!, "Bot đã kết nối với Ariko Bot.", ct);
    }

    /// <summary>
    /// What Discord gives one member in one channel, by its documented order: the @everyone role and the member's roles,
    /// ADMINISTRATOR and the owner get everything, then the channel's overwrites for @everyone, for the roles, for the member.
    /// </summary>
    public static ulong Permissions(string guild, string member, IReadOnlyCollection<string> memberRoles, bool owner, JsonArray roles, JsonArray? overwrites)
    {
        if (owner) return ulong.MaxValue;
        static ulong Bits(JsonNode? n) => ulong.TryParse(n?.ToString(), out var v) ? v : 0;
        ulong p = 0;
        foreach (var r in roles)
            if (r?["id"]?.ToString() is { } id && (id == guild || memberRoles.Contains(id))) p |= Bits(r["permissions"]);
        if ((p & Administrator) != 0) return ulong.MaxValue;
        var all = (overwrites ?? []).Where(o => o is not null).ToList();
        void Apply(Func<string, bool> whose)
        {
            ulong allow = 0, deny = 0;
            foreach (var o in all.Where(o => whose(o!["id"]?.ToString() ?? ""))) { allow |= Bits(o!["allow"]); deny |= Bits(o["deny"]); }
            p = p & ~deny | allow;
        }
        Apply(id => id == guild);
        Apply(memberRoles.Contains);
        Apply(id => id == member);
        return p;
    }

    /// <summary>
    /// Looks at what the token can reach, so the user picks from names and never types an id. The token is the typed one
    /// (not stored by this) or the stored one, and is never part of the answer.
    /// </summary>
    public async Task<object> Check(string id, string? typed, CancellationToken ct)
    {
        var (bot, token) = WithToken(Known(id), typed);
        if (bot.Platform == "telegram")
        {
            var who = (await Send(new(HttpMethod.Get, TelegramUrl(token) + "getMe"), ct))?["result"];
            // getMe says whether BotFather lets this bot create others (Bot API: can_manage_bots)
            return new { bot = new { id = who?["id"]?.ToString() ?? "", name = who?["username"]?.ToString() ?? "" }, canManage = who?["can_manage_bots"]?.GetValueKind() == JsonValueKind.True };
        }
        Task<JsonNode?> Get(string path) => Send(Discord(token, HttpMethod.Get, path), ct);
        var me = (await Get("/users/@me"))!;
        var app = (await Get("/applications/@me"))!;
        var botId = me["id"]!.ToString();
        var guilds = new List<object>();
        var seen = new HashSet<string>();
        // shortcut: 20 servers at most (four requests each), raise it together with a pause between them when someone needs more
        foreach (var g in (await Get("/users/@me/guilds"))!.AsArray().Take(20))
        {
            var guild = g!["id"]!.ToString();
            if (!IsId(guild)) continue;
            var roles = (await Get($"/guilds/{guild}/roles"))!.AsArray();
            string[] mine = [.. (await Get($"/guilds/{guild}/members/{botId}"))?["roles"]?.AsArray().Select(r => r!.ToString()) ?? []];
            var owner = g["owner"]?.GetValueKind() == JsonValueKind.True;
            guilds.Add(new
            {
                id = guild, name = g["name"]?.ToString() ?? "",
                channels = (await Get($"/guilds/{guild}/channels"))!.AsArray().Where(c => c?["type"]?.ToString() is "0" or "5") // text and announcement
                    .OrderBy(c => int.TryParse(c!["position"]?.ToString(), out var at) ? at : 0).Select(c =>
                    {
                        var p = Permissions(guild, botId, mine, owner, roles, c!["permission_overwrites"] as JsonArray);
                        seen.Add(c["id"]!.ToString());
                        return new { id = c["id"]!.ToString(), name = c["name"]?.ToString() ?? "", canRead = (p & (ViewChannel | ReadHistory)) == (ViewChannel | ReadHistory), canSend = (p & (ViewChannel | SendMessages)) == (ViewChannel | SendMessages) };
                    }).ToList(),
                // not @everyone, and not the roles Discord makes for bots and boosters: nobody is given those
                roles = roles.Where(r => r!["id"]!.ToString() != guild && r["managed"]?.GetValueKind() != JsonValueKind.True).Select(r => new { id = r!["id"]!.ToString(), name = r["name"]?.ToString() ?? "" }).ToList(),
            });
        }
        Of(id).Checked = seen;
        var flags = long.TryParse(app["flags"]?.ToString(), out var f) ? f : 0;
        return new
        {
            bot = new { id = botId, name = me["global_name"]?.ToString() ?? me["username"]?.ToString() ?? "", avatar = me["avatar"]?.ToString() ?? "" },
            invite = $"https://discord.com/oauth2/authorize?client_id={app["id"]}&scope=bot&permissions={ViewChannel | SendMessages | ReadHistory}",
            intentOff = (flags & (1L << 18 | 1L << 19)) == 0, // GATEWAY_MESSAGE_CONTENT, or _LIMITED for a small bot: without one, messages arrive empty
            guilds,
        };
    }

    /// <summary>People of one Discord server whose name starts with the query, to add one without typing an id.</summary>
    public async Task<object> Members(string id, string guild, string query, CancellationToken ct)
    {
        var (_, token) = WithToken(Known(id));
        if (!IsId(guild) || query.Trim() == "") return Array.Empty<object>();
        var found = await Send(Discord(token, HttpMethod.Get, $"/guilds/{guild}/members/search?limit=10&query={Uri.EscapeDataString(Cut(query, 32))}"), ct);
        return found!.AsArray().Where(m => m?["user"]?["bot"]?.GetValueKind() != JsonValueKind.True)
            .Select(m => new { id = m!["user"]!["id"]!.ToString(), name = (m["nick"] ?? m["user"]!["global_name"] ?? m["user"]!["username"])?.ToString() ?? "" }).ToList();
    }

    /// <summary>The roles a sender holds in a server. Messages read over REST do not carry them, so the member is looked up, at most once a minute.</summary>
    async Task<string[]> Roles(Bot bot, string token, string guild, string user, CancellationToken ct)
    {
        if (!(bot.Roles ?? []).Any(r => r.GuildId == guild) || !IsId(user)) return [];
        var key = $"{bot.Id}/{guild}/{user}";
        if (members.TryGetValue(key, out var hit) && hit.At > DateTime.UtcNow.AddMinutes(-1)) return hit.Roles;
        string[] roles;
        try { roles = [.. (await Send(Discord(token, HttpMethod.Get, $"/guilds/{guild}/members/{user}"), ct))?["roles"]?.AsArray().Select(r => r!.ToString()) ?? []]; }
        catch (Exception) when (!ct.IsCancellationRequested) { roles = []; } // left the server, or Discord did not answer: no role, so no right
        if (members.Count > 2000) members.Clear();
        members[key] = (DateTime.UtcNow, roles);
        return roles;
    }

    /// <summary>
    /// What this sender may do; null for a stranger. Admin: the bot's admin id, or a role the owner mapped to admin.
    /// Otherwise the rights of their own entry and of every mapped role they hold, together.
    /// </summary>
    public static (BotUser User, bool Admin)? Who(Bot bot, string id, IReadOnlyCollection<string> roles, string guild)
    {
        if (IsShared(bot.Platform, id)) return null; // also when a store from before still names one
        var held = (bot.Roles ?? []).Where(r => r.GuildId == guild && roles.Contains(r.Id)).ToList();
        if ((id != "" && id == bot.Admin) || held.Any(r => r.Level == "admin")) return (new(bot.Platform, id), true);
        var own = (bot.Users ?? []).FirstOrDefault(u => u.Id == id);
        if (own is null && held.Count == 0) return null;
        return (new(bot.Platform, id, own?.Name ?? "", own?.ReadNotes == true || held.Any(r => r.ReadNotes), own?.StrongModel == true || held.Any(r => r.StrongModel),
            [.. (own?.Sections ?? []).Concat(held.SelectMany(r => r.Sections ?? [])).Distinct()]), false);
    }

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
        return [.. Store.List<BotLogEntry>(LogOf(id)).Concat(Store.List<BotLogEntry>(LogOf(id, true))).OrderByDescending(l => l.At)];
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
    TimeSpan OffsetKept => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Bots:OffsetKeptSeconds"], out var s) && s > 0 ? s : 3600);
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
