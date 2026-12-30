using System.Collections.Concurrent;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.DataProtection;
using Microsoft.Extensions.Options;

/// <summary>
/// Chat with an agent from Telegram or Discord. Every bot is polled from this machine, so nothing has to be reachable
/// from the internet. The agent's limits apply as in the app. Works only while the app is running.
/// </summary>
public partial class Bots(JobRunner runner, Agent agent, PrefStore prefs, SocialStore social, SocialScheduler scheduler, IServiceProvider sp,
    IDataProtectionProvider dp, IConfiguration cfg, ILogger<Bots> log, IOptions<BotsOptions>? botOptions = null) : BackgroundService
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
                if (File.Exists(OldFile) && Store.Count("bots") == 0 && SafeFile.Load<BotSettings>(OldFile, Json) is { } old)
                {
                    Store.PutMany("bots", Split(old).Select(b => (b.Id, b)));
                    File.Move(OldFile, OldFile + ".migrated", true);
                }
                migrated = true;
            }
            return Store.List<Bot>("bots", Max);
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
}
