using Microsoft.AspNetCore.Mvc;

/// <summary>
/// The Telegram and Discord bots. Tokens and AI keys go in and never come out. JSON body, so no other web page can send it.
/// "list" and "{id}" are the bots themselves; the routes without an id are the older view of the first Telegram bot and
/// the first Discord bot, kept for the Rust window and old scripts.
/// </summary>
[ApiController, LocalOnly, Route("api/bots")]
public class BotsController(Bots bots) : ControllerBase
{
    public record Change(BotSettings Settings, string? TelegramToken, string? DiscordToken, string? Key);
    public record Create(string? Platform, string? Name);
    public record Edit(Bot Bot, string? Token, string? Key, string? Seen = null);
    public record Typed(string? Token);
    public record Target(string? Channel);
    public record Wanted(string? Name, string? Username);

    object Dto()
    {
        var s = bots.Settings;
        I18nText telegram = bots.StateOf("telegram"), discord = bots.StateOf("discord");
        return new
        {
            settings = s with { TelegramToken = "", DiscordToken = "", Key = "" },
            hasTelegramToken = s.TelegramToken != "", hasDiscordToken = s.DiscordToken != "", hasKey = s.Key != "",
            telegramState = telegram.Text, telegramStateCode = telegram.Code, telegramStateArgs = telegram.Args,
            discordState = discord.Text, discordStateCode = discord.Code, discordStateArgs = discord.Args,
            bots.Stranger, bots.StrangerPlatform,
        };
    }

    object Dto(Bot b)
    {
        var live = bots.Of(b.Id);
        // seen: of the bot as stored (secrets as kept, encrypted); sent back with PUT {id}, see Stamp
        return new { bot = b with { Token = "", Key = "" }, seen = Stamp.Of(b), hasToken = b.Token != "", hasKey = b.Key != "", state = live.State.Text, stateCode = live.State.Code, stateArgs = live.State.Args, stranger = live.Stranger };
    }

    // the store could not be read: nothing was overwritten
    static IActionResult Unsaved(IOException e) => I18n.Reply(500, I18n.From(e));

    static IActionResult Shared() => I18n.Bad("TELEGRAM_ID_SHARED_NOT_A_PERSON", "ID này Telegram dùng chung cho mọi tin gửi ẩn danh thay mặt nhóm hoặc kênh, không phải của một người: không thêm được.");

    static IActionResult? Wrong(string? provider, string? url, params string?[] admins)
    {
        if (!Crawler.Providers.ContainsKey(provider ?? "")) return I18n.Bad("INVALID_AI_PROVIDER", "Nhà cung cấp AI không hợp lệ");
        if (!Crawler.IsAiUrl(url)) return I18n.Bad("AI_ADDRESS_MUST_HTTPS_MACHINE", "Địa chỉ AI phải là https hoặc máy này");
        foreach (var admin in admins)
            if (!string.IsNullOrWhiteSpace(admin) && !Bots.IsId(admin.Trim())) return I18n.Bad("ADMIN_ID_CONTAINS_DIGITS_ONLY_3", "ID Admin chỉ gồm chữ số (3–25 số)");
        return null;
    }

    async Task<IActionResult> Guard(Func<Task<IActionResult>> run)
    {
        try { return await run(); }
        catch (IOException e) { return Unsaved(e); }
        catch (KeyNotFoundException e) { return I18n.NotFound(e); }
        catch (InvalidOperationException e) when (e.Data["i18n.code"] is "RECORD_CHANGED_ELSEWHERE") { return I18n.Conflict(I18n.From(e)); } // changed in another window since it was read
        catch (Exception e) when (e.Data["i18n.code"] is string) { return I18n.Bad(e); } // what Discord or Telegram refused, in the app's own words
        // no answer, or one that is not what Discord or Telegram send: never the exception's own text, which may name an address
        catch (Exception) when (!HttpContext.RequestAborted.IsCancellationRequested) { return I18n.Bad("COULD_NOT_REACH_BOT_SERVER", "Không kết nối được tới máy chủ của Telegram hoặc Discord"); }
    }

    [HttpGet] public IActionResult Get() => Ok(Dto());

    [HttpPost("users"), RequestSizeLimit(1_000)]
    public IActionResult Add([FromBody] BotUser user)
    {
        if (Bots.IsShared(user.Platform, user.Id)) return Shared();
        try { return bots.AddUser(user) ? Ok(Dto()) : I18n.Bad("ID_CONTAINS_DIGITS_ONLY_3_25", "ID chỉ gồm chữ số (3–25 số)"); }
        catch (IOException e) { return Unsaved(e); }
    }

    [HttpDelete("users/{platform}/{id}")]
    public IActionResult Remove(string platform, string id)
    {
        try { bots.RemoveUser(platform, id); }
        catch (IOException e) { return Unsaved(e); }
        return Ok(Dto());
    }

    [HttpPut, RequestSizeLimit(4_000)]
    public IActionResult Put([FromBody] Change f)
    {
        if (Wrong(f.Settings.Provider, f.Settings.Url, f.Settings.TelegramAdmin, f.Settings.DiscordAdmin) is { } wrong) return wrong;
        if (Bots.IsShared("telegram", f.Settings.TelegramAdmin)) return Shared();
        try { bots.Save(f.Settings, f.TelegramToken, f.DiscordToken, f.Key); }
        catch (IOException e) { return Unsaved(e); }
        return Ok(Dto());
    }

    [HttpGet("list")]
    public Task<IActionResult> List() => Guard(() => Task.FromResult<IActionResult>(Ok(new { bots = bots.All().Select(Dto) })));

    [HttpPost("list"), RequestSizeLimit(1_000)]
    public Task<IActionResult> New([FromBody] Create f) => Guard(() => Task.FromResult<IActionResult>(
        f.Platform is "telegram" or "discord" ? Ok(Dto(bots.Save(new Bot("", f.Platform, f.Name ?? ""), null, null))) : I18n.Bad("CHOOSE_TELEGRAM_OR_DISCORD", "Chọn Telegram hoặc Discord")));

    [HttpPut("{id}"), RequestSizeLimit(200_000)]
    public Task<IActionResult> Save(string id, [FromBody] Edit f) => Guard(() => Task.FromResult(
        f.Bot is null || bots.Find(id) is not { } old ? I18n.NotFound("NO_SUCH_BOT", "Không có bot này")
        : Bots.IsShared(old.Platform, f.Bot.Admin) || (f.Bot.Users ?? []).Any(u => Bots.IsShared(old.Platform, u?.Id)) ? Shared()
        : Wrong(f.Bot.Provider, f.Bot.Url, f.Bot.Admin) ?? Ok(Dto(Stored(bots.Save(f.Bot with { Id = id }, f.Token, f.Key, existing: true, seen: f.Seen))))));

    /// <summary>As the next read gives it: the stamp is of the stored form.</summary>
    Bot Stored(Bot saved) => bots.Find(saved.Id) ?? saved;

    /// <summary>leave=true: a Discord bot leaves every server first.</summary>
    [HttpDelete("{id}")]
    public Task<IActionResult> Delete(string id, bool leave, CancellationToken ct) => Guard(async () => { await bots.Delete(id, leave, ct); return NoContent(); });

    [HttpPost("{id}/check"), RequestSizeLimit(1_000)]
    public Task<IActionResult> Check(string id, [FromBody] Typed f, CancellationToken ct) => Guard(async () => Ok(await bots.Check(id, f.Token, ct)));

    [HttpPost("{id}/test"), RequestSizeLimit(1_000)]
    public Task<IActionResult> Test(string id, [FromBody] Target f, CancellationToken ct) => Guard(async () => { await bots.Test(id, f.Channel, ct); return NoContent(); });

    /// <summary>Commands and refusals, newest first; no chat.</summary>
    [HttpGet("{id}/log")]
    public Task<IActionResult> Log(string id) => Guard(() => Task.FromResult<IActionResult>(Ok(bots.Log(id))));

    /// <summary>A manager bot: the t.me link that opens Telegram's own screen for making a bot it will manage.</summary>
    [HttpPost("{id}/newbot"), RequestSizeLimit(1_000)]
    public Task<IActionResult> NewBot(string id, [FromBody] Wanted f, CancellationToken ct) => Guard(async () => Ok(await bots.NewBotLink(id, f.Name, f.Username, ct)));

    /// <summary>A bot made by a manager: Telegram revokes its token and gives a new one.</summary>
    [HttpPost("{id}/replace-token"), RequestSizeLimit(1_000)]
    public Task<IActionResult> ReplaceToken(string id, [FromBody] Typed f, CancellationToken ct) => Guard(async () => Ok(Dto(await bots.ReplaceToken(id, ct))));

    [HttpGet("{id}/members")]
    public Task<IActionResult> Members(string id, string? guild, string? query, CancellationToken ct) => Guard(async () => Ok(await bots.Members(id, guild ?? "", query ?? "", ct)));
}
