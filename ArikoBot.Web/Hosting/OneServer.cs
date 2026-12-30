using System.Text;

/// <summary>
/// The data folder's server.lock, open for writing by one process only for its whole life. Windows closes it when the process ends,
/// a crash included, so a stale file never blocks the next start. Others may read it: it holds the running server's address.
/// </summary>
internal static class OneServer
{
    public const int AlreadyRunning = 3; // exit code of a second server

    static string LockFile(string dataDir) => Path.Combine(dataDir, "server.lock");

    /// <summary>Null while another process holds it; a server that is still closing gets a few seconds to let go.</summary>
    public static async Task<FileStream?> Take(string dataDir)
    {
        Directory.CreateDirectory(dataDir);
        for (var end = DateTime.UtcNow.AddSeconds(10); ; await Task.Delay(250))
        {
            try { return new FileStream(LockFile(dataDir), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.Read); }
            catch (IOException e) when ((e.HResult & 0xFFFF) is 32 or 33) // sharing or lock violation: another server has it
            {
                if (DateTime.UtcNow > end || await Answers(Other(dataDir))) return null;
            }
        }
    }

    static async Task<bool> Answers(string url)
    {
        if (url == "") return false;
        using var http = new HttpClient { Timeout = TimeSpan.FromSeconds(1) };
        try { return (await http.GetStringAsync(url.TrimEnd('/') + "/api/config")).Contains("\"dataDir\""); }
        catch (Exception e) when (e is HttpRequestException or TaskCanceledException or UriFormatException) { return false; }
    }

    /// <summary>The address of the server that holds the lock, "" when it has not written one.</summary>
    public static string Other(string dataDir)
    {
        try
        {
            using var r = new FileStream(LockFile(dataDir), FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
            var text = new StreamReader(r).ReadToEnd().Trim();
            // the second start opens it in the browser (shell): a synced or shared data folder must not make that run a program
            return Uri.TryCreate(text, UriKind.Absolute, out var u) && u.Scheme is "http" or "https" && u.IsLoopback
                && text.Equals(u.GetLeftPart(UriPartial.Authority), StringComparison.OrdinalIgnoreCase) ? text : "";
        }
        catch (IOException) { return ""; }
    }

    /// <summary>A server bound to every address is reached on this machine by 127.0.0.1.</summary>
    public static void Name(FileStream held, string url)
    {
        var bytes = Encoding.UTF8.GetBytes(url.Replace("://[::]", "://127.0.0.1").Replace("://0.0.0.0", "://127.0.0.1"));
        held.SetLength(0);
        held.Write(bytes);
        held.Flush(true);
    }
}
