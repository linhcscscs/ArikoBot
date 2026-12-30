using Microsoft.AspNetCore.Mvc;
using System.Text.Json.Serialization;

/// <summary>"Cắt clip ngắn": proposals and clips from a finished job's subtitles and video (Shorts.cs, ShortsService.cs).</summary>
[ApiController, Route("api/shorts"), LocalOnly]
public class ShortsController(ShortsService shorts) : ControllerBase
{
    [HttpGet("{id}")]
    public Task<IActionResult> Proposals(string id, double min = 30, double max = 60, string? keywords = null) =>
        shorts.Proposals(id, min, max, keywords);

    /// <summary>The source video for the page's player (range requests, so seeking works).</summary>
    [HttpGet("{id}/video")]
    public IActionResult Video(string id, string source = "result")
    {
        var (file, error) = shorts.VideoFile(id, source);
        return error is not null ? error : PhysicalFile(file!, "video/mp4", enableRangeProcessing: true);
    }

    /// <summary>The Video-tab style as the page sends it beside sub_share_style (the snake_case of subFields()). A path is never
    /// among the fields: the font is a family name, and the folder libass reads is the server's own (plan §1.1 note).</summary>
    public record SubStyleRequest
    {
        [JsonPropertyName("sub_font")] public string? SubFont { get; init; }
        [JsonPropertyName("sub_size")] public int SubSize { get; init; }
        [JsonPropertyName("sub_color")] public string? SubColor { get; init; }
        [JsonPropertyName("sub_top")] public bool SubTop { get; init; }
        [JsonPropertyName("sub_align")] public int SubAlign { get; init; }
        [JsonPropertyName("sub_margin_v")] public int? SubMarginV { get; init; }
        [JsonPropertyName("sub_bold")] public bool SubBold { get; init; }
        [JsonPropertyName("sub_italic")] public bool SubItalic { get; init; }
        [JsonPropertyName("sub_outline")] public double? SubOutline { get; init; }
        [JsonPropertyName("sub_outline_color")] public string? SubOutlineColor { get; init; }
        [JsonPropertyName("sub_shadow")] public double? SubShadow { get; init; }
        [JsonPropertyName("sub_spacing")] public double SubSpacing { get; init; }
        [JsonPropertyName("sub_bg")] public string? SubBg { get; init; }
        [JsonPropertyName("sub_bg_opacity")] public double SubBgOpacity { get; init; } = 0.6;
        [JsonPropertyName("sub_effect")] public string? SubEffect { get; init; }
        [JsonPropertyName("sub_highlight_color")] public string? SubHighlightColor { get; init; }

        internal JobsController.JobSettings AsSettings() => new()
        {
            SubFont = SubFont, SubSize = SubSize, SubColor = SubColor, SubTop = SubTop, SubAlign = SubAlign, SubMarginV = SubMarginV,
            SubBold = SubBold, SubItalic = SubItalic, SubOutline = SubOutline, SubOutlineColor = SubOutlineColor, SubShadow = SubShadow,
            SubSpacing = SubSpacing, SubBg = SubBg, SubBgOpacity = SubBgOpacity, SubEffect = SubEffect, SubHighlightColor = SubHighlightColor,
        };

        internal SubAss.SubStyle AsStyle() => new(
            Font: SubFont ?? "", Size: SubSize, Color: SubColor ?? "", Align: SubAlign, Top: SubTop, MarginV: SubMarginV,
            Bold: SubBold, Italic: SubItalic, Outline: SubOutline, OutlineColor: SubOutlineColor ?? "", Shadow: SubShadow,
            Spacing: double.IsFinite(SubSpacing) ? SubSpacing : 0, Bg: SubBg ?? "",
            BgOpacity: double.IsFinite(SubBgOpacity) ? SubBgOpacity : 0.6, Effect: SubEffect ?? "", HighlightColor: SubHighlightColor ?? "");
    }

    public record MakeRequest(List<ClipSpec>? Clips, string? Frame, bool Captions, string? Source, string? ExportDir,
        [property: JsonPropertyName("sub_share_style")] bool SubShareStyle = false,
        [property: JsonPropertyName("sub_style")] SubStyleRequest? SubStyle = null);

    [HttpPost("{id}/make"), RequestSizeLimit(100_000)]
    public Task<IActionResult> Make(string id, MakeRequest r) => shorts.Make(id, r);

    public record RankRequest(string Provider, string? Url, string? Model, string? Key, List<ClipSpec>? Clips);

    public record HighlightsRequest(string? JobId, int N = 5, double Min = 15, double Max = 60, string? Keywords = null,
        string? Provider = null, string? Url = null, string? Model = null, string? Key = null); // Provider empty: no AI, the plain rules answer on their own

    /// <summary>2.1 F1 "AI chọn đoạn hay": the top-N passages of a finished job by its subtitles (Shorts.PickHighlights).</summary>
    [HttpPost("highlights"), RequestSizeLimit(20_000)]
    public Task<IActionResult> Highlights(HighlightsRequest r, CancellationToken ct) => shorts.Highlights(r, HttpContext, ct);

    /// <summary>Optional: an external or local AI re-orders the SAME proposals from their transcript. No key, no button.</summary>
    [HttpPost("{id}/rank"), RequestSizeLimit(50_000)]
    public Task<IActionResult> Rank(string id, RankRequest r, CancellationToken ct) => shorts.Rank(id, r, HttpContext, ct);
}
