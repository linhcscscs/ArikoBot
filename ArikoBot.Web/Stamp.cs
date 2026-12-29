using System.Security.Cryptography;
using System.Text.Json;

/// <summary>
/// The stamp of a stored record as a page read it: "seen" beside the record in a GET. A write that sends it back is refused
/// with 409 RECORD_CHANGED_ELSEWHERE when the record is no longer that one, so a window that stayed open never saves its whole
/// older copy over a newer one. A write without it is saved as before (pages from before the stamp).
/// </summary>
public static class Stamp
{
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    /// <summary>Of the record as it is read from the store, never of one about to be written: the two may differ in form.</summary>
    public static string Of<T>(T stored) => Convert.ToHexStringLower(SHA256.HashData(JsonSerializer.SerializeToUtf8Bytes(stored, Json)))[..16];

    /// <summary>InvalidOperationException with the code when seen is given and is not the stamp of what is stored now.</summary>
    public static void Check<T>(string? seen, T stored)
    {
        if (!string.IsNullOrEmpty(seen) && seen != Of(stored))
            throw new InvalidOperationException("Mục này vừa được sửa ở cửa sổ khác. Hãy tải lại rồi sửa lại.").With("RECORD_CHANGED_ELSEWHERE");
    }
}
