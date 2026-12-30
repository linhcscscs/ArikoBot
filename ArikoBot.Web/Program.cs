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
b.Services
    .AddCoreServices()
    .AddJobsServices()
    .AddAutomationServices()
    .AddBotsServices()   // Telegram & Discord bots, command log (Features/Bots)
    .AddSocialServices() // the store, sessions, APIs, scheduler, stats, OAuth sign-in and the Post page's rules (Features/Social)
    .AddExcelServices()  // the import/export path and the ledger/products books it writes (Features/Excel)
    .AddFlowsServices()  // workflow engine, webhook controller (Features/Flows)
    .AddCaptureServices(); // local screen & window capture daemon (Features/Capture)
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
        try { Process.Start(new ProcessStartInfo(other) { UseShellExecute = true }); }
        catch (Exception e) { Console.Error.WriteLine("browser: cannot open the running app's page: " + e.Message); } // headless box: the message above says it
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
        try { Process.Start(new ProcessStartInfo(app.Urls.First()) { UseShellExecute = true }); }
        catch (Exception e) { Console.Error.WriteLine("browser: cannot open the app's page: " + e.Message); } // headless box: no shell to open it
    });
try { app.Run(); }
catch (IOException e) when (packaged && b.Configuration["VideoTranslator:NoBrowser"] is null) // started by hand: there is no console to read
{
    MessageBoxW(0, "Ariko Bot không khởi động được. Có thể một chương trình khác đang dùng cổng 5000.\n\n" + e.Message, "Ariko Bot", 0x10);
}
GC.KeepAlive(held); // the lock lasts as long as the server

[System.Runtime.InteropServices.DllImport("user32.dll", CharSet = System.Runtime.InteropServices.CharSet.Unicode)]
static extern int MessageBoxW(nint owner, string text, string caption, uint type);
