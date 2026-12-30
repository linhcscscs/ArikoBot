// Uninstall.exe (C# 5, built by tools/make-installer.ps1 with the compiler that ships with Windows).
//   Uninstall.exe [/S] [/PURGE]    /S = no questions, keeps the user's data unless /PURGE is given too.
// A running exe cannot delete itself, so it hands the work to a copy of itself in the temp folder (/DIR=...).
// Removes only what the installer created (install.manifest), never the whole folder blindly.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Windows.Forms;
using Microsoft.Win32;

static class Uninstall
{
    const string Key = @"Software\Microsoft\Windows\CurrentVersion\Uninstall\VideoTranslator";
    // created while the app runs: the user's own work, removed only on request
    static readonly string[] UserData = { "data", "exports", "voices", "models", "settings.user.json" };

    [STAThread]
    static int Main(string[] args)
    {
        // built without an app.config, .NET Framework keeps legacy paths: \\?\ (below) is refused, and Exists() just says false
        AppContext.SetSwitch("Switch.System.IO.UseLegacyPathHandling", false);
        AppContext.SetSwitch("Switch.System.IO.BlockLongPaths", false);
        bool silent = Has(args, "/S"), purge = Has(args, "/PURGE");
        var from = Array.Find(args, a => a.StartsWith("/DIR=", StringComparison.OrdinalIgnoreCase));
        var dir = (from != null ? from.Substring(5) : AppDomain.CurrentDomain.BaseDirectory).TrimEnd('\\');
        var manifest = Path.Combine(dir, "install.manifest");
        if (!File.Exists(manifest)) { Tell(silent, "Không thấy install.manifest: đây không phải thư mục cài Ariko Bot, không xoá gì."); return 1; }
        if (from == null && !silent)
        {
            if (Ask("Gỡ Ariko Bot khỏi " + dir + "?") != DialogResult.Yes) return 1;
            purge = Ask("Xoá luôn dữ liệu của bạn (video đã làm, giọng đã train, model đã tải, thiết lập)?\n\nChọn No để giữ lại.") == DialogResult.Yes;
        }
        if (from == null)
        {
            var copy = Path.Combine(Path.GetTempPath(), "VideoTranslator-uninstall-" + Guid.NewGuid().ToString("N") + ".exe");
            File.Copy(Process.GetCurrentProcess().MainModule.FileName, copy);
            Process.Start(new ProcessStartInfo(copy, "\"/DIR=" + dir + "\"" + (silent ? " /S" : "") + (purge ? " /PURGE" : ""))
            { UseShellExecute = false, WorkingDirectory = Path.GetTempPath() });
            return 0;
        }
        StopProcesses(dir); // also the program that started this copy

        var names = new List<string>(File.ReadAllLines(manifest));
        foreach (var name in names.ToArray()) names.Add(name + ".old"); // left by an update that could not delete them; before UserData: a "data.old" is the user's
        foreach (var name in names.ToArray()) // .old copies an update had to move aside while something held them
            if (Plain(name) && !name.EndsWith(".old")) foreach (var aside in Directory.GetFileSystemEntries(dir, name + ".old-*")) names.Add(Path.GetFileName(aside));
        names.Add("VideoTranslator.install.partial");
        // last, and only when all else is gone: with it the user can try again
        names.RemoveAll(n => n.Trim().Equals("Uninstall.exe", StringComparison.OrdinalIgnoreCase));
        if (purge) names.AddRange(UserData);
        var left = new List<string>();
        foreach (var name in names)
        {
            // plain names directly inside the install folder only: nothing can point outside it
            if (!Plain(name)) continue;
            var path = @"\\?\" + Path.Combine(Path.GetFullPath(dir), name); // \\?\: past 260 characters
            try
            {
                if (Directory.Exists(path)) { if ((File.GetAttributes(path) & FileAttributes.ReparsePoint) == 0) Writable(path); Directory.Delete(path, true); }
                else if (File.Exists(path)) { File.SetAttributes(path, FileAttributes.Normal); File.Delete(path); }
            }
            catch (Exception e) { left.Add(name + ": " + e.Message); }
        }
        if (left.Count == 0)
            try { File.Delete(Path.Combine(dir, "Uninstall.exe")); } catch (Exception e) { left.Add("Uninstall.exe: " + e.Message); }
        if (left.Count > 0) { Tell(silent, "Chưa gỡ xong, đóng ứng dụng rồi chạy lại:\n" + string.Join("\n", left.ToArray())); return 2; }

        foreach (var folder in new[] { Environment.SpecialFolder.DesktopDirectory, Environment.SpecialFolder.Programs })
            foreach (var link in new[] { "Ariko Bot.lnk", "Ariko Bot (Web).lnk", "Agent Workflow.lnk", "Agent Workflow (Web).lnk", "VideoTranslator.lnk", "VideoTranslator (Web).lnk" })
                DeleteShortcut(Path.Combine(Environment.GetFolderPath(folder), link), dir);
        using (var k = Registry.CurrentUser.OpenSubKey(Key))
            if (k != null && string.Equals(k.GetValue("InstallLocation") as string, dir, StringComparison.OrdinalIgnoreCase))
                Registry.CurrentUser.DeleteSubKeyTree(Key, false);
        if (purge) // settings and log of the desktop window
            try { Directory.Delete(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ApplicationData), "VideoTranslator"), true); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        File.Delete(manifest);

        // what is left is the user's: installing again here goes into this folder (Setup's KeptData), not into a new one beside it
        if (!purge && Directory.GetFileSystemEntries(dir).Length > 0)
            try { File.WriteAllText(Path.Combine(dir, "VideoTranslator.kept"), KeptText); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        // only when nothing of the user's is left in it; asked first: deleting a junction succeeds even when the folder behind it is full
        try { if (Directory.GetFileSystemEntries(dir).Length == 0) Directory.Delete(dir); } catch (IOException) { } catch (UnauthorizedAccessException) { }
        Tell(silent, purge ? "Đã gỡ Ariko Bot." : "Đã gỡ Ariko Bot. Dữ liệu của bạn còn ở " + dir);
        return 0;
    }

    const string KeptText = "Agent Workflow: the uninstaller kept the user's data here.\n"; // Setup's KeptData compares this exact text

    // plain names directly inside the install folder only: nothing can point outside it
    static bool Plain(string name) { return name.Trim().Length > 0 && name.IndexOfAny(new[] { '\\', '/', ':', '*', '?' }) < 0 && name.Trim('.').Length > 0; }

    // read-only files refuse deletion; links (junctions) are not entered: Directory.Delete removes them as links
    static void Writable(string dir)
    {
        foreach (var e in new DirectoryInfo(dir).GetFileSystemInfos())
        {
            if ((e.Attributes & FileAttributes.ReadOnly) != 0) e.Attributes &= ~FileAttributes.ReadOnly;
            if ((e.Attributes & (FileAttributes.Directory | FileAttributes.ReparsePoint)) == FileAttributes.Directory) Writable(e.FullName);
        }
    }

    static bool Has(string[] args, string flag) { return Array.Exists(args, a => a.Equals(flag, StringComparison.OrdinalIgnoreCase)); }
    static DialogResult Ask(string text) { return MessageBox.Show(text, "Gỡ Ariko Bot", MessageBoxButtons.YesNo, MessageBoxIcon.Question, MessageBoxDefaultButton.Button2); }
    static void Tell(bool silent, string text) { if (silent) Console.WriteLine(text); else MessageBox.Show(text, "Gỡ Ariko Bot"); }

    /// Stops the programs running from the install folder (web app, desktop window, bundled Python, ffmpeg).
    static void StopProcesses(string dir)
    {
        // the app's own programs only (as in Setup): the folder may hold other programs too.
        // The kernel reports the real path: through a junction or subst drive the folder as typed never matched
        var ours = new List<string>();
        foreach (var d in new[] { dir, FinalPath(dir) })
            foreach (var p in new[] { "VideoTranslator.exe", "Uninstall.exe", "voice.exe", "capture.exe", "ui-native.exe", @"desktop-app\", @"python-rt\", @".venv\", @"data\env\", @"data\tools\" })
                ours.Add(d.TrimEnd('\\') + "\\" + p);
        foreach (var p in Process.GetProcesses())
            try
            {
                var exe = ImagePath(p.Id) ?? "";
                if (p.Id != Process.GetCurrentProcess().Id && ours.Exists(o => exe.StartsWith(o, StringComparison.OrdinalIgnoreCase))) { p.Kill(); p.WaitForExit(10000); }
            }
            catch (Exception) { /* system process, or already gone */ }
    }

    // Process.MainModule takes about a second to fail on each process it may not open: with hundreds of processes the uninstall stood still
    static string ImagePath(int pid)
    {
        var h = OpenProcess(0x1000 /* PROCESS_QUERY_LIMITED_INFORMATION */, false, pid);
        if (h == IntPtr.Zero) return null;
        try { var name = new System.Text.StringBuilder(1024); int size = name.Capacity; return QueryFullProcessImageName(h, 0, name, ref size) ? name.ToString(0, size) : null; }
        finally { CloseHandle(h); }
    }
    /// The folder as the kernel names it (junctions, subst drives, 8.3 names resolved); the folder itself if it cannot be opened.
    static string FinalPath(string dir)
    {
        var h = CreateFile(dir, 0, 7 /* share all */, IntPtr.Zero, 3 /* OPEN_EXISTING */, 0x02000000 /* BACKUP_SEMANTICS: a folder */, IntPtr.Zero);
        if (h == new IntPtr(-1)) return dir;
        try
        {
            var name = new System.Text.StringBuilder(1024);
            int n = GetFinalPathNameByHandle(h, name, name.Capacity, 0);
            if (n <= 0 || n >= name.Capacity) return dir;
            var s = name.ToString();
            return s.StartsWith(@"\\?\UNC\") ? @"\\" + s.Substring(8) : s.StartsWith(@"\\?\") ? s.Substring(4) : s;
        }
        finally { CloseHandle(h); }
    }
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern IntPtr CreateFile(string name, int access, int share, IntPtr security, int mode, int flags, IntPtr template);
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern int GetFinalPathNameByHandle(IntPtr file, System.Text.StringBuilder name, int size, int flags);
    [System.Runtime.InteropServices.DllImport("kernel32", SetLastError = true)] static extern IntPtr OpenProcess(int access, bool inherit, int pid);
    [System.Runtime.InteropServices.DllImport("kernel32")] static extern bool CloseHandle(IntPtr handle);
    [System.Runtime.InteropServices.DllImport("kernel32", CharSet = System.Runtime.InteropServices.CharSet.Unicode, SetLastError = true)] static extern bool QueryFullProcessImageName(IntPtr process, int flags, System.Text.StringBuilder name, ref int size);

    // only a shortcut that points into this folder: another copy of the app keeps its own
    static void DeleteShortcut(string lnk, string dir)
    {
        if (!File.Exists(lnk)) return;
        dynamic shell = Activator.CreateInstance(Type.GetTypeFromProgID("WScript.Shell"));
        string target = shell.CreateShortcut(lnk).TargetPath;
        if (target.StartsWith(dir + "\\", StringComparison.OrdinalIgnoreCase)) File.Delete(lnk);
    }
}
