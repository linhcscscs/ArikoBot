using System.Runtime.InteropServices;
using System.Text.Json.Nodes;

/// <summary>
/// rust/vtcore: the parts shared by the whole application, called through a C FFI.
///
/// ## Safety contract
/// Every public method validates its arguments before calling into native code.
/// Raw pointers (<c>byte*</c>) only live inside <c>fixed</c> blocks pinned to managed spans;
/// the native side bounds-checks its reads (<see cref="input.rs"/>). Native strings
/// returned by value are immediately marshalled via <see cref="TakeString"/> and freed
/// before control returns to the caller — no native pointer outlives the method that
/// produced it. Panics in Rust are caught by <c>catch_unwind</c> on that side, so an
/// abort cannot cross the FFI boundary.
///
/// Methods that accept <c>byte*</c> (<see cref="MediaFormat"/>, <see cref="ImageFormat"/>,
/// <see cref="IsImage"/>) are explicitly <c>unsafe</c> because the caller must guarantee
/// the span is pinned for the duration of the call. Higher-level callers use <c>fixed</c>
/// on a <c>ReadOnlySpan&lt;byte&gt;</c> which is always safe when the span refers to
/// managed memory.
/// </summary>
static partial class VtCore
{
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_chat(string request);
    [LibraryImport("vtcore")] private static partial nint vt_providers();
    [LibraryImport("vtcore")] private static partial void vt_free(nint reply);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial int vt_is_ai_url(string url);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_safe_name(string given, int keepDirs);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_safe_filename(string given, int keepDirs);
    [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] private static partial nint vt_srt_parse(string text);
    [LibraryImport("vtcore")] private static partial void vt_srt_free(nint reply);

    // Pointer-accepting FFI methods: C# requires an unsafe context for LibraryImport with pointer types.
    // They are isolated here so the rest of the class is safe by default.
    private static unsafe partial class UnsafeNative
    {
        [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] internal static partial nint vt_media_format(byte* head, nuint len, string ext);
        [LibraryImport("vtcore")] internal static partial nint vt_image_format(byte* head, nuint len, ulong maxPixels);
        [LibraryImport("vtcore", StringMarshalling = StringMarshalling.Utf8)] internal static partial int vt_is_image(byte* head, nuint len, string ext, ulong maxPixels);
    }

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

    /// <summary>
    /// Parse SRT text into <c>[[start, end, text], ...]</c>. One source of truth shared with Python (subtitles.py).
    /// Empty or unparsable text returns an empty array.
    /// </summary>
    public static JsonArray ParseSrt(string text)
    {
        if (string.IsNullOrEmpty(text)) return [];
        var reply = vt_srt_parse(text);
        try { return (JsonNode.Parse(Marshal.PtrToStringUTF8(reply)!) ?? JsonNode.Parse("[]")!).AsArray(); }
        finally { vt_srt_free(reply); }
    }

    /// <summary>
    /// The ffmpeg demuxer name when <paramref name="ext"/> and the first bytes <paramref name="head"/> agree, else null.
    /// # Safety: the caller must pin <paramref name="head"/> for the duration of this call.
    /// </summary>
    public static unsafe string? MediaFormat(ReadOnlySpan<byte> head, string ext)
    {
        if (string.IsNullOrEmpty(ext) || ext.Contains('\0')) return null;
        fixed (byte* p = head)
            return Marshal.PtrToStringUTF8(UnsafeNative.vt_media_format(p, (nuint)head.Length, ext));
    }

    /// <summary>
    /// Picture format ("png", "jpg", "webp", "bmp") when <paramref name="head"/> is valid and fits maxPixels, else null.
    /// # Safety: the caller must pin <paramref name="head"/> for the duration of this call.
    /// </summary>
    public static unsafe string? ImageFormat(ReadOnlySpan<byte> head, ulong maxPixels = 0)
    {
        fixed (byte* p = head)
            return Marshal.PtrToStringUTF8(UnsafeNative.vt_image_format(p, (nuint)head.Length, maxPixels));
    }

    /// <summary>
    /// True when <paramref name="head"/> is a valid picture matching <paramref name="ext"/> and fitting maxPixels.
    /// # Safety: the caller must pin <paramref name="head"/> for the duration of this call.
    /// </summary>
    public static unsafe bool IsImage(ReadOnlySpan<byte> head, string ext, ulong maxPixels = 0)
    {
        if (string.IsNullOrEmpty(ext) || ext.Contains('\0')) return false;
        fixed (byte* p = head)
            return UnsafeNative.vt_is_image(p, (nuint)head.Length, ext, maxPixels) != 0;
    }
}
