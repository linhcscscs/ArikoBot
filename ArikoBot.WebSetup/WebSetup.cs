// ArikoBot web installer (window): downloads the latest public GitHub Release, checks every file (SHA-256), then runs ArikoBot-Setup.exe.
// Built with the compiler that ships with Windows (tools/make-web-setup.ps1), so it is tiny and needs nothing installed: keep to C# 5.
//   ArikoBot-WebSetup.exe [/S] [/GPU|/NOGPU] [/NODESKTOP] [/D=C:\target] [/EXPORT=D:\out] [/IMPORT=D:\in]
//   ArikoBot-Rust-Setup.exe (/define:RUST_EDITION): installs rust + native + capture, skips desktop.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.IO;
using System.Linq;
using System.Net;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;
using System.Web.Script.Serialization;
using System.Windows.Forms;

static class WebSetup
{
    const string Repo = "linhcscscs/ArikoBot";
#if RUST_EDITION
    const bool IsRustEdition = true;
#else
    const bool IsRustEdition = false;
#endif
    static string api = "https://api.github.com";

    static Action<long, long> report = delegate { };

    [STAThread]
    static int Main(string[] args)
    {
        ServicePointManager.SecurityProtocol |= SecurityProtocolType.Tls12;
        // for the tests only, and only towards this machine
        var test = Environment.GetEnvironmentVariable("VT_SETUP_API");
        if (test != null && test.StartsWith("http://127.0.0.1:")) api = test;

        if (!Has(args, "/S"))
        {
            Application.EnableVisualStyles();
            var form = new Window(args);
            Application.Run(form);
            return form.ExitCode;
        }
        try
        {
            var release = Latest();
            bool desktop = IsRustEdition ? Has(args, "/DESKTOP") : !Has(args, "/NODESKTOP");
            bool gpu = Has(args, "/GPU") && !Has(args, "/NOGPU");
            bool native = (IsRustEdition || Has(args, "/NATIVE")) && !Has(args, "/NONATIVE");
            bool capture = (IsRustEdition || Has(args, "/CAPTURE")) && !Has(args, "/NOCAPTURE");
            return Install(release, args, desktop, gpu, native, capture);
        }
        catch (Exception e) { Console.Error.WriteLine("Lỗi: " + e.Message); return 2; }
    }

    static List<Dictionary<string, object>> Assets(Dictionary<string, object> release, bool desktop, bool gpu, bool native, bool capture)
    {
        var tag = (string)release["tag_name"];
        var assets = ((System.Collections.IEnumerable)release["assets"]).Cast<Dictionary<string, object>>()
            // exact names only: a release can never make us write outside the download folder
            .Where(a => Regex.IsMatch((string)a["name"], @"^((ArikoBot|VideoTranslator)-Setup\.exe|release\.json|(?!(desktop|gpu|native|capture)\.)[a-z]{1,20}\.zip\.\d{3})$")
                || desktop && Regex.IsMatch((string)a["name"], @"^desktop\.zip\.\d{3}$")
                || gpu && Regex.IsMatch((string)a["name"], @"^gpu\.zip\.\d{3}$")
                || native && Regex.IsMatch((string)a["name"], @"^native\.zip\.\d{3}$")
                || capture && Regex.IsMatch((string)a["name"], @"^capture\.zip\.\d{3}$")).ToList();
        var setupName = SetupAsset(assets);
        if (!assets.Any(a => (string)a["name"] == setupName) || !assets.Any(a => ((string)a["name"]).StartsWith("runtime.zip")))
            throw new Exception("Bản phát hành " + tag + " không có đủ file cài đặt.");
        return assets;
    }

    static string SetupAsset(IEnumerable<Dictionary<string, object>> assets)
    {
        return assets.Any(a => (string)a["name"] == "ArikoBot-Setup.exe") ? "ArikoBot-Setup.exe" : "VideoTranslator-Setup.exe";
    }

    static long Size(IEnumerable<Dictionary<string, object>> assets) { return assets.Sum(a => Convert.ToInt64(a["size"])); }

    static int Install(Dictionary<string, object> release, string[] args, bool desktop, bool gpu, bool native, bool capture)
    {
        var assets = Assets(release, desktop, gpu, native, capture);
        var folder = Path.Combine(Path.GetTempPath(), "VideoTranslator-download", Regex.Replace((string)release["tag_name"], @"[^\w.\-]", "_"));
        Directory.CreateDirectory(folder);
        long total = Size(assets), done = 0;
        var files = new List<string>();
        foreach (var a in assets)
        {
            var name = (string)a["name"];
            var digest = a.ContainsKey("digest") ? a["digest"] as string : null;
            if (digest == null || !digest.StartsWith("sha256:")) throw new Exception("GitHub không cho mã kiểm tra của " + name + ", dừng lại.");
            var file = Path.Combine(folder, name);
            long size = Convert.ToInt64(a["size"]);
            // a file kept from an earlier, interrupted run is used again when it is intact
            if (!(File.Exists(file) && Sha256(file) == digest.Substring(7))) Download((string)a["url"], file, size, digest.Substring(7), done, total);
            done += size;
            report(done, total);
            files.Add(file);
        }

        // the choice made here is passed on, so files left from an earlier run are not installed against it
        var pass = args.ToList();
        if (IsRustEdition && !Has(args, "/RUST")) pass.Add("/RUST");
        if (!desktop && !Has(args, "/NODESKTOP")) pass.Add("/NODESKTOP");
        if (!gpu && !Has(args, "/NOGPU")) pass.Add("/NOGPU");
        if (gpu && !Has(args, "/GPU")) pass.Add("/GPU");
        if (native && !IsRustEdition && !Has(args, "/NATIVE")) pass.Add("/NATIVE");
        if (capture && !IsRustEdition && !Has(args, "/CAPTURE")) pass.Add("/CAPTURE");
        var start = new ProcessStartInfo(Path.Combine(folder, SetupAsset(assets)), string.Join(" ", pass.Select(Quote))) { UseShellExecute = false, WorkingDirectory = folder };
        using (var p = Process.Start(start))
        {
            p.WaitForExit();
            if (p.ExitCode != 0) { Console.Error.WriteLine("Bộ cài chưa hoàn tất (" + p.ExitCode + "). File đã tải được giữ ở " + folder); return p.ExitCode; }
        }
        // only the files downloaded here; anything else in the folder is left alone
        foreach (var f in files) try { File.Delete(f); } catch (IOException) { }
        try { Directory.Delete(folder); } catch (IOException) { }
        return 0;
    }

    static bool Has(string[] args, string flag) { return args.Any(a => a.Equals(flag, StringComparison.OrdinalIgnoreCase)); }

    static string Quote(string a)
    {
        int eq = a.IndexOf('=');
        return eq > 0 && a.Contains(" ") ? a.Substring(0, eq + 1) + "\"" + a.Substring(eq + 1).Trim('"').TrimEnd('\\') + "\"" : a;
    }

    static HttpWebRequest Request(string url, string accept)
    {
        var r = (HttpWebRequest)WebRequest.Create(url);
        r.UserAgent = "ArikoBot-WebSetup";
        r.Accept = accept;
        r.AllowAutoRedirect = false;
        return r;
    }

    static HttpWebResponse Get(string url, string accept)
    {
        for (int hop = 0; hop < 5; hop++)
        {
            var response = (HttpWebResponse)Request(url, accept).GetResponse();
            var status = (int)response.StatusCode;
            if (status < 300 || status >= 400) return response;
            url = new Uri(new Uri(url), response.Headers["Location"]).AbsoluteUri;
            response.Close();
        }
        throw new Exception("Chuyển hướng quá nhiều lần.");
    }

    static Dictionary<string, object> Latest()
    {
        try
        {
            using (var r = Get(api + "/repos/" + Repo + "/releases/latest", "application/vnd.github+json"))
            using (var s = new StreamReader(r.GetResponseStream(), Encoding.UTF8))
                return new JavaScriptSerializer().Deserialize<Dictionary<string, object>>(s.ReadToEnd());
        }
        catch (WebException e)
        {
            var res = e.Response as HttpWebResponse;
            if (res != null && ((int)res.StatusCode == 403 || (int)res.StatusCode == 429))
                throw new Exception("GitHub tạm giới hạn tốc độ tải từ địa chỉ IP này. Hãy thử lại sau vài phút hoặc tải trực tiếp từ trang Releases.");
            throw new Exception("Không kết nối được GitHub: " + e.Message);
        }
    }

    static void Download(string url, string file, long size, string sha, long done, long total)
    {
        var part = file + ".part";
        for (int attempt = 1; ; attempt++)
        {
            try
            {
                using (var r = Get(url, "application/octet-stream"))
                using (var from = r.GetResponseStream())
                using (var to = File.Create(part))
                {
                    var buffer = new byte[1 << 16];
                    long got = 0;
                    for (int n = from.Read(buffer, 0, buffer.Length); n > 0; n = from.Read(buffer, 0, buffer.Length))
                    {
                        to.Write(buffer, 0, n);
                        got += n;
                        if (got > size) throw new IOException("file lớn hơn dự kiến");
                        report(done + got, total);
                    }
                }
                if (Sha256(part) != sha) throw new IOException("sai mã kiểm tra");
                if (File.Exists(file)) File.Delete(file);
                File.Move(part, file);
                return;
            }
            catch (Exception e)
            {
                if (!(e is IOException || e is WebException)) throw;
                if (attempt >= 3) throw new Exception("Không tải được " + Path.GetFileName(file) + ": " + e.Message);
                System.Threading.Thread.Sleep(2000 * attempt);
            }
        }
    }

    static string Sha256(string file)
    {
        using (var h = SHA256.Create())
        using (var s = File.OpenRead(file))
            return BitConverter.ToString(h.ComputeHash(s)).Replace("-", "").ToLowerInvariant();
    }

    sealed class Window : Form
    {
        public int ExitCode = 1;
        readonly Label status = new Label { Left = 18, Top = 118, Width = 464, Height = 40, Text = "Đang hỏi bản mới nhất…" };
        readonly CheckBox desktop = new CheckBox { Left = 18, Top = 50, Width = 464, Enabled = false };
        readonly CheckBox gpu = new CheckBox { Left = 18, Top = 80, Width = 464, Enabled = false };
        readonly ProgressBar bar = new ProgressBar { Left = 18, Top = 162, Width = 464, Height = 18, Anchor = AnchorStyles.Top | AnchorStyles.Left | AnchorStyles.Right };
        readonly Button go = new Button { Left = 362, Top = 196, Width = 120, Height = 32, Text = "Tải và cài", Enabled = false, Anchor = AnchorStyles.Bottom | AnchorStyles.Right };
        Dictionary<string, object> release;

        public Window(string[] args)
        {
            Text = IsRustEdition ? "Tải và cài Ariko Bot (Rust Native)" : "Tải và cài Ariko Bot";
            Icon = System.Drawing.Icon.ExtractAssociatedIcon(Application.ExecutablePath);
            Font = new Font("Segoe UI", 9.5f);
            AutoScaleDimensions = new SizeF(96, 96);
            AutoScaleMode = AutoScaleMode.Dpi;
            ClientSize = new Size(500, 244);
            FormBorderStyle = FormBorderStyle.FixedDialog;
            MaximizeBox = false;
            StartPosition = FormStartPosition.CenterScreen;
            Controls.Add(new Label { Left = 18, Top = 18, Width = 464, Text = "Chọn thành phần cần tải (phần dịch chính luôn được tải):" });
            Controls.AddRange(new Control[] { desktop, gpu, status, bar, go });
            AcceptButton = go;

            int shown = -1;
            report = (done, total) =>
            {
                var pct = total == 0 ? 100 : (int)(done * 100 / total);
                if (pct == shown) return;
                shown = pct;
                BeginInvoke(new Action(() => { bar.Value = pct; status.Text = "Đang tải và kiểm tra… " + pct + "%  (" + done / 1048576 + " / " + total / 1048576 + " MB)"; }));
            };
            Shown += (o, e) => Background(() => Latest(), found =>
            {
                release = found;
                Func<string, long> size = prefix => Size(Assets(release, true, true, true, true).Where(a => ((string)a["name"]).StartsWith(prefix))) / 1048576;
                Option(desktop, "Cửa sổ riêng", size("desktop."), IsRustEdition ? Has(args, "/DESKTOP") : !Has(args, "/NODESKTOP"));
                Option(gpu, "Tăng tốc bằng card NVIDIA", size("gpu."), Has(args, "/GPU") && !Has(args, "/NOGPU"));
                status.Text = "Bản " + release["tag_name"] + ". Phần chính: " + (size("app.") + size("ui.") + size("runtime.") + size("rust.")) + " MB.";
                go.Enabled = true;
            });
            go.Click += (o, e) =>
            {
                go.Enabled = desktop.Enabled = gpu.Enabled = false;
                bool d = desktop.Checked, g = gpu.Checked;
                bool nat = (IsRustEdition || Has(args, "/NATIVE")) && !Has(args, "/NONATIVE");
                bool cap = (IsRustEdition || Has(args, "/CAPTURE")) && !Has(args, "/NOCAPTURE");
                Background(() => Install(release, args, d, g, nat, cap), code =>
                {
                    ExitCode = code;
                    if (code == 0) { Close(); return; }
                    status.Text = "Chưa cài xong. File đã tải được giữ lại: bấm lại để tiếp tục.";
                    go.Enabled = true;
                });
            };
        }

        static void Option(CheckBox box, string name, long mb, bool wanted)
        {
            box.Enabled = mb > 0;
            box.Checked = mb > 0 && wanted;
            box.Text = mb > 0 ? name + " (" + mb + " MB)" : name + " (bản này không có gói riêng)";
        }

        void Background<T>(Func<T> work, Action<T> then)
        {
            System.Threading.ThreadPool.QueueUserWorkItem(delegate
            {
                try
                {
                    var result = work();
                    BeginInvoke(new Action(() => then(result)));
                }
                catch (Exception e)
                {
                    BeginInvoke(new Action(() => { status.Text = e.Message; go.Enabled = release != null; MessageBox.Show(this, e.Message, Text, MessageBoxButtons.OK, MessageBoxIcon.Error); }));
                }
            });
        }
    }
}
