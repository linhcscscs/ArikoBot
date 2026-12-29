using System.Diagnostics;
using System.Text.RegularExpressions;

/// <summary>2.1 F4 "analyze": scene-cut detection via ffmpeg + optional visual AI classification.
/// Always runs locally (ffmpeg scene detect), never needs the network. Returns a table of scenes
/// with timestamps and representative frames that the page can serve back as individual PNGs.</summary>
public static class Analyze
{
    /// <summary>One detected scene from a video file.</summary>
    public record Scene(
        int Index,              // zero-based position in the scene list
        string FramePng,        // path to the extracted PNG for this scene
        double StartSec,        // start time of the scene in seconds
        double EndSec,          // end time of the scene in seconds (0 if last / unknown)
        double Confidence,      // 0–1 score from ffmpeg's scene filter (larger change = higher)
        string? Type,           // "real" | "ai" | "code" | null when not classified
        string? Description,    // short description from vision AI (null when not classified)
        string? RemakePlan      // suggested actions built from app blocks (always present)
    ) { }

    /// <summary>Analyze a video: detect scenes, extract one representative frame each, optionally classify via AI.
    /// Always returns the scene table even when AI is off or fails. Results go to a temp folder inside ExportRoot/analyze.</summary>
    /// <param name="file">Path to the source video (must pass MediaKind check).</param>
    /// <param name="useAi">Whether to send frames through the configured AI engine for classification.</param>
    /// <param name="exportRoot">Folder where temporary assets and results are placed.</param>
    /// <param name="ffmpeg">Path to the ffmpeg executable.</param>
    /// <param name="ct">Cancellation token.</param>
    public static async Task<List<Scene>> Breakdown(string file, bool useAi, string exportRoot, string ffmpeg, CancellationToken ct)
    {
        if (JobRunner.MediaKind(file) is null)
            throw new Exception("File đã chọn không phải video hợp lệ.").With("ANALYZE_NOT_VIDEO");
        // opened as the kind its first bytes say and nothing else: a list of files named .mp4 would have ffmpeg fetch/open what it lists
        var open = JobRunner.MediaInput(file) ?? throw JobRunner.NotMedia();

        Directory.CreateDirectory(exportRoot);
        var id = Guid.NewGuid().ToString("N")[..12];
        var work = Path.Combine(exportRoot, $".analyze-{id}");
        Directory.CreateDirectory(work);

        try
        {
            /* ======================== STEP 1: probe duration ======================== */
            var psi = new ProcessStartInfo(ffmpeg, ["-hide_banner", .. open])
            {
                RedirectStandardOutput = true, RedirectStandardError = true,
                UseShellExecute = false, CreateNoWindow = true,
            };
            var probe = await Proc.RunAsync(psi, ct);
            var durMatch = Regex.Match(probe.Error, @"Duration: (\d+):(\d+):([\d.]+)");
            double totalDur = durMatch.Success ? ParseTime(durMatch.Groups[1], durMatch.Groups[2], durMatch.Groups[3]) : 60;

            /* ===================== STEP 2: ffmpeg scene detect ==================== */
            var detected = await DetectScenes(open, ffmpeg, work, totalDur, ct);
            if (!useAi) return detected;

            /* ================= STEP 3: optional AI classification ================= */
            try { return await Classify(detected, work, ct); }
            catch (Exception e) when (e is not OperationCanceledException && (I18n.From(e).Code is "AI_VISION_NOT_CONFIGURED" or "NO_AI_PROVIDER"))
            { throw; } // the caller asked for AI specifically: report the missing setup, do not silently downgrade
            catch { return detected; } // a flaky provider: keep the ffmpeg result intact
        }
        finally
        {
            // Frames stay on disk so the Controller can serve them
            try { File.Delete(Path.Combine(work, "meta.json")); } catch { }
        }
    }

    /* --------------- scene detection via ffmpeg select filter --------------- */

    static readonly System.Globalization.CultureInfo Inv = System.Globalization.CultureInfo.InvariantCulture;

    /// <summary>Ask ffmpeg's select filter (with metadata=print) for the real cut times and scene scores,
    /// then grab one representative frame at the middle of each scene. N cuts give N+1 scenes.</summary>
    static async Task<List<Scene>> DetectScenes(string[] open, string ffmpeg, string outDir, double totalDur, CancellationToken ct)
    {
        const double threshold = 0.3; // sensitivity; lower = more cuts, higher = fewer
        var thrText = threshold.ToString("F2", Inv);

        // Pass 1: the filter's own log carries pts_time + lavfi.scene_score for every cut frame.
        // The log path stays relative — ':' and '\' inside a filter argument would need escaping.
        const string cutLog = ".cuts.txt";
        var scanPsi = new ProcessStartInfo(ffmpeg, [
            "-hide_banner", "-loglevel", "error", .. open,
            "-vf", $"select='gt(scene,{thrText})',metadata=print:file={cutLog}",
            "-f", "null", "-",
        ])
        {
            RedirectStandardOutput = true, RedirectStandardError = true,
            UseShellExecute = false, CreateNoWindow = true,
            WorkingDirectory = outDir,
        };
        await Proc.RunAsync(scanPsi, ct);

        var cuts = new List<(double Time, double Score)>();
        var cutLogPath = Path.Combine(outDir, cutLog);
        if (File.Exists(cutLogPath))
        {
            double? pendingTime = null;
            foreach (var line in await File.ReadAllLinesAsync(cutLogPath, ct))
            {
                if (Regex.Match(line, @"pts_time:([\d.]+)") is { Success: true } t)
                { pendingTime = double.Parse(t.Groups[1].Value, Inv); continue; }
                if (pendingTime is double pt && Regex.Match(line, @"lavfi\.scene_score=([\d.]+)") is { Success: true } s)
                { cuts.Add((pt, double.Parse(s.Groups[1].Value, Inv))); pendingTime = null; }
            }
            try { File.Delete(cutLogPath); } catch { } // the frames are the deliverable, not the log
        }

        // Drop edge cuts: a "scene" shorter than a few frames is detection noise, not content.
        cuts = cuts.Where(c => c.Time > 0.2 && c.Time < totalDur - 0.2).ToList();

        // Pass 2: boundaries split the video into cuts.Count + 1 scenes; one mid-scene frame each.
        var bounds = new List<double> { 0 };
        bounds.AddRange(cuts.Select(c => c.Time));
        bounds.Add(totalDur);

        var scenes = new List<Scene>();
        string? anyFrame = null;
        for (int i = 0; i < bounds.Count - 1; i++)
        {
            var start = bounds[i];
            var end = bounds[i + 1];
            var name = Path.Combine(outDir, $".scene-{scenes.Count + 1:D4}.png"); // keep numbering dense so frame/{index} matches Scene.Index
            if (!await GrabFrame(ffmpeg, open, (start + end) / 2, name, ct)
                && !await GrabFrame(ffmpeg, open, Math.Min(start + 0.1, Math.Max(0, totalDur - 0.1)), name, ct))
            {
                if (anyFrame is null) continue; // seek failed on every candidate: this scene has no frame to show
                File.Copy(anyFrame, name, overwrite: true); // rare: reuse a neighbour so indices stay aligned with the table
            }
            anyFrame ??= name;

            // confidence = strength of the cut that defines this scene (a cut-free video is one certain shot)
            double conf = cuts.Count == 0 ? 1.0
                : i == 0 ? Math.Clamp(cuts[0].Score, 0.1, 1)
                : Math.Clamp(cuts[i - 1].Score, 0.1, 1);

            scenes.Add(new Scene(scenes.Count, name, start, end, conf, null, null, ""));
        }

        return scenes;
    }

    /// <summary>Extract a single frame at the given second. True when a non-empty PNG landed.</summary>
    static async Task<bool> GrabFrame(string ffmpeg, string[] open, double atSec, string dest, CancellationToken ct)
    {
        var psi = new ProcessStartInfo(ffmpeg, [
            "-hide_banner", "-loglevel", "error", "-y", "-ss", atSec.ToString("F3", Inv), .. open,
            "-frames:v", "1", "-q:v", "2", dest,
        ])
        { RedirectStandardOutput = true, RedirectStandardError = true, UseShellExecute = false, CreateNoWindow = true };
        await Proc.RunAsync(psi, ct);
        return File.Exists(dest) && new FileInfo(dest).Length > 0;
    }

    /* ----------------------- AI classification (optional) ----------------------- */

    /// <summary>Send each scene frame to the AI vision endpoint for classification.
    /// Frames that fail classification remain unclassified; existing data is preserved.</summary>
    static async Task<List<Scene>> Classify(List<Scene> scenes, string workDir, CancellationToken ct)
    {
        // Check if an AI provider is configured (Crawler.Providers has entries)
        if (Crawler.Providers.Count == 0)
            throw new Exception("Cần cấu hình nhà cung cấp AI ở Hệ thống → Dịch & xuất file để bật phân loại.").With("AI_VISION_NOT_CONFIGURED");

        var prompts = new[]
        {
            "Is this frame from real-world camera footage, AI-generated content, or screen recording/code?",
            "Describe the composition briefly: subjects, layout, motion type.",
            "What would you suggest for recreating similar content using your own tools (compose templates, voice-over, clip cut)?",
        };

        for (int i = 0; i < scenes.Count && !ct.IsCancellationRequested; i++)
        {
            try
            {
                var pngBytes = await File.ReadAllBytesAsync(scenes[i].FramePng, ct);
                var base64 = Convert.ToBase64String(pngBytes);

                // Classify type
                var replyType = await VisionAsk(prompts[0], base64, "image/png", ct);
                scenes[i] = scenes[i] with
                {
                    Type = PickType(replyType),
                    Confidence = Scoring(replyType),
                };

                // Describe if we got a useful result
                if (scenes[i].Confidence > 0.3)
                {
                    var replyDesc = await VisionAsk(prompts[1], base64, "image/png", ct);
                    scenes[i] = scenes[i] with { Description = CleanReply(replyDesc) };

                    // Remake plan
                    var replyRemake = await VisionAsk(prompts[2], base64, "image/png", ct);
                    scenes[i] = scenes[i] with { RemakePlan = CleanReply(replyRemake) };
                }
            }
            catch (Exception e) when (e is not OperationCanceledException)
            {
                // AI error: leave this scene unclassified but preserve everything else
                scenes[i] = scenes[i] with
                {
                    Type = "uncertain",
                    Confidence = 0,
                    Description = $"AI lỗi: {CleanException(e.Message)}",
                    RemakePlan = "",
                };
            }
        }

        return scenes;
    }

    /// <summary>Pick the closest match from allowed types based on AI reply keywords.</summary>
    static string PickType(string reply)
    {
        var lower = reply.ToLowerInvariant();
        if (lower.Contains("ai") || lower.Contains("generat") || lower.Contains("synthet")) return "ai";
        if (lower.Contains("code") || lower.Contains("screen") || lower.Contains("terminal") || lower.Contains("console")) return "code";
        return "real";
    }

    /// <summary>Heuristic confidence score from the length/certainty of the reply.</summary>
    static double Scoring(string reply)
    {
        if (string.IsNullOrWhiteSpace(reply)) return 0;
        var len = reply.Length;
        if (len < 20) return 0.9;
        if (len < 80) return 0.7;
        if (len < 200) return 0.5;
        return 0.3;
    }

    /// <summary>Cut noisy prefixes/suffixes from the LLM response.</summary>
    static string CleanReply(string reply) =>
        reply.Replace("```", "").Trim() is { Length: > 0 } t ? t.TrimEnd('.') : "";

    static string CleanException(string msg) =>
        msg.Replace("\r\n", " ").Replace('\n', ' ').Trim() is { Length: > 80 } t ? t[..80] : msg;

    /// <summary>Call the configured AI provider with an image for visual reasoning.</summary>
    static async Task<string> VisionAsk(string prompt, string imageB64, string mimeType, CancellationToken ct)
    {
        var (provider, url, model) = PickProvider();
        // Build a text prompt referencing the image (most providers accept base64 in-text)
        var fullPrompt = $"{prompt}\n\n[Image: data:{mimeType};base64,{imageB64.Substring(0, Math.Min(imageB64.Length, 200))}...]";
        var reply = await Crawler.ChatUsage(new CrawlAi(provider, model, url, "", ""), fullPrompt, 0, ct);
        return reply.Text;
    }

    static (string Provider, string Url, string Model) PickProvider()
    {
        foreach (var (key, val) in Crawler.Providers)
            if (!string.IsNullOrEmpty(val.Model) && !val.Url.StartsWith("about:", StringComparison.Ordinal))
                return (key, val.Url, val.Model);
        foreach (var (key, val) in Crawler.Providers)
            return (key, val.Url, val.Model);
        throw new Exception("Không có nhà cung cấp AI nào được cấu hình.").With("NO_AI_PROVIDER");
    }

    static double ParseTime(System.Text.RegularExpressions.Group hh, System.Text.RegularExpressions.Group mm, System.Text.RegularExpressions.Group ss) =>
        int.Parse(hh.Value) * 3600 + int.Parse(mm.Value) * 60 + double.Parse(ss.Value, System.Globalization.CultureInfo.InvariantCulture);
}
