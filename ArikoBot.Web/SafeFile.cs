/// <summary>Writes state files through a temporary one: a crash or a full disk leaves the old content, never half a file.</summary>
public static class SafeFile
{
    public static void Write(string path, string text)
    {
        var tmp = $"{path}.{Guid.NewGuid():N}.tmp"; // its own name: two writers never share one
        try
        {
            File.WriteAllText(tmp, text);
            for (var left = 5; ; left--)
                try { File.Move(tmp, path, true); return; }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) // a reader has the file open
                {
                    if (left == 0) throw new IOException(e.Message, e);
                    Thread.Sleep(20);
                }
        }
        finally { File.Delete(tmp); } // nothing to delete after a successful move
    }

    /// <summary>
    /// A store read in order to be saved again. No file: null (an empty store). A file that cannot be opened stops the save
    /// (IOException) and one that is damaged is kept as "name.bad" first: what was there is never silently replaced by nothing.
    /// </summary>
    public static T? Load<T>(string path, System.Text.Json.JsonSerializerOptions? json = null) where T : class
    {
        if (!File.Exists(path)) return null;
        var text = File.ReadAllText(path);
        try { return System.Text.Json.JsonSerializer.Deserialize<T>(text, json) ?? throw new System.Text.Json.JsonException("null"); }
        catch (System.Text.Json.JsonException e)
        {
            var name = Path.GetFileName(path);
            if (File.Exists(path + ".bad")) File.Move(path + ".bad", $"{path}.{DateTime.Now:yyyyMMddHHmmssfff}.bad", true); // an earlier damaged copy may hold what this one lost
            File.Move(path, path + ".bad", true);
            foreach (var old in Directory.GetFiles(Path.GetDirectoryName(Path.GetFullPath(path))!, name + ".*.bad").OrderByDescending(x => x).Skip(3))
                try { File.Delete(old); } catch (IOException) { }
            throw new IOException($"{name} bị hỏng nên chưa lưu được. File cũ được giữ lại thành {name}.bad; hãy thử lại.", e).With("FILE_DAMAGED_NOT_SAVED_OLD_KEPT_AS_BAD", name, name);
        }
    }
}
