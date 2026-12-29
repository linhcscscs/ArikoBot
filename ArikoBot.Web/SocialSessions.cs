using System.Net.Http.Headers;
using System.Text.Json;
using System.Text.Json.Nodes;

/// <summary>
/// Keeps the social sign-ins alive: renews ahead of expiry in the background and hands out every token through one accessor
/// (Token), with one refresh in flight per account. Only each platform's official token endpoint is used; no passwords, no cookies.
/// </summary>
public class SocialSessions(SocialStore store, IConfiguration cfg) : BackgroundService
{
    /*  What "staying signed in" means per platform (documented OAuth behaviour; none of it tried against the real platforms yet).
     *  youtube  – Google OAuth 2.0 for installed apps, POST oauth2.googleapis.com/token grant_type=refresh_token.
     *             Access token ~1 h (expires_in). Refresh token has no fixed end, is normally NOT rotated (a new one in the answer is stored),
     *             dies when revoked, unused for 6 months, or after 7 days while the consent screen is in "Testing";
     *             a time-limited grant is announced by refresh_token_expires_in -> hard_expires_at (cannot be extended).
     *             Sure: endpoint, fields, invalid_grant. Unsure: whether Testing mode sends refresh_token_expires_in.
     *  threads  – Threads API long-lived token: 60 days; GET graph.threads.net/refresh_access_token?grant_type=th_refresh_token,
     *             allowed once the token is at least 24 h old and not expired; answers a token + expires_in. Treated as rotating:
     *             the new token is stored atomically and the old one is never sent again. Renewable without end. Unsure (not tried).
     *  facebook – Page access token taken from a long-lived user token (the guide's steps): no expiry date. Extending one needs
     *  (+instagram) the app secret (fb_exchange_token), which this app does not keep, so it is only checked (GET /{page-id}) once a day;
     *             error 190 (password change, role or app removed) -> reconnect. Unsure (not tried). */
    record Rule(string Mode, string Doc);
    static readonly Dictionary<string, Rule> Rules = new()
    {
        ["youtube"] = new("refresh", "Google refresh_token grant"),
        ["threads"] = new("refresh", "Threads th_refresh_token"),
        ["facebook"] = new("check", "Graph page token, no expiry"),
    };

    // never follows a redirect: a 307/308 would send the refresh token and the client secret on to wherever the answer points
    static readonly HttpClient Http = new(new SocketsHttpHandler { AllowAutoRedirect = false }) { Timeout = TimeSpan.FromSeconds(60) };
    readonly Dictionary<string, Task<Result>> running = [];
    readonly Dictionary<string, (int Fails, long Due)> retry = []; // Due in Environment.TickCount64 ms: a clock set back does not stretch the wait
    record Result(string? Token, Exception? Error);
    class Rejected(string reason, Exception e) : Exception(e.Message, e) { public string Reason => reason; }

    string Base(string key, string def) => cfg["VideoTranslator:Social:" + key] is { Length: > 0 } v ? v.TrimEnd('/') : def;
    string GoogleToken => Base("GoogleToken", "https://oauth2.googleapis.com/token");
    string Graph => Base("GraphApi", "https://graph.facebook.com");
    string Threads => Base("ThreadsApi", "https://graph.threads.net");
    TimeSpan Sec(string key, double def) => TimeSpan.FromSeconds(double.TryParse(cfg["VideoTranslator:Social:" + key], System.Globalization.CultureInfo.InvariantCulture, out var s) && s > 0 ? s : def);
    TimeSpan Every => Sec("KeepSeconds", 600);            // how often the keeper looks
    TimeSpan CheckEvery => Sec("CheckSeconds", 86400);    // Google keep-alive and Facebook validity check
    TimeSpan RetryBase => Sec("RetrySeconds", 60);        // first back-off after a network error
    TimeSpan MinAge => Sec("ThreadsMinAgeSeconds", 86400); // Threads refuses to refresh a token younger than 24 h

    static string Key(string platform) => platform == "instagram" ? "facebook" : platform;
    long Now => DateTimeOffset.UtcNow.ToUnixTimeSeconds() + (long.TryParse(cfg["VideoTranslator:Social:ClockShiftSeconds"], out var s) ? s : 0); // shift: tests only (a clock set back)
    /// <summary>A stored time; one in the future (the clock went back) counts as never, so it is renewed once instead of waiting.</summary>
    long Stamp(Dictionary<string, string> a, string k) => long.TryParse(a.GetValueOrDefault(k), out var v) && v <= Now + 60 ? v : 0;

    /// <summary>Fields a fresh connection starts with (connect endpoints): "now checked", no reconnect mark.</summary>
    public void Connected(string platform, Dictionary<string, string> a, JsonNode? googleAnswer = null)
    {
        a.Remove("reconnect"); a.Remove("expires_at"); a.Remove("hard_expires_at"); a.Remove("refreshed_at");
        a["connected_at"] = a["checked_at"] = Now.ToString();
        if (googleAnswer is not null) Google(a, googleAnswer);
        lock (retry) retry.Remove(Key(platform));
    }

    void Google(Dictionary<string, string> a, JsonNode t)
    {
        if (t["refresh_token_expires_in"] is { } rx && long.TryParse(rx.ToString(), out var s) && s > 0) a["hard_expires_at"] = (Now + s).ToString();
    }

    /// <summary>The one way to a usable token. YouTube: a new access token on every use, as before (concurrent uses share one call).</summary>
    public async Task<string> Token(string platform)
    {
        var key = Key(platform);
        var a = store.Account(key) ?? throw new Exception($"Chưa kết nối {platform} (trang Kết nối tài khoản)").With("NOT_CONNECTED_CONNECTIONS_TAB", platform);
        if (a.ContainsKey("reconnect")) throw NeedsReconnect(platform);
        if (key == "youtube")
        {
            if (!a.ContainsKey("refresh_token")) throw new Exception("Chưa đăng nhập Google").With("NOT_SIGNED_IN_TO_GOOGLE");
            var r = await Run(key);
            return r.Token ?? throw r.Error ?? NeedsReconnect(platform);
        }
        if (Due(key, a))
        {
            await Run(key); // a network error keeps the current token while it still works
            a = store.Account(key) ?? throw new Exception($"Chưa kết nối {platform} (trang Kết nối tài khoản)").With("NOT_CONNECTED_CONNECTIONS_TAB", platform);
            if (a.ContainsKey("reconnect")) throw NeedsReconnect(platform);
        }
        return a["token"];
    }

    static Exception NoToken() => new Exception("Nền tảng không trả token").With("PLATFORM_DID_NOT_RETURN_TOKEN");
    static Exception NeedsReconnect(string platform) => new Exception($"Tài khoản {platform} cần kết nối lại (trang Kết nối tài khoản)").With("ACCOUNT_NEEDS_RECONNECT_CONNECTIONS_TAB", platform);

    /// <summary>"Refresh now": renews (or checks) at once, also an account marked for reconnect.</summary>
    public async Task<object?> RefreshNow(string platform)
    {
        var key = Key(platform);
        if (store.Account(key) is null || !Rules.ContainsKey(key)) return null;
        lock (retry) retry.Remove(key);
        await Run(key, force: true);
        return Status(key);
    }

    /// <summary>Single flight: a second caller while a refresh runs waits for that one (a rotating token refreshed twice logs the user out).</summary>
    Task<Result> Run(string key, bool force = false)
    {
        lock (running)
        {
            if (running.TryGetValue(key, out var t) && !t.IsCompleted) return t; // a finished one is not handed out again with its old token
            var started = Task.Run(() => Renew(key, force));
            running[key] = started;
            _ = started.ContinueWith(_ => { lock (running) if (running.GetValueOrDefault(key) == started) running.Remove(key); }); // never a newer refresh
            return started;
        }
    }

    async Task<Result> Renew(string key, bool force)
    {
        var a = store.Account(key);
        if (a is null || (a.ContainsKey("reconnect") && !force)) return new(null, null);
        if (key == "youtube" && !a.ContainsKey("refresh_token")) return new(null, null); // another client saved, its consent not given yet
        if (key == "threads" && Now - Issued(a) < MinAge.TotalSeconds) return new(null, null); // too young: Threads would refuse, maybe as "invalid"
        try
        {
            string? access = null;
            if (key == "youtube")
            {
                var rt = a["refresh_token"];
                var t = await Call(new HttpRequestMessage(HttpMethod.Post, GoogleToken)
                {
                    Content = new FormUrlEncodedContent(new Dictionary<string, string>
                    { ["grant_type"] = "refresh_token", ["refresh_token"] = rt, ["client_id"] = a["client_id"], ["client_secret"] = a["client_secret"] }),
                }, key);
                access = (string?)t["access_token"] ?? throw NoToken();
                var kept = store.ChangeAccount(key, x =>
                {
                    if (x.GetValueOrDefault("refresh_token") != rt) return false; // reconnected meanwhile
                    if ((string?)t["refresh_token"] is { Length: > 0 } nrt) x["refresh_token"] = nrt; // rotated: the new one, in the same write
                    x["refreshed_at"] = x["checked_at"] = Now.ToString(); x.Remove("reconnect"); Google(x, t);
                    return true;
                });
                if (!kept) return await Renew(key, force); // this token is the replaced account's: a post must not go to its channel
            }
            else if (key == "threads")
            {
                var old = a["token"];
                var t = await Call(new HttpRequestMessage(HttpMethod.Get, $"{Threads}/refresh_access_token?grant_type=th_refresh_token&access_token={Uri.EscapeDataString(old)}"), key);
                var fresh = (string?)t["access_token"] ?? throw NoToken();
                var life = long.TryParse(t["expires_in"]?.ToString(), out var s) && s > 0 ? s : 60L * 86400;
                store.ChangeAccount(key, x =>
                {
                    if (x.GetValueOrDefault("token") != old) return false;
                    x["token"] = fresh; x["refreshed_at"] = x["checked_at"] = Now.ToString(); x["expires_at"] = (Now + life).ToString(); x.Remove("reconnect");
                    return true;
                });
            }
            else
            {
                var token = a["token"];
                var req = new HttpRequestMessage(HttpMethod.Get, $"{Graph}/{Uri.EscapeDataString(a["page_id"])}?fields=id");
                req.Headers.Authorization = new AuthenticationHeaderValue("Bearer", token);
                await Call(req, key);
                store.ChangeAccount(key, x => { if (x.GetValueOrDefault("token") != token) return false; x["checked_at"] = Now.ToString(); x.Remove("reconnect"); return true; });
            }
            lock (retry) retry.Remove(key);
            return new(access, null);
        }
        catch (Rejected e) when (!(key == "threads" && MaybeYoung(a))) // a young token's 190 may be Threads' "too early": back off below instead
        {
            var secret = key == "youtube" ? a["refresh_token"] : a["token"];
            if (!store.ChangeAccount(key, x => { if (x.GetValueOrDefault(key == "youtube" ? "refresh_token" : "token") != secret) return false; x["reconnect"] = e.Reason; return true; }))
                return await Renew(key, force); // reconnected meanwhile: the refusal was for the replaced sign-in
            Console.Error.WriteLine($"social session: {key} needs reconnect ({e.Reason})"); // never the token
            return new(null, e.InnerException);
        }
        catch (Exception e)
        {
            TimeSpan wait;
            lock (retry)
            {
                var fails = retry.GetValueOrDefault(key).Fails + 1;
                wait = TimeSpan.FromSeconds(Math.Min(RetryBase.TotalSeconds * Math.Pow(2, fails - 1), 6 * 3600) * (1 + Random.Shared.NextDouble() * 0.2));
                retry[key] = (fails, Environment.TickCount64 + (long)wait.TotalMilliseconds);
            }
            Console.Error.WriteLine($"social session: {key} not reachable, retry in {(int)wait.TotalSeconds} s ({e.GetType().Name})");
            return new(null, e);
        }
    }

    /// <summary>An error page from a proxy or gateway may echo the request: the Threads refresh carries its token in the address, the others in a form or header.
    /// What goes into post.Error and the log keeps the parameter name, never its value (as Downloader.cs does with a proxy password).</summary>
    public static string HideTokens(string s) => System.Text.RegularExpressions.Regex.Replace(s,
        @"(?i)\b((?:access|refresh|fb_exchange)_token|client_secret)=[^&\s""'<>]+|\b(Bearer|OAuth) +[\w.~+/=-]{8,}", m => m.Groups[1].Success ? m.Groups[1].Value + "=***" : m.Groups[2].Value + " ***");

    /// <summary>Sends one token-endpoint request; Rejected only when the platform says the grant is invalid or revoked, any other failure is passing.</summary>
    static async Task<JsonNode> Call(HttpRequestMessage req, string key)
    {
        using var r = await Http.SendAsync(req);
        var body = await r.Content.ReadAsStringAsync();
        JsonNode? j = null;
        try { j = body.Length > 0 ? JsonNode.Parse(body) : null; } catch (JsonException) { }
        if (r.IsSuccessStatusCode) return j ?? new JsonObject();
        var detail = HideTokens((string?)(j?["error"] is JsonObject e ? e["message"] : j?["error_description"] ?? j?["error"]) ?? body[..Math.Min(body.Length, 300)]);
        var error = new Exception($"Máy chủ trả {(int)r.StatusCode}: {detail}").With("SERVER_RETURNED_3", ((int)r.StatusCode).ToString(), detail);
        // Google: invalid_grant / invalid_client / unauthorized_client; Meta and Threads: OAuthException code 190 (or 102, session)
        var google = (j?["error"] as JsonValue)?.ToString();
        var meta = (j?["error"] as JsonObject)?["code"]?.ToString();
        string? reason = key == "youtube"
            ? (google is "invalid_grant" or "invalid_client" or "unauthorized_client" ? google : null)
            : (meta is "190" or "102" ? "oauth_" + meta : null);
        throw reason is not null && (int)r.StatusCode is 400 or 401 or 403 ? new Rejected(reason, error) : error;
    }

    long Issued(Dictionary<string, string> a) => Math.Max(Stamp(a, "refreshed_at"), Stamp(a, "connected_at"));
    /// <summary>Issued less than MinAge ago as far as this clock can tell; a stamp in the future (clock set back) counts as young, unlike in Stamp.</summary>
    bool MaybeYoung(Dictionary<string, string> a) => // the last issue only: a sign-in made while the clock ran ahead would stay "young" until that day comes
        long.TryParse(a.GetValueOrDefault("refreshed_at") ?? a.GetValueOrDefault("connected_at"), out var v) && v > Now - MinAge.TotalSeconds;

    bool Due(string key, Dictionary<string, string> a)
    {
        if (a.ContainsKey("reconnect")) return false;
        lock (retry) if (retry.TryGetValue(key, out var r) && r.Due > Environment.TickCount64) return false;
        if (key == "threads")
        {
            var issued = Issued(a); var exp = long.TryParse(a.GetValueOrDefault("expires_at"), out var e) ? e : 0; // a future time by nature: not Stamp
            // half the lifetime left: a PC that is off for weeks still finds a live token to renew
            var after = Math.Max(MinAge.TotalSeconds, exp > issued ? (exp - issued) / 2.0 : 0);
            return Now - issued >= after;
        }
        if (key == "youtube" && !a.ContainsKey("refresh_token")) return false;
        return Now - Stamp(a, "checked_at") >= CheckEvery.TotalSeconds;
    }

    /// <summary>On start, then every few minutes (with jitter): renew or check each account whose window came, missed ones (PC off, asleep) included.</summary>
    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        while (!stop.IsCancellationRequested)
        {
            foreach (var key in Rules.Keys)
            {
                try { if (store.Account(key) is { } a && Due(key, a)) await Run(key); }
                catch (Exception e) { Console.Error.WriteLine($"social session: {key} {e.GetType().Name}"); }
            }
            try { await Task.Delay(Every * (0.8 + Random.Shared.NextDouble() * 0.4), stop); } catch (OperationCanceledException) { }
        }
    }

    static DateTimeOffset? At(Dictionary<string, string> a, string k) => long.TryParse(a.GetValueOrDefault(k), out var v) && v > 0 ? DateTimeOffset.FromUnixTimeSeconds(v) : null;

    /// <summary>What the Connect page shows; never a token.</summary>
    public object? Status(string platform)
    {
        var key = Key(platform);
        if (store.Account(key) is not { } a || !Rules.TryGetValue(key, out var rule)) return null;
        DateTimeOffset? retryAt; lock (retry) retryAt = retry.TryGetValue(key, out var r) ? DateTimeOffset.UtcNow.AddMilliseconds(r.Due - Environment.TickCount64) : null;
        return new
        {
            mode = rule.Mode, reconnect = a.GetValueOrDefault("reconnect"), refreshedAt = At(a, "refreshed_at"), checkedAt = At(a, "checked_at"),
            expiresAt = At(a, "expires_at"), hardExpiresAt = At(a, "hard_expires_at"), retryAt,
        };
    }

    /// <summary>For a scheduled post: "reconnect" when its account already needs it, "expires" when the sign-in ends before the post time and cannot be extended.</summary>
    public Func<SocialPost, string?> Risk()
    {
        var accounts = Rules.Keys.ToDictionary(k => k, store.Account);
        return p =>
        {
            if (p.Status != "scheduled" || accounts.GetValueOrDefault(Key(p.Platform)) is not { } a) return null;
            if (a.ContainsKey("reconnect")) return "reconnect";
            return At(a, "hard_expires_at") is { } end && end < p.PublishAt ? "expires" : null;
        };
    }
}
