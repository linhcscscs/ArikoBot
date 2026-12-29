using System.IO.Compression;
using System.Security.Cryptography;
using System.Text.Json;
using System.Text.Json.Serialization;
using System.Text.RegularExpressions;

/* The zip form of a backup. Its contract is manifest.json, described in docs/backup-manifest.schema.json:
   every other entry is listed there with its size and SHA-256, and nothing outside the known folders is ever written. */
public record PackedFile(string Path, long Size, string Sha256);
/// <summary>Specs: only for a downloadable part (group "part"), the pinned pip requirements its wheels were fetched for.</summary>
public record PackedItem(string Id, string Group, string Name, List<PackedFile> Files,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string[]? Specs = null);
public record Manifest(string Format, int Version, DateTimeOffset Created, PackedFile Data, List<PackedItem> Items);

/// <summary>A voice, voice profile or model that can travel with a backup. Files are relative to the folder named Root.</summary>
public record LocalItem(string Id, string Group, string Name, string Root, List<string> Files, long Size, string? NameCode = null);

public class BackupFiles(JobRunner runner)
{
    public const string Format = "videotranslator-backup";
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web) { WriteIndented = true };
    // data files of voices and models only; a program file is refused both ways
    static readonly string[] Extensions = [".onnx", ".json", ".bin", ".txt", ".model", ".pt", ".pth", ".th", ".wav", ".mp3", ".flac", ".yaml", ".yml", ".md", ".vocab"];

    static string Env(string name, string fallback) => Environment.GetEnvironmentVariable(name) is { Length: > 0 } v ? v : fallback;
    static string Home => Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);

    /// <summary>Where each kind lives on this machine, honoring the same variables as the libraries that use them.</summary>
    string Folder(string root) => root switch
    {
        "voices" => Path.Combine(runner.Root, "models", "voices"),
        "profiles" => runner.VoicesDir,
        "speaker" => Path.Combine(runner.Root, "models", "speaker"),
        "hf" => Env("HF_HUB_CACHE", Path.Combine(Env("HF_HOME", Path.Combine(Home, ".cache", "huggingface")), "hub")),
        "argos" => Env("ARGOS_PACKAGES_DIR", Path.Combine(Env("XDG_DATA_HOME", Path.Combine(Home, ".local", "share")), "argos-translate", "packages")),
        "easyocr" => Path.Combine(Env("EASYOCR_MODULE_PATH", Path.Combine(Home, ".EasyOCR")), "model"),
        "torch" => Path.Combine(Env("TORCH_HOME", Path.Combine(Env("XDG_CACHE_HOME", Path.Combine(Home, ".cache")), "torch")), "hub", "checkpoints"),
        "tts" => Path.Combine(Env("TTS_HOME", Env("XDG_DATA_HOME", Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData))), "tts"),
        _ => throw Broken("thư mục lạ " + root),
    };

    /// <summary>Plain names joined by "/": no "..", no drive, no absolute path, nothing Windows would read another way.</summary>
    static bool Safe(string relative) =>
        relative.Split('/').All(p => p.Length > 0 && p is not ("." or "..") && p.IndexOfAny(['\\', ':', '*', '?', '"', '<', '>', '|', '\0']) < 0 && !p.EndsWith('.') && !p.EndsWith(' '));

    static bool Allowed(string relative) =>
        Safe(relative) && (Extensions.Contains(Path.GetExtension(relative).ToLowerInvariant()) || relative.Split('/') is [.., "refs", _]);

    // a part's model folder may hold files of any name (a Hugging Face cache), but never a program
    static readonly string[] Programs = [".exe", ".dll", ".pyd", ".py", ".pyc", ".pyw", ".bat", ".cmd", ".ps1", ".vbs", ".js", ".lnk", ".scr", ".msi", ".com", ".so", ".sh", ".whl"];

    /// <summary>
    /// What may follow files/part/&lt;id&gt;/ in an offline pack: wheels/&lt;name&gt;.whl, models/&lt;n&gt;/f/&lt;name&gt; (the n-th model of the part is a file)
    /// or models/&lt;n&gt;/d/&lt;relative path&gt; (it is a folder).
    /// </summary>
    public static bool PartFileAllowed(string relative) =>
        Regex.IsMatch(relative, @"^wheels/[A-Za-z0-9][A-Za-z0-9._+!-]*\.whl$")
        || (Regex.Match(relative, @"^models/[0-9]{1,2}/(f/[^/]+|d/.+)$") is { Success: true } && Safe(relative) && !Programs.Contains(Path.GetExtension(relative).ToLowerInvariant()));

    /// <summary>Only what this app uses: other programs' models in the shared caches are left alone.</summary>
    public List<LocalItem> List()
    {
        var items = new List<LocalItem>();
        void Add(string group, string root, string key, string name, IEnumerable<string> paths, string? nameCode = null)
        {
            var folder = Folder(root);
            var files = paths.Select(p => Path.GetRelativePath(folder, p).Replace('\\', '/')).Where(Allowed).Order().ToList();
            if (files.Count > 0) items.Add(new($"{root}/{key}", group, name, root, files, files.Sum(f => new FileInfo(Path.Combine(folder, f)).Length), nameCode));
        }
        static IEnumerable<string> All(string dir) => Directory.Exists(dir) ? JobRunner.Inside(dir) : []; // a junction inside would export files of another place
        static IEnumerable<string> Dirs(string dir) => Directory.Exists(dir) ? Directory.EnumerateDirectories(dir).Where(d => !File.GetAttributes(d).HasFlag(FileAttributes.ReparsePoint)).Order() : [];

        var voices = Folder("voices");
        if (Directory.Exists(voices))
            foreach (var model in Directory.EnumerateFiles(voices, "*.onnx").Order())
            {
                var key = Path.GetFileNameWithoutExtension(model);
                Add("voices", "voices", key, key, Directory.EnumerateFiles(voices).Where(f => Path.GetFileName(f).StartsWith(key + ".")));
            }
        foreach (var d in Dirs(Folder("profiles"))) Add("profiles", "profiles", Path.GetFileName(d), Path.GetFileName(d), All(d));
        foreach (var d in Dirs(Folder("hf")))
            if (Path.GetFileName(d) is var n && (n.StartsWith("models--Systran--faster-whisper") || n == "models--kha-white--manga-ocr-base"))
                // blobs/ only repeats what snapshots/ holds
                Add("models", "hf", n, n.Replace("models--", "").Replace("--", "/"), All(Path.Combine(d, "snapshots")).Concat(All(Path.Combine(d, "refs"))));
        foreach (var d in Dirs(Folder("argos"))) Add("models", "argos", Path.GetFileName(d), "Argos " + Path.GetFileName(d), All(d));
        foreach (var (root, (name, code)) in Whole) Add("models", root, "all", name, All(Folder(root)), code);
        foreach (var d in Dirs(Folder("tts"))) if (Path.GetFileName(d).Contains("xtts")) Add("models", "tts", Path.GetFileName(d), "XTTS", All(d));
        return items;
    }

    /// <summary>Caches List() takes whole, as one item "&lt;root&gt;/all": their shown name and its code.</summary>
    static readonly (string Root, (string Name, string Code))[] Whole =
    [
        ("easyocr", ("EasyOCR (đọc chữ trong ảnh)", "EASYOCR_READS_TEXT_IN_IMAGES")),
        ("torch", ("Demucs / LaMa (tách nhạc, xoá chữ)", "DEMUCS_LAMA_MUSIC_SEPARATION_TEXT_REMOVAL")),
        ("speaker", ("Phân biệt người nói", "DISTINGUISH_SPEAKERS")),
    ];

    /// <summary>The group, the shown name and the folders of an item id List() can make, or null: a backup may only bring back what
    /// this app itself packs, never put files beside another program's model in a shared cache, nor name an item as it likes.</summary>
    static (string Group, string Name, string[] Under)? Known(string root, string key) => root switch
    {
        "voices" => ("voices", key, new[] { $"files/voices/{key}." }),
        "profiles" => ("profiles", key, new[] { $"files/profiles/{key}/" }),
        "hf" when key.StartsWith("models--Systran--faster-whisper") || key == "models--kha-white--manga-ocr-base"
            => ("models", key.Replace("models--", "").Replace("--", "/"), new[] { $"files/hf/{key}/snapshots/", $"files/hf/{key}/refs/" }),
        "argos" => ("models", "Argos " + key, new[] { $"files/argos/{key}/" }),
        "tts" when key.Contains("xtts") => ("models", "XTTS", new[] { $"files/tts/{key}/" }),
        "easyocr" or "torch" or "speaker" when key == "all" => ("models", Whole.First(w => w.Root == root).Item2.Name, new[] { $"files/{root}/" }),
        _ => null,
    };

    // weights in pickle form: torch.load runs what they hold, so they are program-like and come back only when the user confirms
    static readonly string[] Pickles = [".pt", ".pth", ".th", ".bin"];
    public static bool Pickle(string path) => Pickles.Contains(Path.GetExtension(path).ToLowerInvariant());

    static PackedFile Pack(ZipArchive zip, string name, Stream source, CompressionLevel level)
    {
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        long size = 0;
        using (var target = zip.CreateEntry(name, level).Open())
        {
            var buffer = new byte[1 << 20];
            for (int n; (n = source.Read(buffer)) > 0; size += n) { target.Write(buffer, 0, n); hash.AppendData(buffer, 0, n); }
        }
        return new(name, size, Convert.ToHexStringLower(hash.GetHashAndReset()));
    }

    public void Write(string target, byte[] data, IEnumerable<LocalItem> items) => Zip(target, data, items.Select(item =>
        new PackSource(item.Id, item.Group, item.Name, [.. item.Files.Select(f => ($"files/{item.Root}/{f}", Path.Combine(Folder(item.Root), f)))], null)));

    /// <summary>One item to write: its entries in the zip and the files on this machine they are read from.</summary>
    public record PackSource(string Id, string Group, string Name, List<(string Entry, string Source)> Files, string[]? Specs);

    /// <summary>Writes the zip; returns the SHA-256 of its manifest.json (see <see cref="ManifestHash"/>).</summary>
    static string Zip(string target, byte[] data, IEnumerable<PackSource> items)
    {
        byte[] manifestBytes;
        try
        {
            using (var zip = ZipFile.Open(target + ".part", ZipArchiveMode.Create))
            {
                var packed = Pack(zip, "data.json", new MemoryStream(data), CompressionLevel.Optimal);
                var list = new List<PackedItem>();
                foreach (var item in items)
                {
                    var files = new List<PackedFile>();
                    foreach (var (entry, path) in item.Files)
                    {
                        using var source = File.OpenRead(path);
                        // models and wheels barely compress: store them
                        files.Add(Pack(zip, entry, source, CompressionLevel.NoCompression));
                    }
                    list.Add(new(item.Id, item.Group, item.Name, files, item.Specs));
                }
                manifestBytes = JsonSerializer.SerializeToUtf8Bytes(new Manifest(Format, 1, DateTimeOffset.Now, packed, list), Json);
                using var manifest = zip.CreateEntry("manifest.json").Open();
                manifest.Write(manifestBytes);
            }
            File.Move(target + ".part", target, true);
        }
        finally { File.Delete(target + ".part"); }
        return Convert.ToHexStringLower(SHA256.HashData(manifestBytes));
    }

    /// <summary>SHA-256 of manifest.json, which holds the SHA-256 of every other entry: after <see cref="Read"/> it stands for the whole zip.</summary>
    public static string ManifestHash(ZipArchive zip)
    {
        using var s = zip.GetEntry("manifest.json")!.Open();
        return Convert.ToHexStringLower(SHA256.HashData(s));
    }

    /// <summary>An offline pack: a backup whose data.json is empty and whose items are downloadable parts (id part/&lt;part id&gt;). Returns its <see cref="ManifestHash"/>.</summary>
    public static string WritePack(string target, IEnumerable<(string Id, string Name, string[] Specs, List<(string Entry, string Source)> Files)> parts) =>
        Zip(target, """{"app":"VideoTranslator","format":1}"""u8.ToArray(), parts.Select(p =>
            new PackSource("part/" + p.Id, "part", p.Name, [.. p.Files.Select(f => ($"files/part/{p.Id}/{f.Entry}", f.Source))], p.Specs)));

    /// <summary>An entry that does not hold the bytes that were written (size, SHA-256, or the zip's own check): to the caller the same
    /// refusal as <see cref="Broken"/>, and a mark (<see cref="IsDamaged"/>) by which the restore can name the backup itself as damaged.</summary>
    static InvalidDataException Damaged(string entry)
    {
        var e = Broken("file bị hỏng hoặc bị sửa: " + entry);
        e.Data["backup.damaged"] = true;
        return e;
    }
    public static bool IsDamaged(Exception e) => e.Data.Contains("backup.damaged");

    static InvalidDataException Broken(string why) => new InvalidDataException("File sao lưu không đúng định dạng: " + why).With("INVALID_BACKUP_FILE_FORMAT", why);

    /// <summary>The manifest, after checking it against the contract and against the entries actually in the zip.</summary>
    public static Manifest Read(ZipArchive zip)
    {
        var entry = zip.GetEntry("manifest.json") ?? throw Broken("thiếu manifest.json");
        if (entry.Length > 20_000_000 || zip.Entries.Count > 20_000) throw Broken("quá lớn");
        Manifest? m;
        try { using (var s = entry.Open()) m = JsonSerializer.Deserialize<Manifest>(s, Json); }
        catch (Exception e) when (e is JsonException or InvalidDataException) { throw Damaged("manifest.json"); } // cut short or altered: the list itself cannot be read
        if (m is null || m.Format != Format || m.Data is null || m.Items is null) throw Broken("manifest.json không phải của ứng dụng này");
        if (m.Version != 1) throw Broken("do bản mới hơn tạo ra");
        if (m.Data.Path != "data.json" || m.Data.Size > 20_000_000) throw Broken("data.json");
        foreach (var item in m.Items)
        {
            if (item?.Id?.Split('/') is not [var root, var key] || key is "" or "." or ".." || key.IndexOfAny(Path.GetInvalidFileNameChars()) >= 0 || key.EndsWith('.') || key.EndsWith(' ') || item.Group is not ("voices" or "profiles" or "models" or "part") || item.Name is null || item.Files is null) throw Broken("mục không hợp lệ");
            // a part carries its pinned requirements; nothing that pip would read as an option
            if ((item.Group == "part") != (root == "part") || (item.Group == "part") != (item.Specs is not null) || item.Specs?.Any(s => !Regex.IsMatch(s ?? "", @"^[A-Za-z0-9][^\r\n]{0,200}$")) == true) throw Broken("mục không hợp lệ");
            if (root is not ("voices" or "profiles" or "speaker" or "hf" or "argos" or "easyocr" or "torch" or "tts" or "part")) throw Broken("thư mục lạ " + root);
            var known = Known(root, key); // null for a part
            if (root != "part" && known is null) throw Broken("mục không hợp lệ");
            if (known is not null && known.Value.Group != item.Group) throw Broken("mục không hợp lệ");
            var prefix = root == "part" ? $"files/part/{key}/" : $"files/{root}/";
            // a model file stays inside its own item's folder; a voice is files beside its .onnx, nothing below
            bool Inside(string p) => known is null || known.Value.Under.Any(u => p.StartsWith(u) && (root != "voices" || !p[u.Length..].Contains('/')));
            foreach (var f in item.Files)
                if (f?.Path is null || !f.Path.StartsWith(prefix) || !(root == "part" ? PartFileAllowed(f.Path[prefix.Length..]) : Allowed(f.Path[prefix.Length..]) && Inside(f.Path)) || !Regex.IsMatch(f.Sha256 ?? "", "^[0-9a-f]{64}$"))
                    throw Broken("đường dẫn không được phép: " + f?.Path);
        }
        // the shown name is the one this app gives the item, never a text from the file
        m = m with { Items = [.. m.Items.Select(i => i.Group == "part" ? i : i with { Name = Known(i.Id.Split('/')[0], i.Id.Split('/')[1])!.Value.Name })] };
        var listed = m.Items.SelectMany(i => i.Files).Append(m.Data).ToList();
        var names = zip.Entries.Select(e => e.FullName).Where(n => n != "manifest.json").Order(StringComparer.Ordinal);
        if (!names.SequenceEqual(listed.Select(f => f.Path).Order(StringComparer.Ordinal))) throw Broken("nội dung không khớp danh sách");
        if (listed.Any(f => zip.GetEntry(f.Path)!.Length != f.Size)) throw Broken("sai kích thước");
        return m;
    }

    static void Check(ZipArchive zip, PackedFile f)
    {
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        var buffer = new byte[1 << 20];
        long size = 0;
        try
        {
            using var source = zip.GetEntry(f.Path)!.Open();
            for (int n; size <= f.Size && (n = source.Read(buffer)) > 0; size += n) hash.AppendData(buffer, 0, n);
        }
        catch (InvalidDataException) { throw Damaged(f.Path); } // the zip's own check (a deflate stream that does not end, a CRC) may see it first
        if (size != f.Size || Convert.ToHexStringLower(hash.GetHashAndReset()) != f.Sha256) throw Damaged(f.Path);
    }

    /// <summary>Copies one entry out of the zip while checking it: a file whose size or SHA-256 differs from the manifest is deleted and refused.</summary>
    public static void Extract(ZipArchive zip, PackedFile f, string target)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(target)!);
        using var hash = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
        long size = 0;
        try
        {
            using (var source = zip.GetEntry(f.Path)!.Open())
            using (var to = File.Create(target))
            {
                var buffer = new byte[1 << 20];
                for (int n; size <= f.Size && (n = source.Read(buffer)) > 0; size += n) { to.Write(buffer, 0, n); hash.AppendData(buffer, 0, n); }
            }
            if (size != f.Size || Convert.ToHexStringLower(hash.GetHashAndReset()) != f.Sha256) throw new InvalidDataException();
        }
        catch (InvalidDataException) // the zip's own CRC check may see it first
        {
            File.Delete(target);
            throw Damaged(f.Path);
        }
    }

    /// <summary>data.json, with it and every file of the chosen items verified before anything is written.</summary>
    public static byte[] Verify(ZipArchive zip, Manifest m, IEnumerable<PackedItem> chosen)
    {
        Check(zip, m.Data);
        foreach (var f in chosen.SelectMany(i => i.Files)) Check(zip, f);
        using var data = new MemoryStream();
        using (var s = zip.GetEntry(m.Data.Path)!.Open()) s.CopyTo(data);
        return data.ToArray();
    }

    /// <summary>What is already on this machine stays as it is. Returns how many files were written and how many were left.
    /// Pickle weights (<see cref="Pickle"/>) that would be written need programs = true, the user's own yes: else nothing is written.
    /// A voice profile comes back whole or not at all: its files are written to "&lt;profiles folder&gt;.part/&lt;name&gt;" and the folder is
    /// moved in once all are there. Written in place, a restore that stopped half way (the app closed, the disk full, a file that
    /// could not be written) left a folder that the next restore took for a profile already here: "kept", and never completed.</summary>
    public (int Written, int Kept) Restore(ZipArchive zip, IEnumerable<PackedItem> chosen, bool programs = false)
    {
        int kept = 0;
        var todo = new List<(PackedItem Item, PackedFile File, string Target)>();
        var staged = new List<(string Stage, string Final)>();
        foreach (var item in chosen)
        {
            var root = item.Id.Split('/')[0];
            if (item.Group == "part") continue; // a part is installed by Settings > Components (offline pack), never copied here
            var folder = Path.GetFullPath(Folder(root));
            // a voice profile is one thing: never mix its recordings with another's
            if (item.Group == "profiles" && Directory.Exists(Path.Combine(folder, item.Id.Split('/')[1]))) { kept += item.Files.Count; continue; }
            var stage = item.Group == "profiles" ? Path.Combine(folder + ".part", item.Id.Split('/')[1]) : null;
            if (stage is not null) staged.Add((stage, Path.Combine(folder, item.Id.Split('/')[1])));
            foreach (var f in item.Files)
            {
                var target = Path.GetFullPath(Path.Combine(folder, f.Path[$"files/{root}/".Length..]));
                if (!target.StartsWith(folder + Path.DirectorySeparatorChar)) throw Broken("đường dẫn ra ngoài thư mục");
                if (File.Exists(target)) { kept++; continue; }
                todo.Add((item, f, stage is null ? target : stage + target[Path.Combine(folder, item.Id.Split('/')[1]).Length..]));
            }
        }
        if (!programs && todo.Where(t => Pickle(t.File.Path)).Select(t => t.Item.Name).Distinct().ToList() is { Count: > 0 } risky)
        {
            var names = string.Join(", ", risky);
            throw new InvalidDataException($"Model {names} có file dạng chương trình (.pt, .pth, .th, .bin) sẽ chạy trên máy này khi được nạp: chỉ nhập nếu bạn tự tạo bản sao lưu hoặc tin người gửi. Chưa nhập gì").With("BACKUP_HAS_PROGRAM_FILES", names);
        }
        foreach (var (stage, _) in staged) if (Directory.Exists(stage)) Directory.Delete(stage, true); // what an interrupted restore left
        try
        {
            foreach (var (_, f, target) in todo)
            {
                Directory.CreateDirectory(Path.GetDirectoryName(target)!);
                zip.GetEntry(f.Path)!.ExtractToFile(target + ".part", true);
                File.Move(target + ".part", target);
            }
            foreach (var (stage, final) in staged)
            {
                if (!Directory.Exists(stage)) continue; // a profile without files
                Directory.CreateDirectory(Path.GetDirectoryName(final)!);
                Directory.Move(stage, final);
            }
        }
        finally
        {
            // also when it failed half way: ".part" beside the profiles is in the app's folder, where Setup (KeptData) and the
            // uninstaller know the user's folders by name, and it would hold recordings nobody lists
            foreach (var (stage, _) in staged)
                try
                {
                    if (Directory.Exists(stage)) Directory.Delete(stage, true);
                    Directory.Delete(Path.GetDirectoryName(stage)!);
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // not empty: another profile is being restored
        }
        return (todo.Count, kept);
    }
}
