using System.Diagnostics;
using System.Globalization;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;

/// <summary>Title shown big on the first picture; Lines spread over the pictures in order. Tts "" = silent video with on-screen text only.</summary>
public record ProductVideoOptions(string Title, string[] Lines, string Format, double Seconds, string Tts, string? Voice, string Lang);

/// <summary>
/// "Video sản phẩm": a short video from product pictures and a selling text, made with ffmpeg only.
/// Each picture is fitted without distortion over a blurred copy of itself, slowly zoomed or panned, cross-faded to the next;
/// the text is drawn by libass (big, outlined, inside safe margins); an optional narration comes from the script reader.
/// </summary>
public static class ProductVideo
{
    public const int MinPictures = 2, MaxPictures = 12, MaxLineChars = 200, MaxTextChars = 3000;
    public const long MaxPictureBytes = 15_000_000, MaxMusicBytes = 50_000_000, MaxProposedBytes = 5_000_000;
    public const double Fade = 0.5, Lead = 0.3, Tail = 0.5, MinShow = 2.0;
    const int Fps = 30;
    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;
    static readonly TimeSpan Rx = TimeSpan.FromSeconds(2);

    public static (int W, int H) Size(string format) => format switch { "1:1" => (1080, 1080), "16:9" => (1920, 1080), _ => (1080, 1920) };

    /// <summary>Most pixels a picture may have: a file of a few bytes can announce a picture that fills the memory when ffmpeg opens it.
    /// A phone's 64-megapixel photo passes.</summary>
    public const ulong MaxPixels = 100_000_000;
    public const int PictureHead = 1 << 20; // a JPEG says its size after its EXIF and colour profile

    /// <summary>File extension of a picture judged by its header (rust/vtcore; GIF here); null when it is none ffmpeg should be given.
    /// TooLarge: a picture, of more than MaxPixels.</summary>
    public static (string? Ext, bool TooLarge) Picture(ReadOnlySpan<byte> b)
    {
        if (b.StartsWith("GIF87a"u8) || b.StartsWith("GIF89a"u8))
        {
            if (b.Length < 10) return (null, false);
            ulong w = (ulong)(b[6] | b[7] << 8), h = (ulong)(b[8] | b[9] << 8);
            return w == 0 || h == 0 ? (null, false) : w * h > MaxPixels ? (null, true) : (".gif", false);
        }
        return VtCore.ImageFormat(b, MaxPixels) is { } kind ? ("." + kind, false) : (null, VtCore.ImageFormat(b, ulong.MaxValue) is not null);
    }

    public static string? ImageExt(ReadOnlySpan<byte> b) => Picture(b).Ext;

    /// <summary>The ffmpeg demuxer for a picture stored under the extension Picture gave: ffmpeg is told what the file is, it does not look.</summary>
    static string[] PictureInput(string file) => Path.GetExtension(file) switch
    {
        ".jpg" => ["-f", "jpeg_pipe", "-i", file], ".png" => ["-f", "png_pipe", "-i", file], ".webp" => ["-f", "webp_pipe", "-i", file],
        ".bmp" => ["-f", "bmp_pipe", "-i", file], ".gif" => ["-f", "gif", "-i", file], _ => ["-i", file],
    };

    static string Clean(string s) => Regex.Replace(s, @"\s+", " ", RegexOptions.None, Rx).Trim();

    /// <summary>Text per picture: one line each while there are enough pictures, else consecutive lines grouped. "" = no text on that picture.</summary>
    public static string[] Slots(string title, IEnumerable<string> lines, int pictures)
    {
        var all = new[] { title }.Concat(lines).Select(Clean).Where(x => x != "").ToList();
        var slots = new string[pictures];
        for (int i = 0; i < pictures; i++)
            slots[i] = all.Count <= pictures ? (i < all.Count ? all[i] : "") : string.Join("\n", all.Skip(i * all.Count / pictures).Take((i + 1) * all.Count / pictures - i * all.Count / pictures));
        return slots;
    }

    /// <summary>
    /// What the voice reads for a slot: one line, without what the script reader would take for a role, an emotion tag or a comment,
    /// and without control characters (Python's splitlines() breaks a line at \x1c-\x1e, strip() drops them): one slot = one cue.
    /// "" when nothing is left to say (emoji or punctuation only): that picture is shown for the fixed time, silent.
    /// </summary>
    public static string Spoken(string slot) =>
        Clean(Regex.Replace(slot, @"[:：#()\[\]\p{Cc}]", " ", RegexOptions.None, Rx)) is var s && Regex.IsMatch(s, @"[\p{L}\p{N}]", RegexOptions.None, Rx) ? s : "";

    /// <summary>Seconds each picture is shown alone (cross-fades not counted): its narration plus a breath, or the fixed time.</summary>
    public static double[] Shown(string[] slots, double seconds, (double Start, double End)?[]? voice) =>
        [.. slots.Select((_, i) => voice?[i] is { } c ? Math.Round(Math.Max(MinShow, Lead + (c.End - c.Start) + Tail), 2) : seconds)];

    public static double[] Starts(double[] shown) { var s = new double[shown.Length]; for (int i = 1; i < s.Length; i++) s[i] = s[i - 1] + shown[i - 1]; return s; }

    /// <summary>Windows font that has the glyphs of this text (same idea as core.py font_for); libass picks it by name.</summary>
    public static string FontFor(string text) =>
        Regex.IsMatch(text, @"[\u3040-\u30FF]") ? "Yu Gothic"
        : Regex.IsMatch(text, @"[\uAC00-\uD7AF]") ? "Malgun Gothic"
        : Regex.IsMatch(text, @"[\u4E00-\u9FFF\u3400-\u4DBF]") ? "Microsoft YaHei"
        : Regex.IsMatch(text, @"[\u0E00-\u0E7F]") ? "Leelawadee UI"
        : Regex.IsMatch(text, @"[\u0900-\u097F]") ? "Nirmala UI"
        : "Arial";

    static string AssTime(double t) { var c = (long)Math.Round(Math.Max(0, t) * 100); return $"{c / 360000}:{c / 6000 % 60:00}:{c / 100 % 60:00}.{c % 100:00}"; }
    // "{" starts an override block and "\" an escape in ASS: neither may come from the user
    static string AssText(string s) => s.Replace('\\', '/').Replace('{', '(').Replace('}', ')').Replace("\n", "\\N");

    /// <summary>Subtitle file drawing each picture's text while that picture is on screen; the title line bigger and yellow.</summary>
    public static string Ass(string[] slots, double[] shown, int w, int h, bool hasTitle)
    {
        var size = (int)Math.Round(Math.Min(w, h) * 0.062);
        var font = FontFor(string.Concat(slots));
        int side = (int)(w * 0.08), bottom = (int)(h * (h > w ? 0.16 : 0.08)); // tall frames: above the captions and buttons TikTok/Reels lay over the video
        var sb = new StringBuilder();
        sb.Append($"[Script Info]\nScriptType: v4.00+\nPlayResX: {w}\nPlayResY: {h}\nWrapStyle: 0\nScaledBorderAndShadow: yes\n\n");
        sb.Append("[V4+ Styles]\nFormat: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n");
        sb.Append($"Style: Default,{font},{size},&H00FFFFFF,&H00FFFFFF,&H00000000,&H80000000,-1,0,0,0,100,100,0,0,1,{Math.Max(3, size / 12)},2,2,{side},{side},{bottom},1\n\n");
        sb.Append("[Events]\nFormat: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text\n");
        var starts = Starts(shown);
        for (int i = 0; i < slots.Length; i++)
        {
            if (slots[i] == "") continue;
            var lines = slots[i].Split('\n').Select(AssText).ToArray();
            if (i == 0 && hasTitle) lines[0] = $"{{\\fs{size * 5 / 4}\\c&H00E5FF&}}{lines[0]}{{\\r}}";
            sb.Append($"Dialogue: 0,{AssTime(starts[i])},{AssTime(starts[i] + shown[i])},Default,,0,0,0,,{{\\fad(200,200)}}{string.Join("\\N", lines)}\n");
        }
        return sb.ToString();
    }

    /// <summary>
    /// ffmpeg arguments, run inside the work folder (the ass filter then reads "text.ass" with no path to quote).
    /// Inputs: the pictures, then the narration wav, then the music, then silence when there is neither.
    /// </summary>
    public static List<string> Args(IReadOnlyList<string> pictures, double[] shown, int w, int h, bool text, string? voiceWav, (double Start, double End)?[]? voice, string? music, string output)
    {
        int n = pictures.Count;
        var starts = Starts(shown);
        var total = starts[^1] + shown[^1];
        var args = new List<string> { "-y", "-hide_banner", "-nostats", "-progress", "pipe:1" };
        foreach (var p in pictures) args.AddRange(PictureInput(p));
        if (voiceWav is not null) args.AddRange(["-i", voiceWav]);
        // the music as the kind its first bytes say and nothing else: a list of files named .mp3 would have ffmpeg open what it lists
        if (music is not null) args.AddRange(["-stream_loop", "-1", .. JobRunner.MediaInput(music) ?? throw JobRunner.NotMedia()]);
        if (voiceWav is null && music is null) args.AddRange(["-f", "lavfi", "-i", "anullsrc=r=44100:cl=stereo"]); // platforms expect a sound track

        var g = new StringBuilder();
        string F(double x) => x.ToString("0.###", Inv);
        for (int i = 0; i < n; i++)
        {
            var len = shown[i] + (i < n - 1 ? Fade : 0); // the next picture fades in over the last half second of this one
            var frames = (int)Math.Round(len * Fps);
            var (z, x) = (i % 3) switch
            {
                0 => ($"1+0.1*on/{frames}", "iw/2-(iw/zoom/2)"), // zoom in
                1 => ($"1.1-0.1*on/{frames}", "iw/2-(iw/zoom/2)"), // zoom out
                _ => ("1.1", $"(iw-iw/zoom)*on/{frames}"), // pan left to right
            };
            // one frame of the picture (a GIF has many), fitted over a blurred, darker copy of itself, zoomed at twice the size to keep the motion smooth
            g.Append($"[{i}:v]trim=end_frame=1,setpts=PTS-STARTPTS,split=2[a{i}][b{i}];");
            g.Append($"[a{i}]scale={w}:{h}:force_original_aspect_ratio=increase,crop={w}:{h},gblur=sigma=30,eq=brightness=-0.08[g{i}];");
            g.Append($"[b{i}]scale={w}:{h}:force_original_aspect_ratio=decrease:force_divisible_by=2[f{i}];");
            g.Append($"[g{i}][f{i}]overlay=(W-w)/2:(H-h)/2,scale={w * 2}:{h * 2},zoompan=z='{z}':x='{x}':y='ih/2-(ih/zoom/2)':d={frames}:s={w}x{h}:fps={Fps},format=yuv420p,setsar=1[v{i}];");
        }
        var last = "v0";
        for (int i = 1; i < n; i++) { g.Append($"[{last}][v{i}]xfade=transition=fade:duration={F(Fade)}:offset={F(starts[i])}[x{i}];"); last = "x" + i; }
        g.Append(text ? $"[{last}]ass=text.ass[vout];" : $"[{last}]null[vout];");

        var audioIn = n;
        string? voiceOut = null;
        if (voiceWav is not null && voice is not null)
        {
            var parts = Enumerable.Range(0, n).Where(i => voice[i] is not null).ToArray();
            g.Append($"[{audioIn}:a]asplit={parts.Length}{string.Concat(parts.Select(i => $"[s{i}]"))};");
            foreach (var i in parts)
            {
                var (a, b) = voice[i]!.Value;
                var ms = (long)Math.Round((starts[i] + Lead) * 1000);
                g.Append($"[s{i}]atrim=start={F(a)}:end={F(b)},asetpts=PTS-STARTPTS,adelay={ms}:all=1[d{i}];");
            }
            g.Append($"{string.Concat(parts.Select(i => $"[d{i}]"))}amix=inputs={parts.Length}:normalize=0,aformat=sample_rates=44100:channel_layouts=stereo[voice];");
            voiceOut = "voice"; audioIn++;
        }
        if (music is not null)
        {
            var fadeAt = Math.Max(0, total - 1.5);
            g.Append($"[{audioIn}:a]aformat=sample_rates=44100:channel_layouts=stereo,volume={(voiceOut is null ? "0.6" : "0.15")},afade=t=out:st={F(fadeAt)}:d=1.5[music];");
            g.Append(voiceOut is null ? "[music]anull[aout]" : "[voice][music]amix=inputs=2:normalize=0:duration=longest[aout]");
        }
        else g.Append(voiceOut is null ? $"[{audioIn}:a]anull[aout]" : "[voice]apad[aout]");

        args.AddRange(["-filter_complex", g.ToString(), "-map", "[vout]", "-map", "[aout]", "-t", F(total),
            "-c:v", "libx264", "-preset", "veryfast", "-crf", "20", "-pix_fmt", "yuv420p", "-r", Fps.ToString(),
            "-c:a", "aac", "-b:a", "160k", "-movflags", "+faststart", output]);
        return args;
    }

    /// <summary>Cue times of the script reader's .srt, in order. Delegates to rust/vtcore for parsing — one source of truth.</summary>
    public static List<(double Start, double End)> Cues(string srt)
    {
        var parsed = VtCore.ParseSrt(srt);
        var cues = new List<(double Start, double End)>();
        foreach (var entry in parsed)
        {
            if (entry is not System.Text.Json.Nodes.JsonArray arr || arr.Count < 2) continue;
            try
            {
                var start = (double)arr[0]!.AsValue();
                var end = (double)arr[1]!.AsValue();
                if (end > start) cues.Add((start, end));
            }
            catch (InvalidCastException) { }
        }
        return cues;
    }

    // ---- pictures a product page names ----

    static string Attr(string tag, string name) =>
        Regex.Match(tag, $@"\b{name}\s*=\s*(?:""([^""]*)""|'([^']*)')", RegexOptions.IgnoreCase, Rx) is { Success: true } m ? WebUtility.HtmlDecode(m.Groups[1].Value + m.Groups[2].Value).Trim() : "";

    static IEnumerable<string> JsonImages(JsonNode? n) => n switch
    {
        JsonArray a => a.SelectMany(JsonImages),
        JsonObject o when o["@type"]?.ToJsonString().Contains("Product") == true => ImageValues(o["image"]),
        JsonObject o => o.Select(p => p.Value).SelectMany(JsonImages), // @graph, nested
        _ => [],
    };

    static IEnumerable<string> ImageValues(JsonNode? n) => n switch
    {
        JsonValue v when v.TryGetValue<string>(out var s) => [s],
        JsonArray a => a.SelectMany(ImageValues),
        JsonObject o => ImageValues(o["url"] ?? o["contentUrl"]),
        _ => [],
    };

    /// <summary>Picture addresses of a product page, best first: og:image / twitter:image, JSON-LD Product.image, then &lt;img&gt; declared at least 300 px.</summary>
    public static List<string> PageImages(Uri page, string html)
    {
        var found = new List<string>();
        foreach (Match tag in Regex.Matches(html, @"<meta\b[^>]*>", RegexOptions.IgnoreCase, Rx))
            if ((Attr(tag.Value, "property") is var p && p != "" ? p : Attr(tag.Value, "name")).ToLowerInvariant() is "og:image" or "og:image:url" or "og:image:secure_url" or "twitter:image")
                found.Add(Attr(tag.Value, "content"));
        foreach (Match m in Regex.Matches(html, @"<script[^>]*type\s*=\s*[""']application/ld\+json[""'][^>]*>(.*?)</script>", RegexOptions.IgnoreCase | RegexOptions.Singleline, Rx))
            try { found.AddRange(JsonImages(JsonNode.Parse(m.Groups[1].Value))); } catch (JsonException) { }
        foreach (Match tag in Regex.Matches(html, @"<img\b[^>]*>", RegexOptions.IgnoreCase, Rx))
        {
            int.TryParse(Attr(tag.Value, "width"), out var iw); int.TryParse(Attr(tag.Value, "height"), out var ih);
            if (Math.Max(iw, ih) < 300) continue; // icons, logos, tracking pixels
            found.Add(Attr(tag.Value, "data-src") is { Length: > 0 } ds ? ds : Attr(tag.Value, "src"));
        }
        return [.. found.Select(u => Uri.TryCreate(page, u, out var x) && x.Scheme is "http" or "https" ? x.AbsoluteUri : null).OfType<string>().Distinct().Take(MaxPictures)];
    }

    /// <summary>Same connect-time rule as the crawler (Crawler.ConnectPublicAsync): no internal address, redirects included.</summary>
    public static HttpClient Client(bool allowPrivate)
    {
        var handler = new SocketsHttpHandler
        {
            UseProxy = false,
            AutomaticDecompression = DecompressionMethods.All,
            ConnectCallback = async (ctx, ct) => new NetworkStream(await Crawler.ConnectPublicAsync(ctx.DnsEndPoint.Host, ctx.DnsEndPoint.Port, allowPrivate, ct)
                ?? throw new HttpRequestException("Địa chỉ nội bộ, không được đọc").With("INTERNAL_ADDRESS_NOT_ALLOWED_READ"), true),
        };
        var http = new HttpClient(handler) { Timeout = TimeSpan.FromSeconds(30) };
        http.DefaultRequestHeaders.UserAgent.ParseAdd("VideoTranslator-Crawler/1.0");
        return http;
    }

    /// <summary>At most max bytes of a page or picture; null when it is larger.</summary>
    public static async Task<(Uri Url, byte[] Body, string Type)?> Get(HttpClient http, Uri url, int max, CancellationToken ct)
    {
        using var res = await http.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, ct);
        if (!res.IsSuccessStatusCode) throw new Exception($"Máy chủ trả {(int)res.StatusCode}").With("SERVER_RETURNED_2", ((int)res.StatusCode).ToString());
        await using var s = await res.Content.ReadAsStreamAsync(ct);
        using var limit = CancellationTokenSource.CreateLinkedTokenSource(ct);
        limit.CancelAfter(TimeSpan.FromSeconds(30)); // a body sent a byte at a time
        var buf = new byte[max + 1];
        var n = await s.ReadAtLeastAsync(buf, buf.Length, false, limit.Token);
        return n > max ? null : (res.RequestMessage!.RequestUri!, buf[..n], res.Content.Headers.ContentType?.MediaType ?? "");
    }
}

public partial class JobRunner
{
    /// <summary>Product video job: narration (optional, the script reader's voices), then one ffmpeg run. Same status, cancel and history as other jobs.</summary>
    public Job StartProductVideo(string jid, List<string> pictures, string? music, ProductVideoOptions o)
    {
        var job = new Job { Id = jid, Status = "queued", Tgt = o.Lang, Stem = "video-san-pham" };
        job.SetStep("WAITING_IN_QUEUE", "Đang chờ tới lượt");
        Jobs[jid] = job;
        _ = Task.Run(async () =>
        {
            var held = false;
            var dir = Path.Combine(DataDir, jid);
            try
            {
                await TakeSlotAsync(job.Cancel.Token);
                held = true;
                job.Status = "running"; job.SetStep("START", "Bắt đầu");
                var ffmpeg = await sp.GetRequiredService<Downloader>().FfmpegAsync();
                var slots = ProductVideo.Slots(o.Title, o.Lines, pictures.Count);
                (double, double)?[]? voice = null;
                string? wav = null;
                if (o.Tts != "" && slots.Any(s => ProductVideo.Spoken(s) != "")) // nothing to say (emoji only): a silent video
                {
                    job.SetStep("READING_NARRATION", "Đang đọc lời thuyết minh");
                    var said = Enumerable.Range(0, slots.Length).Where(i => ProductVideo.Spoken(slots[i]) != "").ToArray();
                    var script = Path.Combine(dir, "loi.txt");
                    await File.WriteAllLinesAsync(script, said.Select(i => ProductVideo.Spoken(slots[i])), job.Cancel.Token);
                    var psi = NewPsi();
                    foreach (var a in new[] { "-u", "-m", "arikobot.cli", script, "--script", "--tgt", o.Lang, "--tts", o.Tts, "--gap", "0", "--no-emotion", "-o", Path.Combine(dir, "voice") })
                        psi.ArgumentList.Add(a);
                    if (!string.IsNullOrEmpty(o.Voice)) { psi.ArgumentList.Add("--voice"); psi.ArgumentList.Add(o.Voice); }
                    LimitEnvironment(psi);
                    var run = await Proc.RunAsync(psi, job.Cancel.Token);
                    if (run.Code != 0) throw new Exception(run.LastError ?? $"exit {run.Code}");
                    wav = Path.Combine(dir, "voice", "loi.wav");
                    var cues = ProductVideo.Cues(await File.ReadAllTextAsync(Path.Combine(dir, "voice", "loi.srt"), job.Cancel.Token));
                    if (cues.Count != said.Length) throw new Exception($"Giọng đọc không khớp lời: đọc được {cues.Count}/{said.Length} câu").With("NARRATION_DOES_NOT_MATCH_TEXT", cues.Count.ToString(), said.Length.ToString());
                    voice = new (double, double)?[slots.Length];
                    for (int k = 0; k < said.Length; k++) voice[said[k]] = cues[k];
                }
                var shown = ProductVideo.Shown(slots, o.Seconds, voice);
                var (w, h) = ProductVideo.Size(o.Format);
                var text = slots.Any(s => s != "");
                if (text) await File.WriteAllTextAsync(Path.Combine(dir, "text.ass"), ProductVideo.Ass(slots, shown, w, h, o.Title.Trim() != ""), new UTF8Encoding(false), job.Cancel.Token);
                var outDir = Path.Combine(dir, "out");
                Directory.CreateDirectory(outDir);
                const string name = "video-san-pham.mp4";
                var total = shown.Sum();
                job.SetStep("RENDERING_VIDEO", "Đang dựng video");
                var ff = new ProcessStartInfo(ffmpeg, ProductVideo.Args(pictures, shown, w, h, text, wav, voice, music, Path.Combine(outDir, name)))
                { WorkingDirectory = dir, RedirectStandardOutput = true, RedirectStandardError = true, UseShellExecute = false, CreateNoWindow = true };
                using (var p = Proc.Start(ff))
                {
                    LimitProcess(p);
                    using var kill = job.Cancel.Token.Register(() => { try { p.Kill(entireProcessTree: true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { } });
                    var err = p.StandardError.ReadToEndAsync();
                    string? line;
                    while ((line = await p.StandardOutput.ReadLineAsync()) != null)
                        if (line.StartsWith("out_time_us=") && long.TryParse(line.AsSpan(12), out var us)) job.Percent = (int)Math.Clamp(us / 10_000 / total, 0, 100);
                    await p.WaitForExitAsync();
                    job.Cancel.Token.ThrowIfCancellationRequested();
                    if (p.ExitCode != 0) throw new Exception((await err).Split('\n').LastOrDefault(l => l.Trim().Length > 0)?.Trim() ?? $"exit {p.ExitCode}");
                }
                job.Files = new() { ["video"] = name };
                if (AutoExport && !job.Guest) ExportFiles(job, outDir, ExportRoot);
                job.SetStep("DONE_2", "Hoàn tất"); job.Status = "done";
            }
            catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.SetStep("CANCELLED", "Đã huỷ"); job.Status = "error"; }
            catch (Exception e) { job.SetError(e); job.SetStep("ERROR_2", "Lỗi"); job.Status = "error"; }
            finally
            {
                if (held) FreeSlot();
                Save(job);
            }
        });
        return job;
    }
}
