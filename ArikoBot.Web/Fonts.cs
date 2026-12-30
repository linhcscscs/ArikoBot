using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

/// <summary>One font family as the subtitle picker sees it: faces are grouped under their real Family Name so libass
/// can pick the true Bold/Italic file instead of faking it. Files lists only the imported folder's file names.</summary>
public record FontInfo(string Name, bool Vi, bool Recommended, bool Custom, string[] Files);

/// <summary>Fonts for the subtitle style card: the machine's families (read from the font files themselves — the folders
/// plus what the registry points at — so the name shown is the Family Name libass and DirectWrite answer to) and the user's own in data/fonts/, which survive
/// upgrades because they live in the data folder. A file dropped into data/fonts/ by hand shows up on the next listing
/// (the folder's signature is re-checked in about a millisecond). Nothing here needs Python.</summary>
public class FontStore(JobRunner runner)
{
    public string Dir => runner.FontsDir;
    const long MaxBytes = 25L * 1024 * 1024;   // one font file (Noto CJK reaches ~20 MB)
    public const int MaxFiles = 100;           // fontsdir stays under 50 ms to build
    public const int MaxPerUpload = 10;
    static readonly string[] RecommendedList = ["Arial", "Segoe UI", "Tahoma", "Verdana", "Calibri", "Times New Roman", "Georgia", "Bahnschrift"];
    static readonly Regex GoodFamily = new(@"^[\p{L}\p{N} .\-_]{1,80}$", RegexOptions.CultureInvariant);
    // a file that landed in the folder by hand keeps its name (spaces included); nothing with a path mark gets in or out
    static readonly Regex GoodFile = new(@"^[^\p{C}\\/:*?""<>|]{1,100}\.(ttf|otf|ttc)$", RegexOptions.CultureInvariant | RegexOptions.IgnoreCase);

    readonly object gate = new();
    List<FontInfo>? system;                                  // the machine's fonts change rarely: one scan per run
    (string Sig, List<FontInfo> Fonts, Dictionary<string, string> Sha)? custom; // data/fonts/, cached by folder signature

    public List<FontInfo> List(bool refresh = false)
    {
        lock (gate)
        {
            system ??= ScanSystem();
            return [.. system, .. Custom(refresh)];
        }
    }

    // ---- the machine's fonts ----

    static string[] FontDirs() =>
    [
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "Fonts"),
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Microsoft", "Windows", "Fonts"),
    ];

    // the folders alone miss fonts installed through the Store or as per-user links: spec §4.2 asks for the two folders
    // plus the HKLM/HKCU font registry, which lists every face DirectWrite itself resolves (V review F10)
    static IEnumerable<string> SystemFontFiles()
    {
        var seen = new HashSet<string>(StringComparer.OrdinalIgnoreCase);   // the registry mostly points back at the folders: parse each file once (V recheck)
        foreach (var dir in FontDirs())
        {
            string[] files;
            try { files = Directory.Exists(dir) ? Directory.GetFiles(dir) : []; }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { continue; }
            foreach (var f in files) if (seen.Add(f)) yield return f;
        }
        if (!OperatingSystem.IsWindows()) yield break;
        var win = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.Windows), "Fonts");
        foreach (var hive in new[] { Microsoft.Win32.RegistryHive.LocalMachine, Microsoft.Win32.RegistryHive.CurrentUser })
        {
            var got = new List<string>();   // yield may not sit inside a try-with-catch (CS1626)
            try
            {
                using var root = Microsoft.Win32.RegistryKey.OpenBaseKey(hive, Microsoft.Win32.RegistryView.Default);
                using var key = root.OpenSubKey(@"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Fonts");
                if (key is null) continue;
                foreach (var name in key.GetValueNames())
                {
                    if (key.GetValue(name) is not string p || p.Trim().Length == 0) continue;
                    p = p.Trim();
                    if (!FontTag(Path.GetExtension(p))) continue;
                    var full = Path.IsPathRooted(p) ? p : Path.Combine(win, Path.GetFileName(p));
                    if (File.Exists(full) && seen.Add(full)) got.Add(full);
                }
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Security.SecurityException) { }   // an ACL-blocked hive skips, never 500s the list (V recheck V4)
            foreach (var f in got) yield return f;
        }
    }

    List<FontInfo> ScanSystem()
    {
        var families = new Dictionary<string, (string Name, bool Vi)>(StringComparer.OrdinalIgnoreCase);
        try
        {
            foreach (var file in SystemFontFiles())
            {
                try
                {
                    if (!FontTag(Path.GetExtension(file)) || !TryRead(file, out var family, out var vi)) continue;
                    if (family is null || !GoodFamily.IsMatch(family)) continue;
                    families[family] = (family, vi || (families.TryGetValue(family, out var old) && old.Vi));
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }   // one unreadable file never breaks the list
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }           // or one unreadable directory
        var found = families.Values
            .OrderBy(f => Recommended(f.Name) ? 0 : 1).ThenBy(f => f.Name, StringComparer.Ordinal)
            .Select(f => new FontInfo(f.Name, f.Vi, Recommended(f.Name), false, [])).ToList();
        if (found.Count > 0) return found;
        // not Windows (or nothing readable): the recommended families stay offered, the pipeline picks by language anyway
        return RecommendedList.Select(n => new FontInfo(n, true, true, false, [])).ToList();
    }

    static bool Recommended(string name) => Array.Exists(RecommendedList, r => string.Equals(r, name, StringComparison.OrdinalIgnoreCase));

    static bool FontTag(string ext) => ext.Equals(".ttf", StringComparison.OrdinalIgnoreCase) || ext.Equals(".otf", StringComparison.OrdinalIgnoreCase) || ext.Equals(".ttc", StringComparison.OrdinalIgnoreCase);

    // ---- data/fonts/, refreshed by the folder's signature: count, bytes, newest write ----

    List<FontInfo> Custom(bool refresh)
    {
        var sig = Signature();
        if (!refresh && custom is { } old && old.Sig == sig) return old.Fonts;
        var byName = new Dictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        var families = new Dictionary<string, (string Name, bool Vi, List<string> Files)>(StringComparer.OrdinalIgnoreCase);
        if (Directory.Exists(Dir))
            foreach (var file in Directory.EnumerateFiles(Dir))
            {
                var name = Path.GetFileName(file);
                if (!GoodFile.IsMatch(name)) continue;   // a stray file by hand is not a font we understand
                try
                {
                    if (!TryRead(file, out var family, out var vi) || family is null || !GoodFamily.IsMatch(family)) continue;
                    byName[name] = Sha256(file);
                    if (!families.TryGetValue(family, out var f)) families[family] = f = (family, false, []);
                    f.Files.Add(name);
                    if (vi) families[family] = f with { Vi = true };
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    Console.Error.WriteLine($"font skipped: {name}: {e.Message}");   // damaged or held: the rest still lists
                }
            }
        var list = families.Values.OrderBy(f => f.Name, StringComparer.Ordinal)
            .Select(f => new FontInfo(f.Name, f.Vi, false, true, [.. f.Files.OrderBy(n => n, StringComparer.OrdinalIgnoreCase)])).ToList();
        custom = (sig, list, byName);
        return list;
    }

    string Signature()
    {
        try
        {
            if (!Directory.Exists(Dir)) return "none";
            long bytes = 0, last = 0; int n = 0;
            foreach (var f in Directory.EnumerateFiles(Dir)) { var i = new FileInfo(f); if (!FontTag(i.Extension)) continue; n++; bytes += i.Length; last = Math.Max(last, i.LastWriteTimeUtc.Ticks); }
            return $"{n}/{bytes}/{last}";
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return "?/" + e.GetType().Name + DateTime.UtcNow.Ticks; }
    }

    static string Sha256(string file)
    {
        using var fs = new FileStream(file, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
        return Convert.ToHexString(SHA256.HashData(fs));
    }

    // ---- import ----

    public record Added(string File, string Name, bool Vi);
    public record Skipped(string File, string Name);

    /// <summary>Validates every file first (nothing is written when one is refused), then stores each accepted font under a
    /// clean ASCII name: the same bytes already present are skipped, a name taken by other bytes gets -2, -3.</summary>
    public async Task<(I18nText? No, Added[] Added, Skipped[] Skipped)> Import(IFormFile[] files)
    {
        if (files.Length == 0) return (I18n.Of("FONT_CHOOSE_FILES", "Chọn file font (.ttf, .otf hoặc .ttc) để nhập"), [], []);
        if (files.Length > MaxPerUpload) return (I18n.Of("FONT_UPLOAD_MAX_TEN", "Mỗi lần nhập tối đa 10 file font"), [], []);
        var read = new List<(byte[] Data, string Ext, string Family, bool Vi, string Original)>();
        foreach (var f in files)
        {
            var said = Path.GetExtension(f.FileName).ToLowerInvariant();
            if (said is ".woff" or ".woff2") return (I18n.Of("FONT_UNSUPPORTED_FORMAT", "Chỉ hỗ trợ file font .ttf, .otf hoặc .ttc (không hỗ trợ .woff/.woff2)"), [], []);
            if (f.Length > MaxBytes) return (I18n.Of("FONT_FILE_TOO_LARGE", "File font quá lớn (tối đa 25 MB)"), [], []);
            byte[] data = new byte[(int)f.Length];
            using (var s = f.OpenReadStream())
                for (int got = 0; got < data.Length;) { var n = await s.ReadAsync(data.AsMemory(got)); if (n == 0) break; got += n; }
            if (!FontMagic(data, out var real)) return (I18n.Of("FONT_UNSUPPORTED_FORMAT", "Chỉ hỗ trợ file font .ttf, .otf hoặc .ttc (không hỗ trợ .woff/.woff2)"), [], []);
            if (!TryRead(data, out var family, out var vi) || family is null || !GoodFamily.IsMatch(family))
                return (I18n.Of("INVALID_FONT_FILE", "File font không đọc được hoặc bị hỏng"), [], []);
            read.Add((data, real, family, vi, Path.GetFileName(f.FileName)));
        }
        lock (gate)
        {
            var have = Custom(false);
            var hashes = custom?.Sha ?? [];
            // dedupe first: bytes already on disk (or already in this batch) neither cost a copy nor a slot of the limit (V review F9)
            var seen = new HashSet<string>(hashes.Values);
            var fresh = new List<(byte[] Data, string Ext, string Family, bool Vi, string Original, string Sha)>();
            var skipped = new List<Skipped>();
            foreach (var (data, ext, family, vi, original) in read)
            {
                var sha = Convert.ToHexString(SHA256.HashData(data));
                if (!seen.Add(sha)) { skipped.Add(new Skipped(original, family)); continue; }
                fresh.Add((data, ext, family, vi, original, sha));
            }
            if (have.Sum(x => x.Files.Length) + fresh.Count > MaxFiles)
                return (I18n.Of("FONT_TOO_MANY_FILES", $"Đã đủ giới hạn tối đa {MaxFiles} file font tự nhập", MaxFiles.ToString()), [], []);
            var added = new List<Added>();
            foreach (var (data, ext, family, vi, original, sha) in fresh)
            {
                // the original name is kept (cleaned) so BeVietnamPro-Regular and -Bold stay told apart in the list; the family is the fallback (V review F9)
                var stem = CleanStem(Path.GetFileNameWithoutExtension(original));
                if (stem == "font") stem = CleanStem(family.Replace(' ', '-'));
                var name = stem + ext;
                for (int k = 2; File.Exists(Path.Combine(Dir, name)); k++) name = stem + "-" + k + ext;
                var part = Path.Combine(Dir, name) + ".part";
                try
                {
                    Directory.CreateDirectory(Dir);
                    File.WriteAllBytes(part, data);
                    File.Move(part, Path.Combine(Dir, name));
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    try { File.Delete(part); } catch (IOException) { }
                    return (I18n.Of("COULD_NOT_SAVE", "Không lưu được: " + e.Message, e.Message), [], []);
                }
                added.Add(new Added(name, family, vi));
                hashes[name] = sha;
            }
            custom = null;   // signature changes: the next listing rescans
            return (null, [.. added], [.. skipped]);
        }
    }

    // ---- delete / serve ----

    string? Safe(string file) => GoodFile.IsMatch(file ?? "") && LocalPath.Ok(Path.Combine(Dir, file!)) && LocalPath.Under(Path.GetFullPath(Path.Combine(Dir, file!)), Dir + Path.DirectorySeparatorChar) ? Path.GetFullPath(Path.Combine(Dir, file!)) : null;

    public I18nResult? Delete(string file)
    {
        if (Safe(file) is not { } path || !File.Exists(path)) return I18n.Reply(404, "FONT_NOT_IMPORTED", "Không có file font nhập nào như vậy");
        try { File.Delete(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return I18n.Conflict("FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau"); }
        lock (gate) custom = null;
        return null;
    }

    public string? ServePath(string file) => Safe(file) is { } p && File.Exists(p) ? p : null;

    public static string ContentType(string file) => Path.GetExtension(file).ToLowerInvariant() switch { ".otf" => "font/otf", ".ttc" => "font/collection", _ => "font/ttf" };

    public void OpenFolder()
    {
        Directory.CreateDirectory(Dir);
        System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo("explorer.exe", $"\"{Dir}\"") { UseShellExecute = false })?.Dispose();
    }

    // ---- helpers ----

    /// <summary>The best custom font file path for drawing text in this target language, or null when no font is imported.
    /// Prefers a Vietnamese-supporting face; falls back to the first .ttf/.otf/.ttc file in the custom fonts folder.</summary>
    public string? FontFile(string tgt)
    {
        lock (gate)
        {
            var fonts = Custom(false);
            if (fonts.Count == 0) return null;
            // Prefer a Vietnamese face when the target is Vietnamese
            if ((tgt ?? "").StartsWith("vi"))
            {
                var vi = fonts.FirstOrDefault(f => f.Vi);
                if (vi is not null && vi.Files.Length > 0)
                    return Path.Combine(Dir, vi.Files[0]);
            }
            // Fall back to the first face's first file
            var first = fonts.FirstOrDefault(f => f.Files.Length > 0);
            return first is not null ? Path.Combine(Dir, first.Files[0]) : null;
        }
    }

    /// <summary>The bytes begin with a sfnt font: 00 01 00 00 or "true" (ttf), "OTTO" (otf), "ttcf" (collection).</summary>
    static bool FontMagic(byte[] d, out string ext)
    {
        ext = ".ttf";
        if (d.Length < 8) return false;
        if (d[0] == 0 && d[1] == 1 && d[2] == 0 && d[3] == 0) { ext = ".ttf"; return true; }   // all four bytes of the sfnt version, not the first two (V review F12)
        if (d[0] == 'O' && d[1] == 'T' && d[2] == 'T' && d[3] == 'O') { ext = ".otf"; return true; }
        if (d[0] == 't' && d[1] == 't' && d[2] == 'c' && d[3] == 'f') { ext = ".ttc"; return true; }
        if (d[0] == 't' && d[1] == 'r' && d[2] == 'u' && d[3] == 'e') { ext = ".ttf"; return true; }
        return false;
    }

    /// <summary>A file name the ffmpeg filter and Windows both swallow: ASCII letters, digits, dot, dash, underscore
    /// (accents are stripped by the decompose, spaces and odd marks collapse to a dash).</summary>
    static string CleanStem(string raw)
    {
        var decomposed = raw.Normalize(NormalizationForm.FormD);
        var sb = new StringBuilder(decomposed.Length);
        foreach (var c in decomposed)
        {
            if (char.IsAsciiLetterOrDigit(c) || c is '.' or '_' or '-') sb.Append(c);
            else if (char.GetUnicodeCategory(c) == UnicodeCategory.NonSpacingMark || c >= 0x7F || c < 0x20) { }
            else sb.Append('-');
        }
        var s = Regex.Replace(sb.ToString(), "[-_.]{2,}", "-").Trim('-', '_', '.');
        if (s.Length > 76) s = s[..76].Trim('-', '_', '.');
        if (s.Length == 0) return "font";
        if (!char.IsAsciiLetterOrDigit(s[0])) s = "font-" + s;
        return s.Length > 80 ? s[..80].Trim('-', '_', '.') : s;
    }

    // ---- TrueType/OpenType reading (name + cmap), pure C#, no library ----

    public static bool TryRead(string path, out string? family, out bool vi)
    {
        family = null; vi = false;
        try
        {
            using var fs = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.ReadWrite | FileShare.Delete);
            return Read(fs, 0, ref family, ref vi);
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; }
    }

    static bool TryRead(byte[] data, out string? family, out bool vi)
    {
        family = null; vi = false;
        try { using var fs = new MemoryStream(data); return Read(fs, 0, ref family, ref vi); }
        catch (Exception e) when (e is IOException) { return false; }
    }

    static bool Read(Stream s, long origin, ref string? family, ref bool vi)
    {
        s.Seek(origin, SeekOrigin.Begin);
        var head = new byte[12];
        if (!Full(s, head)) return false;
        if (head[0] == 't' && head[1] == 't' && head[2] == 'c' && head[3] == 'f')   // collection: the faces share one family, any bold/regular answers
        {
            int count = Math.Min((int)U32(head, 8), 64);
            if (count <= 0) return false;
            var offs = new byte[count * 4];
            if (!Full(s, offs)) return false;
            bool any = false;
            for (int i = 0; i < count && i < 16; i++)
            {
                long at = U32(offs, i * 4);
                if (at < 12 || at >= s.Length) continue;   // a face pointing into the header or at the file's end is broken: skip it, never walk back into ourselves (V review F1)
                string? f = family; bool v = false;
                if (ReadFace(s, at, ref f, ref v)) { any = true; family ??= f; vi |= v; }   // faces are plain sfnt: no nesting here, so no unbounded recursion
            }
            return any;
        }
        return ReadFace(s, origin, ref family, ref vi);
    }

    // a face's table records hold offsets from the start of the whole file, even inside a .ttc (OpenType, TrueType Collections);
    // adding the directory origin to them walked into the middle of the name table and lost every real collection (V review F2)
    static bool ReadFace(Stream s, long origin, ref string? family, ref bool vi)
    {
        s.Seek(origin, SeekOrigin.Begin);
        var head = new byte[12];
        if (!Full(s, head)) return false;
        if (!(head[0] == 0 && head[1] == 1 && head[2] == 0 && head[3] == 0) && !(head[0] == 'O' && head[1] == 'T' && head[2] == 'T' && head[3] == 'O') && !(head[0] == 't' && head[1] == 'r' && head[2] == 'u' && head[3] == 'e')) return false;
        int tables = (head[4] << 8) | head[5];
        long nameAt = -1, nameLen = 0, cmapAt = -1, cmapLen = 0;
        var dir = new byte[16];
        for (int i = 0; i < tables && i < 256; i++)
        {
            if (!Full(s, dir)) break;
            var tag = Encoding.ASCII.GetString(dir, 0, 4);
            if (tag == "name") { nameAt = U32(dir, 8); nameLen = U32(dir, 12); }
            else if (tag == "cmap") { cmapAt = U32(dir, 8); cmapLen = U32(dir, 12); }
        }
        if (nameAt < 0 || nameAt >= s.Length || nameLen is < 6 or > 4_000_000) return false;
        s.Seek(nameAt, SeekOrigin.Begin);
        var name = new byte[(int)nameLen];
        if (!Full(s, name)) return false;
        family = FamilyName(name);
        if (family is null) return false;
        if (cmapAt >= 0 && cmapAt < s.Length && cmapLen is >= 4 and <= 4_000_000)
        {
            s.Seek(cmapAt, SeekOrigin.Begin);
            var cmap = new byte[(int)cmapLen];
            if (Full(s, cmap)) vi = HasVietnamese(cmap);
        }
        return true;
    }

    /// <summary>Name ID 16 (typographic family) over 1, Windows platform over Mac; UTF-16BE for Windows (and for the
    /// rare Unicode platform 0, which the old Latin1 pass turned into "R\0o\0b" garbage — V review F7);
    /// English-US (0x409) wins over the first localised record the table happens to carry.</summary>
    static string? FamilyName(byte[] t)
    {
        int format = U16(t, 0), count = U16(t, 2), str = U16(t, 4);
        if (format > 1 || count > 2000) return null;
        string? winEn = null, winEn1 = null, win = null, win1 = null, mac = null, mac1 = null;
        for (int i = 0; i < count; i++)
        {
            int r = 6 + i * 12;
            if (r + 12 > t.Length) break;
            int plat = U16(t, r), lang = U16(t, r + 4), nameId = U16(t, r + 6), len = U16(t, r + 8), off = U16(t, r + 10);
            if (str + off + len > t.Length || len == 0) continue;
            if (nameId is not (1 or 16)) continue;
            string value = plat is 0 or 3 ? Utf16(t, str + off, len) : Encoding.Latin1.GetString(t, str + off, len);
            value = value.Trim('\0').Replace('\n', ' ').Replace('\r', ' ');
            if (value.Length == 0) continue;
            if (plat is 0 or 3)
            {
                if (lang == 0x409) { if (nameId == 16) winEn ??= value; else winEn1 ??= value; }
                else { if (nameId == 16) win ??= value; else win1 ??= value; }
            }
            else { if (nameId == 16) mac ??= value; else mac1 ??= value; }
        }
        return winEn ?? winEn1 ?? win ?? win1 ?? mac ?? mac1;
    }

    static string Utf16(byte[] b, int at, int len)
    {
        var c = new char[len / 2];
        for (int i = 0; i < c.Length; i++) c[i] = (char)((b[at + i * 2] << 8) | b[at + i * 2 + 1]);
        return new string(c);
    }

    /// <summary>Both marks a burnt-in Vietnamese line needs: ệ (U+1EC7) and Đ (U+0110). A font covering only one
    /// is not a Vietnamese font — the old first-hit return made the check an OR (V review F4). Coverage may
    /// spread over several subtables, so the bits are merged before answering.</summary>
    static bool HasVietnamese(byte[] cmap)
    {
        int subtables = U16(cmap, 2), got = 0;
        int[] wants = [0x1EC7, 0x110];
        for (int i = 0; i < subtables && i < 64; i++)
        {
            int rec = 4 + i * 8;
            if (rec + 8 > cmap.Length) break;
            int plat = U16(cmap, rec), enc = U16(cmap, rec + 2);
            long at = U32(cmap, rec + 4);
            if (plat is not (0 or 3)) continue;
            if (plat == 3 && enc is not (1 or 10)) continue;
            if (at < 0 || at + 2 > cmap.Length) continue;
            int format = U16(cmap, (int)at);
            if (format == 4) got |= Covers4(cmap, at, wants);
            else if (format == 12) got |= Covers12(cmap, at, wants);
            if (got == 3) return true;
        }
        return got == 3;
    }

    /// <summary>Format 4, as a bitmask over wants. The header carries a language u16 before segCountX2 (at +6) and
    /// the two-byte reservedPad sits BETWEEN endCode[] and startCode[] — arial.ttf parsed byte-for-byte, V recheck
    /// V1/V2 corrected an earlier wrong "fix" here. The tail glyphIdArray may be empty when every segment maps
    /// through idDelta, so the bound covers only the fixed 16 + 4·seg2 bytes (F6).</summary>
    static int Covers4(byte[] t, long at, int[] wants)
    {
        int seg2 = U16(t, (int)at + 6);
        int seg = seg2 / 2, baseAt = (int)at;
        if (seg <= 0 || baseAt + 16 + seg2 * 4 > t.Length) return 0;
        int ends = baseAt + 14, starts = ends + seg2 + 2, deltas = starts + seg2, ranges = deltas + seg2;
        int found = 0;
        for (int i = 0; i < seg; i++)
        {
            int end = U16(t, ends + i * 2), start = U16(t, starts + i * 2);
            if (start == 0xFFFF) continue;
            for (int w = 0; w < wants.Length; w++)
            {
                int c = wants[w];
                if ((found & (1 << w)) != 0 || c < start || c > end) continue;
                int delta = (short)U16(t, deltas + i * 2), ro = U16(t, ranges + i * 2);
                int glyph;
                if (ro == 0) glyph = (c + delta) & 0xFFFF;
                else
                {
                    long p = ranges + i * 2L + ro + 2L * (c - start);
                    if (p + 1 >= t.Length) continue;
                    glyph = U16(t, (int)p);
                    if (glyph != 0) glyph = (glyph + delta) & 0xFFFF;
                }
                if (glyph != 0) found |= 1 << w;
            }
        }
        return found;
    }

    /// <summary>Format 12, same bitmask. numGroups is at +12: +4 is the subtable's byte length (V review F5).</summary>
    static int Covers12(byte[] t, long at, int[] wants)
    {
        long groups = U32(t, (int)at + 12);
        int found = 0;
        for (long i = 0; i < groups && i < 60000; i++)
        {
            int g = (int)(at + 16 + i * 12);
            if (g + 12 > t.Length) break;
            long s = U32(t, g), e = U32(t, g + 4), g0 = U32(t, g + 8);
            for (int w = 0; w < wants.Length; w++)
                if ((found & (1 << w)) == 0 && wants[w] >= s && wants[w] <= e && g0 + (wants[w] - s) != 0) found |= 1 << w;
        }
        return found;
    }

    static int U16(byte[] b, int at) => at + 1 < b.Length ? (b[at] << 8) | b[at + 1] : 0xFFFF;
    static uint U32(byte[] b, int at) => at + 3 < b.Length ? ((uint)b[at] << 24) | ((uint)b[at + 1] << 16) | ((uint)b[at + 2] << 8) | b[at + 3] : 0;
    static bool Full(Stream s, byte[] b) { int got = 0; while (got < b.Length) { var n = s.Read(b, got, b.Length - got); if (n <= 0) break; got += n; } return got == b.Length; }
}
