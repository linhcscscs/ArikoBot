using System.IO.Compression;

/*
 * Offline packs (docs/ke-hoach-2.0.md F3): a backup zip (BackupFiles, docs/backup-manifest.schema.json) whose items are
 * downloadable parts, id part/<part id>: the wheels of its pinned requirements plus the models it has on this machine.
 * Export runs pip wheel where there is a network; import checks every file, then runs the normal install with
 * pip install --no-index --find-links <checked wheels>, so it never goes to the network.
 */
public partial class JobRunner
{
    /// <summary>Only parts whose every requirement is pinned and installed without dependencies: the pack then holds all pip will ask for.</summary>
    public static bool Packable(Module m) => m.Args is ["--no-deps", .. var specs] && specs.Length > 0 && specs.All(s => s.Contains("=="));

    /// <summary>The pinned requirements a pack of this part is made for; a pack with others belongs to another version of the app.</summary>
    public static string[] SpecsOf(Module m) => m.Args[1..];

    /// <summary>The part and every part it runs on, theirs first, installed here or not: the other machine may have none of them.</summary>
    public static List<Module> WithAllRequired(Module module, List<Module> all) =>
        [.. module.Requires.Select(r => all.First(m => m.Id == r)).SelectMany(m => WithAllRequired(m, all)).Append(module).DistinctBy(m => m.Id)];

    static void DeleteQuietly(string dir)
    {
        try { if (Directory.Exists(dir)) Directory.Delete(dir, true); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // a temporary folder: the next job's folder is another one
    }

    /// <summary>Lock files and a Hugging Face cache's blobs/ (snapshots/ holds the same files) stay behind.</summary>
    static bool Skipped(string folder, string relative)
    {
        var parts = relative.Split('/');
        if (parts.Contains(".locks") || relative.EndsWith(".lock") || relative.EndsWith(".incomplete")) return true;
        var blobs = Array.IndexOf(parts, "blobs");
        return blobs >= 0 && Directory.Exists(Path.Combine([folder, .. parts[..blobs], "snapshots"]));
    }

    public Job StartPackExport(string jid, Module module, List<Module> all)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = "", Stem = "goi-" + module.Id };
        job.SetStep("DOWNLOADING", "Đang tải…");
        Jobs[jid] = job;
        Background(job, async () =>
        {
            var work = Path.Combine(DataDir, jid, "pack");
            try
            {
                var parts = new List<(string, string, string[], List<(string, string)>)>();
                var missing = new List<string>();
                foreach (var part in WithAllRequired(module, all))
                {
                    var dir = Directory.CreateDirectory(Path.Combine(work, part.Id)).FullName;
                    // the app's own Python fetches them: the same version and platform as the machine that imports the pack
                    var psi = NewPsi();
                    foreach (var a in new[] { "-u", "-m", "pip", "wheel", "--disable-pip-version-check", "--use-feature=truststore", "--wheel-dir", dir }.Concat(part.Args)) psi.ArgumentList.Add(a);
                    var run = await Proc.RunAsync(psi, job.Cancel.Token);
                    if (run.Code != 0) throw new InvalidOperationException($"Không tải được thư viện của phần này: {run.LastError}").With("COULD_NOT_FETCH_PART_LIBRARIES", run.LastError ?? "");
                    var files = Directory.EnumerateFiles(dir, "*.whl").Order(StringComparer.Ordinal).Select(f => ("wheels/" + Path.GetFileName(f), f)).ToList();
                    // models only as they are on this machine: a model never used here is not downloaded for the pack
                    var models = ModelsOf(part.Id);
                    for (var i = 0; i < models.Length; i++)
                    {
                        var found = new List<(string, string)>();
                        if (System.IO.File.Exists(models[i])) found.Add(($"models/{i}/f/{Path.GetFileName(models[i])}", models[i]));
                        else if (Directory.Exists(models[i]))
                            foreach (var f in Directory.EnumerateFiles(models[i], "*", SearchOption.AllDirectories).Order(StringComparer.Ordinal))
                                if (Path.GetRelativePath(models[i], f).Replace('\\', '/') is var rel && !Skipped(models[i], rel)) found.Add(($"models/{i}/d/{rel}", f));
                        found = [.. found.Where(f => BackupFiles.PartFileAllowed(f.Item1))];
                        if (found.Count == 0) missing.Add(models[i]);
                        files.AddRange(found);
                    }
                    parts.Add((part.Id, part.Name, SpecsOf(part), files));
                }
                job.SetStep("PACKING", "Đang đóng gói…");
                Directory.CreateDirectory(ExportRoot);
                var target = Path.Combine(ExportRoot, $"videotranslator-pack-{module.Id}-{DateTime.Now:yyyyMMdd-HHmmss}.zip");
                RememberPack(BackupFiles.WritePack(target, parts));
                job.Exported = [target];
                var absent = string.Join(", ", missing);
                if (missing.Count > 0) job.SetStep("PACK_EXPORTED_WITHOUT_MISSING_MODELS", $"Đã xuất gói, không kèm model chưa có trên máy này: {absent}", absent);
                else job.SetStep("DONE_2", "Hoàn tất");
                job.Status = "done"; Save(job);
            }
            finally { DeleteQuietly(work); }
        });
        return job;
    }

    // the manifest hashes of the packs this installation made, one a line; the data folder never travels with a pack, so a pack's author cannot add one
    string MadeList => Path.Combine(DataDir, "packs-made.txt");
    static readonly object MadeGate = new();
    void RememberPack(string hash) { lock (MadeGate) System.IO.File.AppendAllLines(MadeList, [hash]); }

    /// <summary>True for a pack this installation made (by its <see cref="BackupFiles.ManifestHash"/>): installed without asking. Any other pack holds
    /// programs from elsewhere and needs the user's explicit yes.</summary>
    // shortcut: trust is "made here" or "the user said yes", not a signed hash list of the release's wheels; upgrade in 2.0.1 (pip --require-hashes)
    public bool MadeHere(ZipArchive zip)
    {
        var hash = BackupFiles.ManifestHash(zip);
        lock (MadeGate) return System.IO.File.Exists(MadeList) && System.IO.File.ReadLines(MadeList).Contains(hash);
    }

    /// <summary>parts: the missing ones to install from the pack at path, theirs first (ModulesController.Unpack checked the manifest and the pins).
    /// checkedManifest: the <see cref="BackupFiles.ManifestHash"/> that was checked then: a file changed since is refused.</summary>
    public Job StartPackImport(string jid, string path, List<Module> parts, string checkedManifest)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = "", Stem = "nhap-goi-" + parts[^1].Id };
        job.SetStep("CHECKING_PACK", "Đang kiểm tra gói…");
        Jobs[jid] = job;
        Background(job, async () =>
        {
            var work = Path.Combine(DataDir, jid, "pack");
            try
            {
                // every file of every part is copied out and checked against the manifest before anything is installed;
                // the manifest is read again here: the file may have changed since the request was answered
                using (var zip = ZipFile.OpenRead(path))
                {
                    var manifest = BackupFiles.Read(zip);
                    // what the user said yes to (or this machine made) is that manifest, and the manifest holds every file's hash
                    if (BackupFiles.ManifestHash(zip) != checkedManifest)
                        throw new InvalidDataException("Gói đã thay đổi sau khi kiểm tra: chưa cài gì").With("PACK_CHANGED_AFTER_CHECK");
                    foreach (var part in parts)
                    {
                        var item = manifest.Items.FirstOrDefault(i => i.Id == "part/" + part.Id)
                            ?? throw new InvalidDataException($"Gói thiếu phần “{part.Name}” mà phần trong gói cần: chưa cài gì").With("PACK_LACKS_REQUIRED_PART", part.Name);
                        if (!(item.Specs ?? []).SequenceEqual(SpecsOf(part)))
                            throw new InvalidDataException($"Gói “{part.Name}” làm cho phiên bản khác của ứng dụng: chưa cài gì").With("PACK_MADE_FOR_ANOTHER_VERSION", part.Name);
                        var folder = Path.GetFullPath(Path.Combine(work, part.Id));
                        foreach (var f in item.Files)
                        {
                            var target = Path.GetFullPath(Path.Combine(folder, f.Path[$"files/part/{part.Id}/".Length..]));
                            if (!target.StartsWith(folder + Path.DirectorySeparatorChar)) throw new InvalidDataException("đường dẫn không được phép: " + f.Path).With("PATH_NOT_ALLOWED", f.Path);
                            BackupFiles.Extract(zip, f, target);
                        }
                    }
                }
                foreach (var part in parts)
                {
                    var wheels = Directory.CreateDirectory(Path.Combine(work, part.Id, "wheels")).FullName;
                    // models first: the usability check inside InstallAsync must find the part whole;
                    // what is there already stays, and what this copied goes again if the install fails
                    job.SetStep("COPYING_MODELS", "Đang chép model…");
                    var copied = CopyModels(Path.Combine(work, part.Id, "models"), ModelsOf(part.Id));
                    var ok = false;
                    try { ok = await InstallAsync(job, part, wheels); }
                    finally { if (!ok) foreach (var f in copied) System.IO.File.Delete(f); }
                    if (!ok) return;
                }
                job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done"; Save(job);
            }
            finally { DeleteQuietly(work); }
        });
        return job;
    }

    /// <summary>models/&lt;n&gt;/f/&lt;name&gt; becomes the n-th model file itself, models/&lt;n&gt;/d/&lt;path&gt; a file inside the n-th model folder.</summary>
    static List<string> CopyModels(string from, string[] models)
    {
        var copied = new List<string>();
        if (!Directory.Exists(from)) return copied;
        foreach (var file in Directory.EnumerateFiles(from, "*", SearchOption.AllDirectories))
        {
            if (Path.GetRelativePath(from, file).Split(Path.DirectorySeparatorChar) is not [var n, var kind, .. var rest] || !int.TryParse(n, out var i) || i >= models.Length || rest.Length == 0) continue;
            var root = Path.GetFullPath(models[i]);
            var target = kind == "f" ? root : Path.GetFullPath(Path.Combine([root, .. rest]));
            if (kind != "f" && !target.StartsWith(root + Path.DirectorySeparatorChar)) continue;
            if (System.IO.File.Exists(target)) continue;
            Directory.CreateDirectory(Path.GetDirectoryName(target)!);
            System.IO.File.Copy(file, target + ".part", true);
            System.IO.File.Move(target + ".part", target);
            copied.Add(target);
        }
        return copied;
    }
}
