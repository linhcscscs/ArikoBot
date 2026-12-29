using Microsoft.AspNetCore.Http.Features;
using System.Diagnostics;

// Published single-file exe: content root is the exe's folder (wwwroot/, python/ live beside it), not the cwd.
var packaged = File.Exists(Path.Combine(AppContext.BaseDirectory, "python", "requirements.txt")); // false under dotnet run
var b = WebApplication.CreateBuilder(new WebApplicationOptions
{
    Args = args,
    ContentRootPath = packaged ? AppContext.BaseDirectory : null,
});
// folders chosen in the installer (ExportRoot, ImportRoot, DataDir) live in settings.user.json beside the exe; it survives upgrades
b.Configuration.AddJsonFile(Path.Combine(AppContext.BaseDirectory, "settings.user.json"), optional: true, reloadOnChange: false);
if (packaged && b.Configuration["urls"] is null) b.WebHost.UseUrls("http://127.0.0.1:5000");
// the framework's own lines name every request with its full address: a webhook's token (/api/hooks/{token}, its password) and Google's
// sign-in code would stay in the log (the desktop window keeps it as server.log). Its warnings and errors are still written, and "Now listening on".
b.Logging.AddFilter("Microsoft.AspNetCore", LogLevel.Warning);

b.Services.AddControllers();
b.Services.AddSingleton<JobRunner>();
b.Services.AddSingleton<Downloader>();
b.Services.AddSingleton<SetupService>();
b.Services.AddHostedService(sp => sp.GetRequiredService<SetupService>());
b.Services.AddDataProtection();
b.Services.AddSingleton<Updater>();
b.Services.AddHostedService(sp => sp.GetRequiredService<Updater>());
b.Services.AddSingleton<Crawler>();
b.Services.AddSingleton<Agent>();
b.Services.AddSingleton<PrefStore>();
b.Services.AddSingleton<ScreenTranslator>();
b.Services.AddSingleton<VoiceTranslator>();
b.Services.AddSingleton<Portal>();
b.Services.AddHostedService(sp => sp.GetRequiredService<Portal>());
b.Services.AddSingleton<BackupFiles>();
b.Services.AddSingleton<Bots>();
b.Services.AddHostedService(sp => sp.GetRequiredService<Bots>());
b.Services.AddSingleton<Watcher>();
b.Services.AddHostedService(sp => sp.GetRequiredService<Watcher>());
b.Services.AddSingleton<Channels>();
b.Services.AddHostedService(sp => sp.GetRequiredService<Channels>());
b.Services.AddSingleton<SocialStore>();
b.Services.AddSingleton<SocialSessions>();
b.Services.AddHostedService(sp => sp.GetRequiredService<SocialSessions>());
b.Services.AddSingleton<SocialApi>();
b.Services.AddSingleton<SocialScheduler>();
b.Services.AddSingleton<VoiceEngine>();
b.Services.AddHostedService(sp => sp.GetRequiredService<VoiceEngine>());
b.Services.AddSingleton<FlowEngine>();
b.Services.AddHostedService(sp => sp.GetRequiredService<FlowEngine>());
b.Services.AddHostedService(sp => sp.GetRequiredService<SocialScheduler>());
b.Services.AddSingleton<SocialStats>();
b.Services.AddSingleton<FontStore>();
b.Services.AddHostedService(sp => sp.GetRequiredService<SocialStats>());
// uploads carry [DisableRequestSizeLimit] themselves; every other body keeps Kestrel's limit
b.Services.Configure<FormOptions>(o => o.MultipartBodyLengthLimit = long.MaxValue);
// .NET's default stops the whole app when one background service throws: a scheduler that fails must not take the rest with it
b.Services.Configure<HostOptions>(o => o.BackgroundServiceExceptionBehavior = BackgroundServiceExceptionBehavior.Ignore);

var app = b.Build();
var runner = app.Services.GetRequiredService<JobRunner>();
// One server per data folder, whatever its address: two schedulers would publish the same post twice, and the second one's start
// would mark the first one's upload as interrupted. The second one shows the first and ends before any service starts.
if (await OneServer.Take(runner.DataDir) is not { } held)
{
    var other = OneServer.Other(runner.DataDir);
    var where = other is { Length: > 0 } ? other : runner.DataDir;
    Console.Error.WriteLine("AGENT_WORKFLOW_ALREADY_RUNNING_SAME_DATA: " + $"Ariko Bot đang chạy với thư mục dữ liệu này ({where}). Không mở máy chủ thứ hai để bài hẹn giờ không bị đăng hai lần.");
    if (packaged && b.Configuration["VideoTranslator:NoBrowser"] is null && other != "")
        try { Process.Start(new ProcessStartInfo(other) { UseShellExecute = true }); } catch { /* headless box: the message above says it */ }
    Environment.ExitCode = OneServer.AlreadyRunning;
    return;
}
app.Lifetime.ApplicationStarted.Register(() => OneServer.Name(held, app.Urls.FirstOrDefault() ?? ""));
// "*" and "+" (every address) are no host name for Uri
app.Lifetime.ApplicationStarted.Register(() => Crawler.OwnPorts = app.Urls.Select(a => new Uri(a.Replace("*", "localhost").Replace("+", "localhost")).Port).ToHashSet());
Migrate.Run(app.Services, app.Logger); // before any service starts writing
runner.LoadHistory();
app.Lifetime.ApplicationStopping.Register(() => { foreach (var j in runner.Jobs.Values) j.Cancel.Cancel(); }); // no orphaned Python or ffmpeg, however the app ends
app.UseSameOrigin();
app.UseDefaultFiles();
app.UseStaticFiles();
app.MapControllers();
if (packaged && b.Configuration["VideoTranslator:NoBrowser"] is null)
    app.Lifetime.ApplicationStarted.Register(() =>
    {
        try { Process.Start(new ProcessStartInfo(app.Urls.First()) { UseShellExecute = true }); } catch { /* headless box: ignore */ }
    });
try { app.Run(); }
catch (IOException e) when (packaged && b.Configuration["VideoTranslator:NoBrowser"] is null) // started by hand: there is no console to read
{
    MessageBoxW(0, "Ariko Bot không khởi động được. Có thể một chương trình khác đang dùng cổng 5000.\n\n" + e.Message, "Ariko Bot", 0x10);
}
GC.KeepAlive(held); // the lock lasts as long as the server

[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
static extern int MessageBoxW(nint owner, string text, string caption, uint type);

/// <summary>
/// The data folder's server.lock, open for writing by one process only for its whole life. Windows closes it when the process ends,
/// a crash included, so a stale file never blocks the next start. Others may read it: it holds the running server's address.
/// </summary>
static class OneServer
{
    public const int AlreadyRunning = 3; // exit code of a second server

    static string File(string dataDir) => Path.Combine(dataDir, "server.lock");

    /// <summary>Null while another process holds it; a server that is still closing gets a few seconds to let go.</summary>
    public static async Task<FileStream?> Take(string dataDir)
    {
        Directory.CreateDirectory(dataDir);
        for (var end = DateTime.UtcNow.AddSeconds(10); ; await Task.Delay(250))
        {
            try { return new FileStream(File(dataDir), FileMode.OpenOrCreate, FileAccess.ReadWrite, FileShare.Read); }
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
            using var r = new FileStream(File(dataDir), FileMode.Open, FileAccess.Read, FileShare.ReadWrite);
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
        var bytes = System.Text.Encoding.UTF8.GetBytes(url.Replace("://[::]", "://127.0.0.1").Replace("://0.0.0.0", "://127.0.0.1"));
        held.SetLength(0);
        held.Write(bytes);
        held.Flush(true);
    }
}
