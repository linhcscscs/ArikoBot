using System.Collections.Frozen;

/// <summary>File extensions accepted by the server, shared so every page accepts the same formats.</summary>
static class MediaTypes
{
    /// <summary>The widest video list (the former JobsController, SocialController and ShortsController copies merged, audio-only
    /// sources included): a format accepted by one page is accepted everywhere.</summary>
    public static readonly FrozenSet<string> VideoExtensions =
        FrozenSet.ToFrozenSet([".mp4", ".mkv", ".mov", ".avi", ".webm", ".m4v", ".flv", ".wmv", ".mp3", ".wav", ".m4a"], StringComparer.OrdinalIgnoreCase);
}
