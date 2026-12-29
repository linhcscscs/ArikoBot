using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

/// <summary>2.1 F4 "analyze": scene-cut detection via ffmpeg + optional AI classification.
/// The breakdown endpoint runs locally (ffmpeg never touches the network); the optional vision pass uses whatever AI provider is configured.</summary>
[ApiController, Route("api/analyze"), LocalOnly]
public class AnalyzeController(JobRunner runner, Downloader downloader, SetupService setup) : ControllerBase
{
    /// <summary>The caller's request: which video to analyze, whether to include an AI classification pass, and where results should land.</summary>
    public record BreakdownRequest(string File, bool? UseAi, string? ExportRoot);
    /// <summary>A single scene returned from the breakdown — the page shows these in a table and renders each FramePng as a preview thumbnail.</summary>
    public record SceneView(int Index, string FramePng, double StartSec, double EndSec, double Confidence, string? Type, string? Description, string RemakePlan);

    /// <summary>Detect scenes in a video file. On success returns a JSON array of scenes with timestamps, confidence scores, representative frames, and (if useAi=true) an AI classification per scene.</summary>
    [HttpPost("breakdown")]
    public async Task<IActionResult> Breakdown(BreakdownRequest r, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        try
        {
            var exportRoot = string.IsNullOrWhiteSpace(r.ExportRoot) ? runner.ExportRoot : Path.GetFullPath(r.ExportRoot);
            var ffmpeg = await downloader.FfmpegAsync();

            var scenes = await Analyze.Breakdown(r.File, r.UseAi ?? false, exportRoot, ffmpeg, ct);
            var views = scenes.Select(s => new SceneView(s.Index, Path.GetFileName(s.FramePng), s.StartSec, s.EndSec, s.Confidence, s.Type, s.Description, s.RemakePlan ?? "")).ToList();

            // Save meta.json so the page can reload later without re-scanning
            var metaPath = Path.Combine(exportRoot, ".analyze-meta.json");
            using var stream = System.IO.File.Create(metaPath);
            await JsonSerializer.SerializeAsync(stream, new { totalScenes = views.Count, file = Path.GetFileName(r.File), scenes = views });

            return Ok(new { scenes = views });
        }
        catch (Exception e) when (e is not OperationCanceledException) { return Fail(e); }
    }

    /// <summary>Serve one scene's frame by its position in the list, newest analyze run first. Files are the `.scene-NNNN.png` that Analyze wrote — nothing outside those folders reaches the disk.</summary>
    [HttpGet("frame/{index}")]
    public IActionResult Frame(int index)
    {
        var root = Path.GetFullPath(runner.ExportRoot);
        // Run folders carry random ids, so "newest first" has to read creation time, not the name.
        foreach (var candidate in Directory.GetDirectories(root, ".analyze-*")
                     .Select(d => (Path: d, Created: Directory.GetCreationTimeUtc(d)))
                     .OrderByDescending(x => x.Created))
        {
            var files = Directory.GetFiles(candidate.Path, ".scene-*.png").OrderBy(f => f, StringComparer.Ordinal).ToList();
            if (index < 0 || index >= files.Count) continue;
            var full = Path.GetFullPath(files[index]);
            if (!LocalPath.Under(full, root)) continue; // sanity: stay inside ExportRoot
            return PhysicalFile(full, "image/png");
        }
        return NotFound();
    }

    /// <summary>What the caller asked wrong (or a page without a clock) is a 400 with its code; what the machine could not do is a 500.</summary>
    static IActionResult Fail(Exception e)
    {
        var t = I18n.From(e);
        return t.Code switch
        {
            "ANALYZE_NOT_VIDEO" or "AI_VISION_NOT_CONFIGURED" or "NO_AI_PROVIDER" => I18n.Bad(t),
            _ => I18n.Reply(500, t),
        };
    }
}
