using System.Collections.Concurrent;
using System.Diagnostics;
using System.Globalization;
using System.Net;
using System.Net.Sockets;
using System.Net.WebSockets;
using System.Text;
using System.Text.Json;
using System.Text.RegularExpressions;

/// <summary>What one render is: the frame size (a whitelisted pair), fps, seconds, and what the machine provides — the ffmpeg to
/// join the frames with, the folder the result goes to, optionally a sound track to lay under the video and the browser to
/// render with (empty = the Edge of this machine is looked up, Compose.EdgePath).</summary>
public sealed record RenderOpts(int W, int H, int Fps, double Duration, string Ffmpeg, string OutDir)
{
    public string? Audio { get; init; }
    public string? Browser { get; init; }
    public string? Name { get; init; } // the result's name without ".mp4"; empty = a new id of its own
}

/// <summary>One shipped compose template as the page lists it: its id, the {{…}} names it wants and its own default length.</summary>
public record TemplateInfo(string Id, string[] Placeholders, double Seconds);

/// <summary>
/// 2.1 F3 "compose": a video rendered from an HTML page by the headless Edge this machine already has, driven over DevTools
/// (CDP). The page gives the render its clock: window.__seek(seconds) puts the page at one instant, and each frame is captured
/// on its own (a seek, two animation frames for the compositor, Page.captureScreenshot), so the result never depends on how
/// fast the machine was — the same page, data and options give the same bytes (fixed x264 parameters, +bitexact, no mountain
/// of temporary pictures either: the PNGs go into ffmpeg's stdin as they are captured). The result takes its final name only
/// after a whole render, by the rule of Reframe (Flows.cs): a stopped or failed render leaves no file that looks done.
/// The browser runs with a proxy that refuses everything (--proxy-server=127.0.0.1:1, the flags of tests/lib/offline.js), so a
/// page that calls the network still renders — it just never reaches it.
/// </summary>
public static partial class Compose
{
    public static readonly (int W, int H)[] Sizes = [(1280, 720), (1920, 1080), (1080, 1920)];
    public static readonly int[] FpsChoices = [24, 30, 60];
    public const double MinSeconds = 0.1, MaxSeconds = 60; // the length cap is also the hang cap
    public const int MaxHtmlChars = 2_000_000, MaxValueChars = 10_000;
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
    static readonly TimeSpan Call = TimeSpan.FromSeconds(30);     // one DevTools call: a seek, a screenshot, a navigate
    static readonly TimeSpan PageWait = TimeSpan.FromSeconds(30); // the page's window.__seek appearing
    static readonly string[] AudioExt = [".mp3", ".wav", ".m4a", ".aac", ".ogg", ".flac", ".mp4"];

    /* ---------------- what gets rendered ---------------- */

    [GeneratedRegex(@"\{\{\s*([\w\-]+(?:\.[\w\-]+)*)\s*\}\}")]
    private static partial Regex Placeholder();

    /// <summary>{{name}} and {{a.b.0}} are filled from the data, HTML-escaped: a value is text on the page and can never become
    /// markup, script or another host (the rule the value checks of SameOrigin/Flows.KeepsHost stand for, on a page instead of
    /// an address). A name the data does not have becomes empty; a value is cut at MaxValueChars.</summary>
    public static string Substitute(string html, JsonElement data) => Placeholder().Replace(html, m =>
    {
        var at = data;
        foreach (var part in m.Groups[1].Value.Split('.'))
            at = at.ValueKind switch
            {
                JsonValueKind.Object when at.TryGetProperty(part, out var child) => child,
                JsonValueKind.Array when int.TryParse(part, out var i) && i >= 0 && i < at.GetArrayLength() => at[i],
                _ => default, // a name the data does not have: the placeholder becomes empty text
            };
        var text = at.ValueKind switch
        {
            JsonValueKind.String => at.GetString() ?? "",
            JsonValueKind.Object or JsonValueKind.Array => at.GetRawText(),
            JsonValueKind.Undefined or JsonValueKind.Null => "",
            _ => at.ToString(),
        };
        return WebUtility.HtmlEncode(text.Length > MaxValueChars ? text[..MaxValueChars] : text);
    });

    /// <summary>The page's own default length ("window.__duration = …"); 5 seconds when it says nothing. Clamped to the whitelist.</summary>
    public static double DefaultSeconds(string html) =>
        Regex.Match(html, @"__duration\s*=\s*([0-9]{1,3}(?:[.,][0-9]{1,3})?)").Groups[1].Value.Replace(',', '.') is { Length: > 0 } s
            && double.TryParse(s, NumberStyles.Float, Inv, out var d) && d is >= MinSeconds and <= MaxSeconds ? d : 5;

    /// <summary>"1280x720" (a whitelisted pair) or empty for the default; anything else is refused.</summary>
    public static (int W, int H) ParseSize(string? resolution)
    {
        var asked = (resolution ?? "").Trim();
        if (asked == "") return Sizes[0];
        foreach (var (w, h) in Sizes) if (asked == $"{w}x{h}") return (w, h);
        throw new Exception("Kích thước video phải là 1280x720, 1920x1080 hoặc 1080x1920.").With("COMPOSE_BAD_SIZE");
    }

    public static void Validate(string html, int w, int h)
    {
        if (string.IsNullOrWhiteSpace(html)) throw new Exception("Chọn một mẫu hoặc dán HTML cho khối compose.").With("COMPOSE_NEED_TEMPLATE_OR_HTML");
        if (html.Length > MaxHtmlChars) throw new Exception("Mã HTML quá lớn (tối đa 2 triệu ký tự).").With("COMPOSE_HTML_TOO_LARGE");
        if (!Sizes.Contains((w, h))) throw new Exception("Kích thước video phải là 1280x720, 1920x1080 hoặc 1080x1920.").With("COMPOSE_BAD_SIZE");
    }

    /// <summary>Options, and the audio opened as the kind its first bytes say: the ffmpeg input words for the track, null when there is none.
    /// A playlist or manifest under an audio name must not reach a bare -i (it would make ffmpeg fetch a URL or open another file).</summary>
    static string[]? Validate(RenderOpts opts)
    {
        if (!FpsChoices.Contains(opts.Fps)) throw new Exception("FPS phải là 24, 30 hoặc 60.").With("COMPOSE_BAD_FPS");
        if (!(opts.Duration >= MinSeconds) || opts.Duration > MaxSeconds) throw new Exception("Thời lượng phải từ 0,1 đến 60 giây.").With("COMPOSE_BAD_DURATION");
        if (opts.Audio is not { Length: > 0 } audio) return null;
        // a sound track is a plain local media file: no UNC, no "..", there, and of a kind ffmpeg reads (Reframe's checks on its input)
        if (!LocalPath.Ok(audio) || audio.Split('\\', '/').Contains("..")
            || !File.Exists(audio) || !AudioExt.Contains(Path.GetExtension(audio).ToLowerInvariant()))
            throw new Exception("Không thấy file video hoặc link: " + audio).With("NO_VIDEO_FILE_OR_LINK", audio);
        // the same guard the rest of the repo uses (Reframe, Shorts, Analyze): refuse before ffmpeg or the browser starts
        return JobRunner.MediaInput(Path.GetFullPath(audio)) ?? throw JobRunner.NotMedia();
    }

    /* ---------------- the templates ---------------- */

    /// <summary>Where the shipped templates sit: under the content root when it has the folder (dev checkout: the web project;
    /// packaged: beside the exe), else beside the assembly.</summary>
    public static string TemplatesDir(string? contentRoot) =>
        contentRoot is { Length: > 0 } && Directory.Exists(Path.Combine(contentRoot, "compose-templates"))
            ? Path.Combine(contentRoot, "compose-templates")
            : Path.Combine(AppContext.BaseDirectory, "compose-templates");

    public static TemplateInfo[] Templates(string dir) =>
        Directory.Exists(dir)
            ? [.. Directory.GetFiles(dir, "*.html").Order().Select(f =>
            {
                var html = File.ReadAllText(f);
                return new TemplateInfo(Path.GetFileNameWithoutExtension(f),
                    [.. Placeholder().Matches(html).Select(m => m.Groups[1].Value).Distinct()], DefaultSeconds(html));
            })]
            : [];

    /// <summary>The text of a shipped template. The id is a plain file name of that folder; nothing else is looked for anywhere.</summary>
    public static string Template(string dir, string id)
    {
        var shown = id.Length > 80 ? id[..80] : id;
        var file = Regex.IsMatch(id, @"^[\w\-]{1,60}$") ? Path.Combine(dir, id + ".html") : "";
        return file != "" && File.Exists(file) ? File.ReadAllText(file)
            : throw new Exception($"Không tìm thấy mẫu: {shown}").With("COMPOSE_TEMPLATE_NOT_FOUND", shown);
    }

    /* ---------------- the render ---------------- */

    /// <summary>
    /// The page as an MP4 in opts.OutDir, and the path of the file. Deterministic: the same html, data and options give the
    /// same bytes on this machine (the spike of S5 measured two renders byte-identical; a sound track re-encoded to aac is
    /// the one part that is not promised bit for bit). A timeout or a cancel kills the browser and ffmpeg and leaves no file
    /// under a result's name; only a whole render is moved into place.
    /// </summary>
    public static async Task<string> RenderHtml(string html, JsonElement data, RenderOpts opts, CancellationToken ct)
    {
        Validate(html, opts.W, opts.H);
        var audioInput = Validate(opts);
        Directory.CreateDirectory(opts.OutDir);
        Sweep(opts.OutDir);
        var id = SafeName(opts.Name) is { Length: > 0 } name ? name : Guid.NewGuid().ToString("N")[..12];
        // as in Reframe: ffmpeg writes aside under a name of its own, and the whole video then takes a free final name —
        // a run stopped or failed half-way leaves nothing a next block could take as done, and two renders never write one file
        var part = Path.Combine(opts.OutDir, $".{id}.{Guid.NewGuid():N}.part");
        Composing[part] = 0;
        var frames = (int)Math.Round(opts.Fps * opts.Duration);
        // the S5 spike measured ~0.1 s per frame at 720p; a second per frame plus a minute is the hang guard, not a speed limit
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(1) + TimeSpan.FromSeconds(frames));
        using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct, timeout.Token);
        var err = new StringBuilder();
        try
        {
            var psi = new ProcessStartInfo(opts.Ffmpeg) { RedirectStandardInput = true, RedirectStandardError = true, UseShellExecute = false, CreateNoWindow = true };
            foreach (var a in Encoder(opts, part, audioInput)) psi.ArgumentList.Add(a);
            using var ff = Proc.Start(psi); // in the app's job object: it cannot outlive the server
            ff.ErrorDataReceived += (_, e) => { if (e.Data is { } line) lock (err) err.AppendLine(line); };
            ff.BeginErrorReadLine();
            using var kill = linked.Token.Register(() => { try { ff.Kill(entireProcessTree: true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { } });
            try
            {
                var times = new double[frames];
                for (var i = 0; i < frames; i++) times[i] = i / (double)opts.Fps;
                await Capture(Substitute(html, data), opts.W, opts.H, times, async (png, c) =>
                {
                    await ff.StandardInput.BaseStream.WriteAsync(png, c);
                    await ff.StandardInput.BaseStream.FlushAsync(c);
                }, opts.Browser, linked.Token);
                ff.StandardInput.Close();
                await ff.WaitForExitAsync(linked.Token);
                if (ff.ExitCode != 0) throw Failed(err);
            }
            finally
            {
                try { if (!ff.HasExited) ff.Kill(entireProcessTree: true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            }
            for (var n = 1; ; n++) // nothing is overwritten: the move fails on a name taken in the meantime
            {
                var output = Path.Combine(opts.OutDir, n == 1 ? id + ".mp4" : $"{id} ({n}).mp4");
                if (File.Exists(output)) continue;
                try { File.Move(part, output); }
                catch (IOException) when (File.Exists(output)) { continue; }
                return output;
            }
        }
        // what the caller cancelled stays a cancel; what the hang guard cut, or a DevTools call that never answered, is the timeout;
        // a broken pipe or a dropped socket with nothing cancelled is the render failing (ffmpeg's own last line says why)
        catch (Exception e) when (e is not OperationCanceledException || !ct.IsCancellationRequested)
        {
            throw timeout.IsCancellationRequested || e is OperationCanceledException && !ct.IsCancellationRequested
                ? new Exception("Render quá thời gian cho phép, đã huỷ.").With("COMPOSE_TIMEOUT")
                : e is IOException or WebSocketException or ObjectDisposedException ? Failed(err, e) : e;
        }
        finally
        {
            try { File.Delete(part); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            Composing.TryRemove(part, out _);
        }
    }

    /// <summary>One frame of the page at the second asked for, as a PNG (the page's preview button).</summary>
    public static async Task<byte[]> PreviewPng(string html, JsonElement data, int w, int h, double at, string? browser, CancellationToken ct)
    {
        Validate(html, w, h);
        var second = double.IsFinite(at) && at > 0 ? Math.Min(at, 3600) : 0;
        using var timeout = new CancellationTokenSource(TimeSpan.FromMinutes(2));
        using var linked = CancellationTokenSource.CreateLinkedTokenSource(ct, timeout.Token);
        byte[]? png = null;
        try { await Capture(Substitute(html, data), w, h, [second], (b, _) => { png = b; return Task.CompletedTask; }, browser, linked.Token); }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested) { throw new Exception("Render quá thời gian cho phép, đã huỷ.").With("COMPOSE_TIMEOUT"); }
        return png ?? throw new Exception("Không render được video từ mẫu HTML.").With("COMPOSE_RENDER_FAILED");
    }

    // the fixed encoding: same frames in, same bytes out (+bitexact keeps timestamps and encoder tags out of the container)
    static IEnumerable<string> Encoder(RenderOpts opts, string part, string[]? audioInput)
    {
        var audio = audioInput is not null;
        foreach (var a in new[] { "-hide_banner", "-loglevel", "error", "-y", "-f", "image2pipe", "-framerate", opts.Fps.ToString(Inv), "-i", "-" }) yield return a;
        // the audio input comes with its own per-input options (placed after "-i -" they bind to input 1 only, never the pipe)
        if (audio) foreach (var a in audioInput!.Concat(["-map", "0:v:0", "-map", "1:a:0?", "-shortest"])) yield return a;
        foreach (var a in new[] { "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-fflags", "+bitexact", "-flags:v", "+bitexact" }) yield return a;
        if (audio) foreach (var a in new[] { "-c:a", "aac" }) yield return a;
        foreach (var a in new[] { "-movflags", "+faststart", "-f", "mp4", part }) yield return a;
    }

    static Exception Failed(StringBuilder err, Exception? inner = null) =>
        LastLine(err) is { Length: > 0 } last ? new Exception(last, inner)
        : new Exception("Không render được video từ mẫu HTML.", inner).With("COMPOSE_RENDER_FAILED");

    static string LastLine(StringBuilder err)
    {
        lock (err) return err.ToString().Split('\n').LastOrDefault(l => l.Trim().Length > 0)?.Trim() ?? "";
    }

    /// <summary>The Edge of this machine (every Windows has one); a configured path wins when its file is there. Null when there is none.</summary>
    public static string? EdgePath(string? asked = null)
    {
        if (asked is { Length: > 0 }) return File.Exists(asked) ? asked : null;
        foreach (var folder in new[] { Environment.SpecialFolder.ProgramFilesX86, Environment.SpecialFolder.ProgramFiles, Environment.SpecialFolder.LocalApplicationData })
            if (File.Exists(Path.Combine(Environment.GetFolderPath(folder), @"Microsoft\Edge\Application\msedge.exe")))
                return Path.Combine(Environment.GetFolderPath(folder), @"Microsoft\Edge\Application\msedge.exe");
        return null;
    }

    /// <summary>Opens the filled page in a fresh headless browser and hands each captured PNG (at times[i] seconds) to frame, in order.</summary>
    static async Task Capture(string filled, int w, int h, double[] times, Func<byte[], CancellationToken, Task> frame, string? asked, CancellationToken ct)
    {
        var edgePath = EdgePath(asked) ?? throw new Exception("Không tìm thấy trình duyệt Edge trên máy để render.").With("COMPOSE_BROWSER_MISSING");
        var work = Path.Combine(Path.GetTempPath(), "vt-compose", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(work); // TEMP, not the export folder: an Edge profile is a thousand files nobody must see or sync
        Process? edge = null;
        try
        {
            var page = Path.Combine(work, "page.html");
            await File.WriteAllTextAsync(page, filled, new UTF8Encoding(false), ct);
            var port = FreePort();
            var psi = new ProcessStartInfo(edgePath) { UseShellExecute = false, CreateNoWindow = true };
            // the flags of tests/lib/offline.js: no network for the page (the proxy is a port nothing listens on), no Edge traffic of its own;
            // "<-loopback>" takes loopback out of the proxy's implicit bypass, so a pasted page cannot even reach a local service
            foreach (var a in new[] { "--headless=new", "--no-first-run", "--no-default-browser-check", "--disable-background-networking",
                "--disable-component-update", "--disable-extensions", "--disable-sync", "--proxy-server=127.0.0.1:1", "--proxy-bypass-list=<-loopback>",
                $"--remote-debugging-port={port}", $"--user-data-dir={Path.Combine(work, "edge")}", $"--window-size={w},{h}",
                "--hide-scrollbars", "--force-device-scale-factor=1", "--mute-audio", "about:blank" }) psi.ArgumentList.Add(a);
            edge = Proc.Start(psi); // in the app's job object: a server that dies takes the browser with it
            await using var cdp = new Cdp();
            await cdp.Connect(await Target(port, PageWait, edge, ct), TimeSpan.FromSeconds(15), ct);
            await cdp.Send("Page.enable", null, ct);
            await cdp.Send("Runtime.enable", null, ct);
            await cdp.Send("Emulation.setDeviceMetricsOverride", new { width = w, height = h, deviceScaleFactor = 1, mobile = false }, ct);
            await cdp.Send("Page.navigate", new { url = new Uri(page).AbsoluteUri }, ct);
            await WaitReady(cdp, ct);
            foreach (var t in times)
            {
                ct.ThrowIfCancellationRequested();
                // seek, then two animation frames: the compositor has painted the sought instant before it is captured
                await cdp.Send("Runtime.evaluate", new { expression = $"window.__seek({t.ToString("0.######", Inv)}); new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)))", awaitPromise = true }, ct);
                var shot = await cdp.Send("Page.captureScreenshot", new { format = "png", captureBeyondViewport = false }, ct);
                await frame(Convert.FromBase64String(shot.GetProperty("data").GetString()!), ct);
            }
        }
        finally
        {
            try { if (edge is { HasExited: false } p) { p.Kill(entireProcessTree: true); p.WaitForExit(3000); } } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            edge?.Dispose();
            try { Directory.Delete(work, recursive: true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // a profile Windows still holds: TEMP cleans it
        }
    }

    const string Ready = "typeof window.__seek === 'function' && document.readyState === 'complete' && window.__ready !== false";

    /// <summary>The page's clock function appearing. __ready === false is the page saying it is broken itself (a template's own
    /// check, e.g. that a value did not become markup); a page that never gets there is refused as one that cannot be rendered.</summary>
    static async Task WaitReady(Cdp cdp, CancellationToken ct)
    {
        for (var until = DateTime.UtcNow + PageWait; DateTime.UtcNow < until;)
        {
            ct.ThrowIfCancellationRequested();
            var r = await cdp.Send("Runtime.evaluate", new { expression = Ready, returnByValue = true }, ct);
            // an evaluate answer is nested: {"result": {"type":"boolean","value":true}} — the boolean is the RemoteObject's value
            if (r.TryGetProperty("result", out var remote) && remote.TryGetProperty("value", out var value) && value.ValueKind == JsonValueKind.True) return;
            await Task.Delay(150, ct);
        }
        throw new Exception("Trang HTML phải có hàm window.__seek(seconds) để render từng khung.").With("COMPOSE_NO_SEEK");
    }

    /// <summary>The DevTools address of the browser's page target, once the fresh Edge answers; said as a missing browser when it dies.</summary>
    static async Task<string> Target(int port, TimeSpan limit, Process edge, CancellationToken ct)
    {
        using var http = new HttpClient(new SocketsHttpHandler { UseProxy = false }) { Timeout = TimeSpan.FromSeconds(2) }; // loopback DevTools, never through a proxy of the machine
        for (var until = DateTime.UtcNow + limit; DateTime.UtcNow < until;)
        {
            ct.ThrowIfCancellationRequested();
            if (edge.HasExited) break;
            try
            {
                using var doc = JsonDocument.Parse(await http.GetStringAsync($"http://127.0.0.1:{port}/json/list", ct));
                foreach (var t in doc.RootElement.EnumerateArray())
                    if (t.TryGetProperty("type", out var type) && type.GetString() == "page" && t.TryGetProperty("webSocketDebuggerUrl", out var url))
                        return url.GetString()!;
            }
            catch (Exception e) when (e is HttpRequestException or TaskCanceledException or JsonException) { } // not up yet
            await Task.Delay(200, ct);
        }
        throw new Exception("Không tìm thấy trình duyệt Edge trên máy để render.").With("COMPOSE_BROWSER_MISSING");
    }

    /// <summary>A DevTools session: commands go out one at a time, a pump matches the answers and drops the events.</summary>
    sealed class Cdp : IAsyncDisposable
    {
        readonly ClientWebSocket ws = new();
        readonly CancellationTokenSource stopped = new();
        readonly ConcurrentDictionary<int, TaskCompletionSource<JsonElement>> waiting = new();
        int next;
        Task pump = Task.CompletedTask;

        public async Task Connect(string url, TimeSpan limit, CancellationToken ct)
        {
            ws.Options.Proxy = new WebProxy(); // an empty proxy: the loopback DevTools is never sent through one the machine may have
            using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
            timeout.CancelAfter(limit);
            await ws.ConnectAsync(new Uri(url), timeout.Token);
            pump = Pump();
        }

        public async Task<JsonElement> Send(string method, object? pars, CancellationToken ct)
        {
            var id = Interlocked.Increment(ref next);
            var tcs = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
            waiting[id] = tcs;
            try
            {
                var payload = pars is null ? JsonSerializer.SerializeToUtf8Bytes(new { id, method }) : JsonSerializer.SerializeToUtf8Bytes(new { id, method, @params = pars });
                await ws.SendAsync(payload, WebSocketMessageType.Text, endOfMessage: true, ct);
                using var timeout = CancellationTokenSource.CreateLinkedTokenSource(ct);
                timeout.CancelAfter(Call);
                return await tcs.Task.WaitAsync(timeout.Token);
            }
            finally { waiting.TryRemove(id, out _); }
        }

        async Task Pump()
        {
            Memory<byte> buffer = new byte[64 * 1024]; // a 1080p screenshot is a few megabytes of base64: the message is read in pieces
            try
            {
                while (true)
                {
                    using var ms = new MemoryStream();
                    ValueWebSocketReceiveResult got;
                    do
                    {
                        got = await ws.ReceiveAsync(buffer, stopped.Token);
                        if (got.MessageType == WebSocketMessageType.Close) throw new WebSocketException("DevTools closed the session");
                        ms.Write(buffer.Span[..got.Count]);
                    } while (!got.EndOfMessage);
                    using var doc = JsonDocument.Parse(ms.ToArray());
                    var root = doc.RootElement;
                    if (!root.TryGetProperty("id", out var idEl) || !waiting.TryGetValue(idEl.GetInt32(), out var tcs)) continue; // an event, or an answer nobody waits for
                    if (root.TryGetProperty("error", out var error)) tcs.TrySetException(new Exception($"DevTools: {error.GetProperty("message").GetString()}"));
                    else tcs.TrySetResult(root.TryGetProperty("result", out var result) ? result.Clone() : default);
                }
            }
            catch (Exception e)
            {
                foreach (var w in waiting) w.Value.TrySetException(e); // nobody is left hanging when the socket goes
            }
        }

        public async ValueTask DisposeAsync()
        {
            stopped.Cancel();
            try { ws.Abort(); } catch (Exception e) when (e is WebSocketException or ObjectDisposedException or InvalidOperationException) { }
            try { await pump; } catch (Exception e) when (e is not OperationCanceledException) { }
            ws.Dispose();
            stopped.Dispose();
        }
    }

    static int FreePort()
    {
        var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Start();
        var port = ((IPEndPoint)listener.LocalEndpoint).Port;
        listener.Stop();
        return port;
    }

    static readonly ConcurrentDictionary<string, byte> Composing = new(); // the files a render is writing now, not to be swept as left over

    static void Sweep(string dir)
    {
        foreach (var left in Directory.GetFiles(dir, ".*.part").Where(f => !Composing.ContainsKey(f))) // what a killed app left
            try { File.Delete(left); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
    }

    /// <summary>A result's name from what the caller asked: letters, digits, space, dot, dash, underscore; nothing that reaches
    /// out of the folder (no separator survives, no leading dot). Empty when nothing usable is left.</summary>
    public static string SafeName(string? name)
    {
        var clean = Regex.Replace(name ?? "", @"[^\p{L}\p{N} ._-]", "").Trim().TrimStart('.');
        return clean.Length is > 0 and <= 80 ? clean : "";
    }
}
