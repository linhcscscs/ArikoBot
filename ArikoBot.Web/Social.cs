using System.Text.Json.Serialization;

/// <summary>
/// One scheduled or published post, as posts.json stores it and GET /api/social/posts answers it.
/// The services that keep, post and connect it live in Features/Social; the request DTOs in Contracts.
/// The post model stays in this file: tests/social_e2e.js reads the Unsure codes from this path,
/// so the server, the web page (PostPage.jsx) and the window (post.rs) name the same ones.
/// </summary>
public sealed class SocialPost
{
    public string Id { get; set; } = "";
    public string Platform { get; set; } = "";      // youtube | facebook | instagram | threads
    public string Video { get; set; } = "";         // full path on this machine
    public string VideoUrl { get; set; } = "";      // threads only: it cannot take a file, only a public address
    public string Title { get; set; } = "";
    public string Description { get; set; } = "";
    public string Comment { get; set; } = "";       // posted under the new video (affiliate link goes here)
    public string Privacy { get; set; } = "public"; // youtube only
    public bool MadeForKids { get; set; }
    public bool Synthetic { get; set; }             // youtube "altered or synthetic content" declaration
    public DateTimeOffset PublishAt { get; set; }
    /// <summary>youtube only (2.1 F1): the video is uploaded at once and the platform publishes it at PublishAt (status.publishAt in the upload); the post stays "scheduled" until its upload is through.</summary>
    public bool PlatformScheduled { get; set; }
    public string Status { get; set; } = "scheduled"; // scheduled | uploading | done | error | missed
    public string CommentStatus { get; set; } = "";   // "" | done | error
    public string? RemoteId { get; set; }
    public string Link { get; set; } = "";            // permanent https address of the published post ("" when the platform did not give one)
    public bool Added { get; set; }                   // an existing post the user added by its link: the app did not upload it
    I18nText? _error;
    [JsonIgnore] public I18nText? ErrorInfo { get => _error; set => _error = value; }
    public string? Error
    {
        get => _error?.Text;
        set => _error = value is null ? null : new(value, _error?.Code, _error?.Args);
    }
    /// <summary>How many times the post, or then its comment, was sent: a client confirming an unsure post says what it saw (retry?seen=) and is refused when another try came since.</summary>
    public int Tries { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode
    {
        get => _error?.Code;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", value, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string[]? ErrorArgs
    {
        get => _error?.Args;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", _error?.Code, value);
    }
    public void SetError(I18nText? t) => _error = t;
    /// <summary>The post (or, on a published post, its first comment) may be online already: it is sent again only when the user says so after checking the page (never by itself).</summary>
    [JsonIgnore] public bool Unsure => (ErrorCode is "PUBLISH_RESULT_UNKNOWN_CHECK_PAGE" or "APP_CLOSED_WHILE_POSTING_CHECK_PAGE")
        && (Status == "error" || Status == "done" && CommentStatus == "error");
    /// <summary>Only in GET /api/social/posts, never stored: "reconnect" | "expires" when the account cannot post it at its time (SocialSessions.Risk).</summary>
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? SessionRisk { get; set; }
}
