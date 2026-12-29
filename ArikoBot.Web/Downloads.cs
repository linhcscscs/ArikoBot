using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

/// <summary>Links in what the user pasted: one per line, or the share text a video app copies ("复制打开抖音，看看【…】 https://v.douyin.com/x/ …").</summary>
public static class DownloadLinks
{
    public const int Max = 20; // each link starts a Python process to look at it
    static readonly TimeSpan Rx = TimeSpan.FromSeconds(2);
    // an address ends at a space, a quote, or punctuation of Chinese / Japanese text, which apps glue to it
    static readonly Regex Url = new(@"https?://[^\s<>""'，。！？、；：（）【】《》「」『』…“”‘’]+", RegexOptions.IgnoreCase, Rx);
    static readonly Regex Bv = new(@"(?<![0-9A-Za-z])BV1[0-9A-Za-z]{9}(?![0-9A-Za-z])", RegexOptions.None, Rx);

    /// <summary>Every http(s) address in the text, in order and once, trailing punctuation dropped; a bare Bilibili BV id becomes its video page.</summary>
    public static List<string> Find(string text)
    {
        var found = new List<string>();
        void Add(string s) { if (Crawler.IsWebUrl(s, out var u) && !found.Contains(u.AbsoluteUri)) found.Add(u.AbsoluteUri); }
        try
        {
            foreach (Match m in Url.Matches(text)) Add(m.Value.TrimEnd('.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"', '>'));
            foreach (Match m in Bv.Matches(Url.Replace(text, " "))) Add("https://www.bilibili.com/video/" + m.Value);
        }
        catch (RegexMatchTimeoutException) { return []; } // a paste too long to read: every caller answers "no link found"
        return found;
    }

    static readonly string[] Carriers = ["origin_link", "url", "u", "link", "target", "dest", "destination", "redirect", "redirect_url", "to"];

    /// <summary>An affiliate redirect link (s.shopee.vn/an_redir?origin_link=…, a network's …?url=…) opens at the product address it carries; others stay as they are.</summary>
    public static Uri Unwrap(Uri link)
    {
        var query = System.Web.HttpUtility.ParseQueryString(link.Query);
        foreach (var name in Carriers)
            if (query[name] is { } v && Crawler.IsWebUrl(v, out var inner) && inner != link) return inner;
        return link;
    }
}

/// <summary>Download jobs: one link per job, kept under data/ID/out with the same status, cancel and history as every other job.</summary>
public partial class JobRunner
{
    static readonly SemaphoreSlim DownloadSlots = new(2); // a long list must not open dozens of connections at once
    /// <summary>Downloads queued or running at once, at most; VideoTranslator:Download:MaxQueued overrides it (tests).</summary>
    public const int MaxDownloads = 100;
    int downloadsActive;
    public int DownloadLimit => int.TryParse(cfg["VideoTranslator:Download:MaxQueued"], out var n) && n > 0 ? n : MaxDownloads;
    /// <summary>How many more downloads may start now.</summary>
    public int DownloadRoom => Math.Max(0, DownloadLimit - Volatile.Read(ref downloadsActive));

    /// <summary>data/ID/download.json: what was asked (and, once done, what came), so the list can tell downloads from other jobs.</summary>
    public string DownloadInfo(string jid) => Path.Combine(DataDir, jid, "download.json");

    /// <summary>Queues one download; throws DOWNLOAD_QUEUE_FULL when DownloadLimit downloads are queued or running already.</summary>
    public Job StartDownload(string jid, Uri url)
    {
        if (Interlocked.Increment(ref downloadsActive) > DownloadLimit)
        {
            Interlocked.Decrement(ref downloadsActive);
            throw new InvalidOperationException($"Đã có {DownloadLimit} lượt tải đang chờ hoặc đang chạy, thử lại sau").With("DOWNLOAD_QUEUE_FULL", DownloadLimit.ToString());
        }
        var job = new Job { Id = jid, Status = "queued", Stem = url.Host };
        job.SetStep("WAITING_IN_QUEUE", "Đang chờ tới lượt");
        var meta = new JsonObject { ["url"] = url.AbsoluteUri };
        try
        {
            Directory.CreateDirectory(Path.Combine(DataDir, jid));
            SafeFile.Write(DownloadInfo(jid), meta.ToJsonString());
        }
        catch { Interlocked.Decrement(ref downloadsActive); throw; }
        Jobs[jid] = job;
        _ = Task.Run(async () =>
        {
            var held = false;
            try
            {
                await DownloadSlots.WaitAsync(job.Cancel.Token);
                held = true;
                job.Status = "running";
                var outDir = Path.Combine(DataDir, jid, "out");
                string file; JsonObject? info; Uri source;
                try { (file, info, source) = await sp.GetRequiredService<Downloader>().DownloadAsync(url, outDir, job.SetStep, true, job.Cancel.Token); }
                catch { await Downloader.DeleteFolder(outDir); throw; } // yt-dlp's .part files, up to gigabytes: another try is another job and never takes them up
                var title = info?["title"]?.ToString() is { Length: > 0 } t ? t : Path.GetFileNameWithoutExtension(file);
                // yt-dlp writes ASCII names (Chinese titles turn into "_"): the file takes the title back
                var named = Path.Combine(outDir, VtCore.SafeFilename((title.Length > 80 ? title[..80] : title).Trim()) + Path.GetExtension(file));
                if (!named.Equals(file, StringComparison.OrdinalIgnoreCase) && !File.Exists(named) && Path.GetFileNameWithoutExtension(named).Trim('_', ' ', '.') != "") { File.Move(file, named); file = named; }
                double? seconds = info?["duration"] is JsonValue d && d.TryGetValue<double>(out var s) ? s : null;
                if (seconds is null) try { seconds = await InputMinutes(file) * 60; } catch (Exception) { } // best effort: a file ffmpeg cannot read has no length
                meta["page"] = source.AbsoluteUri;
                meta["site"] = info?["extractor_key"]?.ToString() ?? source.Host;
                meta["title"] = title;
                meta["duration"] = seconds is { } x ? JsonValue.Create(Math.Round(x, 1)) : null;
                meta["size"] = new FileInfo(file).Length;
                meta["file"] = Path.GetFileName(file);
                SafeFile.Write(DownloadInfo(jid), meta.ToJsonString());
                job.Stem = title;
                job.Files = new() { ["video"] = Path.GetFileName(file) }; // "video": the Post page and NextSteps take it like a translated one
                job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done";
            }
            catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.SetStep("CANCELLED", "Đã huỷ"); job.Status = "error"; }
            catch (Exception e) { job.SetError(e); job.SetStep("ERROR_2", "Lỗi"); job.Status = "error"; }
            finally { if (held) DownloadSlots.Release(); Interlocked.Decrement(ref downloadsActive); }
            Save(job);
        });
        return job;
    }

    /// <summary>The download jobs, newest first, with what download.json knows about each.</summary>
    public IEnumerable<object> Downloads() => Jobs.Values.Where(j => !j.Guest && File.Exists(DownloadInfo(j.Id))).OrderByDescending(j => j.Created).Select(j =>
    {
        JsonObject m;
        try { m = JsonNode.Parse(File.ReadAllText(DownloadInfo(j.Id))) as JsonObject ?? []; }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or JsonException) { m = []; } // access denied: SafeFile.Write's File.Move is replacing it right now
        var file = j.Files.GetValueOrDefault("video");
        // a field of another type (a hand edit, an older version) is left empty: it must not stop the whole list
        string? Text(string k) => m[k] is JsonValue v && v.TryGetValue<string>(out var s) ? s : null;
        T? Number<T>(string k) where T : struct => m[k] is JsonValue v && v.TryGetValue<T>(out var n) ? n : null;
        return new
        {
            id = j.Id, status = j.Status, step = j.Step, stepCode = j.StepCode, stepArgs = j.StepArgs, error = j.Error, errorCode = j.ErrorCode, errorArgs = j.ErrorArgs,
            url = Text("url"), page = Text("page"), site = Text("site"), title = Text("title"), duration = Number<double>("duration"), size = Number<long>("size"),
            file, path = file is null ? null : Path.Combine(DataDir, j.Id, "out", file), created = j.Created,
        };
    });
}
