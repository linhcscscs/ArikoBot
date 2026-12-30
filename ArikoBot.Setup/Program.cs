using System.Security.Cryptography;
using System.Text;
using System.Diagnostics;
using System.IO.Compression;
using Microsoft.Win32;

// VideoTranslator installer (window): reassembles the *.zip.001, .002, ... next to this exe and extracts them.
//   app.zip.*, ui.zip.*, runtime.zip.*  the app (required)    desktop.zip.*  own window (optional)    gpu.zip.*  NVIDIA libraries (optional)    voice.zip.*  voice changer (optional)
//   /UPDATE /D=folder [/WAIT=pid] [/RELAUNCH=web|desktop]: started by the app itself; replaces only the modules found here.
//   ArikoBot-Setup.exe [/S] [/D=C:\target] [/EXPORT=D:\out] [/IMPORT=D:\in] [/NODESKTOP] [/NOVOICE] [/GPU] [/LANG=vi|en|zh]
//   The window asks for the language before anything else; it becomes the app's language.
//   /S = no window, no questions, do not launch.
//   Exit codes: 0 installed; 1 a folder given is not acceptable (nothing changed); 2 not installed, what is on disk is one whole version
//   (the old one put back, or nothing changed, or another Setup is running); 3 not installed and the old version could not be put back
//   whole: the message says what to rename or to run again.
static class Program
{
    [STAThread]
    static int Main(string[] args)
    {
        var o = Options.From(args);
        if (o.Silent && o.Preview is not null) return 1; // /PREVIEW is a window state: silent mode has nothing to paint and must never install for real by mistake
        if (!o.Silent)
        {
            ApplicationConfiguration.Initialize();
            // the exe folder can be read-only (an ISO, a share): the log goes to the temp folder, and the user still sees the failure
            var crash = Path.Combine(Path.GetTempPath(), "ariko-setup-crash.log");
            void LogCrash(Exception e) { try { File.AppendAllText(crash, e + "\n"); } catch (Exception) { } }
            Application.ThreadException += (_, e) => { LogCrash(e.Exception); MessageBox.Show(e.Exception.Message, "Lỗi cài đặt", MessageBoxButtons.OK, MessageBoxIcon.Error); }; // dev aid: a broken form otherwise dies behind a "Microsoft .NET" box
            SetupForm form;
            try { form = new SetupForm(o); }
            catch (Exception e) { LogCrash(e); MessageBox.Show(e.Message, "Lỗi cài đặt", MessageBoxButtons.OK, MessageBoxIcon.Error); throw; }
            Application.Run(form);
            return form.ExitCode;
        }
        // UTF-8, not the code page: Vietnamese messages would reach whoever reads them (a script, a test) as "?"
        using var err = new StreamWriter(Console.OpenStandardError(), new UTF8Encoding(false)) { AutoFlush = true };
        try { Installer.Run(o, _ => { }); return 0; }
        catch (ArgumentException e) { err.WriteLine(e.Message); return 1; }
        catch (Exception e) { err.WriteLine("Lỗi cài đặt: " + e.Message); return e is RolledBack { Restored: false } ? 3 : 2; }
    }
}

sealed class Options
{
    public bool Silent, Desktop, Gpu, Voice, Native, Capture, RustEdition, Update;
    public int Wait;
    public string Relaunch = "web";
    public string Target = "";
    public string? Export, Import, Language;
    public string? Preview, Shot;   // /PREVIEW=ready|extracting|done|error paints a state without touching disk; /SHOT=<png> saves a screenshot of the window
    public bool? Dark;               // /THEME=light|dark overrides the Windows choice, for screenshots

    public static string[] Parts(string name) => Directory.GetFiles(AppContext.BaseDirectory, name + ".*")
        .Where(f => char.IsDigit(f[^1])).OrderBy(f => f, StringComparer.Ordinal).ToArray(); // .001, .002: not a half-downloaded .part

    // /PREVIEW, /PREVIEW= and /PREVIEW=<state> all land on a floor (spec §4.1; V recheck: an empty = used to fall out of preview mode)
    static string? PreviewOf(Func<string, bool> has, Func<string, string?> arg)
        => arg("/PREVIEW=")?.ToLowerInvariant() is { Length: > 0 } v ? v : (has("/PREVIEW") || arg("/PREVIEW=") is not null) ? "ready" : null;

    /// <summary>Where an earlier install is, from its Windows uninstall entry.</summary>
    static string? Installed()
    {
        using var k = Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\VideoTranslator");
        return k?.GetValue("InstallLocation") is string d && File.Exists(Path.Combine(d, "VideoTranslator.exe")) ? d : null;
    }

    public static Options From(string[] args)
    {
        bool Has(string flag) => args.Any(a => a.Equals(flag, StringComparison.OrdinalIgnoreCase));
        string? Arg(string n) => args.FirstOrDefault(a => a.StartsWith(n, StringComparison.OrdinalIgnoreCase))?[n.Length..].Trim('"');
        var target = Arg("/D=") ?? Installed() ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Programs", "VideoTranslator");
        bool hadGpu; // reinstalling over an install that has it: unticked, the runtime swap would drop it silently
        try { hadGpu = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(Path.Combine(target, "installed.json")))?["modules"]?["gpu"] is not null; }
        catch (Exception) { hadGpu = false; } // no earlier install, or a damaged file
        var rustEdition = Has("/RUST") || string.Equals(Arg("/EDITION="), "rust", StringComparison.OrdinalIgnoreCase);
        return new Options
        {
            Silent = Has("/S"),
            RustEdition = rustEdition,
            Desktop = rustEdition ? Has("/DESKTOP") : !Has("/NODESKTOP"),
            Voice = !Has("/NOVOICE"),
            Native = (rustEdition || Has("/NATIVE") || Has("/UPDATE")) && !Has("/NONATIVE"),
            Capture = (rustEdition || Has("/CAPTURE") || Has("/UPDATE")) && !Has("/NOCAPTURE"),
            Gpu = (Has("/GPU") || Has("/UPDATE") || hadGpu) && !Has("/NOGPU"), // a first install is the basic one
            Target = target,
            Export = Arg("/EXPORT="), Import = Arg("/IMPORT="), Language = Arg("/LANG=")?.ToLowerInvariant() is "vi" or "en" or "zh" ? Arg("/LANG=")?.ToLowerInvariant() : null, // /LANG=EN from a script is the same language (review P2)
            Update = Has("/UPDATE"), Wait = int.TryParse(Arg("/WAIT="), out var pid) ? pid : 0, Relaunch = Arg("/RELAUNCH=") ?? "web",
            Preview = PreviewOf(Has, Arg), Shot = Arg("/SHOT="),   // spec §4.1: /PREVIEW, /PREVIEW= and /PREVIEW=<state> all show a floor (V review notes, recheck)
            Dark = Arg("/THEME=")?.ToLowerInvariant() switch { "dark" => true, "light" => false, _ => null },
        };
    }
}

/// <summary>What the installer is doing right now, for a footer bar that never jumps back to 0 between packages.</summary>
enum InstallPhase { Checking, Stopping, BackingUp, Extracting, Finalizing, Done }
readonly record struct InstallProgress(InstallPhase Phase, string Label, int Index, int Count, long BytesDone, long BytesTotal);

static class Installer
{
    /// <summary>Returns the installed folder. ArgumentException = a folder the user typed is not acceptable.</summary>
    public static (string Target, string Launch) Run(Options o, Action<InstallProgress> progress)
    {
        // two at once (a double click, the page and the Rust window) would each take the other's half-swapped files for a cut-off run
        using var only = new Mutex(false, @"Local\VideoTranslator-Setup");
        // not RolledBack: exit 2 all the same, but an update window must not reopen the old app while the other one swaps its files
        try { if (!only.WaitOne(0)) throw new IOException($"Một bộ cài Ariko Bot khác đang chạy. Chưa thay đổi gì; đợi nó xong rồi chạy lại {Environment.ProcessPath}."); }
        catch (AbandonedMutexException) { /* the one before was killed: ours now, and Recover finishes its work */ }
        try { return Swap(o, progress); }
        finally { only.ReleaseMutex(); }
    }

    static (string Target, string Launch) Swap(Options o, Action<InstallProgress> progress)
    {
        progress(new(InstallPhase.Checking, "", 0, 0, 0, 0));
        // Only absolute local folders are accepted: relative paths, UNC shares and ".." are refused.
        foreach (var d in new[] { o.Target, o.Export, o.Import })
            if (d is not null && (!Path.IsPathFullyQualified(d) || Path.GetFullPath(d).StartsWith(@"\\") || d.Split('\\', '/').Contains("..")))
                throw new ArgumentException("Đường dẫn không hợp lệ (cần đường dẫn đầy đủ trên máy này): " + d);
        var target = Path.GetFullPath(o.Target);
        // The app gets a folder of its own, so that uninstalling can never take the user's files with it.
        // (a cut-off update may have its exe renamed away; what Uninstall.exe keeps of the user's is installed into again, not beside)
        bool Foreign(string dir) => Directory.Exists(dir) && Directory.EnumerateFileSystemEntries(dir).Any() && !Ours(dir);
        // a drive root, even an empty one, is never the app's own folder (its uninstall entry and shortcuts would not match)
        if (Path.GetPathRoot(target) == target || Foreign(target)) target = Path.Combine(target, "VideoTranslator");
        // that subfolder can be the user's too (a folder of theirs with this name): its files would be renamed and deleted below
        if (Foreign(target)) throw new ArgumentException("Thư mục này đã có file không phải của Ariko Bot, hãy chọn thư mục khác: " + target);

        var sets = new[] { ("app", "Ứng dụng"), ("ui", "Giao diện"), ("runtime", "Python và thư viện"), ("rust", "Lõi Rust"), ("desktop", "Cửa sổ riêng"), ("gpu", "Thư viện card NVIDIA"), ("voice", "Đổi giọng"), ("capture", "Quay màn hình"), ("native", "Giao diện Rust") }
            .Select(m => (Name: m.Item1, Label: m.Item2, Parts: m.Item1 == "desktop" && !o.Desktop || m.Item1 == "gpu" && !o.Gpu || m.Item1 == "voice" && !o.Voice || m.Item1 == "capture" && !o.Capture || m.Item1 == "native" && !o.Native ? [] : Options.Parts(m.Item1 + ".zip"))).ToArray();
        if (!o.Update && sets.Take(3).Any(m => m.Parts.Length == 0))
            throw new FileNotFoundException("Thiếu file app.zip / ui.zip / runtime.zip cạnh file cài. Hãy giữ nguyên cả thư mục.");
        // the old folders stay on disk (as .old) until the new ones are in: room for all of the new files is needed first
        long need = 0; var topFiles = new List<string>();
        foreach (var (_, _, set) in sets.Where(m => m.Parts.Length > 0))
        {
            using var zip = new ZipArchive(new MultiStream(set), ZipArchiveMode.Read);
            need += zip.Entries.Sum(e => e.Length);
            topFiles.AddRange(zip.Entries.Where(e => e.FullName.IndexOfAny(['/', '\\']) < 0).Select(e => Path.Combine(target, e.FullName)));
        }
        long bytesTotal = need; // the honest denominator: what the packages really hold, before the slack below
        need += need / 10; // cluster slack of many small files
        // a running copy holds its files open, and deleting around them would leave the install half gone
        var cut = IsMarker(target);
        if (o.Update || cut || File.Exists(Path.Combine(target, "VideoTranslator.exe"))) { progress(new(InstallPhase.Stopping, "", 0, 0, 0, bytesTotal)); StopRunning(target, o.Wait); }
        progress(new(InstallPhase.BackingUp, "", 0, 0, 0, bytesTotal));
        // .old left by an earlier run: the good copies if it was cut off (power loss, killed), else stale; back first, then the room is measured
        try { Recover(target, topFiles); }
        catch (Exception e) when (e is not RolledBack)
        {
            throw new RolledBack((cut ? "Lần cập nhật trước bị ngắt giữa chừng và chưa trả lại được bản cũ" : "Chưa dọn được phần một lần cài trước để lại")
                + $": {e.Message}\n\nĐóng ứng dụng (và chương trình đang mở file trong {target}) rồi chạy lại {Environment.ProcessPath}.", false, e);
        }
        var free = FreeSpace(target);
        if (free < need) throw new RolledBack($"Không đủ chỗ trống trên ổ {Path.GetPathRoot(target)}: cần khoảng {need / 1e9:0.0} GB, còn {free / 1e9:0.0} GB. Chưa thay đổi gì; dọn bớt rồi chạy lại {Environment.ProcessPath}.", true, null);

        Directory.CreateDirectory(target);
        bool Replaces(string name) => sets.Any(m => m.Name == name && m.Parts.Length > 0);
        var site = Path.Combine(target, "python-rt", "Lib", "site-packages");
        var moved = new List<string>();
        HashSet<string>? before = null; // the top-level entries once the old files are aside: anything else at the top is this run's
        try
        {
            // old files of a replaced module go, so versions never mix (only folders that are wholly ours); renamed, not deleted, until the new ones are in
            var replaced = new List<string>();
            if (Replaces("app")) replaced.Add(Path.Combine(target, "python"));
            if (Replaces("ui")) replaced.Add(Path.Combine(target, "wwwroot"));
            if (Replaces("desktop")) replaced.Add(Path.Combine(target, "desktop-app"));
            if (Replaces("runtime")) replaced.Add(Path.Combine(target, "python-rt"));
            else if (Directory.Exists(site)) // packages inside python-rt that come in their own module
                foreach (var (module, glob) in new[] { ("app", "arikobot*"), ("app", "videotranslator*"), ("gpu", "nvidia*") })
                    if (Replaces(module)) replaced.AddRange(Directory.GetDirectories(site, glob).Where(d => !Path.GetFileName(d).Contains(".old"))); // nor one moved aside (.old-<ticks>)
            // still in use (the app could not be closed): fails here, before anything changed. A rename fails on an open file or a working folder
            // (read access: a read-only file can still be renamed, and a write open would refuse it)
            foreach (var f in topFiles.Where(File.Exists)) using (File.Open(f, FileMode.Open, FileAccess.Read, FileShare.None)) { }
            // the proof Recover asks for, before there is anything to recover (a first install writes its full list at the end)
            var list = Path.Combine(target, "install.manifest");
            // An install before 1.2 (no manifest, Uninstall.cmd beside the exe) also gets the names it already has of ours, or a failed update would leave
            // an uninstaller that removes only installed.json. Only there: in a new or kept-data folder these names are not there, or are not ours
            if (!Proven(target))
                File.WriteAllLines(list, (File.Exists(list) ? File.ReadAllLines(list) : []).Append("installed.json")
                    .Concat(File.Exists(Path.Combine(target, "Uninstall.cmd")) && File.Exists(Path.Combine(target, "VideoTranslator.exe"))
                        ? new[] { "VideoTranslator.exe", "python", "wwwroot", "python-rt", "desktop-app" }.Concat(topFiles.Select(f => Path.GetFileName(f)))
                            .Where(n => Path.Exists(Path.Combine(target, n)))
                        : []).Distinct(StringComparer.OrdinalIgnoreCase).ToArray());
            File.WriteAllText(Path.Combine(target, Marker), MarkerText); // until it goes, the .old copies are the version to keep
            var record = Path.Combine(target, "installed.json"); // rewritten at the end, not extracted
            if (File.Exists(record)) { File.Copy(record, record + ".old", true); moved.Add(record); }
            // the programs beside the folders too (VideoTranslator.exe, vtcore.dll, Uninstall.exe...): a failed update must leave no new server on the old interface
            foreach (var path in replaced.Where(Directory.Exists).Concat(topFiles.Where(File.Exists)).ToArray()) { Rename(path, path + ".old"); moved.Add(path); }
            before = new(Directory.GetFileSystemEntries(target), StringComparer.OrdinalIgnoreCase);

            var root = target.EndsWith(Path.DirectorySeparatorChar) ? target : target + Path.DirectorySeparatorChar;
            var names = new List<string>(); // top-level entries extracted
            long overallDone = 0; int lastPct = -1, which = -1;
            int chosen = sets.Count(m => m.Parts.Length > 0);
            foreach (var (_, label, set) in sets)
            {
                if (set.Length == 0) continue;
                which++;
                using var zip = new ZipArchive(new MultiStream(set), ZipArchiveMode.Read);
                foreach (var e in zip.Entries)
                {
                    var dest = Path.GetFullPath(Path.Combine(target, e.FullName));
                    if (!dest.StartsWith(root, StringComparison.OrdinalIgnoreCase)) throw new InvalidDataException("Đường dẫn không hợp lệ trong gói: " + e.FullName); // zip-slip guard
                    names.Add(e.FullName.Split('/', '\\')[0]);
                    if (e.FullName.EndsWith('/')) { Directory.CreateDirectory(dest); continue; }
                    Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
                    e.ExtractToFile(dest, overwrite: true);
                    overallDone += e.Length;
                    var pct = (int)(overallDone * 100 / Math.Max(bytesTotal, 1));
                    if (pct != lastPct) { lastPct = pct; progress(new(InstallPhase.Extracting, label, which, chosen, overallDone, bytesTotal)); }
                }
                progress(new(InstallPhase.Extracting, label, which, chosen, overallDone, bytesTotal)); // a finished package always shows, even inside the same percent
            }
            progress(new(InstallPhase.Finalizing, "", 0, 0, bytesTotal, bytesTotal));
            // what Uninstall.exe may remove: the top-level entries of this and earlier versions
            var manifest = Path.Combine(target, "install.manifest");
            File.WriteAllLines(manifest, (File.Exists(manifest) ? File.ReadAllLines(manifest) : [])
                .Concat(names).Append("installed.json").Distinct(StringComparer.OrdinalIgnoreCase).ToArray());
            File.Delete(Path.Combine(target, "Uninstall.cmd")); // versions up to 1.2.0: it removed the whole folder

            Record(target, sets.Where(m => m.Parts.Length > 0).Select(m => m.Name).ToArray());
            File.Delete(Path.Combine(target, Marker)); // from here on the new version is the one to keep
            File.Delete(Path.Combine(target, Kept)); // the kept data is an install again
        }
        catch (Exception e)
        {
            var stuck = new List<string>();
            foreach (var path in moved)
                try { Remove(path); Rename(path + ".old", path); }
                catch (Exception) { stuck.Add(path + ".old → " + Path.GetFileName(path)); }
            // files and folders the old version did not have
            if (before is not null)
                foreach (var entry in Directory.GetFileSystemEntries(target).Where(x => !before.Contains(x) && !moved.Contains(x, StringComparer.OrdinalIgnoreCase)))
                    try { Remove(entry); } catch (Exception) { /* the old version does not use it */ }
            // still there when something could not be put back: the next run finishes the job
            if (stuck.Count == 0) try { File.Delete(Path.Combine(target, Marker)); } catch (Exception) { /* the next run finds nothing to put back */ }
            throw new RolledBack((stuck.Count == 0 ? "Chưa cài được, bản cũ vẫn giữ nguyên. " : "Chưa cài được và chưa trả lại được bản cũ; đổi tên bằng tay: " + string.Join(", ", stuck) + ". ")
                + $"Đóng ứng dụng rồi chạy lại {Environment.ProcessPath}.\n\n{e.Message}", stuck.Count == 0, e);
        }
        foreach (var path in moved) try { Discard(path + ".old"); } catch (Exception) { /* still held: the next run removes it */ }

        if (o.Export is not null || o.Import is not null || o.Language is not null) // chosen at install; kept in a file the upgrade does not overwrite
        {
            var file = Path.Combine(target, "settings.user.json");
            var all = File.Exists(file) ? System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(file))!.AsObject() : [];
            if (all["VideoTranslator"] is not System.Text.Json.Nodes.JsonObject cfg) all["VideoTranslator"] = cfg = [];
            foreach (var (key, dir) in new[] { ("ExportRoot", o.Export), ("ImportRoot", o.Import) })
                if (dir is not null) cfg[key] = Directory.CreateDirectory(dir).FullName;
            if (o.Language is not null) cfg["Language"] = o.Language;
            File.WriteAllText(file + ".tmp", all.ToJsonString(new System.Text.Json.JsonSerializerOptions { WriteIndented = true }));
            File.Move(file + ".tmp", file, true);
        }

        var web = Path.Combine(target, "VideoTranslator.exe"); // server + the default browser
        var window = Path.Combine(target, "desktop-app", "VideoTranslator Desktop.exe");
        var nativeExe = Path.Combine(target, "ui-native.exe");
        var launch = (o.RustEdition || string.Equals(o.Relaunch, "native", StringComparison.OrdinalIgnoreCase)) && File.Exists(nativeExe)
            ? nativeExe
            : File.Exists(window) ? window : web;
        if (!o.Update) // an update keeps the shortcuts and the Windows uninstall entry it already has
        {
            foreach (var folder in new[] { Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.Programs })
            {
                // every name the app has shipped with: an upgrade under the new name must leave no dead icon behind
                // every name the app has shipped with, its own current names included: a reinstall that drops the desktop package must not leave last run's "Ariko Bot (Web).lnk" behind (review P2)
                foreach (var old in new[] { "VideoTranslator.lnk", "VideoTranslator (Web).lnk", "Agent Workflow.lnk", "Agent Workflow (Web).lnk", "Ariko Bot.lnk", "Ariko Bot (Web).lnk" }) File.Delete(Path.Combine(Environment.GetFolderPath(folder), old));
                Shortcut(Path.Combine(Environment.GetFolderPath(folder), "Ariko Bot.lnk"), launch);
                if (launch == window) Shortcut(Path.Combine(Environment.GetFolderPath(folder), "Ariko Bot (Web).lnk"), web);
            }
            using var k = Registry.CurrentUser.CreateSubKey(@"Software\Microsoft\Windows\CurrentVersion\Uninstall\VideoTranslator"); // the key name is a contract: Installed() and Uninstall.exe read it
            var uninstall = "\"" + Path.Combine(target, "Uninstall.exe") + "\"";
            k.SetValue("DisplayName", "Ariko Bot");
            k.SetValue("InstallLocation", target);
            k.SetValue("UninstallString", uninstall);
            k.SetValue("QuietUninstallString", uninstall + " /S");
            k.SetValue("DisplayIcon", web);
        }
        return (target, launch);
    }

    // names and texts no other program writes: a file a user or another program happens to name "install.partial" must never count
    const string Marker = "VideoTranslator.install.partial", MarkerText = "Agent Workflow Setup: files are being swapped; the .old copies are the version to keep.\n";
    const string Kept = "VideoTranslator.kept", KeptText = "Agent Workflow: the uninstaller kept the user's data here.\n"; // written by Uninstall.cs, same text
    static bool Says(string file, string text) { try { return File.Exists(file) && new FileInfo(file).Length < 1000 && File.ReadAllText(file) == text; } catch (IOException) { return false; } }
    static bool IsMarker(string dir) => Says(Path.Combine(dir, Marker), MarkerText);

    /// <summary>Proof this folder holds our install: install.manifest as Setup writes it (always with installed.json), or installed.json as Setup writes it.</summary>
    static bool Proven(string dir)
    {
        try
        {
            var manifest = Path.Combine(dir, "install.manifest");
            if (File.Exists(manifest) && File.ReadLines(manifest).Contains("installed.json")) return true;
            var record = Path.Combine(dir, "installed.json");
            return File.Exists(record) && System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(record))?["modules"] is System.Text.Json.Nodes.JsonObject;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException) { return false; }
    }

    /// <summary>A folder Setup may install into as it is: ours, or what our uninstaller left. Versions before 1.2 had no manifest, but Uninstall.cmd.</summary>
    static bool Ours(string dir) => Proven(dir) || KeptData(dir)
        || File.Exists(Path.Combine(dir, "VideoTranslator.exe")) && File.Exists(Path.Combine(dir, "Uninstall.cmd"));

    /// <summary>Deletes a file or folder; read-only files too. Junctions and other links inside are removed as links, never entered.</summary>
    static void Remove(string path)
    {
        if (Directory.Exists(path))
        {
            var top = new DirectoryInfo(path);
            if (!top.Attributes.HasFlag(FileAttributes.ReparsePoint))
                foreach (var e in top.EnumerateFileSystemInfos("*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint, IgnoreInaccessible = true }))
                    if (e.Attributes.HasFlag(FileAttributes.ReadOnly)) e.Attributes &= ~FileAttributes.ReadOnly;
            Directory.Delete(path, true); // .NET deletes a link inside the tree without following it
        }
        else if (File.Exists(path)) { File.SetAttributes(path, File.GetAttributes(path) & ~FileAttributes.ReadOnly); File.Delete(path); }
    }
    static void Rename(string from, string to) { if (Directory.Exists(from)) Directory.Move(from, to); else File.Move(from, to); }

    /// <summary>Deletes a stale .old; still held by some program: moved aside (Uninstall.exe removes those too), so the next swap has its name free.</summary>
    static void Discard(string path)
    {
        try { Remove(path); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { if (Path.Exists(path)) Rename(path, path + "-" + DateTime.UtcNow.Ticks); }
    }

    /// <summary>The .old copies an earlier run left: the version to keep if that run was cut off (marker there) or the real one is gone, else stale.</summary>
    static void Recover(string target, List<string> topFiles)
    {
        if (!Proven(target)) return; // never rename or delete in a folder that is not provably our install
        var marker = Path.Combine(target, Marker);
        var cut = IsMarker(target);
        void Settle(IEnumerable<string> paths)
        {
            foreach (var path in paths.Distinct(StringComparer.OrdinalIgnoreCase).Where(p => Path.Exists(p + ".old")).ToArray())
                if (cut || !Path.Exists(path)) { Remove(path); Rename(path + ".old", path); }
                else
                    try { Discard(path + ".old"); }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException) // the real one is there: the version on disk is whole
                    {
                        throw new RolledBack($"Chưa cài được: {path}.old (bản cũ còn lại từ lần cập nhật trước) đang bị một chương trình khác mở nên chưa xoá hay dời đi được. Bản đang cài vẫn giữ nguyên. Đóng chương trình đó (hoặc khởi động lại máy) rồi chạy lại {Environment.ProcessPath}.\n\n{e.Message}", true, e);
                    }
        }
        // what that run may have renamed: its packages may differ from these, so every name an install ever wrote too
        var manifest = Path.Combine(target, "install.manifest");
        var names = new[] { "python", "wwwroot", "desktop-app", "python-rt", "installed.json" }.Concat(topFiles.Select(f => Path.GetFileName(f)))
            .Concat(File.Exists(manifest) ? File.ReadAllLines(manifest) : []).OfType<string>()
            .Where(n => n.Trim('.', ' ').Length > 0 && n.IndexOfAny(['\\', '/', ':', '*', '?']) < 0).ToArray(); // plain names inside the folder only
        Settle(names.Select(n => Path.Combine(target, n)));
        var site = Path.Combine(target, "python-rt", "Lib", "site-packages"); // only now: python-rt itself may just have come back
        if (Directory.Exists(site)) Settle(new[] { "arikobot*.old", "videotranslator*.old", "nvidia*.old" }.SelectMany(g => Directory.GetDirectories(site, g)).Where(d => d.EndsWith(".old")).Select(d => d[..^4]));
        // copies moved aside earlier: gone once nothing holds them any more
        var asides = names.SelectMany(n => Directory.GetFileSystemEntries(target, n + ".old-*"));
        if (Directory.Exists(site)) asides = asides.Concat(Directory.GetDirectories(site, "*.old-*"));
        foreach (var aside in asides.ToArray())
            try { Remove(aside); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { /* still held: next time */ }
        if (cut) File.Delete(marker);
    }

    /// <summary>Free bytes where the folder really is: through a junction or mounted folder that is another drive than its letter says.</summary>
    internal static long FreeSpace(string dir)
    {
        while (!Directory.Exists(dir) && Path.GetDirectoryName(dir) is { } parent) dir = parent;
        return GetDiskFreeSpaceEx(dir.TrimEnd('\\') + "\\", out var free, out _, out _) ? free : new DriveInfo(Path.GetPathRoot(dir)!).AvailableFreeSpace;
    }
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern bool GetDiskFreeSpaceEx(string dir, out long free, out long total, out long all);

    /// <summary>Only what Uninstall.exe leaves when the user keeps the data: installing again must find it, not start empty in a subfolder.
    /// Its marker proves it; uninstallers before that marker left settings.user.json with our "VideoTranslator" section beside the data.</summary>
    public static bool KeptData(string target)
    {
        try
        {
            if (!Directory.Exists(target)) return false;
            var names = Directory.EnumerateFileSystemEntries(target).Select(e => Path.GetFileName(e).ToLowerInvariant()).ToArray();
            if (names.Any(n => n is not ("data" or "exports" or "voices" or "models" or "settings.user.json" or "videotranslator.kept"))) return false;
            if (Says(Path.Combine(target, Kept), KeptText)) return true;
            var settings = Path.Combine(target, "settings.user.json");
            return File.Exists(settings) && System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(settings))?["VideoTranslator"] is System.Text.Json.Nodes.JsonObject;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException or InvalidOperationException) { return false; }
    }

    /// <summary>Waits for the program that asked for the update, then closes whatever still runs from the folder.</summary>
    static void StopRunning(string target, int pid)
    {
        if (pid > 0) try { using var p = Process.GetProcessById(pid); p.WaitForExit(30000); } catch (ArgumentException) { /* already gone */ }
        foreach (var p in Running(target))
            try { p.Kill(); p.WaitForExit(10000); }
            catch (Exception) { /* gone, or not ours to close */ }
    }

    /// <summary>The processes started from the app's own files in this folder.</summary>
    public static List<Process> Running(string target)
    {
        // never everything under the folder: it may hold other programs too
        // the kernel reports the real path: through a junction, subst drive or 8.3 name the folder as typed never matched
        var dirs = new[] { Path.GetFullPath(target), FinalPath(Path.GetFullPath(target)) }.Distinct(StringComparer.OrdinalIgnoreCase);
        var ours = dirs.SelectMany(d => new[] { "VideoTranslator.exe", "voice.exe", "capture.exe", "ui-native.exe", @"desktop-app\", @"python-rt\", @"data\env\" }.Select(p => Path.Combine(d, p))).ToArray();
        return Process.GetProcesses().Where(p =>
        {
            try { return p.Id != Environment.ProcessId && ImagePath(p.Id) is { } exe && ours.Any(o => exe.StartsWith(o, StringComparison.OrdinalIgnoreCase)); }
            catch (Exception) { return false; } // a system process, or gone
        }).ToList();
    }

    // not Process.MainModule: it lists every module and, on a process it may not read, fails only after ~0.8 s; on a busy machine the update waited 30 s and more
    static string? ImagePath(int pid)
    {
        var h = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, false, pid);
        if (h == 0) return null;
        try { var name = new StringBuilder(1024); int size = name.Capacity; return QueryFullProcessImageName(h, 0, name, ref size) ? name.ToString(0, size) : null; }
        finally { CloseHandle(h); }
    }
    /// <summary>The folder as the kernel names it (junctions, subst drives and 8.3 names resolved); the folder itself if it cannot be opened.</summary>
    static string FinalPath(string dir)
    {
        using var h = CreateFile(dir, 0, 7 /* share all */, 0, 3 /* OPEN_EXISTING */, 0x02000000 /* BACKUP_SEMANTICS: a folder */, 0);
        if (h.IsInvalid) return dir;
        var name = new StringBuilder(1024);
        int n = GetFinalPathNameByHandle(h, name, name.Capacity, 0);
        if (n <= 0 || n >= name.Capacity) return dir;
        var s = name.ToString();
        return s.StartsWith(@"\\?\UNC\") ? @"\\" + s[8..] : s.StartsWith(@"\\?\") ? s[4..] : s;
    }
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern Microsoft.Win32.SafeHandles.SafeFileHandle CreateFile(string name, int access, int share, nint security, int mode, int flags, nint template);
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern int GetFinalPathNameByHandle(Microsoft.Win32.SafeHandles.SafeFileHandle file, StringBuilder name, int size, int flags);
    [System.Runtime.InteropServices.DllImport("kernel32", SetLastError = true)] static extern nint OpenProcess(int access, bool inherit, int pid);
    [System.Runtime.InteropServices.DllImport("kernel32")] static extern bool CloseHandle(nint handle);
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern bool QueryFullProcessImageName(nint process, int flags, StringBuilder name, ref int size);

    /// <summary>installed.json: the version and content hash of each module now on disk (what the updater compares).</summary>
    static void Record(string target, string[] extracted)
    {
        var source = Path.Combine(AppContext.BaseDirectory, "release.json");
        if (!File.Exists(source)) return;
        var release = System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(source))!;
        var file = Path.Combine(target, "installed.json");
        var modules = (File.Exists(file) ? System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(file))!["modules"]?.DeepClone() : null)?.AsObject() ?? [];
        if (extracted.Contains("runtime") && !extracted.Contains("gpu")) modules.Remove("gpu"); // they lived inside python-rt
        foreach (var name in extracted) modules[name] = (string)release["modules"]![name]!["hash"]!;
        File.WriteAllText(file + ".tmp", new System.Text.Json.Nodes.JsonObject { ["version"] = (string)release["version"]!, ["modules"] = modules }.ToJsonString());
        File.Move(file + ".tmp", file, true);
    }

    static void Shortcut(string lnk, string exe)
    {
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell")!)!;
        var s = shell.CreateShortcut(lnk);
        s.TargetPath = exe;
        // the desktop window's exe carries Electron's picture: take ours from the server beside its folder
        var ours = Path.Combine(Path.GetDirectoryName(exe)!, "..", "VideoTranslator.exe");
        if (File.Exists(ours)) s.IconLocation = Path.GetFullPath(ours) + ",0";
        s.WorkingDirectory = Path.GetDirectoryName(exe);
        s.Save();
    }
}

static class Texts
{
    static readonly Dictionary<string, (string En, string Zh)> All = new()
    {
        ["Cài đặt Ariko Bot"] = ("Ariko Bot Setup", "安装 Ariko Bot"),
        ["Đang cập nhật Ariko Bot"] = ("Updating Ariko Bot", "正在更新 Ariko Bot"),
        ["Giữ nguyên dữ liệu và thiết lập của bạn"] = ("Your data and settings are kept", "数据与设置将保留"),
        ["Dịch video, truyện tranh và tự động hoá ngay trên máy"] = ("Local video & comic translation and automation", "本地视频与漫画翻译及自动化"),
        ["Thư mục lưu trữ"] = ("Folders", "存储目录"),
        ["Thư mục nhập nguồn"] = ("Input folder", "导入目录"),
        ["Nơi mở sẵn khi chọn video hoặc ảnh cần dịch"] = ("Where the videos and comics you pick are read from", "选择待翻译视频/漫画时的默认目录"),
        ["Đã thấy bản cài cũ ở đây — dữ liệu và thiết lập sẽ được giữ nguyên."] = ("Existing installation found — your data and settings will be kept.", "已检测到旧版本 — 数据和设置将保留。"),
        ["Thành phần cài đặt"] = ("Components", "安装组件"),
        ["Phần dịch chính chạy trên máy luôn được cài sẵn."] = ("The core local translator is always installed.", "本地翻译主体始终安装。"),
        ["Chạy như ứng dụng độc lập, không cần mở trình duyệt."] = ("Runs as its own program, no browser needed.", "独立程序运行，无需浏览器。"),
        ["Nhận dạng giọng nói nhanh hơn nhiều. Chỉ cần khi máy có NVIDIA GPU."] = ("Much faster speech recognition. Only needed with an NVIDIA GPU.", "语音识别快得多，仅 NVIDIA 显卡需要。"),
        ["Biến đổi giọng nói theo thời gian thực."] = ("Live voice conversion.", "实时变声。"),
        ["Chưa có gói trong thư mục cài (có thể tải sau trong ứng dụng)"] = ("This package is not next to the installer (you can add it later in the app)", "该安装包不在安装目录（可稍后在应用内添加）"),
        ["Mở Ariko Bot sau khi cài"] = ("Open Ariko Bot after installing", "安装后打开 Ariko Bot"),
        ["Tuỳ chọn cập nhật (GitHub token chỉ đọc)"] = ("Update options (read-only GitHub token)", "更新选项（只读 GitHub 令牌）"),
        ["Cập nhật"] = ("Update", "更新"),
        ["Tăng tốc card NVIDIA"] = ("NVIDIA graphics acceleration", "使用 NVIDIA 显卡加速"),
        ["Huỷ"] = ("Cancel", "取消"),
        ["Sẵn sàng."] = ("Ready.", "准备就绪。"),
        ["Đang kiểm tra gói cài đặt và dung lượng trống…"] = ("Checking the packages and free space…", "正在检查安装包与剩余空间…"),
        ["Đang đóng Ariko Bot đang chạy…"] = ("Closing the running Ariko Bot…", "正在关闭运行中的 Ariko Bot…"),
        ["Đang sao lưu tạm bản cũ để đảm bảo an toàn…"] = ("Setting the old version aside for safety…", "正在安全备份旧版本…"),
        ["Đang ghi cấu hình và tạo lối tắt…"] = ("Writing settings and creating shortcuts…", "正在写入配置并创建快捷方式…"),
        ["Đang cập nhật: "] = ("Updating: ", "正在更新："),
        ["còn ~{0} giây"] = ("about {0} sec left", "剩余约 {0} 秒"),
        ["còn ~{0} phút"] = ("about {0} min left", "剩余约 {0} 分钟"),
        ["đang ước tính…"] = ("estimating…", "正在估算…"),
        ["Cần khoảng ~{0} GB · {1} còn {2} GB"] = ("Needs about {0} GB · {1} has {2} GB free", "约需 {0} GB · {1} 剩余 {2} GB"),
        ["Phiên bản"] = ("Version", "版本"),
        ["Giao diện Rust (thử nghiệm)"] = ("Rust interface (experimental)", "Rust 界面（试验）"),
        ["Cài đặt"] = ("Install", "安装"),
        ["Ứng dụng đang chạy và sẽ bị đóng để cài. Việc đang xử lý dở sẽ mất. Tiếp tục?"] = ("The app is running and will be closed to install. Unfinished jobs will be lost. Continue?", "应用正在运行，安装前会被关闭，未完成的任务将丢失。是否继续？"),
        ["Chọn…"] = ("Browse…", "选择…"),
        ["Thư mục cài đặt"] = ("Install folder", "安装目录"),
        ["Thư mục xuất kết quả"] = ("Output folder", "导出目录"),
        ["Thư mục nhập (nơi để video/ảnh cần dịch)"] = ("Input folder (videos and comics to translate)", "导入目录（待翻译的视频/漫画）"),
        ["GitHub token để cập nhật (đã lưu; nhập để thay)"] = ("GitHub token for updates (saved; type to replace)", "用于更新的 GitHub 令牌（已保存；输入可替换）"),
        ["GitHub token chỉ đọc để cập nhật (có thể để trống)"] = ("Read-only GitHub token for updates (may be left empty)", "用于更新的只读 GitHub 令牌（可留空）"),
        ["Thành phần (phần dịch chính luôn được cài)"] = ("Components (the translator itself is always installed)", "组件（翻译主体始终安装）"),
        ["Cửa sổ riêng (chạy như phần mềm, không cần trình duyệt)"] = ("Own window (runs like a program, no browser needed)", "独立窗口（像软件一样运行，无需浏览器）"),
        ["Cửa sổ riêng (chạy như phần mềm, không cần trình duyệt) (chưa tải gói này)"] = ("Own window (package not downloaded)", "独立窗口（未下载该包）"),
        ["Tăng tốc bằng card NVIDIA"] = ("NVIDIA graphics acceleration", "使用 NVIDIA 显卡加速"),
        ["Tăng tốc bằng card NVIDIA (chưa tải gói này)"] = ("NVIDIA graphics acceleration (package not downloaded)", "NVIDIA 显卡加速（未下载该包）"),
        ["Mở ứng dụng sau khi cài"] = ("Open the app after installing", "安装后打开应用"),
        ["Đang giải nén"] = ("Extracting", "正在解压"),
        ["Ứng dụng"] = ("Application", "应用程序"),
        ["Giao diện"] = ("Interface", "界面"),
        ["Python và thư viện"] = ("Python and libraries", "Python 和依赖库"),
        ["Cửa sổ riêng"] = ("Own window", "独立窗口"),
        ["Đổi giọng"] = ("Voice changer", "变声器"),
        ["Đổi giọng trực tiếp"] = ("Real-time voice changer", "实时变声器"),
        ["Đổi giọng trực tiếp (chưa tải gói này)"] = ("Voice changer (package not downloaded)", "变声器（未下载该包）"),
        ["Thư viện card NVIDIA"] = ("NVIDIA libraries", "NVIDIA 库"),
        ["Đã cài xong vào"] = ("Installed into", "已安装到"),
        ["Đóng"] = ("Close", "关闭"),
        ["Chưa cài được."] = ("Not installed.", "安装未完成。"),
        ["Lỗi cài đặt"] = ("Installation error", "安装错误"),
    };
    public static bool TryGetValue(string key, out (string En, string Zh) value) => All.TryGetValue(key, out value);
}

/// <summary>An install that failed after it started changing files; Restored = every replaced folder is back as it was.</summary>
sealed class RolledBack(string message, bool restored, Exception? inner) : IOException(message, inner)
{
    public bool Restored => restored;
}

/// <summary>Read-only seekable stream over several files in order (a split zip).</summary>
sealed class MultiStream : Stream
{
    readonly FileStream[] fs; readonly long[] start; long pos;
    public MultiStream(string[] files)
    {
        fs = files.Select(f => new FileStream(f, FileMode.Open, FileAccess.Read, FileShare.Read, 1 << 16)).ToArray();
        start = new long[fs.Length + 1];
        for (int i = 0; i < fs.Length; i++) start[i + 1] = start[i] + fs[i].Length;
    }
    public override bool CanRead => true; public override bool CanSeek => true; public override bool CanWrite => false;
    public override long Length => start[^1];
    public override long Position { get => pos; set => pos = value; }
    public override int Read(byte[] buf, int off, int count)
    {
        int read = 0;
        while (count > 0 && pos < Length)
        {
            int i = Array.FindLastIndex(start, fs.Length - 1, fs.Length, s => s <= pos);
            fs[i].Position = pos - start[i];
            int n = fs[i].Read(buf, off, (int)Math.Min(count, start[i + 1] - pos));
            if (n <= 0) break;
            pos += n; off += n; count -= n; read += n;
        }
        return read;
    }
    public override long Seek(long o, SeekOrigin origin) => pos = origin switch { SeekOrigin.Begin => o, SeekOrigin.Current => pos + o, _ => Length + o };
    public override void Flush() { }
    public override void SetLength(long v) => throw new NotSupportedException();
    public override void Write(byte[] b, int o, int c) => throw new NotSupportedException();
    protected override void Dispose(bool d) { if (d) foreach (var f in fs) f.Dispose(); base.Dispose(d); }
}
