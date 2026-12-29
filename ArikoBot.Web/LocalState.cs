using System.Security.Cryptography;
using System.Text;

/// <summary>
/// What must survive a data folder that goes back to an older copy (OneDrive, a restored backup): kept OUTSIDE the data folder.
/// The same folder as SocialStore.StartedFile (started-posts.json).
/// </summary>
public static class LocalState
{
    /// <summary>VideoTranslator:LocalStateDir, else a folder of this Windows user (never synced) named after the data folder, so two data folders do not mix.</summary>
    public static string File(IConfiguration cfg, string dataDir, string name) => File(cfg, dataDir, name, out _);

    /// <summary>The same. held: the folder's name could not be read now (Name), so this path is a guess from the data folder's path: what is
    /// absent there is not known to be absent. For what must not take "cannot be read now" for "nothing kept" (Portal: who was revoked).</summary>
    public static string File(IConfiguration cfg, string dataDir, string name, out bool held)
    {
        held = false;
        if (cfg["VideoTranslator:LocalStateDir"] is { Length: > 0 } set) return Path.Combine(set, name);
        var local = Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
        if (local == "") return Path.Combine(dataDir, name); // no per-user folder (a service account): in the data folder, better than nothing
        return Path.Combine(local, "VideoTranslator", "state-" + Name(dataDir, out held), name);
    }

    static readonly System.Collections.Concurrent.ConcurrentDictionary<string, string> Names = new();

    /// <summary>
    /// What the folder of this data folder is called after "state-": 16 hex digits made from the data folder's path the first time, then kept
    /// in the data folder itself (the file "local-state"). Made from the path at every start, a data folder that was moved, renamed or opened
    /// through another path (a junction, a mapped drive) got a new, empty folder: nothing noted before was found, and a post already sent
    /// went up a second time when the list was an older copy. An older copy of the data folder carries the same name, so it meets its marks.
    /// A file that cannot be read or written for about 2 seconds, or does not hold such a name: the name from the path, as before.
    /// In a data folder two machines share, the one that came second finds the other's name: what it noted so far under its own goes along.
    /// </summary>
    public static string Name(string dataDir) => Name(dataDir, out _);

    /// <summary>The same. held: the file is there and could not be read for those 2 seconds; the name returned is the one from the path.</summary>
    public static string Name(string dataDir, out bool held)
    {
        held = false;
        if (Names.TryGetValue(dataDir, out var known)) return known;
        // one at a time: two services asking at start would both move the folder, and the one that lost took the name from the path
        lock (Names)
        {
            if (Names.TryGetValue(dataDir, out known)) return known;
            var made = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(Path.GetFullPath(dataDir).TrimEnd('\\', '/').ToUpperInvariant())))[..16];
            var kept = Path.Combine(dataDir, "local-state");
            // a file held for a moment (a sync tool writing it, a scanner) is waited for, about 2 seconds: the name from the path taken in its
            // place at once meant another, empty folder, and a post of an older list went up again. A file held longer than that: the name
            // from the path for this call only, the next one asks again
            for (var left = 20; ; left--)
            {
                var there = false;
                try
                {
                    if (System.IO.File.Exists(kept))
                    {
                        there = true;
                        // only ever a name this code made: the text becomes part of a path
                        if (System.IO.File.ReadAllText(kept).Trim() is not { Length: 16 } name || !name.All(char.IsAsciiHexDigitUpper)) return made;
                        var local = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "VideoTranslator");
                        if (name != made && Directory.Exists(Path.Combine(local, "state-" + made)) && !Directory.Exists(Path.Combine(local, "state-" + name)))
                            Directory.Move(Path.Combine(local, "state-" + made), Path.Combine(local, "state-" + name));
                        return Names[dataDir] = name;
                    }
                    if (!Directory.Exists(dataDir)) return made;
                    SafeFile.Write(kept, made);
                    return Names[dataDir] = made;
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    if (left == 0) { held = there; return made; } // not there and not writable (a read-only data folder): the name from the path is the name
                    Thread.Sleep(100);
                }
            }
        }
    }
}
