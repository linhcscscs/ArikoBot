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
