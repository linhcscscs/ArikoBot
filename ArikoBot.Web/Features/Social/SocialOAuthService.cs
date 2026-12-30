using System.Collections.Concurrent;
using System.Security.Cryptography;
using System.Text;
using Microsoft.AspNetCore.Mvc;

/// <summary>
/// Connecting accounts: the user's own Google OAuth client and the PKCE sign-in, the Facebook Page and the Threads token.
/// A sign-in is finished within minutes or not at all: the address Google sends back (with the state) stays in the browser's history,
/// so the pending verifiers are kept for 20 minutes at most, five at a time.
/// </summary>
public sealed class SocialOAuthService(SocialStore store, SocialApi api, SocialSessions sessions)
{
    // OAuth state -> PKCE verifier
    private readonly ConcurrentDictionary<string, (string Verifier, DateTime At)> _pending = new();
    private static readonly TimeSpan PendingKept = TimeSpan.FromMinutes(20);
    private const int MaxPending = 5;

    /// <summary>Saves the user's own OAuth client and answers the Google consent page address.</summary>
    public IActionResult StartYouTube(YouTubeClient c, string callbackUrl)
    {
        if (string.IsNullOrWhiteSpace(c.ClientId) || string.IsNullOrWhiteSpace(c.ClientSecret)) return I18n.Bad("ENTER_CLIENT_ID_CLIENT_SECRET", "Nhập Client ID và Client secret");
        // the sign-in already stored stays until the new consent succeeds (the same client only: another client's token is useless)
        var a = store.Account("youtube") is { } old && old.GetValueOrDefault("client_id") == c.ClientId.Trim() ? old : [];
        a["client_id"] = c.ClientId.Trim(); a["client_secret"] = c.ClientSecret.Trim();
        store.SetAccount("youtube", a);
        var state = Convert.ToHexString(RandomNumberGenerator.GetBytes(16));
        var verifier = Convert.ToHexString(RandomNumberGenerator.GetBytes(32));
        _pending[state] = (verifier, DateTime.UtcNow);
        foreach (var stale in _pending.OrderByDescending(p => p.Value.At).Where((p, i) => i >= MaxPending || DateTime.UtcNow - p.Value.At > PendingKept).ToList()) _pending.TryRemove(stale.Key, out _);
        var challenge = Convert.ToBase64String(SHA256.HashData(Encoding.ASCII.GetBytes(verifier))).TrimEnd('=').Replace('+', '-').Replace('/', '_');
        var q = new Dictionary<string, string>
        {
            ["client_id"] = c.ClientId.Trim(), ["redirect_uri"] = callbackUrl, ["response_type"] = "code", ["access_type"] = "offline", ["prompt"] = "consent",
            ["scope"] = "https://www.googleapis.com/auth/youtube.upload https://www.googleapis.com/auth/youtube.force-ssl",
            ["state"] = state, ["code_challenge"] = challenge, ["code_challenge_method"] = "S256",
        };
        return new OkObjectResult(new { url = api.GoogleAuth + "?" + string.Join('&', q.Select(kv => kv.Key + "=" + Uri.EscapeDataString(kv.Value))) });
    }

    /// <summary>Finishes the Google sign-in; answers the text of the page to show (the controller wraps it in HTML). Never answers a token.</summary>
    public async Task<string> CompleteYouTube(string? code, string? state, string? error, string callbackUrl)
    {
        if (state is null || !_pending.TryRemove(state, out var begun) || DateTime.UtcNow - begun.At > PendingKept) return "Phiên đăng nhập không hợp lệ. Bấm Kết nối lại trong ứng dụng.";
        var a = store.Account("youtube");
        if (code is null || a is null) return "Google báo: " + (error ?? "không có mã đăng nhập");
        try
        {
            var t = await api.Token(new() { ["grant_type"] = "authorization_code", ["code"] = code, ["code_verifier"] = begun.Verifier, ["redirect_uri"] = callbackUrl,
                ["client_id"] = a["client_id"], ["client_secret"] = a["client_secret"] });
            a["refresh_token"] = (string?)t["refresh_token"] ?? throw new Exception("Google không trả refresh token").With("GOOGLE_DID_NOT_RETURN_REFRESH_TOKEN");
            sessions.Connected("youtube", a, t);
            store.SetAccount("youtube", a);
        }
        catch (Exception e) { return "Không đăng nhập được: " + e.Message; }
        return "Đã kết nối YouTube. Đóng tab này và quay lại ứng dụng.";
    }

    /// <summary>Connects a Facebook Page by its id and token; the linked Instagram account comes with it when there is one.</summary>
    public async Task<IActionResult> ConnectFacebook(FacebookPage p)
    {
        if (!System.Text.RegularExpressions.Regex.IsMatch(p.PageId ?? "", @"^\d{3,30}$") || string.IsNullOrWhiteSpace(p.Token)) return I18n.Bad("PAGE_ID_STRING_DIGITS_TOKEN_CANNOT", "Page ID là dãy số; token không được trống");
        try
        {
            var (name, ig) = await api.FacebookPageInfo(p.PageId!, p.Token.Trim());
            var account = new Dictionary<string, string> { ["page_id"] = p.PageId!, ["token"] = p.Token.Trim(), ["name"] = name };
            if (ig is not null) account["ig_id"] = ig;
            sessions.Connected("facebook", account);
            store.SetAccount("facebook", account);
            return new OkObjectResult(new { name, instagram = ig is not null });
        }
        catch (Exception e) { return I18n.Bad(e); }
    }

    /// <summary>Connects a Threads account by its token.</summary>
    public async Task<IActionResult> ConnectThreads(ThreadsToken t)
    {
        if (string.IsNullOrWhiteSpace(t.Token)) return I18n.Bad("ENTER_TOKEN", "Nhập token");
        try
        {
            var (id, name) = await api.ThreadsUser(t.Token.Trim());
            var account = new Dictionary<string, string> { ["user_id"] = id, ["token"] = t.Token.Trim(), ["name"] = name };
            sessions.Connected("threads", account);
            store.SetAccount("threads", account);
            return new OkObjectResult(new { name });
        }
        catch (Exception e) { return I18n.Bad(e); }
    }
}
