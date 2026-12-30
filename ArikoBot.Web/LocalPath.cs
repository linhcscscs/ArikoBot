using System.Text.RegularExpressions;

/// <summary>Path checks for what comes from a request or an imported file.</summary>
static class LocalPath
{
    // judged after GetFullPath: "//host/share" is a network path too, and opening one hands Windows' login to that host
    public static bool Ok(string path) => Path.IsPathFullyQualified(path) && !path.Contains('\0') && !Path.GetFullPath(path).StartsWith(@"\\");

    /// <summary>The export folder: empty, a plain subfolder name, or a full path on this machine; no UNC, no "..".</summary>
    public static bool ValidExportDir(string? d) => string.IsNullOrEmpty(d)
        || (Path.IsPathFullyQualified(d) ? Ok(d) && !d.Split('\\', '/').Contains("..") : Regex.IsMatch(d, @"^[\w][\w .\-]*$"));

    /// <summary>The folder itself or something inside it ("exports2" is not inside "exports").</summary>
    public static bool Under(string path, string folder) => Slashed(path).StartsWith(Slashed(folder), StringComparison.OrdinalIgnoreCase);

    /// <summary>True once the file's size was the same at the previous scan (kept in sizes) and it opens: nobody is still writing it.</summary>
    public static bool Settled(FileInfo file, Dictionary<string, long> sizes)
    {
        if (!sizes.TryGetValue(file.FullName, out var last) || last != file.Length) { sizes[file.FullName] = file.Length; return false; }
        try { using var _ = file.Open(FileMode.Open, FileAccess.Read, FileShare.Read); } // fails while someone is still writing
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return false; } // also pending delete, access denied
        // the size and time in "file" are from the listing of the folder, a moment ago: a writer that finished in between left others,
        // and a key made from the listing would be of a file that never was (the next scan would start the same file again)
        var (length, written) = (file.Length, file.LastWriteTimeUtc);
        file.Refresh();
        if (file.Exists && file.Length == length && file.LastWriteTimeUtc == written) return true;
        sizes.Remove(file.FullName);
        return false;
    }

    /// <summary>
    /// A seen file (key in seen) that is gone is forgotten, or the list grows for ever; but only after a day away: a file back after a
    /// moment (antivirus quarantine, a sync tool that deletes and writes it again, moved out and back) has the same key and must not run
    /// again. Never on an empty listing: a network folder that is away for a moment may show as empty. True when something changed.
    /// </summary>
    /// <param name="emptyIsEmpty">The folder is on a disk of this machine: a listing without files is a folder without files.</param>
    public static bool Forget(HashSet<string> seen, Dictionary<string, DateTimeOffset> missing, HashSet<string> here, bool emptyIsEmpty = false)
    {
        if (here.Count == 0 && !emptyIsEmpty) return false;
        var now = DateTimeOffset.Now;
        var changed = false;
        foreach (var k in seen) if (!here.Contains(k)) changed |= missing.TryAdd(k, now);
        foreach (var (k, since) in missing.ToList())
            if (here.Contains(k) || !seen.Contains(k)) changed |= missing.Remove(k);
            else if (since > now) { missing[k] = now; changed = true; } // noted while the clock was ahead: counted from now, or it is never forgotten
            else if (now - since > TimeSpan.FromDays(1)) { missing.Remove(k); seen.Remove(k); changed = true; }
        return changed;
    }

    static string Slashed(string p) => Path.GetFullPath(p) is var full && Path.EndsInDirectorySeparator(full) ? full : full + Path.DirectorySeparatorChar;
}
