using System.Collections.Frozen;
using System.Text.Json;
using System.Text.RegularExpressions;

/// <summary>
/// Validates job settings forms shared by the video, script, comic, shorts and workflow endpoints.
/// The static checks (field values, engine names, regex patterns) live here; instance-specific helpers
/// (local-path checks, key filling) stay on the controller.
/// </summary>
public static class JobValidator
{
    public static readonly HashSet<string> Engines = ["sapi", "piper", "xtts", "vieneu", "vieneu-rust", "api"];
    public static readonly HashSet<string> Models = ["tiny", "base", "small", "medium", "large-v3", "turbo"];
    public static readonly FrozenSet<string> ComicExtensions = FrozenSet.ToFrozenSet([".zip", ".cbz"], StringComparer.OrdinalIgnoreCase);

    /// <summary>Nothing to read or show: Python's strip() drops \x1c–\x1f, which C#'s IsNullOrWhiteSpace keeps as text, and other control characters say nothing either.</summary>
    public static bool Blank(string? s) => s is null || s.All(c => char.IsWhiteSpace(c) || char.IsControl(c));

    /// <summary>Validate the fields of a video / script / comic / shorts job that are independent of the request context.</summary>
    public static I18nText? Validate(JobsController.JobSettings f)
    {
        if (!Models.Contains(f.Model)) return I18n.Of("INVALID_MODEL", "Model không hợp lệ");
        // language codes go straight to the CLI: allow only short alphabetic codes
        if (!Regex.IsMatch(f.Tgt, "^[a-z]{2,3}$") || (!string.IsNullOrEmpty(f.Src) && !Regex.IsMatch(f.Src, "^[a-z]{2,3}$")))
            return I18n.Of("INVALID_LANGUAGE_CODE", "Mã ngôn ngữ không hợp lệ");
        if (!Regex.IsMatch(f.Formats ?? "srt", "^(srt|vtt|ass|txt)(,(srt|vtt|ass|txt))*$")) return I18n.Of("INVALID_SUBTITLE_FORMAT", "Định dạng phụ đề không hợp lệ");
        if (!Engines.Contains(f.Tts)) return I18n.Of("INVALID_DUBBING_ENGINE", "Engine lồng tiếng không hợp lệ");
        if (!string.IsNullOrEmpty(f.Voice) && !Regex.IsMatch(f.Voice, @"^[\w.\-]+$")) return I18n.Of("INVALID_VOICE_NAME", "Tên giọng không hợp lệ");
        if (!string.IsNullOrEmpty(f.Refine) && !Crawler.Providers.ContainsKey(f.Refine)) return I18n.Of("INVALID_PROVIDER", "Provider không hợp lệ");
        if (!Crawler.IsAiUrl(f.RefineUrl)) return I18n.Of("INVALID_URL", "URL không hợp lệ"); // the key travels with it: https, or this machine
        if (f.TranslateEngine is not ("local" or "ai") || f.AsrEngine is not ("local" or "api") || (!string.IsNullOrEmpty(f.AsrModel) && !Regex.IsMatch(f.AsrModel, @"^[\w.:/\-]{1,80}$")))
            return I18n.Of("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        if ((f.TranslateEngine == "ai" || f.AsrEngine == "api" || f.Dub && f.Tts == "api") && string.IsNullOrEmpty(f.Refine)) return I18n.Of("AI_ENGINE_NEEDS_PROVIDER", "Bộ máy AI cần chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file");
        // only these have the OpenAI-compatible /audio endpoints (ai_engines.AUDIO): say it before the job runs, not after transcribing
        if ((f.AsrEngine == "api" || f.Dub && f.Tts == "api") && f.Refine is not ("openai" or "groq")) return I18n.Of("AI_AUDIO_PROVIDER_UNSUPPORTED", "Nhà cung cấp AI này chưa dùng được cho âm thanh: chọn OpenAI, Groq hoặc máy chủ tương thích OpenAI trên máy này");
        // Groq's only speech model reads English (ai_engines.ENGLISH_ONLY): refuse before transcribing and translating, not at the dub step
        if (f.Dub && f.Tts == "api" && f.Refine == "groq" && f.Tgt != "en") return I18n.Of("AI_VOICE_LANGUAGE_UNSUPPORTED", "Giọng đọc AI mặc định của nhà cung cấp này chỉ đọc tiếng Anh: hãy chọn OpenAI hoặc một bộ máy đọc trên máy");
        if (f.Dub && f.Tts == "api" && string.IsNullOrWhiteSpace(f.Voice)) return I18n.Of("AI_VOICE_NAME_NEEDED", "Giọng đọc bằng AI cần tên giọng (ví dụ alloy với OpenAI, troy với Groq)"); // ai_engines.Speech has no default voice
        if (f.Dub && f.Tts is "vieneu" or "vieneu-rust" && f.Tgt != "vi") return I18n.Of("VIENEU_VIETNAMESE_ONLY", "VieNeu chỉ đọc tiếng Việt: hãy chọn bộ máy đọc khác cho ngôn ngữ này"); // tts.Vieneu: Vietnamese G2P only, and the Rust exe reads Vietnamese too
        if (f.AsrEngine == "api" && string.IsNullOrEmpty(f.Src)) return I18n.Of("AI_STT_NEEDS_SOURCE_LANGUAGE", "Nhận dạng giọng nói bằng AI cần chọn ngôn ngữ nguồn");
        if (!LocalPath.ValidExportDir(f.ExportDir)) return I18n.Of("EXPORT_DIR_MUST_SUBFOLDER_NAME_ABSOLUTE", "export_dir phải là tên thư mục con hoặc đường dẫn tuyệt đối trên máy (không UNC, không ..)");
        if (!string.IsNullOrEmpty(f.Agents))
        {
            try { var a = JsonSerializer.Deserialize<string[]>(f.Agents); if (a is null || a.Length > 5 || f.Agents.Length > 24000 /* Windows command line limit */ || a.Any(x => string.IsNullOrWhiteSpace(x) || x.Length > 8000)) return I18n.Of("AGENT_AT_MOST_5_STEPS_EACH", "Agent: tối đa 5 bước, mỗi lệnh 1–8000 ký tự, tổng không quá 24000"); }
            catch (JsonException) { return I18n.Of("AGENT_INVALID_COMMAND_LIST", "Agent: danh sách lệnh không hợp lệ"); }
            if (string.IsNullOrEmpty(f.Refine)) return I18n.Of("AGENT_NEEDS_AI_PROVIDER_SELECTED_GENERAL", "Agent cần chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file");
        }
        if (!string.IsNullOrEmpty(f.SubBg) && !Regex.IsMatch(f.SubBg, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_SUBTITLE_BACKGROUND_COLOR", "Màu nền phụ đề không hợp lệ");
        if (f.SubSize != 0 && f.SubSize is < 8 or > 72) return I18n.Of("FONT_SIZE_FROM_8_72", "Cỡ chữ từ 8 đến 72");
        if (!string.IsNullOrEmpty(f.SubColor) && !Regex.IsMatch(f.SubColor, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_TEXT_COLOR", "Màu chữ không hợp lệ");
        if (ValidateSubStyle(f) is { } badStyle) return badStyle;
        if (f.Glossary is { Length: > 5000 }) return I18n.Of("GLOSSARY_TOO_LONG_MAX_5000_CHARACTERS", "Bảng thuật ngữ quá dài (tối đa 5000 ký tự)");
        if (f.FitDub && string.IsNullOrEmpty(f.Refine)) return I18n.Of("SHORTENING_SENTENCES_REQUIRES_AI_PROVIDER_GENERAL", "Rút gọn câu cần chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file");
        if (!double.IsFinite(f.SubBgOpacity) || f.SubBgOpacity is < 0 or > 1) return I18n.Of("BACKGROUND_OPACITY_MUST_BETWEEN_0_1", "Độ đậm nền phải từ 0 đến 1");
        if (f.Speakers is < 1 or > 6) return I18n.Of("NUMBER_SPEAKERS_MUST_1_6", "Số người nói phải từ 1 đến 6");
        if (!string.IsNullOrEmpty(f.SpeakerVoices) && !Regex.IsMatch(f.SpeakerVoices, @"^[1-6]=(sapi|piper|xtts|vieneu-rust|vieneu)(:[\w.\-]+)?(,[1-6]=(sapi|piper|xtts|vieneu-rust|vieneu)(:[\w.\-]+)?)*$")) return I18n.Of("INVALID_VOICE_PER_ROLE", "Giọng theo vai không hợp lệ");
        if (!string.IsNullOrEmpty(f.Vertical) && f.Vertical is not ("blur" or "crop")) return I18n.Of("INVALID_VERTICAL_FRAME_STYLE", "Kiểu khung dọc không hợp lệ");
        if (!string.IsNullOrEmpty(f.LogoPos) && f.LogoPos is not ("tl" or "tr" or "bl" or "br")) return I18n.Of("INVALID_LOGO_POSITION", "Vị trí logo không hợp lệ");
        if (f.LogoOpacity is < 0 or > 1) return I18n.Of("LOGO_OPACITY_MUST_BETWEEN_0_1", "Độ mờ logo phải từ 0 đến 1");
        if (!string.IsNullOrEmpty(f.OcrRegion) && !Regex.IsMatch(f.OcrRegion, @"^(0(\.\d{1,4})?|1(\.0+)?)(,(0(\.\d{1,4})?|1(\.0+)?)){3}$")) return I18n.Of("INVALID_TEXT_AREA", "Vùng chữ không hợp lệ");
        if (!string.IsNullOrEmpty(f.Clip) && !Regex.IsMatch(f.Clip, @"^(\d{1,5}(:\d{1,2}){0,2}(\.\d+)?)?-(\d{1,5}(:\d{1,2}){0,2}(\.\d+)?)?$")) return I18n.Of("INVALID_SEGMENT_E_G_0_30", "Đoạn cắt không hợp lệ (vd 0-30 hoặc 1:00-2:30)");
        if (f.ExportName is { Length: > 150 }) return I18n.Of("EXPORT_NAME_TOO_LONG", "export_name quá dài");
        if (!string.IsNullOrEmpty(f.VoiceFx))
        {
            try { if (f.VoiceFx.Length > 600 || System.Text.Json.Nodes.JsonNode.Parse(f.VoiceFx) is not System.Text.Json.Nodes.JsonObject) return I18n.Of("VOICE_EFFECT_NOT_VALID", "Giọng đổi không hợp lệ"); }
            catch (JsonException) { return I18n.Of("VOICE_EFFECT_NOT_VALID", "Giọng đổi không hợp lệ"); }
        }
        return null;
    }

    /// <summary>The 2.1 subtitle style fields, checked apart so Shorts and the workflow can reuse the same words (plan §5).
    /// A font is a family name, never a path; every number is finite before its range test, so NaN cannot slip through a comparison.</summary>
    public static I18nText? ValidateSubStyle(JobsController.JobSettings f)
    {
        if (!string.IsNullOrEmpty(f.SubFont) && !Regex.IsMatch(f.SubFont, @"^[\p{L}\p{N} .\-_]{1,80}$")) return I18n.Of("INVALID_SUBTITLE_FONT", "Tên phông chữ phụ đề không hợp lệ");
        if (f.SubAlign != 0 && f.SubAlign is < 1 or > 9) return I18n.Of("INVALID_SUBTITLE_ALIGN", "Vị trí phụ đề phải từ 1 đến 9");
        if (f.SubMarginV is < 0 or > 35) return I18n.Of("INVALID_SUBTITLE_MARGIN", "Lề dọc phụ đề phải từ 0 đến 35%");
        if (f.SubOutline is { } ol && (!double.IsFinite(ol) || ol is < 0 or > 6)) return I18n.Of("INVALID_SUBTITLE_OUTLINE", "Độ dày viền phụ đề phải từ 0 đến 6");
        if (!string.IsNullOrEmpty(f.SubOutlineColor) && !Regex.IsMatch(f.SubOutlineColor, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_SUBTITLE_OUTLINE_COLOR", "Màu viền phụ đề không hợp lệ");
        if (f.SubShadow is { } sh && (!double.IsFinite(sh) || sh is < 0 or > 6)) return I18n.Of("INVALID_SUBTITLE_SHADOW", "Độ đổ bóng phụ đề phải từ 0 đến 6");
        if (!double.IsFinite(f.SubSpacing) || f.SubSpacing is < 0 or > 10) return I18n.Of("INVALID_SUBTITLE_SPACING", "Độ giãn chữ phải từ 0 đến 10");
        if (!string.IsNullOrEmpty(f.SubEffect) && f.SubEffect is not ("fade" or "pop" or "slide" or "glow" or "typewriter" or "highlight")) return I18n.Of("INVALID_SUBTITLE_EFFECT", "Hiệu ứng phụ đề không hợp lệ");
        if (!string.IsNullOrEmpty(f.SubHighlightColor) && !Regex.IsMatch(f.SubHighlightColor, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_SUBTITLE_HIGHLIGHT_COLOR", "Màu nhấn từ không hợp lệ");
        return null;
    }

    /// <summary>The whole subtitle style, the four pre-2.1 fields included: what Shorts validates on a shared style before
    /// cutting (plan §5.1). Validate() above checks the same four inside its longer list; the words are one and the same.</summary>
    public static I18nText? ValidateStyleAll(JobsController.JobSettings f)
    {
        if (!string.IsNullOrEmpty(f.SubBg) && !Regex.IsMatch(f.SubBg, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_SUBTITLE_BACKGROUND_COLOR", "Màu nền phụ đề không hợp lệ");
        if (f.SubSize != 0 && f.SubSize is < 8 or > 72) return I18n.Of("FONT_SIZE_FROM_8_72", "Cỡ chữ từ 8 đến 72");
        if (!string.IsNullOrEmpty(f.SubColor) && !Regex.IsMatch(f.SubColor, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_TEXT_COLOR", "Màu chữ không hợp lệ");
        if (!double.IsFinite(f.SubBgOpacity) || f.SubBgOpacity is < 0 or > 1) return I18n.Of("BACKGROUND_OPACITY_MUST_BETWEEN_0_1", "Độ đậm nền phải từ 0 đến 1");
        return ValidateSubStyle(f);
    }
}