/// <summary>The user's own Google OAuth client, entered on the Connect page.</summary>
public record YouTubeClient(string ClientId, string ClientSecret);
/// <summary>A Facebook Page connected by its id and a page token.</summary>
public record FacebookPage(string PageId, string Token);
/// <summary>A Threads account connected by its token.</summary>
public record ThreadsToken(string Token);
/// <summary>A tracking link to make: the template's name, the product link and an optional sub id.</summary>
public record AffiliateRequest(string Template, string Url, string? Sub);
/// <summary>A post to schedule: where, what video, what text, when. The wire format of POST /api/social/posts and /publish.</summary>
public record PostRequest(string[] Platforms, string? JobId, string? LocalPath, string Title, string? Description, string? Comment, string? Privacy,
    bool MadeForKids, bool Synthetic, DateTimeOffset? PublishAt, string? VideoUrl = null, Dictionary<string, string>? Comments = null,
    // a text of its own per platform; a platform not named (or named with an empty title) takes Title / Description
    Dictionary<string, string?>? Titles = null, Dictionary<string, string?>? Descriptions = null,
    bool Again = false); // Again: the user was told the same post is in the schedule already and wants one more
/// <summary>A comment to send under a post of the list.</summary>
public record CommentRequest(string? Comment);
/// <summary>A comment under a post found by its link, not in the list.</summary>
public record CommentByLinkRequest(string? Platform, string? Url, string? Comment);

/// <summary>An affiliate link template: {url} / {url_enc} or added parameters, and the disclosure to show.</summary>
public record AffiliateTemplate(string Name, string Template, string Disclosure);

/// <summary>The first comment a new post starts with: one text for all, and per platform ("" = the common one).</summary>
public sealed class CommentDefaults
{
    public string? Comment { get; set; } = "";
    public Dictionary<string, string>? Platforms { get; set; } = [];
}
