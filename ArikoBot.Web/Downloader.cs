using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

/// <summary>What a link holds, found without downloading it. Url is what to download: the link itself, or a video address found on the page.</summary>
public record ProbeItem(string Link, string Url, string Page, string Site, string Title, double? Duration, string? Thumbnail, bool Playlist, string Via);

/// <summary>
/// Fetches a link into a folder: a direct media file goes through HttpClient, a video page through yt-dlp.
/// Links to this machine or the local network are refused, and a download stops at a size cap.
/// </summary>
public class Downloader(JobRunner runner, IConfiguration cfg, PrefStore prefs)
{
    static readonly string[] MediaExt = [".mp4", ".mkv", ".webm", ".mov", ".avi", ".m4v", ".mp3", ".m4a", ".wav", ".flac", ".ogg", ".ts", ".aac"];
    readonly bool allowPrivate = cfg["VideoTranslator:Download:AllowPrivate"] == "true"; // tests with a local fake server only
    /// <summary>VideoTranslator:Download:MaxMb, default 4000 MB (the largest upload the portal allows).</summary>
    readonly long maxMb = long.TryParse(cfg["VideoTranslator:Download:MaxMb"], out var mb) && mb > 0 ? mb : 4000;
    /// <summary>A look at a link (probe, channel list) ends after this many seconds; VideoTranslator:Download:LookSeconds overrides it (tests).</summary>
    public const int LookSeconds = 240;
    readonly int lookSeconds = int.TryParse(cfg["VideoTranslator:Download:LookSeconds"], out var ls) && ls > 0 ? ls : LookSeconds;
    /// <summary>A direct download ends when the server sends nothing for this many seconds; VideoTranslator:Download:StallSeconds overrides it (tests).</summary>
    readonly int stallSeconds = int.TryParse(cfg["VideoTranslator:Download:StallSeconds"], out var st) && st > 0 ? st : 120;
    string? ffmpeg;
    // only protocols whose connections go through --proxy (yt-dlp's own HTTP, ffmpeg via http_proxy): rtmp, rtsp, mms, ftp would connect directly
    const string Proto = "[protocol~='^(https?|m3u8(_native)?|http_dash_segments(_generator)?|f4m|ism)$']";
    const string Formats = $"bv*{Proto}+ba{Proto}/b{Proto}";
    /// <summary>Prefs value: the full path of a Netscape cookies.txt the user exported, handed to yt-dlp as --cookies. Never read by the app.</summary>
    public const string CookiesPref = "vt-dl-cookies";
    // sites that only have these: repacked without re-encoding into a container of MediaExt, else the finished download is not found
    const string Remux = "flv>mkv/ts>mkv/3gp>mkv/mpg>mkv/mpeg>mkv/wmv>mkv/opus>ogg/aac>m4a";
    HttpClient? http;
    HttpClient Http => http ??= Client();

    static Exception Internal() => new HttpRequestException("Link trỏ tới địa chỉ nội bộ, không được tải").With("LINK_POINTS_TO_INTERNAL_ADDRESS");
    // HttpClient wraps what the connect check throws; the page scan (Crawler) has its own code for the same refusal
    static bool IsInternal(Exception? e)
    {
        for (; e is not null; e = e.InnerException) if (e.Data["i18n.code"] as string is "LINK_POINTS_TO_INTERNAL_ADDRESS" or "INTERNAL_ADDRESS_NOT_ALLOWED_READ") return true;
        return false;
    }
    Exception TooLarge() => new InvalidDataException($"File tải về lớn hơn giới hạn {maxMb} MB").With("DOWNLOAD_FILE_LARGER_THAN_LIMIT", maxMb.ToString());
    static Exception NoVideo() => new Exception("Không tìm thấy video trên trang này (trang tự dựng bằng trình duyệt hoặc cần đăng nhập)").With("NO_VIDEO_FOUND_ON_PAGE");
    static Exception NeedsLogin() => new Exception("Trang này cần đăng nhập hoặc cookies mới: xuất file cookies.txt từ trình duyệt đang đăng nhập rồi chọn nó ở trang Tải video").With("LINK_NEEDS_LOGIN_COOKIES");

    HttpClient Client() => new(new SocketsHttpHandler
    {
        UseProxy = false, // through a proxy the check below would see the proxy's address (Crawler.Client)
        // checked at connect time: redirects and a name that resolves differently the second time are caught too
        ConnectCallback = async (ctx, ct) =>
            new NetworkStream(await Crawler.ConnectPublicAsync(ctx.DnsEndPoint.Host, ctx.DnsEndPoint.Port, allowPrivate, ct) ?? throw Internal(), true),
    }) { Timeout = Timeout.InfiniteTimeSpan };

    /// <summary>
    /// The early, clear refusal: every address of the link's host must be public. What enforces it is the connect-time
    /// check (ConnectCallback, and GuardProxy for yt-dlp), which also covers redirects and a name that changes.
    /// </summary>
    async Task CheckHostAsync(Uri url, CancellationToken ct)
    {
        if (allowPrivate) return;
        IPAddress[] ips;
        try { ips = await Crawler.ResolveAsync(url.IdnHost, ct); }
        catch (SocketException e) { throw new Exception("Tải lỗi: " + e.Message).With("DOWNLOAD_FAILED_2", e.Message); } // fail closed: nothing to check, nothing to fetch
        catch (ArgumentException) { throw Internal(); } // 0.0.0.0 / ::, the unspecified address
        if (ips.Length == 0 || !ips.All(Crawler.IsPublic)) throw Internal();
    }

    /// <summary>A cookies.txt path is a full local file path (no network share, no ".."); null when fine.</summary>
    public static I18nText? CheckCookies(string path)
    {
        if (!LocalPath.Ok(path) || path.Split('\\', '/').Contains("..")) return I18n.Of("INVALID_COOKIES_PATH", "Đường dẫn file cookies không hợp lệ (cần đường dẫn đầy đủ trên máy này)");
        if (Directory.Exists(path)) return I18n.Of("FILE_REQUIRED_NOT_FOLDER", "Cần một file, không phải thư mục");
        return File.Exists(path) ? null : I18n.Of("COOKIES_FILE_NOT_FOUND", "Không tìm thấy file cookies");
    }

    /// <summary>--cookies with a copy of the user's file in the run's own folder when one is set; checked again at every run, the file may have moved since.</summary>
    string[] CookieArgs(string work)
    {
        var path = prefs.Values().GetValueOrDefault(CookiesPref);
        if (string.IsNullOrEmpty(path)) return [];
        if (CheckCookies(path) is { } bad) throw new Exception(bad.Text).With(bad);
        // yt-dlp writes its cookie jar back on exit: runs at once on the user's own file would rewrite it under each other
        var copy = Path.Combine(work, "cookies.txt");
        File.Copy(path, copy);
        File.SetAttributes(copy, FileAttributes.Normal); // a read-only file gives a read-only copy: yt-dlp fails on it and it could not be deleted
        return ["--cookies", copy];
    }

    /// <summary>
    /// The one place yt-dlp's arguments are built, for the probe and the download alike, so both see the same video.
    /// No user config (it could read a browser's cookies or set another proxy); one video, even from a playlist link.
    /// </summary>
    async Task<List<string>> YtDlpArgs(Uri url, GuardProxy? guard, string[] mode, string work)
    {
        List<string> a = ["-m", "yt_dlp", "--ignore-config", .. JsRuntime() ?? Array.Empty<string>(), .. guard is null ? Array.Empty<string>() : ["--proxy", guard.Url], .. CookieArgs(work),
            "--no-playlist", "--playlist-items", "1", "-f", Formats, "--ffmpeg-location", await FfmpegAsync(), .. mode, "--", url.ToString()];
        return a;
    }

    const string WorkPrefix = "vt-ytdlp-";
    // at the start: a server killed or a PC switched off in the middle of a run left the folder with the cookies copy
    readonly Task swept = Task.Run(async () =>
    {
        // again until the folders are gone: the dead server's yt-dlp may still run in one, and writes the cookies back when it ends
        for (var i = 0; i < 360; i++, await Task.Delay(10_000))
        {
            var left = Directory.GetDirectories(Path.GetTempPath(), WorkPrefix + "*")
                .Where(d => int.TryParse(Path.GetFileName(d)[WorkPrefix.Length..].Split('-')[0], out var pid) && !OtherServer(pid)).ToList();
            foreach (var dir in left)
                try { Directory.Delete(dir, true); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { }
            if (!left.Any(Directory.Exists)) return;
        }
    });

    /// <summary>The folder's owner still runs. A program that got a dead server's number has another name; our own number is never handed on.</summary>
    static bool OtherServer(int pid)
    {
        if (pid == Environment.ProcessId) return true;
        try { using var p = Process.GetProcessById(pid); using var me = Process.GetCurrentProcess(); return p.ProcessName == me.ProcessName; }
        catch (Exception e) when (e is ArgumentException or InvalidOperationException) { return false; }
    }

    /// <summary>
    /// Runs yt-dlp through the guard and turns its failures into the coded errors; scan: the failure was yt-dlp not knowing the page.
    /// look: a probe or a channel list, which ends after lookSeconds (a download has no limit, its job can be cancelled).
    /// </summary>
    async Task<Proc.Result> YtDlpAsync(Uri url, string[] mode, CancellationToken ct, bool look = false)
    {
        // yt-dlp follows redirects and resolves names itself: all its connections go through the guard
        using var guard = allowPrivate ? null : GuardProxy.Start();
        // an empty folder of its own as working folder (python -m puts it on sys.path), also holding the cookies copy; -o paths are absolute
        var work = Directory.CreateTempSubdirectory($"{WorkPrefix}{Environment.ProcessId}-").FullName;
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        if (look) limit.CancelAfter(TimeSpan.FromSeconds(lookSeconds));
        try { return await RunAsync(runner.Python, [.. await YtDlpArgs(url, guard, mode, work)], work, limit.Token); }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            const string program = "yt-dlp";
            throw new TimeoutException($"{program} không trả lời sau {lookSeconds} giây").With("PROGRAM_DID_NOT_ANSWER_AFTER_SECONDS", program, lookSeconds.ToString());
        }
        catch (Exception e) when (guard?.Refused == true && !ct.IsCancellationRequested && e is not InvalidDataException) { throw Internal(); }
        // without a runtime yt-dlp still tries (fewer formats): only a failure points to the part
        catch (Exception e) when (JsRuntime() is null && IsYoutube(url) && !ct.IsCancellationRequested && e is not InvalidDataException)
        {
            throw new Exception(JobRunner.MissingPart(JobRunner.YoutubeName).Text).With(JobRunner.MissingPart(JobRunner.YoutubeName));
        }
        finally
        {
            await DeleteFolder(work); // the cookies copy holds session cookies: never left behind
        }
    }

    /// <summary>Deletes a folder; a yt-dlp just killed may hold its files a moment.</summary>
    internal static async Task DeleteFolder(string dir)
    {
        for (var i = 0; i < 6 && Directory.Exists(dir); i++)
            try { Directory.Delete(dir, true); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { await Task.Delay(500, CancellationToken.None); }
    }

    // yt-dlp's last error line: a site that wants a login or fresh cookies, or a page none of its site extractors knows
    static readonly Regex Login = new(@"cookies|log ?in\b|sign ?in|authenticat|registered users|members[- ]only|premium", RegexOptions.IgnoreCase);
    static bool Unknown(string detail) => detail.Contains("Unsupported URL") || detail.Contains("[generic]");

    public async Task<string> FetchAsync(Uri url, string dir, Action<I18nText> step, CancellationToken ct = default) =>
        (await DownloadAsync(url, dir, step, false, ct)).File;

    /// <summary>
    /// Downloads one video: a media file directly, a page through yt-dlp; with scan, a page yt-dlp does not know is read for
    /// the video it names (a product page) and that address is downloaded the same way, checked again.
    /// Info: what yt-dlp said about the video (title, extractor_key, duration), null for a plain file.
    /// </summary>
    public async Task<(string File, JsonObject? Info, Uri Source)> DownloadAsync(Uri url, string dir, Action<I18nText> step, bool scan, CancellationToken ct = default)
    {
        Directory.CreateDirectory(dir);
        if (scan) url = DownloadLinks.Unwrap(url);
        await CheckHostAsync(url, ct);
        JsonObject? info = null;
        var direct = await IsDirectMediaAsync(url, ct);
        if (direct)
        {
            step(I18n.Of("DOWNLOADING_VIDEO", "Đang tải video"));
            direct = await HttpGetAsync(url, dir, ct);
        }
        if (!direct)
        {
            step(I18n.Of("DOWNLOADING_VIDEO_FROM_PAGE", "Đang tải video từ trang"));
            try
            {
                // --no-quiet: -O would silence the max-filesize notice RunAsync looks for
                var run = await YtDlpAsync(url, ["--restrict-filenames", "--merge-output-format", "mp4", "--remux-video", Remux, "--max-filesize", maxMb + "M", "-o", Path.Combine(dir, "%(title).80B.%(ext)s"),
                    "--no-simulate", "--no-quiet", "--no-progress", "-O", "after_move:%(.{title,extractor_key,duration})j"], ct);
                info = LastJson(run.Output);
                // what yt-dlp stored is the other server's file all the same (a page's one video, taken as it came): checked and copied like a direct download
                if (Media(dir) is { } got)
                {
                    File.Move(got, Path.Combine(dir, Raw));
                    await CleanAsync(dir, Path.GetFileName(got), ct);
                }
            }
            catch (Exception e) when (scan && !ct.IsCancellationRequested && I18n.From(e) is { Code: "DOWNLOAD_FAILED_2", Args: [var detail, ..] } && Unknown(detail))
            {
                var (page, title, videos) = await ScanAsync(url, step, ct);
                if (videos.Count == 0) throw NoVideo();
                var found = await DownloadAsync(new Uri(videos[0]), dir, step, false, ct);
                // the page names the product; the video's own name is often a hash
                return found with { Source = page, Info = new JsonObject { ["title"] = title != "" ? title : found.Info?["title"]?.ToString(), ["extractor_key"] = page.Host } };
            }
        }
        return (Media(dir) ?? throw new Exception("Không tìm thấy file video sau khi tải").With("VIDEO_FILE_NOT_FOUND_AFTER_DOWNLOAD"), info, url);
    }

    /// <summary>The download in a job's folder: its largest media file.</summary>
    static string? Media(string dir) => Directory.GetFiles(dir).Where(f => MediaExt.Contains(Path.GetExtension(f).ToLowerInvariant()))
        .OrderByDescending(f => new FileInfo(f).Length).FirstOrDefault();

    async Task<(Uri Page, string Title, List<string> Videos)> ScanAsync(Uri url, Action<I18nText> step, CancellationToken ct)
    {
        step(I18n.Of("LOOKING_FOR_VIDEO_ON_PAGE", "Đang tìm video trong trang"));
        try { return await Crawler.FindVideos(url, allowPrivate, ct); }
        catch (Exception e) when (IsInternal(e)) { throw Internal(); }
        catch (Exception e) when (!ct.IsCancellationRequested) { throw NoVideo(); } // blocked, gone, not a page, too slow: nothing readable
    }

    static JsonObject? LastJson(string output)
    {
        foreach (var line in output.Split('\n').Reverse().Select(l => l.Trim()).Where(l => l.StartsWith('{')))
            try { return JsonNode.Parse(line) as JsonObject; } catch (System.Text.Json.JsonException) { }
        return null;
    }

    /// <summary>
    /// What one link holds, without downloading it: a media file, a video yt-dlp knows (site, title, length, playlist or not),
    /// or the videos a page names. An affiliate redirect link is opened at the product address it carries.
    /// </summary>
    public async Task<List<ProbeItem>> ProbeAsync(Uri link, CancellationToken ct)
    {
        var url = DownloadLinks.Unwrap(link);
        await CheckHostAsync(url, ct);
        if (await IsDirectMediaAsync(url, ct))
            return [new(link.AbsoluteUri, url.AbsoluteUri, url.AbsoluteUri, url.Host, Path.GetFileName(Uri.UnescapeDataString(url.AbsolutePath)), null, null, false, "file")];
        try
        {
            var j = LastJson((await YtDlpAsync(url, ["--simulate", "--flat-playlist", "--dump-single-json"], ct, look: true)).Output)
                ?? throw new Exception("Tải lỗi: " + "yt-dlp").With("DOWNLOAD_FAILED_2", "yt-dlp");
            var playlist = j["_type"]?.ToString() == "playlist";
            return [new(link.AbsoluteUri, url.AbsoluteUri, j["webpage_url"]?.ToString() ?? url.AbsoluteUri, j["extractor_key"]?.ToString() ?? url.Host, j["title"]?.ToString() ?? "",
                j["duration"] is JsonValue d && d.TryGetValue<double>(out var s) ? s : null, j["thumbnail"]?.ToString(), playlist, "yt-dlp")];
        }
        catch (Exception e) when (!ct.IsCancellationRequested && I18n.From(e) is { Code: "DOWNLOAD_FAILED_2", Args: [var detail, ..] } && Unknown(detail))
        {
            var (page, title, videos) = await ScanAsync(url, _ => { }, ct);
            if (videos.Count == 0) throw NoVideo();
            return [.. videos.Select(v => new ProbeItem(link.AbsoluteUri, v, page.AbsoluteUri, page.Host, title, null, null, false, "page"))];
        }
    }

    /// <summary>
    /// The newest entries of a channel or playlist, yt-dlp's flat list (nothing downloaded), through the same arguments and guard.
    /// The options after YtDlpArgs' own win: a playlist, its first items (yt-dlp merges overlapping ranges, each entry once).
    /// </summary>
    public async Task<JsonObject> ListAsync(Uri url, int items, CancellationToken ct)
    {
        await CheckHostAsync(url, ct);
        // a playlist (?list=) keeps its own order, often oldest first: its last items too. A channel tab or a feed lists
        // newest first, and asking for its tail would page through the whole channel
        var range = "1:" + items + (System.Web.HttpUtility.ParseQueryString(url.Query)["list"] is not null ? ",-" + items + ":" : "");
        var j = LastJson((await YtDlpAsync(url, ["--yes-playlist", "--playlist-items", range, "--simulate", "--flat-playlist", "--dump-single-json"], ct, look: true)).Output)
            ?? throw new Exception("Tải lỗi: " + "yt-dlp").With("DOWNLOAD_FAILED_2", "yt-dlp");
        if (j["_type"]?.ToString() != "playlist") throw new Exception("Link này không phải kênh hay danh sách phát").With("NOT_A_CHANNEL_OR_PLAYLIST");
        return j;
    }

    /// <summary>yt-dlp's JavaScript runtime for YouTube: the downloaded part, a deno on PATH (yt-dlp's default), else node (must be named); null when none.</summary>
    string[]? JsRuntime()
    {
        if (File.Exists(runner.DenoExe)) return ["--js-runtimes", "deno:" + runner.DenoExe];
        if (OnPath("deno.exe")) return [];
        return OnPath("node.exe") ? ["--js-runtimes", "node"] : null;
    }

    static bool OnPath(string exe) => (Environment.GetEnvironmentVariable("PATH") ?? "").Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries)
        .Any(d => { try { return File.Exists(Path.Combine(d.Trim('"'), exe)); } catch (ArgumentException) { return false; } });

    internal static bool IsYoutube(Uri url) => url.Host.ToLowerInvariant() is var h
        && (h is "youtu.be" or "youtube.com" or "youtube-nocookie.com" || h.EndsWith(".youtube.com") || h.EndsWith(".youtube-nocookie.com"));

    async Task<bool> IsDirectMediaAsync(Uri url, CancellationToken ct)
    {
        if (MediaExt.Contains(Path.GetExtension(url.AbsolutePath).ToLowerInvariant())) return true;
        try
        {
            using var req = new HttpRequestMessage(HttpMethod.Head, url);
            using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
            limit.CancelAfter(TimeSpan.FromSeconds(30));
            using var res = await Http.SendAsync(req, limit.Token);
            var type = res.Content.Headers.ContentType?.MediaType ?? "";
            return (type.StartsWith("video/") || type.StartsWith("audio/")) && !NotAFile(type);
        }
        catch (Exception e) when (IsInternal(e)) { throw Internal(); } // never handed on to yt-dlp, which would follow the redirect
        catch when (!ct.IsCancellationRequested) { return false; }
    }

    /// <summary>What a browser shows or a player reads further, whatever the address ends with: a web page, an HLS playlist. yt-dlp's work.</summary>
    static bool NotAFile(string type) => type.Contains("html", StringComparison.OrdinalIgnoreCase) || type.Contains("mpegurl", StringComparison.OrdinalIgnoreCase);

    /// <summary>False, with nothing stored, when the address answers with a page or a playlist.</summary>
    async Task<bool> HttpGetAsync(Uri url, string dir, CancellationToken ct)
    {
        // a silent server would hold one of the two download places for good: the limit starts again with every piece that comes
        using var stall = CancellationTokenSource.CreateLinkedTokenSource(ct);
        stall.CancelAfter(TimeSpan.FromSeconds(stallSeconds));
        string? name;
        try { name = await HttpGetAsync(url, dir, stall); }
        catch (OperationCanceledException) when (!ct.IsCancellationRequested)
        {
            throw new TimeoutException($"{url.Host} không trả lời sau {stallSeconds} giây").With("PROGRAM_DID_NOT_ANSWER_AFTER_SECONDS", url.Host, stallSeconds.ToString());
        }
        if (name is null) return false;
        await CleanAsync(dir, name, ct); // the server is done: no longer under the stall limit
        return true;
    }

    /// <summary>
    /// The other server's file is a stranger's, like a visitor's upload (Portal): what it holds must be a kind of media we know,
    /// whatever its name and Content-Type say, and only our own copy of its pictures and sound is kept (JobRunner.CleanUpload).
    /// A playlist under a video's name would have ffmpeg open the files it lists, on this machine too.
    /// </summary>
    async Task CleanAsync(string dir, string name, CancellationToken ct)
    {
        string raw = Path.Combine(dir, Raw), file = "";
        try
        {
            var head = new byte[64 * 1024]; // as much as untrusted.py reads: an MPEG-TS packet is 188 bytes, an MP3 may start after junk
            int got;
            using (var peek = File.OpenRead(raw)) got = JobRunner.ReadHead(peek, head);
            // the name's own kind when the content agrees, else the kind the content is (an address without a name was called .mp4)
            var ext = MediaExt.Prepend(Path.GetExtension(name).ToLowerInvariant()).FirstOrDefault(e => JobRunner.MediaFormat(head.AsSpan(0, got), e) is not null)
                ?? throw new InvalidDataException("Loại file không được hỗ trợ").With("UNSUPPORTED_FILE_TYPE");
            File.Move(raw, raw += ext); // the check is made again there, by this extension
            // kinds the rest of the application lists as video or sound: .ts and .aac are kept in a container it knows
            file = Path.Combine(dir, Path.GetFileNameWithoutExtension(name) + ext switch { ".m4v" => ".mp4", ".ts" => ".mkv", ".aac" => ".m4a", _ => ext });
            if (!await runner.CleanUpload(raw, file, ct))
            {
                // our copy is about as large as the file: when the disk cannot hold what is left of it, that is why it failed
                if (FreeSpace(dir) < new FileInfo(raw).Length - (File.Exists(file) ? new FileInfo(file).Length : 0))
                    throw new IOException("Không đủ chỗ trống trên ổ đĩa").With("NOT_ENOUGH_DISK_SPACE");
                throw new InvalidDataException("Loại file không được hỗ trợ").With("UNSUPPORTED_FILE_TYPE");
            }
        }
        catch { Drop(file); throw; }
        finally { Drop(raw); }
    }

    long FreeSpace(string dir) => runner.FreeSpace(dir);

    const string Raw = ".raw"; // the file as it arrived, gone once our copy is made
    static void Drop(string file)
    {
        try { if (file != "") File.Delete(file); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // an ffmpeg just killed may hold it a moment: the job's folder is deleted after a failure
    }

    /// <summary>The name to store it under, the bytes in dir/Raw; null, with nothing stored, when it is not a file.</summary>
    async Task<string?> HttpGetAsync(Uri url, string dir, CancellationTokenSource stall)
    {
        var ct = stall.Token;
        HttpResponseMessage res;
        try { res = await Http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, ct); }
        catch (HttpRequestException e) when (IsInternal(e)) { throw Internal(); }
        using var _ = res;
        res.EnsureSuccessStatusCode();
        if (NotAFile(res.Content.Headers.ContentType?.MediaType ?? "")) return null;
        var max = maxMb * 1_000_000;
        if (res.Content.Headers.ContentLength > max) throw TooLarge();
        // the file, then our clean copy of it (CleanAsync), about as large: refused before a byte is written when both cannot fit
        if (res.Content.Headers.ContentLength is long length && FreeSpace(dir) < 2 * length) throw new IOException(JobRunner.NoSpace.Text).With(JobRunner.NoSpace);
        var name = Path.GetFileName(res.Content.Headers.ContentDisposition?.FileName?.Trim('"') ?? Uri.UnescapeDataString(url.AbsolutePath));
        // the other server's name must not bring an .exe, .py or .lnk: anything but media is called .mp4 (CleanAsync looks at what it is)
        if (!MediaExt.Contains(Path.GetExtension(name).ToLowerInvariant())) name = Path.GetFileNameWithoutExtension(name) + ".mp4";
        if (Path.GetFileNameWithoutExtension(name).Trim() == "") name = "video.mp4";
        name = VtCore.SafeFilename(name); // the name comes from the other server
        var file = Path.Combine(dir, Raw);
        try
        {
            await using var fs = File.Create(file);
            await using var body = await res.Content.ReadAsStreamAsync(ct);
            var buf = new byte[81920];
            for (int n; (n = await body.ReadAsync(buf, ct)) > 0;)
            {
                if (fs.Length + n > max) throw TooLarge(); // the length the server announced may be missing or false
                if (runner.TestDiskFree is { } free && fs.Length + n > free)
                {
                    await fs.WriteAsync(buf.AsMemory(0, (int)Math.Max(0, free - fs.Length)), ct);
                    throw JobRunner.DiskFull();
                }
                await fs.WriteAsync(buf.AsMemory(0, n), ct);
                stall.CancelAfter(TimeSpan.FromSeconds(stallSeconds));
            }
        }
        catch { File.Delete(file); throw; } // too large, cancelled, cut off: half a video is of no use
        return name;
    }

    public async Task<string> FfmpegAsync() // the ffmpeg bundled with imageio-ffmpeg, same one the pipeline uses
    {
        if (ffmpeg is { } known && File.Exists(known)) return known; // asked of Python once per process; again if an update moved it
        var run = await Proc.RunAsync(new ProcessStartInfo(runner.Python, ["-c", "import imageio_ffmpeg;print(imageio_ffmpeg.get_ffmpeg_exe())"]), TimeSpan.FromMinutes(2));
        if (run.Code != 0) throw new Exception("Tải lỗi: " + (run.LastError ?? $"exit {run.Code}")).With("DOWNLOAD_FAILED_2", run.LastError ?? $"exit {run.Code}");
        return ffmpeg = run.Output.Trim();
    }

    async Task<Proc.Result> RunAsync(string exe, string[] args, string cwd, CancellationToken ct)
    {
        // UTF-8 both ways: titles in Chinese, Japanese, Vietnamese come back intact
        var psi = new ProcessStartInfo(exe, args) { WorkingDirectory = cwd, StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8 };
        psi.Environment["PYTHONIOENCODING"] = "utf-8";
        foreach (var name in psi.Environment.Keys.Where(k => k.Equals("no_proxy", StringComparison.OrdinalIgnoreCase)).ToList())
            psi.Environment.Remove(name); // would let a host skip --proxy
        var run = await Proc.RunAsync(psi, ct);
        // shortcut: yt-dlp checks --max-filesize only against a length the server announces, not for HLS/DASH fragments; a byte watch on the folder if that matters
        if (run.Output.Contains("max-filesize") || run.Error.Contains("max-filesize")) throw TooLarge();
        if (run.Code != 0)
        {
            var detail = Regex.Replace(run.LastError ?? $"exit {run.Code}", @"//[^@\s/]*@", "//***@"); // a proxy address in an error carries the guard's password
            if (detail.StartsWith("ERROR") && !Unknown(detail) && Login.IsMatch(detail)) throw NeedsLogin();
            if (JobRunner.SaysDiskFull(detail)) throw new IOException(JobRunner.NoSpace.Text).With(JobRunner.NoSpace); // its .part files go with the job's folder
            throw new Exception("Tải lỗi: " + detail).With("DOWNLOAD_FAILED_2", detail);
        }
        return run;
    }
}
