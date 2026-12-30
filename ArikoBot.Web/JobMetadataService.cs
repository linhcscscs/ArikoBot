using System.Text.Json;
using Microsoft.AspNetCore.Mvc;

/// <summary>
/// Generates post metadata (title, description, hashtags) from a finished job's subtitles.
/// Used by JobsController.Metadata — separated so the AI logic is testable without a controller context.
/// </summary>
public class JobMetadataService(JobRunner runner, PrefStore prefs)
{
    /// <summary>
    /// Title, description and hashtags of a post for each platform, fitted to its limits. Made from the translated subtitles and the file name with no AI;
    /// with an AI provider (external or local Ollama) one request asks for all platforms and its answer is cut by the same table.
    /// Returns the DTO or an error result.
    /// </summary>
    public async Task<IActionResult> Build(string id, JobsController.MetadataRequest r, HttpContext http, CancellationToken ct)
    {
        if (!runner.Jobs.TryGetValue(id, out var j) || !j.Files.TryGetValue("srt", out var name)) return I18n.NotFound("JOB_HAS_NO_SUBTITLES", "Job không có phụ đề");
        var ai = !string.IsNullOrEmpty(r.Provider);
        if (ai && !Crawler.Providers.ContainsKey(r.Provider!)) return I18n.Bad("CHOOSE_AI_PROVIDER_GENERAL_SETTINGS", "Chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file");
        if (!Crawler.IsAiUrl(r.Url)) return I18n.Bad("AI_BASE_URL_MUST_HTTPS_LOCALHOST", "Base URL của AI phải là https (hoặc localhost)");
        var platforms = (r.Platforms is { Length: > 0 } ? r.Platforms : PostText.Limits.Select(l => l.Platform).ToArray()).Where(p => PostText.For(p) is not null).Distinct().ToArray();
        if (platforms.Length == 0) return I18n.Bad("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        var tgt = string.IsNullOrEmpty(j.Tgt) ? "vi" : j.Tgt;
        var srt = await File.ReadAllTextAsync(Path.Combine(runner.DataDir, id, "out", name), ct);
        var local = PostText.Suggest(srt, Path.GetFileNameWithoutExtension(j.Stem ?? ""), tgt);
        string? aiError = null;
        Dictionary<string, PostText.Variant>? made = null;
        var lang = tgt;
        if (ai)
        {
            lang = r.Lang is "vi" or "en" or "zh" ? r.Lang : tgt;
            var text = PostText.Spoken(srt);
            if (text.Length > 8000) text = text[..8000];
            try
            {
                var answer = await Crawler.Chat(new(r.Provider!, r.Model, r.Url, prefs.KeyFor(http, r.Provider, r.Url, r.Key), ""), PostText.Prompt(lang, platforms, text), ct);
                made = PostText.ReadAnswer(answer, platforms).ToDictionary(x => x.Key, x => PostText.Fit(x.Key, x.Value.Title, x.Value.Body, x.Value.Tags));
            }
            catch (Exception e) when (e is not OperationCanceledException)
            {
                if (!r.Fallback) return I18n.Reply(502, "AI_DID_NOT_ANSWER_CORRECTLY", "AI không trả lời đúng: " + e.Message, e.Message);
                aiError = e.Message; lang = tgt;
            }
        }
        made ??= platforms.ToDictionary(p => p, p => PostText.Fit(p, local.Title, local.Body, local.Tags));
        var main = made.TryGetValue("youtube", out var yt) ? yt : made.Values.First();
        return new OkObjectResult(new
        {
            title = main.Title.Length > 0 ? main.Title : PostText.Cut(local.Title, 100, false, true),
            description = main.Description,
            mode = made is not null && ai && aiError is null ? "ai" : "local", lang, aiError,
            platforms = made.ToDictionary(x => x.Key, x => new { title = x.Value.Title, description = x.Value.Description, tags = x.Value.Tags, cutTitle = x.Value.CutTitle, cutDescription = x.Value.CutDescription }),
        });
    }
}