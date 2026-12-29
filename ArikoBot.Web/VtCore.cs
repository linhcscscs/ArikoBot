using System.Runtime.InteropServices;
using System.Text.Json.Nodes;

/// <summary>rust/vtcore: the parts shared by the whole application.</summary>
static unsafe partial class VtCore
{
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_chat(string request);
    [LibraryImport("vtcore")] private static partial nint vt_providers();
    [LibraryImport("vtcore")] private static partial void vt_free(nint reply);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial int vt_is_ai_url(string url);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_safe_name(string given, int keepDirs);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_safe_filename(string given, int keepDirs);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_media_format(byte* head, nuint len, string ext);
    [LibraryImport("vtcore")] private static partial nint vt_image_format(byte* head, nuint len, ulong maxPixels);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial int vt_is_image(byte* head, nuint len, string ext, ulong maxPixels);

    static string TakeString(nint reply)
    {
        try { return Marshal.PtrToStringUTF8(reply)!; }
        finally { vt_free(reply); }
    }

    static JsonNode Take(nint reply) => JsonNode.Parse(TakeString(reply))!;

    public static JsonNode Chat(JsonObject request) => Take(vt_chat(request.ToJsonString()));
    /// <summary>[[name, address, default model], ...]</summary>
    public static JsonArray Providers() => Take(vt_providers()).AsArray();

    public static bool IsAiUrl(string url) => !string.IsNullOrEmpty(url) && !url.Contains('\0') && vt_is_ai_url(url) != 0;
    public static string SafeName(string given, bool keepDirs = false) => TakeString(vt_safe_name((given ?? "").Replace('\0', '_'), keepDirs ? 1 : 0));
    public static string SafeFilename(string given, bool keepDirs = false) => TakeString(vt_safe_filename((given ?? "").Replace('\0', '_'), keepDirs ? 1 : 0));

    public static string? MediaFormat(ReadOnlySpan<byte> head, string ext)
    {
        if (string.IsNullOrEmpty(ext) || ext.Contains('\0')) return null;
        fixed (byte* p = head)
            return Marshal.PtrToStringUTF8(vt_media_format(p, (nuint)head.Length, ext));
    }

    public static string? ImageFormat(ReadOnlySpan<byte> head, ulong maxPixels = 0)
    {
        fixed (byte* p = head)
            return Marshal.PtrToStringUTF8(vt_image_format(p, (nuint)head.Length, maxPixels));
    }

    public static bool IsImage(ReadOnlySpan<byte> head, string ext, ulong maxPixels = 0)
    {
        if (string.IsNullOrEmpty(ext) || ext.Contains('\0')) return false;
        fixed (byte* p = head)
            return vt_is_image(p, (nuint)head.Length, ext, maxPixels) != 0;
    }
}
