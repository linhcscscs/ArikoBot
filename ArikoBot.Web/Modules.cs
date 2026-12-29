using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;

/// <summary>Args goes after "pip install", Packages after "pip uninstall"; both are fixed here and never come from a request.</summary>
public record Module(string Id, string Name, string About, bool Installed, string License,
    [property: JsonIgnore] string[] Args, [property: JsonIgnore] string[] Packages,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? NameCode = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? AboutCode = null,
    [property: JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] string? LicenseCode = null)
{
    // on the machine's libraries pip cannot remove what the machine installed, so nothing is offered for removal there
    public bool Removable { get; init; } = Installed;
    /// <summary>MB on disk once installed and used once (packages and the model fetched at first use).</summary>
    public int Size { get; init; }
    /// <summary>Parts this one runs on: downloading it downloads them first, and none of them can be removed while it is installed.</summary>
    public string[] Requires { get; init; } = [];
    /// <summary>MB it takes on disk now: its packages (one shared with another part counts in both) and its models.</summary>
    public int Disk { get; init; }
    /// <summary>Feature ids (frontend/src/modules/*/index.js) whose `needs` name this part.</summary>
    public string[] UsedBy { get; init; } = [];
    /// <summary>Full paths the last update or removal of this part could not delete (locked, no permission) and that are still there.</summary>
    public string[] Leftovers { get; init; } = [];
    /// <summary>MB the last update or removal of this part freed.</summary>
    public int Freed { get; init; }
    /// <summary>True when an offline pack can be made of it: its libraries and those of every part it runs on are pinned (JobRunner.Packable).</summary>
    public bool Packable { get; init; }
}

/// <summary>What one part's last update or removal left behind (data/cleanup.json).</summary>
public record Cleanup(int Freed, string[] Leftovers);
/// <summary>What one download of a part brought (data/module-id.json): removing or replacing it frees exactly that.</summary>
record Owned(string[] Dists, string[] Models);

public partial class JobRunner
{
    // prints which optional parts are there; argv[1] = {part: its distributions}: a pip run cut short (app closed) leaves some of them out,
    // and such a part must show as missing so that downloading it again completes it
    const string Probe = Record + """
        import json, sys, sysconfig, importlib.util as u
        from pathlib import Path
        def has(name):
            try: return m.distribution(name) is not None
            except m.PackageNotFoundError: return False
        whole = {part: all(has(n) for n in names) for part, names in json.loads(sys.argv[1]).items()}
        def size(name):  # the sizes pip wrote in RECORD
            return sum(int(r[2]) for r in record(name)[1] if len(r) > 2 and r[2].isdigit())
        print(json.dumps({"gpu": any(Path(sysconfig.get_paths()["purelib"]).glob("nvidia/*/bin/*cublas*")),
                          "lama": u.find_spec("simple_lama_inpainting") is not None, "xtts": u.find_spec("TTS") is not None,
                          "ocr": u.find_spec("easyocr") is not None and whole["ocr"], "manga": u.find_spec("manga_ocr") is not None and whole["manga"],
                          "separate": u.find_spec("demucs") is not None and whole["separate"], "vieneu": u.find_spec("vieneu") is not None and whole["vieneu"],
                          "torch": u.find_spec("torch") is not None and whole["torch"],
                          "size": {part: sum(size(n) for n in set(names)) for part, names in json.loads(sys.argv[2]).items()}}))
        """;

    // pip install lists them in this order; the same names go to pip uninstall
    static readonly string[] GpuPackages = ["nvidia-cublas-cu12", "nvidia-cudnn-cu12", "nvidia-cuda-nvrtc-cu12"];
    static readonly string[] OcrPackages = ["easyocr", "imageio", "lazy-loader", "ninja", "scikit-image", "tifffile", "torchvision"];
    // regex .. pygments: only transformers needs them, and 2.0's base no longer has them
    static readonly string[] MangaPackages = ["manga-ocr", "fire", "fugashi", "jaconv", "kernels", "loguru", "pyperclip", "safetensors", "termcolor", "tomlkit", "transformers", "unidic-lite", "win32-setctime",
        "regex", "typer", "rich", "shellingham", "markdown-it-py", "mdurl", "pygments"];
    // 2.0's base has no torch (translation runs on ctranslate2 + sentencepiece): the parts on it share this one; filelock, fsspec, typing-extensions, setuptools stay in the base
    static readonly string[] TorchPackages = ["torch", "sympy", "mpmath", "networkx", "jinja2", "markupsafe"];
    static readonly string[] SeparatePackages = ["demucs", "einops", "julius", "lameenc", "safetensors", "sphn"];
    // onnxruntime, numpy, tokenizers, huggingface-hub and PyYAML are the base's own; gradio and librosa are only for vieneu's web demo.
    // tokenizers: the trial pinned 0.22.2 because 1.0.0 breaks Tokenizer.encode; the base has 0.23.3 (faster-whisper's, and manga's transformers
    // wants >=0.23.1), so the part never moves it. Checked 2026-12-21: vieneu 3.9.0's tokenizer.json loads and encodes sea-g2p phonemes on 0.23.3;
    // a whole voice (model download, ONNX run) on 0.23.3 is not checked yet.
    static readonly string[] VieneuPackages = ["vieneu", "sea-g2p", "kaldi-native-fbank", "soxr", "soundfile", "cffi", "pycparser"];

    // the `needs` of the page tree (frontend/src/modules/*/index.js), for the Rust window and the API; tests/needs_test.mjs checks they agree
    static readonly Dictionary<string, string[]> UsedByFeatures = new()
    {
        ["gpu"] = ["video", "live"], ["lama"] = ["comic"], ["xtts"] = ["workflow", "video", "voice", "script"], ["ocr"] = ["workflow", "video", "comic", "screen"], // only for vi, hi, th, ar or a chosen EasyOCR: the needs say "ocr?" and needs.js asks for it
        ["manga"] = ["workflow", "comic"], ["separate"] = ["workflow", "video", "voice"], ["vieneu"] = ["workflow", "video", "voice", "script"], ["youtube"] = [],
        ["vieneu-rust"] = ["workflow", "video", "script"], // the S4 engine selector names it; voice-training stays an ONNX thing
        ["torch"] = ["workflow", "video", "comic", "screen", "voice", "script"], // no page names it: the features of the parts on it
    };

    bool modelHomes;
    /// <summary>
    /// Plan 2.0 4.2 item 3: the libraries keep their models in &lt;Root&gt;/models. Set on this process, so every child inherits it and ModelsOf
    /// and BackupFiles read the same place. A variable the user set is kept; a library whose new folder is empty while its old shared cache
    /// has files keeps the shared cache (a 1.x install downloads nothing again, and the shared cache is never deleted: see Ours).
    /// </summary>
    void UseAppModels()
    {
        if (modelHomes) return;
        modelHomes = true;
        static string Env(string name, string fallback) => Environment.GetEnvironmentVariable(name) is { Length: > 0 } v ? v : fallback;
        static bool Has(string dir)
        {
            try { return Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any(); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return true; } // unreadable: assume something is there, keep it
        }
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var models = Path.Combine(Root, "models");
        string cache = Env("XDG_CACHE_HOME", Path.Combine(home, ".cache")), data = Env("XDG_DATA_HOME", Path.Combine(home, ".local", "share"));
        // the variable, its value here, where the models sit with it set, where they sit without it (the library's default)
        static void SetEnv(string name, string value, string mine, string shared)
        {
            if (Environment.GetEnvironmentVariable(name) is { Length: > 0 } || !Has(mine) && Has(shared)) return;
            Environment.SetEnvironmentVariable(name, value);
        }
        if (Environment.GetEnvironmentVariable("HF_HUB_CACHE") is not { Length: > 0 }) // set by the user: it wins over HF_HOME
            SetEnv("HF_HOME", Path.Combine(models, "huggingface"), Path.Combine(models, "huggingface", "hub"), Path.Combine(cache, "huggingface", "hub"));
        SetEnv("EASYOCR_MODULE_PATH", Path.Combine(models, "easyocr"), Path.Combine(models, "easyocr", "model"), Path.Combine(home, ".EasyOCR", "model"));
        // the base's own text reader (ocr.py): its small script packs, not a part's
        SetEnv("VT_OCR_MODELS", Path.Combine(models, "rapidocr"), Path.Combine(models, "rapidocr"), Path.Combine(models, "rapidocr"));
        SetEnv("ARGOS_PACKAGES_DIR", Path.Combine(models, "argos-translate", "packages"), Path.Combine(models, "argos-translate", "packages"), Path.Combine(data, "argos-translate", "packages"));
        SetEnv("TORCH_HOME", Path.Combine(models, "torch"), Path.Combine(models, "torch", "hub"), Path.Combine(cache, "torch", "hub"));
        // Coqui adds "tts" itself: <Root>/models/tts
        SetEnv("TTS_HOME", models, Path.Combine(models, "tts"), Path.Combine(Env("XDG_DATA_HOME", Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData)), "tts"));
    }

    /// <summary>Only files in the app's own folders are deleted; a model in a shared cache goes to the delete-by-hand list (other programs may use it).</summary>
    bool Ours(string path) => LocalPath.Under(path, Root) || LocalPath.Under(path, DataDir);

    /// <summary>Where a part's models go (a file or a folder): removed with it, and swept when an update stops using one.</summary>
    string[] ModelsOf(string id)
    {
        UseAppModels();
        string Env(string name, string fallback) => Environment.GetEnvironmentVariable(name) is { Length: > 0 } v ? v : fallback;
        var home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        var hf = Env("HF_HUB_CACHE", Path.Combine(Env("HF_HOME", Path.Combine(home, ".cache", "huggingface")), "hub"));
        return id switch
        {
            "xtts" => [Path.Combine(Env("TTS_HOME", Env("XDG_DATA_HOME", Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData))), "tts", "tts_models--multilingual--multi-dataset--xtts_v2")],
            "ocr" => [Path.Combine(Env("EASYOCR_MODULE_PATH", Path.Combine(home, ".EasyOCR")), "model")],
            "manga" => [Path.Combine(hf, "models--kha-white--manga-ocr-base")],
            "separate" => [Path.Combine(hf, "models--adefossez--HTDemucs")],
            "lama" => [Path.Combine(Env("TORCH_HOME", Path.Combine(Env("XDG_CACHE_HOME", Path.Combine(home, ".cache")), "torch")), "hub", "checkpoints", "big-lama.pt")],
            "vieneu" => [Path.Combine(Root, "models", "vieneu")], // tts.py sets HF_HOME there: VieNeu-TTS-v3-Turbo and the MOSS audio codec
            "vieneu-rust" => [Path.Combine(Root, "models", "vieneu-rust")], // the release zip's own folder: exe, assets, runtime and the models/voices the exe downloads beside itself
            "youtube" => [DenoExe],
            _ => [],
        };
    }

    Owned OwnedOf(string id)
    {
        try
        {
            if (!System.IO.File.Exists(AddedFile(id))) return new([], []);
            var e = JsonDocument.Parse(System.IO.File.ReadAllText(AddedFile(id))).RootElement;
            // 1.x wrote the list of distributions alone
            return e.ValueKind == JsonValueKind.Array ? new(e.Deserialize<string[]>() ?? [], []) : e.Deserialize<Owned>(JsonSerializerOptions.Web) ?? new([], []);
        }
        catch (Exception e) when (e is IOException or JsonException) { return new([], []); } // the part's own packages are still known
    }

    string CleanupFile => Path.Combine(DataDir, "cleanup.json");

    Dictionary<string, Cleanup> Cleanups()
    {
        try { return SafeFile.Load<Dictionary<string, Cleanup>>(CleanupFile, JsonSerializerOptions.Web) ?? []; }
        catch (IOException) { return []; } // a damaged list was kept as .bad: start a new one
    }

    void SaveCleanups(Dictionary<string, Cleanup> all)
    {
        lock (Jobs)
        {
            Directory.CreateDirectory(DataDir);
            SafeFile.Write(CleanupFile, JsonSerializer.Serialize(all, JsonSerializerOptions.Web));
        }
    }

    static bool Exists(string path) => System.IO.File.Exists(path) || Directory.Exists(path);

    /// <summary>
    /// Files (or folders) at any depth, hidden ones too, without walking into a junction or folder link: its target is another place.
    /// The link itself is listed, so deleting it removes the link only.
    /// </summary>
    internal static IEnumerable<string> Inside(string dir, bool folders = false, bool skipUnreadable = false) =>
        new System.IO.Enumeration.FileSystemEnumerable<string>(dir, (ref System.IO.Enumeration.FileSystemEntry e) => e.ToFullPath(),
            new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = 0, IgnoreInaccessible = skipUnreadable })
        {
            ShouldIncludePredicate = (ref System.IO.Enumeration.FileSystemEntry e) => e.IsDirectory == folders,
            ShouldRecursePredicate = (ref System.IO.Enumeration.FileSystemEntry e) => (e.Attributes & FileAttributes.ReparsePoint) == 0,
        };

    static long SizeOf(string path)
    {
        try
        {
            if (System.IO.File.Exists(path)) return new FileInfo(path).Length;
            return Directory.Exists(path) ? Inside(path).Sum(f => new FileInfo(f).Length) : 0;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return 0; }
    }

    /// <summary>Deletes a file or a folder with everything in it; returns the full paths that could not go (locked, no permission).</summary>
    static List<string> Sweep(string path)
    {
        var left = new List<string>();
        void Drop(string f)
        {
            try { System.IO.File.SetAttributes(f, FileAttributes.Normal); System.IO.File.Delete(f); } // a read-only file is still ours
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { left.Add(f); }
        }
        if (System.IO.File.Exists(path)) Drop(path);
        else if (Directory.Exists(path))
        {
            // a folder it cannot list (no permission, gone meanwhile) must not stop the rest: what stays is recorded
            static List<string> Listed(string dir, bool folders)
            {
                var found = new List<string>();
                try { foreach (var x in Inside(dir, folders, skipUnreadable: true)) found.Add(x); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
                return found;
            }
            foreach (var f in Listed(path, false)) Drop(f);
            foreach (var d in Listed(path, true).Append(path).OrderByDescending(d => d.Length).ToList())
                try { Directory.Delete(d); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // not empty: it holds a leftover
            if (Directory.Exists(path) && left.Count == 0) left.Add(path); // something could not even be listed: the folder is the leftover
        }
        return left;
    }

    // RECORD rows (path, hash, size) read as text: Distribution.files takes ~15 s on torch; (None, []) when not installed
    const string Record = """
        import csv, importlib.metadata as m
        def record(name):
            try: d = m.distribution(name)
            except m.PackageNotFoundError: return None, []
            return d, [r for r in csv.reader((d.read_text("RECORD") or "").splitlines()) if r]

        """;

    // prints the files of the given distributions (RECORD), as full paths; only those inside this Python's folder, as pip itself does:
    // a RECORD row like ../../../Users/x/file is not ours to delete
    const string FilesOf = Record + """
        import json, sys
        from pathlib import Path
        home = Path(sys.prefix).resolve()
        out = []
        for name in sys.argv[1:]:
            d, rows = record(name)
            if d is None: continue
            # an egg-info install has no RECORD: Distribution.files reads its other list
            out += [str(p) for p in (Path(d.locate_file(f)).resolve() for f in [r[0] for r in rows] or d.files or []) if p.is_relative_to(home)]
        print(json.dumps(out))
        """;

    /// <summary>
    /// The owner's cleanup rule: pip uninstalls the distributions, the models are deleted, then whatever is still there is tried once more
    /// file by file and what cannot go is recorded with its full path for the page. Returns the MB freed.
    /// </summary>
    async Task<int> DropAsync(string id, string[] dists, IEnumerable<string> models)
    {
        string[] files = [];
        if (dists.Length > 0)
        {
            var list = NewPsi();
            foreach (var a in new[] { "-c", FilesOf }.Concat(dists)) list.ArgumentList.Add(a);
            var run = await Proc.RunAsync(list, TimeSpan.FromMinutes(2));
            if (run.Code != 0) throw new InvalidOperationException("Không kiểm tra được thành phần: " + run.Error.Trim()).With("COULD_NOT_CHECK_COMPONENT", run.Error.Trim());
            files = JsonSerializer.Deserialize<string[]>(run.Output) ?? [];
        }
        var shared = models.Where(m => !Ours(m)).ToList();
        string[] paths = [.. files.Concat(models.Except(shared)).Where(Exists).Distinct(StringComparer.OrdinalIgnoreCase)];
        var before = paths.Sum(SizeOf);
        if (dists.Length > 0)
        {
            var pip = NewPsi();
            foreach (var a in new[] { "-u", "-m", "pip", "uninstall", "--disable-pip-version-check", "-y" }.Concat(dists)) pip.ArgumentList.Add(a);
            await Proc.RunAsync(pip, TimeSpan.FromMinutes(10)); // a locked file makes pip undo it all: the sweep below then removes the rest
        }
        var left = paths.Where(Exists).SelectMany(Sweep).Concat(shared).ToList();
        // a package folder pip did not remove still holds its __pycache__, and an empty folder would still import as a namespace package
        foreach (var dir in files.Select(Path.GetDirectoryName).OfType<string>().Distinct(StringComparer.OrdinalIgnoreCase).Where(d => Directory.Exists(d) && !Directory.EnumerateFiles(d).Any()).OrderByDescending(d => d.Length))
        {
            left.AddRange(Sweep(Path.Combine(dir, "__pycache__")));
            try { Directory.Delete(dir); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
        }
        var freed = (int)((before - paths.Sum(SizeOf)) / 1_000_000);
        var all = Cleanups();
        all[id] = new(freed, [.. left.Union(all.GetValueOrDefault(id)?.Leftovers ?? []).Where(Exists).Distinct(StringComparer.OrdinalIgnoreCase)]);
        SaveCleanups(all);
        return freed;
    }

    /// <summary>"Try again" on the page: deletes what can go now from the to-delete-by-hand list.</summary>
    public Dictionary<string, Cleanup> RetryCleanup()
    {
        var all = Cleanups();
        foreach (var (id, c) in all.ToList()) all[id] = c with { Leftovers = [.. c.Leftovers.Where(Exists).SelectMany(p => Ours(p) ? Sweep(p) : [p]).Distinct(StringComparer.OrdinalIgnoreCase)] };
        SaveCleanups(all);
        return all;
    }

    /// <summary>The path when it is on the to-delete-by-hand list (only those may be shown in Explorer).</summary>
    public string? Leftover(string path) => Cleanups().Values.SelectMany(c => c.Leftovers).FirstOrDefault(p => string.Equals(p, path, StringComparison.OrdinalIgnoreCase));

    string XttsAgreed => Path.Combine(Root, "models", "xtts-license-agreed");

    string ChosenFile => Path.Combine(DataDir, "modules.json");

    /// <summary>Optional parts the user asked for; null until the first-run question was answered. They are offered again if an update drops them.
    /// A file another program holds (a sync tool, a backup, an antivirus) for longer than about a second is not "never answered": IOException
    /// FILE_USE_TRY_AGAIN_LATER, or the page would ask again and its answer be saved over the owner's choices. A damaged one (cut short, not a
    /// list) is kept as modules.json.bad before it reads as null: the question is asked again, and what was there is not lost to the answer.</summary>
    public string[]? Chosen
    {
        get
        {
            for (var left = 10; ; left--)
                try { return SafeFile.Load<string?[]>(ChosenFile)?.OfType<string>().ToArray(); }
                catch (IOException e) when (e.InnerException is JsonException) { return null; }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException)
                {
                    if (left == 0) throw new IOException("File đang được dùng, thử lại sau", e).With("FILE_USE_TRY_AGAIN_LATER");
                    Thread.Sleep(100);
                }
        }
    }

    /// <summary>For what goes on without the list (a listing, the end of a download or a removal): null also while the file is held.
    /// The list is then left as it is; ModulesAsync adds a part found on the machine at the next listing.</summary>
    string[]? ChosenIfFree { get { try { return Chosen; } catch (IOException) { return null; } } }

    /// <summary>null forgets every choice (and remembers that the question was answered).</summary>
    public void Choose(string? id)
    {
        lock (Jobs)
        {
            Directory.CreateDirectory(DataDir);
            var had = Chosen; // also to forget: a held file stops here, a damaged one is kept as .bad before the write
            string[] next = id is null ? [] : [.. (had ?? []).Append(id).Distinct()];
            SafeFile.Write(ChosenFile, JsonSerializer.Serialize(next));
        }
    }

    /// <summary>Choose at the end of a download: a modules.json held right then does not fail a part that is installed and checked
    /// (ModulesAsync adds it to the list at the next listing).</summary>
    void Remember(string id)
    {
        try { Choose(id); }
        catch (IOException e) { Console.Error.WriteLine("modules.json: " + e.Message); }
    }

    public async Task<List<Module>> ModulesAsync()
    {
        // the sizes: what each part's own download brought (module-id.json) beside its listed packages
        string[] pip = ["gpu", "lama", "xtts", "ocr", "manga", "separate", "vieneu", "torch"];
        var psi = NewPsi();
        foreach (var a in new[] { "-c", Probe, JsonSerializer.Serialize(new { ocr = OcrPackages, manga = MangaPackages, separate = SeparatePackages, vieneu = VieneuPackages, torch = TorchPackages }),
            JsonSerializer.Serialize(pip.ToDictionary(id => id, id => OwnedOf(id).Dists.Concat(id switch { "gpu" => GpuPackages,
                "lama" => ["simple-lama-inpainting"], "xtts" => ["coqui-tts"], "ocr" => OcrPackages, "manga" => MangaPackages, "separate" => SeparatePackages, "torch" => TorchPackages, _ => VieneuPackages }))) })
            psi.ArgumentList.Add(a);
        var run = await Proc.RunAsync(psi, TimeSpan.FromMinutes(2));
        if (run.Code != 0)
        {
            var detail = run.Error.Trim();
            throw new InvalidOperationException("Không kiểm tra được thành phần: " + detail).With("COULD_NOT_CHECK_COMPONENT", detail);
        }
        var found = JsonDocument.Parse(run.Output).RootElement;
        var nvidia = OperatingSystem.IsWindows() && System.IO.File.Exists(Path.Combine(Environment.SystemDirectory, "nvcuda.dll"));
        List<Module> all =
        [
            new("gpu", "Tăng tốc card NVIDIA", nvidia ? "Máy này có card NVIDIA. Tải khoảng 1,4 GB." : "Máy này không thấy card NVIDIA: tải về cũng không dùng được.",
                found.GetProperty("gpu").GetBoolean(), "", ["nvidia-cublas-cu12", "nvidia-cudnn-cu12==9.*"], GpuPackages,
                "NVIDIA_GPU_ACCELERATION", nvidia ? "MACHINE_HAS_NVIDIA_CARD_ABOUT_1" : "NO_NVIDIA_CARD_FOUND_MACHINE_DOWNLOADING") { Size = 1950 },
            new("lama", "Xoá chữ trong ảnh đẹp hơn (LaMa)", "Vẽ lại nền sau khi xoá chữ trong ảnh. Lần dùng đầu tải thêm model.",
                found.GetProperty("lama").GetBoolean(), "", ["--no-deps", "simple-lama-inpainting==0.1.2"], ["simple-lama-inpainting"],
                "CLEANER_TEXT_REMOVAL_IMAGES_LAMA", "REPAINTS_BACKGROUND_AFTER_REMOVING_TEXT_FROM") { Size = 200, Requires = ["torch"] },
            new("xtts", "Nhân bản giọng XTTS-v2", "Đọc bằng giọng mẫu 6–30 giây (không có tiếng Việt). Lần dùng đầu tải model khoảng 2 GB.",
                found.GetProperty("xtts").GetBoolean(), "Model XTTS-v2 theo giấy phép Coqui CPML: chỉ dùng phi thương mại (coqui.ai/cpml).", ["coqui-tts"], ["coqui-tts"],
                "XTTS_V2_VOICE_CLONING", "READS_VOICE_6_30_SECOND_SAMPLE", "XTTS_V2_MODEL_UNDER_COQUI_CPML") { Size = 2200, Requires = ["torch"] },
            // --no-deps with every pin: pip may not move a base library; easyocr's opencv-python-headless is the base's own cv2 (simple-lama asks for opencv-python, hence its --no-deps too)
            new("ocr", "Đọc chữ trong ảnh (EasyOCR)", "Chỉ cần cho chữ trong ảnh bằng tiếng Việt, Hindi, Thái, Ả Rập, hoặc khi bạn chọn EasyOCR; các ngôn ngữ khác đã đọc được sẵn. Tải khoảng 50 MB, lần dùng đầu thêm model khoảng 125 MB.",
                found.GetProperty("ocr").GetBoolean(), "", ["--no-deps", "easyocr==1.7.2", "imageio==2.38.2", "lazy-loader==0.6", "ninja==1.13.2",
                    "scikit-image==0.26.0", "tifffile==2026.12.12", "torchvision==0.29.2"],
                OcrPackages,
                "READ_TEXT_IN_IMAGES_EASYOCR", "COMICS_IMAGES_VIDEO_TEXT_SCREEN_ABOUT_50") { Size = 180, Requires = ["torch"] },
            new("manga", "Đọc chữ truyện tranh Nhật (manga-ocr)", "Đọc chữ tiếng Nhật trong truyện tranh tốt hơn EasyOCR. Tải khoảng 330 MB, lần dùng đầu thêm model khoảng 450 MB.",
                found.GetProperty("manga").GetBoolean(), "", ["--no-deps", "manga-ocr==0.1.16", "fire==0.7.1", "fugashi==1.5.2", "jaconv==0.5.0", "kernels==0.19.3",
                    "loguru==0.8.0", "pyperclip==1.11.0", "safetensors==0.8.0", "termcolor==3.4.0", "tomlkit==0.15.3", "transformers==5.27.1", "unidic-lite==1.0.8",
                    "win32-setctime==1.2.1; sys_platform == 'win32'",
                    "regex==2026.12.19", "typer==0.29.5", "rich==15.0.0", "shellingham==1.5.4", "markdown-it-py==4.4.0", "mdurl==0.1.2", "pygments==2.21.0"],
                MangaPackages,
                "READ_JAPANESE_MANGA_TEXT_MANGA_OCR", "READS_JAPANESE_COMIC_TEXT_BETTER_THAN") { Size = 780, Requires = ["torch"] }, // the text boxes come from the reader of the source language (RapidOCR for Japanese: ocr.py), manga-ocr only reads them
            new("separate", "Tách giọng khỏi nhạc nền (Demucs)", "Giữ nhạc nền khi lồng tiếng, tách giọng khi tạo giọng từ video. Tải khoảng 5 MB, lần dùng đầu thêm model khoảng 80 MB.",
                found.GetProperty("separate").GetBoolean(), "", ["--no-deps", "demucs==4.1.0", "einops==0.8.2", "julius==0.2.8", "lameenc==1.9.0", "safetensors==0.8.0", "sphn==0.2.1"],
                SeparatePackages,
                "SEPARATE_VOICE_FROM_MUSIC_DEMUCS", "KEEPS_BACKGROUND_MUSIC_WHEN_DUBBING_ABOUT") { Size = 90, Requires = ["torch"] },
            // VieNeu-TTS v3 Turbo on ONNX, no torch (.scratch/2.0/t3/REPORT.md); --no-deps keeps out gradio and librosa (its web demo) and never moves a base library
            new("vieneu", "Nhân bản giọng tiếng Việt (VieNeu-TTS)", "Đọc tiếng Việt bằng giọng mẫu vài giây. Tải khoảng 32 MB, lần dùng đầu thêm model khoảng 610 MB.",
                found.GetProperty("vieneu").GetBoolean(), "Mã và model theo giấy phép Apache-2.0. Chỉ nhân bản giọng của người đã đồng ý; không dùng để mạo danh hay lừa đảo.",
                ["--no-deps", "vieneu==3.9.0", "sea-g2p==0.13.0", "kaldi-native-fbank==1.24.0", "soxr==1.2.0", "soundfile==0.14.0", "cffi==2.1.1", "pycparser==3.12"],
                VieneuPackages,
                "VIENEU_VOICE_CLONING_VIETNAMESE_PART", "READS_VIETNAMESE_IN_SAMPLE_VOICE", "VIENEU_CODE_MODEL_APACHE_CLONE_CONSENT") { Size = 690 },
            // not a Python package: the VieNeu-TTS-Rust release zip checked into models/vieneu-rust — the same Vietnamese cloning as "vieneu", as one exe with no Python (vieneu_rust.py)
            new("vieneu-rust", VieneuRustName, "Đọc tiếng Việt và nhân bản giọng bằng engine Rust: một file chạy duy nhất, không cần Python. Tải khoảng 13 MB, lần dùng đầu thêm model khoảng 343 MB.",
                System.IO.File.Exists(VieneuRustExe), "Mã theo giấy phép Apache-2.0. Chỉ nhân bản giọng của người đã đồng ý; không dùng để mạo danh hay lừa đảo.", [], [],
                "VIENEU_RUST_VOICE_CLONING_PART", "VIENEU_RUST_ONE_EXE_NO_PYTHON", "VIENEU_RUST_CODE_APACHE_CLONE_CONSENT") { Size = 380 },
            // the CPU wheel, the version the 1.x base shipped; the gpu part is CTranslate2's cuBLAS/cuDNN, not a CUDA torch
            new("torch", "Thư viện PyTorch dùng chung", "Các phần đọc chữ trong ảnh, tách nhạc, LaMa và XTTS chạy trên nó; được tải cùng phần đầu tiên cần nó.",
                found.GetProperty("torch").GetBoolean(), "", ["--no-deps", "torch==2.16.0", "sympy==1.14.0", "mpmath==1.3.0", "networkx==3.7", "jinja2==3.1.6", "markupsafe==3.0.4"],
                TorchPackages,
                "SHARED_PYTORCH_LIBRARY", "PARTS_RUN_ON_PYTORCH_DOWNLOADED_WITH_FIRST") { Size = 700 },
            // not a Python package: one checked file in data/tools (Downloader.cs passes it to yt-dlp)
            new("youtube", YoutubeName, "YouTube cần trình chạy JavaScript Deno để đọc đủ các định dạng video. Tải khoảng 45 MB.",
                System.IO.File.Exists(DenoExe), "", [], [], "DOWNLOAD_YOUTUBE_VIDEOS_DENO", "YOUTUBE_NEEDS_DENO_JAVASCRIPT_RUNTIME") { Size = 100 },
        ];
        // a part whose own packages are there still cannot run without the parts it requires (a 1.x ocr after the base lost torch):
        // shown as missing, so downloading it brings what it lacks
        bool Usable(Module m) => m.Installed && m.Requires.All(r => Usable(all.First(x => x.Id == r)));
        all = [.. all.Select(m => Usable(m) ? m : m with { Installed = false })];
        var sizes = found.GetProperty("size");
        var cleanups = Cleanups();
        all = [.. all.Select(m => m with
        {
            Disk = (int)(((sizes.TryGetProperty(m.Id, out var b) ? b.GetInt64() : 0) + ModelsOf(m.Id).Sum(SizeOf)) / 1_000_000),
            UsedBy = UsedByFeatures.GetValueOrDefault(m.Id, []),
            Freed = cleanups.GetValueOrDefault(m.Id)?.Freed ?? 0,
            Packable = WithAllRequired(m, all).All(Packable),
            Leftovers = [.. (cleanups.GetValueOrDefault(m.Id)?.Leftovers ?? []).Where(Exists)], // deleted by hand: gone from the list
        })];
        if (cleanups.Any(c => c.Value.Leftovers.Any(p => !Exists(p))))
            SaveCleanups(cleanups.ToDictionary(c => c.Key, c => c.Value with { Leftovers = [.. c.Value.Leftovers.Where(Exists)] }));
        if (ChosenIfFree is { } chosen && all.Where(m => m.Installed).Select(m => m.Id).Except(chosen).Any()) // an update that replaces python-rt drops them: the first-run question then offers them again
            try { lock (Jobs) SafeFile.Write(ChosenFile, JsonSerializer.Serialize(chosen.Union(all.Where(m => m.Installed).Select(m => m.Id)))); }
            catch (IOException) { } // held now: the list of parts is still shown, the next listing adds them
        return UsesMachine ? [.. all.Select(x => x.Id == "youtube" ? x : x with { Removable = false })] : all;
    }

    public static I18nText MissingPart(string name) => I18n.Of("MISSING_PART", $"Thiếu phần “{name}”: tải ở Hệ thống → Máy & dữ liệu → Thành phần rồi chạy lại.");

    /// <summary>The refusal for a job when one of these parts is missing; null when all are there or the check itself failed (Python then says it).</summary>
    public async Task<I18nText?> MissingAsync(params string[] ids)
    {
        if (ids.Length == 0) return null;
        try
        {
            return (await ModulesAsync()).FirstOrDefault(m => ids.Contains(m.Id) && !m.Installed) is { } m ? MissingPart(m.Name) : null;
        }
        catch (Exception e) when (e is InvalidOperationException or TimeoutException or JsonException) { return null; }
    }

    /// <summary>Which downloadable parts a job with these options runs; the API refuses up front, every job checks again when it starts (flows, watch folder, portal).</summary>
    /// <summary>Whether reading text in pictures needs part "ocr" (EasyOCR). One rule, as ocr.py route(): "easyocr" always; "rapidocr" never;
    /// otherwise only the sources "auto" gives to EasyOCR. An unknown or auto-detected source is not asked for up front: the pipeline names the part itself.</summary>
    public static bool NeedsEasyOcr(string? src, string engine) => engine == "easyocr" || engine is not ("rapidocr" or "ai") && src is "vi" or "hi" or "th" or "ar";

    /// <summary>Whether a per-speaker choice list ("1=engine:voice,2=engine…") names this engine; whole tokens only, so "=vieneu" does not also match "=vieneu-rust".</summary>
    static bool RoleSays(string roles, string engine) =>
        roles.Split(',', StringSplitOptions.RemoveEmptyEntries).Any(r => r.Split(':')[0].Trim().EndsWith("=" + engine, StringComparison.Ordinal));

    public static string[] PartsOf(JobOptions o) => [.. new[] { o.Ocr && NeedsEasyOcr(o.Src, "auto") ? "ocr" : null, o.Dub && o.KeepBg ? "separate" : null,
        o.Dub && (o.Tts == "xtts" || RoleSays(o.SpeakerVoices, "xtts")) ? "xtts" : null, o.Dub && (o.Tts == "vieneu" || RoleSays(o.SpeakerVoices, "vieneu")) ? "vieneu" : null,
        o.Dub && (o.Tts == "vieneu-rust" || RoleSays(o.SpeakerVoices, "vieneu-rust")) ? "vieneu-rust" : null }.OfType<string>()];
    // re-rendering edits reads no text: only the cleaner can be missing then; "auto" falls back to OpenCV
    // manga-ocr is only loaded for a Japanese comic (comic.py translate_comic)
    public static string[] PartsOf(ComicOptions o) => [.. new[] { o.Edits is null && NeedsEasyOcr(o.Src, o.OcrEngine) ? "ocr" : null,
        o.Edits is null && o.OcrEngine == "manga-ocr" && o.Kind == "comic" && o.Src == "ja" ? "manga" : null, o.Clean == "lama" ? "lama" : null }.OfType<string>()];
    /// <summary>What an unattended video job (watch folder, flow, portal) must have when it starts: without Demucs, Python dubs without the background music.</summary>
    static string[] HardPartsOf(JobOptions o) => [.. PartsOf(o).Where(p => p != "separate")];
    public static string[] PartsOf(ScriptOptions o) => [.. new[] { o.Tts == "xtts" || RoleSays(o.Roles, "xtts") ? "xtts" : null, o.Tts == "vieneu" || RoleSays(o.Roles, "vieneu") ? "vieneu" : null,
        o.Tts == "vieneu-rust" || RoleSays(o.Roles, "vieneu-rust") ? "vieneu-rust" : null }.OfType<string>()];
    public static string[] PartsOf(VoiceTrainOptions o) => o.Isolate ? ["separate"] : [];

    /// <summary>Ends the job with the same sentence as the API's 409 before any Python starts.</summary>
    async Task Require(string[] ids)
    {
        if (await MissingAsync(ids) is { } missing) throw new Exception(missing.Text).With(missing);
    }

    // prints the given distributions that no other installed one requires: parts share some (torchvision, safetensors, transformers)
    const string Unneeded = """
        import re, sys, importlib.metadata as m
        try: from packaging.requirements import Requirement
        except ImportError: from pip._vendor.packaging.requirements import Requirement
        n = lambda s: re.sub(r"[-_.]+", "-", s or "").lower()
        drop = {n(a) for a in sys.argv[1:]}
        while True:
            needed = set()
            for d in m.distributions():
                if n(d.metadata["Name"]) in drop: continue
                for r in d.requires or []:
                    try: q = Requirement(r)
                    except Exception: continue
                    if not q.marker or q.marker.evaluate({"extra": ""}): needed.add(n(q.name))
            if not drop & needed: break
            drop -= needed
        print("\n".join(a for a in sys.argv[1:] if n(a) in drop))
        """;

    string AddedFile(string id) => Path.Combine(DataDir, "module-" + id + ".json");

    async Task<string[]> DistributionsAsync()
    {
        var psi = NewPsi();
        foreach (var a in new[] { "-c", "import importlib.metadata as m, json; print(json.dumps([d.metadata['Name'] for d in m.distributions()]))" }) psi.ArgumentList.Add(a);
        var run = await Proc.RunAsync(psi, TimeSpan.FromMinutes(2));
        return run.Code == 0 ? JsonSerializer.Deserialize<string[]>(run.Output) ?? [] : [];
    }

    /// <summary>Of these distributions, the ones no other installed distribution requires and no other installed part lists.</summary>
    async Task<string[]> UnneededAsync(string id, IEnumerable<string> names, List<Module> all)
    {
        var others = all.Where(m => m.Id != id && m.Installed).SelectMany(m => m.Packages.Concat(OwnedOf(m.Id).Dists)).ToHashSet(StringComparer.OrdinalIgnoreCase);
        // names that start with "-" would be read as options
        string[] ask = [.. names.Where(n => n.Length > 0 && char.IsLetterOrDigit(n[0]) && !others.Contains(n)).Distinct(StringComparer.OrdinalIgnoreCase)];
        if (ask.Length == 0) return [];
        var check = NewPsi();
        foreach (var a in new[] { "-c", Unneeded }.Concat(ask)) check.ArgumentList.Add(a);
        var run = await Proc.RunAsync(check, TimeSpan.FromMinutes(2));
        if (run.Code != 0) throw new InvalidOperationException("Không kiểm tra được thành phần: " + run.Error.Trim()).With("COULD_NOT_CHECK_COMPONENT", run.Error.Trim());
        return run.Output.Split('\n', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries);
    }

    public Job RemoveModule(string jid, Module module)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = "", Stem = "xoa-" + module.Id };
        job.SetStep("REMOVING_PART", "Đang gỡ…");
        Jobs[jid] = job;
        Background(job, async () =>
        {
            if (!await TakeInstallingAsync(job)) return; // a download started meanwhile must not pip into what this uninstalls
            try
            {
                var owned = OwnedOf(module.Id);
                // every package still needed by another part: nothing to uninstall, only the model goes
                var drop = await UnneededAsync(module.Id, module.Packages.Concat(owned.Dists), await ModulesAsync());
                await DropAsync(module.Id, drop, ModelsOf(module.Id).Concat(owned.Models));
                System.IO.File.Delete(AddedFile(module.Id));
                Forget(module.Id);
            }
            finally { Installing.Release(); }
            job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; Save(job);
        });
        return job;
    }

    /// <summary>A removed module is not offered again and not updated again.</summary>
    void Forget(string id)
    {
        lock (Jobs)
            try { if (ChosenIfFree is { } chosen) SafeFile.Write(ChosenFile, JsonSerializer.Serialize(chosen.Where(c => c != id))); }
            catch (IOException e) { Console.Error.WriteLine("modules.json: " + e.Message); } // held: the part is removed all the same, and offered once more at the next start
        var installed = Path.Combine(Root, "installed.json");
        if (id == "gpu" && System.IO.File.Exists(installed))
        {
            var json = System.Text.Json.Nodes.JsonNode.Parse(System.IO.File.ReadAllText(installed))!;
            json["modules"]?.AsObject().Remove("gpu"); // or the next update would download it again
            SafeFile.Write(installed, json.ToJsonString());
        }
    }

    public const string YoutubeName = "Tải video YouTube (Deno)";
    /// <summary>yt-dlp reads YouTube with a JavaScript runtime (github.com/yt-dlp/yt-dlp/wiki/EJS: deno 2.3+ recommended).</summary>
    public string DenoExe => Path.Combine(DataDir, "tools", "deno.exe");
    // the official release asset and its SHA-256 (the release's .sha256sum and GitHub's digest agree); config may point elsewhere for tests or a mirror
    string DenoUrl => cfg["VideoTranslator:Deno:Url"] ?? "https://github.com/denoland/deno/releases/download/v2.9.9/deno-x86_64-pc-windows-msvc.zip";
    string DenoSha256 => cfg["VideoTranslator:Deno:Sha256"] ?? "efdeb5d780faba02b4af2dddaaae6b360c188f97f0e43774df56e0240b7aeade";
    static readonly HttpClient Http = new() { Timeout = TimeSpan.FromMinutes(30) };

    async Task DenoAsync(Job job)
    {
        job.Status = "running"; job.SetStep("DOWNLOADING", "Đang tải…");
        var dir = Directory.CreateDirectory(Path.GetDirectoryName(DenoExe)!).FullName;
        string name = "deno.zip", exe = "deno.exe", zip = Path.Combine(dir, name + ".part");
        try
        {
            using (var reply = await Http.GetAsync(DenoUrl, HttpCompletionOption.ResponseHeadersRead, job.Cancel.Token))
            {
                reply.EnsureSuccessStatusCode();
                var size = reply.Content.Headers.ContentLength;
                await using var to = System.IO.File.Create(zip);
                await using var from = await reply.Content.ReadAsStreamAsync(job.Cancel.Token);
                var buffer = new byte[1 << 16];
                long got = 0;
                for (int n; (n = await from.ReadAsync(buffer, job.Cancel.Token)) > 0;)
                {
                    if ((got += n) > 200_000_000) throw new InvalidDataException("File lớn hơn dự kiến: " + name).With("FILE_IS_LARGER_THAN_EXPECTED", name);
                    await to.WriteAsync(buffer.AsMemory(0, n), job.Cancel.Token);
                    if (size > 0) job.Percent = (int)(got * 100 / size.Value);
                }
            }
            await using (var s = System.IO.File.OpenRead(zip))
                if (!Convert.ToHexString(await System.Security.Cryptography.SHA256.HashDataAsync(s, job.Cancel.Token)).Equals(DenoSha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Sai mã kiểm tra: " + name).With("CHECKSUM_MISMATCH", name);
            using (var archive = System.IO.Compression.ZipFile.OpenRead(zip))
            {
                var entry = archive.GetEntry(exe) ?? throw new InvalidDataException("Bản phát hành thiếu file " + exe).With("THE_RELEASE_IS_MISSING_FILE", exe);
                System.IO.Compression.ZipFileExtensions.ExtractToFile(entry, DenoExe + ".part", true);
            }
            System.IO.File.Move(DenoExe + ".part", DenoExe, true); // only a whole, checked file ever has the real name
        }
        finally
        {
            System.IO.File.Delete(zip);
            System.IO.File.Delete(DenoExe + ".part");
        }
    }

    public const string VieneuRustName = "Nhân bản giọng tiếng Việt (VieNeu Rust)";
    /// <summary>VieNeu-TTS-Rust v0.2.7: the exe of part "vieneu-rust"; the engine keeps its models and cloned voices in the same folder (vieneu_rust.py passes --home).</summary>
    public string VieneuRustExe => Path.Combine(Root, "models", "vieneu-rust", "vieneu.exe");
    // the official release asset and its SHA-256 (release v0.2.7's SHA256SUMS.txt and hashing the downloaded zip agree); config may point elsewhere for tests or a mirror
    string VieneuRustUrl => cfg["VideoTranslator:VieneuRust:Url"] ?? "https://github.com/vuisme/VieNeu-TTS-Rust/releases/download/v0.2.7/vieneu-windows-x86_64.zip";
    string VieneuRustSha256 => cfg["VideoTranslator:VieneuRust:Sha256"] ?? "a0e6c3179d08d92e97c4b44885c4313355757d45443dd9b4f1ba0ad4403b27e1";

    async Task VieneuRustAsync(Job job)
    {
        job.Status = "running"; job.SetStep("DOWNLOADING", "Đang tải…");
        var dir = Directory.CreateDirectory(Path.GetDirectoryName(VieneuRustExe)!).FullName;
        string name = "vieneu-windows-x86_64.zip", zip = Path.Combine(dir, name + ".part");
        var added = new List<string>(); // what this download wrote, in case the exe itself fails its check
        try
        {
            using (var reply = await Http.GetAsync(VieneuRustUrl, HttpCompletionOption.ResponseHeadersRead, job.Cancel.Token))
            {
                reply.EnsureSuccessStatusCode();
                var size = reply.Content.Headers.ContentLength;
                await using var to = System.IO.File.Create(zip);
                await using var from = await reply.Content.ReadAsStreamAsync(job.Cancel.Token);
                var buffer = new byte[1 << 16];
                long got = 0;
                for (int n; (n = await from.ReadAsync(buffer, job.Cancel.Token)) > 0;)
                {
                    if ((got += n) > 200_000_000) throw new InvalidDataException("File lớn hơn dự kiến: " + name).With("FILE_IS_LARGER_THAN_EXPECTED", name);
                    await to.WriteAsync(buffer.AsMemory(0, n), job.Cancel.Token);
                    if (size > 0) job.Percent = (int)(got * 100 / size.Value);
                }
            }
            await using (var s = System.IO.File.OpenRead(zip))
                if (!Convert.ToHexString(await System.Security.Cryptography.SHA256.HashDataAsync(s, job.Cancel.Token)).Equals(VieneuRustSha256, StringComparison.OrdinalIgnoreCase))
                    throw new InvalidDataException("Sai mã kiểm tra: " + name).With("CHECKSUM_MISMATCH", name);
            // two passes over the release: every path is checked to stay inside the part's folder before anything is written; writing never deletes,
            // so the models/ and voices/ the exe itself keeps under the folder survive an update to a newer release
            using (var archive = System.IO.Compression.ZipFile.OpenRead(zip))
            {
                foreach (var entry in archive.Entries.Where(e => e.Name.Length > 0)) // folder entries write nothing
                    if (!LocalPath.Under(Path.GetFullPath(Path.Combine(dir, entry.FullName)), dir))
                        throw new InvalidDataException("Bản phát hành có đường dẫn ra ngoài thư mục: " + entry.FullName).With("THE_RELEASE_HAS_A_PATH_OUTSIDE_THE_FOLDER", entry.FullName);
                foreach (var entry in archive.Entries.Where(e => e.Name.Length > 0))
                {
                    var dest = Path.GetFullPath(Path.Combine(dir, entry.FullName));
                    Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                    System.IO.Compression.ZipFileExtensions.ExtractToFile(entry, dest + ".part", true);
                    System.IO.File.Move(dest + ".part", dest, true); // only a whole file ever has the real name
                    added.Add(dest);
                }
            }
            if (!System.IO.File.Exists(VieneuRustExe)) throw new InvalidDataException("Bản phát hành thiếu file " + Path.GetFileName(VieneuRustExe)).With("THE_RELEASE_IS_MISSING_FILE", "vieneu.exe");
            // installed means the exe answers: a build that will not run stays a failed job, not a broken part in the list
            job.SetStep("CHECKING_DOWNLOADED_PART", "Đang kiểm tra phần vừa tải…");
            try
            {
                var probe = await Proc.RunAsync(new ProcessStartInfo(VieneuRustExe, "--version") { WorkingDirectory = dir }, TimeSpan.FromSeconds(30));
                if (probe.Code != 0) throw new InvalidOperationException("vieneu --version: exit " + probe.Code);
            }
            catch (Exception e) when (e is TimeoutException or System.ComponentModel.Win32Exception or InvalidOperationException or UnauthorizedAccessException)
            {
                foreach (var f in added) Sweep(f); // take back what this download wrote: the folder is as before, so a retry starts clean
                throw new InvalidOperationException($"Đã tải “{VieneuRustName}” nhưng chạy kiểm tra không được: đã dọn phần vừa tải, hãy thử tải lại.").With("PART_DOWNLOADED_BUT_DID_NOT_RUN", VieneuRustName);
            }
        }
        finally
        {
            try { System.IO.File.Delete(zip); } catch (IOException) { }
        }
    }

    /// <summary>The parts it requires that are missing (theirs first), then the part itself.</summary>
    public static List<Module> WithRequired(Module module, List<Module> all) =>
        [.. module.Requires.Select(r => all.First(m => m.Id == r)).Where(m => !m.Installed).SelectMany(m => WithRequired(m, all)).Append(module).DistinctBy(m => m.Id)];

    public Job StartModule(string jid, Module module, List<Module> all)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = "", Stem = "cai-" + module.Id };
        Jobs[jid] = job;
        Background(job, async () =>
        {
            foreach (var part in WithRequired(module, all))
                if (!await InstallAsync(job, part)) return;
            job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; Save(job);
        });
        return job;
    }

    // one pip at a time on the one site-packages (and one Deno or VieNeu-Rust download): two downloads of the same part, or of two parts that share
    // torch, would write the same files at once. Only this server installs parts; a second app instance only opens this one (Program.cs).
    static readonly SemaphoreSlim Installing = new(1, 1);

    /// <summary>wheels: a folder of checked wheel files (offline pack, OfflinePacks.cs); pip then never goes to the network.</summary>
    async Task<bool> InstallAsync(Job job, Module part, string? wheels = null)
    {
        var waited = !Installing.Wait(0);
        if (waited)
        {
            job.SetStep("WAITING", "Đang chờ");
            if (!await TakeInstallingAsync(job)) return false;
        }
        try
        {
            // the download it waited for may have brought this part already
            if (waited && (await ModulesAsync()).Any(m => m.Id == part.Id && m.Installed)) { job.Status = "running"; return true; }
            return await InstallNowAsync(job, part, wheels);
        }
        finally { Installing.Release(); }
    }

    /// <summary>False when the job is cancelled while it waits: it then ends as cancelled, not as an error with .NET's own text (Background).</summary>
    async Task<bool> TakeInstallingAsync(Job job)
    {
        try { await Installing.WaitAsync(job.Cancel.Token); return true; }
        catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.SetStep("CANCELLED", "Đã huỷ"); job.Status = "error"; Save(job); return false; }
    }

    async Task<bool> InstallNowAsync(Job job, Module part, string? wheels)
    {
        job.Status = "running"; // the part before it ended as done: the page must not stop waiting between two parts
        if (part.Id == "youtube")
        {
            await DenoAsync(job);
            Remember(part.Id);
            job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; Save(job);
            return true;
        }
        if (part.Id == "vieneu-rust")
        {
            await VieneuRustAsync(job);
            Remember(part.Id);
            job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; Save(job);
            return true;
        }
        var outDir = Path.Combine(DataDir, job.Id, "out");
        Directory.CreateDirectory(outDir);
        var psi = NewPsi();
        foreach (var a in new[] { "-u", "-m", "pip", "install", "--disable-pip-version-check", "--use-feature=truststore", "--no-warn-script-location" }.Concat(wheels is null ? [] : new[] { "--no-index", "--find-links", wheels }).Concat(part.Args)) psi.ArgumentList.Add(a);
        var before = await DistributionsAsync();
        await Exec(job, psi, outDir, null, keepOpen: true); // an error ends the job; a good run leaves it running until the checks below pass
        if (job.Status == "error") return false;
        // the owner's three steps; the job is reported done (and saved) only once they are over
        job.SetStep("CHECKING_DOWNLOADED_PART", "Đang kiểm tra phần vừa tải…");
        var now = await ModulesAsync();
        // (1) the new version must be usable before anything old goes
        if (now.FirstOrDefault(m => m.Id == part.Id) is not { Installed: true })
            throw new InvalidOperationException($"Đã tải “{part.Name}” nhưng kiểm tra chưa dùng được: chưa dọn gì, hãy tải lại.").With("PART_DOWNLOADED_BUT_NOT_USABLE", part.Name);
        Remember(part.Id);
        var added = (await DistributionsAsync()).Except(before, StringComparer.OrdinalIgnoreCase).ToArray();
        // (2) what the replaced version brought and nothing uses now: its packages and the models it no longer reads; (3) DropAsync lists what cannot go
        job.SetStep("CLEANING_UP_OLD_FILES", "Đang dọn phần cũ không còn dùng…");
        var owned = OwnedOf(part.Id);
        var stale = await UnneededAsync(part.Id, owned.Dists.Except(part.Packages, StringComparer.OrdinalIgnoreCase).Except(added, StringComparer.OrdinalIgnoreCase), now);
        await DropAsync(part.Id, stale, owned.Models.Except(ModelsOf(part.Id), StringComparer.OrdinalIgnoreCase));
        // what this download really added (its own dependencies too), so removing it frees all of that;
        // an empty "before" means the listing failed: recording everything would make removal take it all
        if (before.Any())
            SafeFile.Write(AddedFile(part.Id), JsonSerializer.Serialize(new Owned([.. owned.Dists.Union(added, StringComparer.OrdinalIgnoreCase).Except(stale, StringComparer.OrdinalIgnoreCase)], ModelsOf(part.Id)), JsonSerializerOptions.Web));
        if (part.Id == "xtts") // the user agreed in the UI; Coqui would otherwise ask in a console
        {
            Directory.CreateDirectory(Path.GetDirectoryName(XttsAgreed)!);
            System.IO.File.WriteAllText(XttsAgreed, DateTime.Now.ToString("s"));
        }
        return true; // the caller reports the job done once every part is
    }
}
