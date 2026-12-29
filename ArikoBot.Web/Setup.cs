using System.Diagnostics;
using System.Security.Cryptography;
using System.Text;

/// <summary>
/// First run of the packaged app: builds a private Python environment (.venv beside the exe) from python/requirements.txt
/// and the bundled arikobot wheel. Re-runs only when the bundled files change. Dev checkouts skip it.
/// </summary>
public class SetupService(JobRunner runner, ILogger<SetupService> log) : BackgroundService
{
    public string State { get; private set; } = "installing"; // installing | ready | error
    public I18nText MessageInfo { get; private set; } = I18n.Of("PREPARING_ENVIRONMENT_FIRST_TIME", "Đang chuẩn bị môi trường lần đầu…");
    public string Message => MessageInfo.Text;

    protected override async Task ExecuteAsync(CancellationToken ct)
    {
        if (runner.UsesMachine && runner.Packaged) // an update brings a new wheel: the machine environment needs it too
        {
            try { await InstallWheelAsync(ct); }
            catch (Exception e) when (e is not OperationCanceledException) { log.LogError(e, "could not refresh the machine environment"); runner.UseMachine(false); } // closing the app is not a failure
        }
        if (!runner.Packaged || runner.CustomPython || runner.HasBundledPython || runner.UsesMachine) { State = "ready"; MessageInfo = I18n.Of("READY", "Sẵn sàng"); return; }  // dev checkout, or a python configured by hand
        try { await Task.Run(() => EnsureAsync(ct), ct); State = "ready"; MessageInfo = I18n.Of("READY", "Sẵn sàng"); }
        catch (Exception e) { State = "error"; MessageInfo = I18n.From(e); log.LogError(e, "setup failed"); }
    }

    async Task EnsureAsync(CancellationToken ct)
    {
        var py = Path.Combine(runner.Root, "python");
        var wheel = Directory.GetFiles(py, "*.whl").FirstOrDefault() ?? throw new Exception("Thiếu file .whl trong thư mục python/").With("MISSING_WHL_FILE_PYTHON_FOLDER");
        var req = Path.Combine(py, "requirements.txt");
        var stamp = Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(File.ReadAllText(req) + new FileInfo(wheel).Length + File.GetLastWriteTimeUtc(wheel).Ticks)));
        var marker = Path.Combine(runner.Root, ".venv", ".setup-ok");
        if (File.Exists(runner.Python) && File.Exists(marker) && File.ReadAllText(marker) == stamp) return;

        var venv = Path.Combine(runner.Root, ".venv");
        if (!File.Exists(runner.Python))
        {
            MessageInfo = I18n.Of("CREATING_PYTHON_ENVIRONMENT", "Tạo môi trường Python…");
            var (sysPy, pre) = FindPython();
            await Run(sysPy, [.. pre, "-m", "venv", venv], ct);
        }
        MessageInfo = I18n.Of("INSTALLING_LIBRARIES_FIRST_TIME_MAY_TAKE", "Cài thư viện (lần đầu có thể mất vài phút và vài GB)…");
        await Run(runner.Python, ["-m", "pip", "install", "--disable-pip-version-check", "--use-feature=truststore", // Windows certificate store
             "-r", req], ct);
        await Run(runner.Python, ["-m", "pip", "install", "--disable-pip-version-check", "--use-feature=truststore", // Windows certificate store
             "--no-deps", "--force-reinstall", wheel], ct);
        File.WriteAllText(marker, stamp);
    }

    /// <summary>A private environment that also sees the libraries already installed on this machine.</summary>
    public async Task BuildMachineEnvAsync(CancellationToken ct)
    {
        if (!File.Exists(runner.EnvPython))
        {
            var (sysPy, pre) = FindPython();
            await Run(sysPy, [.. pre, "-m", "venv", "--system-site-packages", runner.EnvDir], ct);
        }
        if (runner.Packaged) await InstallWheelAsync(ct);
    }

    async Task InstallWheelAsync(CancellationToken ct)
    {
        var wheel = Directory.GetFiles(Path.Combine(runner.Root, "python"), "*.whl").FirstOrDefault() ?? throw new Exception("Thiếu file .whl trong thư mục python/").With("MISSING_WHL_FILE_PYTHON_FOLDER");
        var marker = Path.Combine(runner.EnvDir, ".wheel");
        var stamp = new FileInfo(wheel).Length + " " + File.GetLastWriteTimeUtc(wheel).Ticks;
        if (File.Exists(marker) && File.ReadAllText(marker) == stamp) return;
        await Run(runner.EnvPython, ["-m", "pip", "install", "--disable-pip-version-check", "--no-deps", "--force-reinstall", wheel], ct);
        File.WriteAllText(marker, stamp);
    }

    public static (string exe, string[] pre) FindPython()
    {
        foreach (var (exe, pre) in new[] { ("py", new[] { "-3" }), ("python", Array.Empty<string>()) })
        {
            try
            {
                using var p = Proc.Start(new ProcessStartInfo(exe, [.. pre, "-c", "import sys;assert sys.version_info>=(3,10)"])
                    { UseShellExecute = false, CreateNoWindow = true, RedirectStandardError = true });
                p.WaitForExit();
                if (p.ExitCode == 0) return (exe, pre);
            }
            catch { /* not on PATH */ }
        }
        throw new Exception("Không tìm thấy Python 3.10+ trên máy. Cài từ https://www.python.org/downloads/ (tick 'Add to PATH') rồi mở lại chương trình.").With("PYTHON_3_10_WAS_NOT_FOUND");
    }

    async Task Run(string exe, string[] args, CancellationToken ct)
    {
        var run = await Proc.RunAsync(new ProcessStartInfo(exe, args) { WorkingDirectory = runner.Root }, ct);
        if (run.Code != 0)
        {
            var detail = run.LastError ?? $"exit {run.Code}";
            throw new Exception("Cài đặt lỗi: " + detail).With("INSTALLATION_FAILED", detail);
        }
    }
}
