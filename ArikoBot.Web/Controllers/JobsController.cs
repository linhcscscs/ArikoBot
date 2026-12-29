using System.Text.Json.Serialization;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.Mvc.Filters;

[ApiController]
[Route("api/jobs")]
public class JobsController(JobRunner runner, SetupService setup, PrefStore prefs) : ControllerBase
{
    /// <summary>Options shared by upload (form) and link (JSON) jobs.</summary>
    public class JobSettings
    {
        public string Tgt { get; set; } = "vi";
        public string? Src { get; set; }
        public string Model { get; set; } = "small";
        public bool Sub { get; set; } = true;
        public bool Dub { get; set; }
        public bool Ocr { get; set; }
        [FromForm(Name = "keep_bg"), JsonPropertyName("keep_bg")] public bool KeepBg { get; set; } = true;
        [FromForm(Name = "ocr_mode"), JsonPropertyName("ocr_mode")] public string OcrMode { get; set; } = "erase"; // erase | box
        [FromForm(Name = "ocr_region"), JsonPropertyName("ocr_region")] public string? OcrRegion { get; set; } // "x,y,w,h" fractions of the frame
        public string? Vertical { get; set; }                   // 9:16 export: "blur" | "crop"
        [FromForm(Name = "logo_pos"), JsonPropertyName("logo_pos")] public string? LogoPos { get; set; } // corner of the stored logo: tl|tr|bl|br
        [FromForm(Name = "logo_opacity"), JsonPropertyName("logo_opacity")] public double LogoOpacity { get; set; } = 1;
        public string Formats { get; set; } = "srt";           // subtitle export formats: srt,vtt,ass,txt
        /// <summary>Workflow agent steps (JSON array of instructions) run by the external LLM after translation, in order.</summary>
        public string? Agents { get; set; }
        /// <summary>Dub by role: number of different speakers in the video (1 = single voice) and their voices "1=piper:x,2=sapi" (order of first appearance).</summary>
        [FromForm(Name = "sub_size"), JsonPropertyName("sub_size")] public int SubSize { get; set; }        // burn-in font size, 0 = default
        [FromForm(Name = "sub_color"), JsonPropertyName("sub_color")] public string? SubColor { get; set; }  // "#RRGGBB"
        [FromForm(Name = "sub_top"), JsonPropertyName("sub_top")] public bool SubTop { get; set; }
        // the 2.1 subtitle style card (docs/design/agy-subs-ass-plan.md §1.1); every old job omits these and keeps the old look
        [FromForm(Name = "sub_font"), JsonPropertyName("sub_font")] public string? SubFont { get; set; }    // family name only, never a path: the data/fonts/ folder is the server's own
        [FromForm(Name = "sub_align"), JsonPropertyName("sub_align")] public int SubAlign { get; set; }     // ASS numpad 1..9, 0 = fall back to sub_top
        [FromForm(Name = "sub_margin_v"), JsonPropertyName("sub_margin_v")] public int? SubMarginV { get; set; }  // percent of frame height, null = auto
        [FromForm(Name = "sub_bold"), JsonPropertyName("sub_bold")] public bool SubBold { get; set; }
        [FromForm(Name = "sub_italic"), JsonPropertyName("sub_italic")] public bool SubItalic { get; set; }
        [FromForm(Name = "sub_outline"), JsonPropertyName("sub_outline")] public double? SubOutline { get; set; }       // 0..6, null = automatic
        [FromForm(Name = "sub_outline_color"), JsonPropertyName("sub_outline_color")] public string? SubOutlineColor { get; set; }
        [FromForm(Name = "sub_shadow"), JsonPropertyName("sub_shadow")] public double? SubShadow { get; set; }          // 0..6, null = automatic
        [FromForm(Name = "sub_spacing"), JsonPropertyName("sub_spacing")] public double SubSpacing { get; set; }       // 0..10
        [FromForm(Name = "sub_effect"), JsonPropertyName("sub_effect")] public string? SubEffect { get; set; }         // "" | fade | pop | slide | glow | typewriter | highlight
        [FromForm(Name = "sub_highlight_color"), JsonPropertyName("sub_highlight_color")] public string? SubHighlightColor { get; set; }
        [FromForm(Name = "sub_share_style"), JsonPropertyName("sub_share_style")] public bool SubShareStyle { get; set; } // Shorts/workflow: take the live Video-tab style (resolved before the run, never sent to Python)
        public string? Glossary { get; set; }                  // "from => to" per line, applied to the translation
        [FromForm(Name = "fit_dub"), JsonPropertyName("fit_dub")] public bool FitDub { get; set; }        // shorten long lines with the external LLM
        public bool Review { get; set; }                        // stop after translating so the lines can be edited
        public string? Clip { get; set; }                       // "from-to": only translate this part (seconds or mm:ss, either side may be empty)
        public int Speakers { get; set; } = 1;
        /// <summary>Box behind burnt-in subtitles: "#RRGGBB" (empty = none) and its opacity 0..1.</summary>
        [FromForm(Name = "sub_bg"), JsonPropertyName("sub_bg")] public string? SubBg { get; set; }
        [FromForm(Name = "sub_bg_opacity"), JsonPropertyName("sub_bg_opacity")] public double SubBgOpacity { get; set; } = 0.6;
        [FromForm(Name = "speaker_voices"), JsonPropertyName("speaker_voices")] public string? SpeakerVoices { get; set; }
        public bool Denoise { get; set; }                      // filter noise from the audio before speech recognition
        public bool Song { get; set; }                         // the audio is mostly singing: speech recognition skips the voice filter
        /// <summary>Steps done by the AI account of Refine instead of the local models: translation local|ai, speech recognition local|api (+ its model).</summary>
        [FromForm(Name = "translate_engine"), JsonPropertyName("translate_engine")] public string TranslateEngine { get; set; } = "local";
        [FromForm(Name = "asr_engine"), JsonPropertyName("asr_engine")] public string AsrEngine { get; set; } = "local";
        [FromForm(Name = "asr_model"), JsonPropertyName("asr_model")] public string? AsrModel { get; set; }
        public bool Bilingual { get; set; }                    // subtitle export: original under the translation
        public bool Accents { get; set; } = true;             // false: strip diacritics from subtitles/on-screen text
        public string? Refine { get; set; }                   // a key of Crawler.Providers: polish MT with an external LLM
        [FromForm(Name = "refine_model"), JsonPropertyName("refine_model")] public string? RefineModel { get; set; }
        [FromForm(Name = "refine_url"), JsonPropertyName("refine_url")] public string? RefineUrl { get; set; }
        [FromForm(Name = "refine_key"), JsonPropertyName("refine_key")] public string? RefineKey { get; set; }
        public bool Expressive { get; set; } = true;          // intonation from punctuation
        /// <summary>Voice changer applied to the dubbed lines: {"params": {...}, "ai": "name"}.</summary>
        [FromForm(Name = "voice_fx"), JsonPropertyName("voice_fx")] public string? VoiceFx { get; set; }
        public string Tts { get; set; } = "sapi";            // sapi | piper | xtts
        public string? Voice { get; set; }                    // piper voice name in models/voices (auto-downloaded)
        /// <summary>Sub-folder of the export root (config VideoTranslator:ExportRoot) the results are copied to.</summary>
        [FromForm(Name = "export_dir"), JsonPropertyName("export_dir")] public string? ExportDir { get; set; }
        /// <summary>File-name pattern for exported files, e.g. "{name}.{lang}"; tokens {name} {lang} {type} {date} {time} {job}.</summary>
        [FromForm(Name = "export_name"), JsonPropertyName("export_name")] public string? ExportName { get; set; }
        /// <summary>Use a file/folder already on this machine instead of an upload (local requests only).</summary>
        [FromForm(Name = "local_path"), JsonPropertyName("local_path")] public string? LocalPath { get; set; }
    }

    public class ScriptRequest : JobSettings
    {
        public string Script { get; set; } = "";
        public string Roles { get; set; } = "";   // "An=piper:vi_VN-x,Binh=xtts:myvoice,Dan=sapi"
        public double Gap { get; set; } = 0.4;
        public bool Emotions { get; set; } = true;          // honour "(vui)" style emotion tags
        [JsonPropertyName("emotion_strength")] public double EmotionStrength { get; set; } = 1.0;  // 0-2
    }

    public class CreateJobForm : JobSettings
    {
        public IFormFile? File { get; set; }
        [FromForm(Name = "voice_files")] public List<IFormFile> VoiceFiles { get; set; } = []; // imported voice: .onnx(+.json) for piper, .wav for xtts
    }

    public class UrlJobRequest : JobSettings
    {
        public string Url { get; set; } = "";
    }

    public class ComicForm : JobSettings
    {
        public List<IFormFile> Files { get; set; } = [];       // page images, or one .zip/.cbz
        [FromForm(Name = "ocr_engine")] public string OcrEngine { get; set; } = "auto"; // auto | easyocr | rapidocr | manga-ocr
        public string Clean { get; set; } = "auto";            // auto | cv2 | lama
        public string Kind { get; set; } = "comic";            // comic | photo | document
    }

    static readonly HashSet<string> Engines = ["sapi", "piper", "xtts", "vieneu", "vieneu-rust", "api"];
    static readonly HashSet<string> Models = ["tiny", "base", "small", "medium", "large-v3", "turbo"];

    bool HasProfile(string? name) => !string.IsNullOrEmpty(name) && Regex.IsMatch(name, @"^[\w][\w.\-]{0,40}$") && System.IO.File.Exists(Path.Combine(runner.VoicesDir, name, "reference.wav"));

    internal static I18nText? Validate(JobSettings f)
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
        if (!ValidExportDir(f.ExportDir)) return I18n.Of("EXPORT_DIR_MUST_SUBFOLDER_NAME_ABSOLUTE", "export_dir phải là tên thư mục con hoặc đường dẫn tuyệt đối trên máy (không UNC, không ..)");
        if (!string.IsNullOrEmpty(f.Agents))
        {
            try { var a = System.Text.Json.JsonSerializer.Deserialize<string[]>(f.Agents); if (a is null || a.Length > 5 || f.Agents.Length > 24000 /* Windows command line limit */ || a.Any(x => string.IsNullOrWhiteSpace(x) || x.Length > 8000)) return I18n.Of("AGENT_AT_MOST_5_STEPS_EACH", "Agent: tối đa 5 bước, mỗi lệnh 1–8000 ký tự, tổng không quá 24000"); }
            catch (System.Text.Json.JsonException) { return I18n.Of("AGENT_INVALID_COMMAND_LIST", "Agent: danh sách lệnh không hợp lệ"); }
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
            catch (System.Text.Json.JsonException) { return I18n.Of("VOICE_EFFECT_NOT_VALID", "Giọng đổi không hợp lệ"); }
        }
        return null;
    }

    /// <summary>The 2.1 subtitle style fields, checked apart so Shorts and the workflow can reuse the same words (plan §5).
    /// A font is a family name, never a path; every number is finite before its range test, so NaN cannot slip through a comparison.</summary>
    internal static I18nText? ValidateSubStyle(JobSettings f)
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
    internal static I18nText? ValidateStyleAll(JobSettings f)
    {
        if (!string.IsNullOrEmpty(f.SubBg) && !Regex.IsMatch(f.SubBg, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_SUBTITLE_BACKGROUND_COLOR", "Màu nền phụ đề không hợp lệ");
        if (f.SubSize != 0 && f.SubSize is < 8 or > 72) return I18n.Of("FONT_SIZE_FROM_8_72", "Cỡ chữ từ 8 đến 72");
        if (!string.IsNullOrEmpty(f.SubColor) && !Regex.IsMatch(f.SubColor, "^#[0-9a-fA-F]{6}$")) return I18n.Of("INVALID_TEXT_COLOR", "Màu chữ không hợp lệ");
        if (!double.IsFinite(f.SubBgOpacity) || f.SubBgOpacity is < 0 or > 1) return I18n.Of("BACKGROUND_OPACITY_MUST_BETWEEN_0_1", "Độ đậm nền phải từ 0 đến 1");
        return ValidateSubStyle(f);
    }

    /// <summary>The downloadable parts (Modules.cs) a video job uses.</summary>
    static string[] Parts(JobSettings f) => JobRunner.PartsOf(Opts(f, null, null));

    static bool ValidExportDir(string? d) =>
        string.IsNullOrEmpty(d) || (Path.IsPathFullyQualified(d) ? LocalPath.Ok(d) && !d.Split('\\', '/').Contains("..") : Regex.IsMatch(d, @"^[\w][\w .\-]*$"));

    bool Local => HttpContext.Connection.RemoteIpAddress is { } ip && System.Net.IPAddress.IsLoopback(ip) && !LocalOnlyAttribute.Passed(Request);

    /// <summary>An AI account's key kept in a job's options is the owner's to spend: a draft is rendered or read aloud with it only from this machine.</summary>
    I18nResult? OwnersKey(RefineOptions? account) => Local || string.IsNullOrEmpty(account?.Key) ? null
        : I18n.Forbidden("ONLY_AVAILABLE_MACHINE_RUNNING_APP_OPENED", "Chỉ dùng được trên chính máy chạy ứng dụng (mở bằng http://127.0.0.1).");

    /// <summary>Pages get only a mask for a saved key (GET /api/prefs): the real one is filled in here.</summary>
    void FillKey(JobSettings f) => f.RefineKey = prefs.KeyFor(HttpContext, f.Refine, f.RefineUrl, f.RefineKey);

    /// <summary>local_path must be an absolute, existing, non-UNC path and the request must come from this machine.</summary>
    I18nText? CheckLocal(string path, bool folderOk, params string[] exts)
    {
        if (!Local) return I18n.Of("LOCAL_FILE_PATHS_CAN_ONLY_USED", "Chỉ dùng được đường dẫn trên máy khi truy cập từ chính máy này");
        if (!LocalPath.Ok(path) || path.Split('\\', '/').Contains("..")) return I18n.Of("INVALID_SOURCE_PATH", "Đường dẫn nguồn không hợp lệ");
        if (Directory.Exists(path)) return folderOk ? null : I18n.Of("FILE_REQUIRED_NOT_FOLDER", "Cần một file, không phải thư mục");
        if (!System.IO.File.Exists(path)) return I18n.Of("SOURCE_PATH_NOT_FOUND", "Không tìm thấy đường dẫn nguồn");
        return exts.Length == 0 || exts.Contains(Path.GetExtension(path).ToLowerInvariant()) ? null : I18n.Of("UNSUPPORTED_FILE_TYPE", "Loại file không được hỗ trợ");
    }

    /// <summary>A folder anywhere on this machine is for the person at it, like local_path; others get sub-folders of the export root.</summary>
    I18nText? CheckExport(string? dir) => Local || string.IsNullOrEmpty(dir) || !Path.IsPathFullyQualified(dir) ? null
        : I18n.Of("LOCAL_FILE_PATHS_CAN_ONLY_USED", "Chỉ dùng được đường dẫn trên máy khi truy cập từ chính máy này");

    internal static JobOptions Opts(JobSettings f, string? voice, string? voiceRef) =>
        new(f.Tgt, f.Src, f.Model, f.Sub, f.Dub, f.Ocr, f.KeepBg, f.Tts, voice, voiceRef, f.Expressive,
            f.OcrMode == "box" ? "box" : "erase", f.Accents,
            string.IsNullOrEmpty(f.Refine) ? null : new(f.Refine, f.RefineModel, f.RefineUrl, f.RefineKey), f.ExportDir,
            string.IsNullOrEmpty(f.Formats) ? "srt" : f.Formats, f.Bilingual, f.ExportName, f.Denoise,
            string.IsNullOrEmpty(f.Agents) ? null : System.Text.Json.JsonSerializer.Deserialize<string[]>(f.Agents), f.Speakers, f.SpeakerVoices ?? "", f.SubBg ?? "", f.SubBgOpacity, f.Review, null, f.SubSize, f.SubColor ?? "", f.SubTop, f.Glossary ?? "", f.FitDub, f.Clip ?? "", f.OcrRegion ?? "", f.Vertical ?? "", f.LogoPos ?? "", f.LogoOpacity, f.VoiceFx ?? "",
            f.TranslateEngine, f.AsrEngine, f.AsrModel ?? "", f.Song,
            f.SubFont ?? "", f.SubAlign, f.SubMarginV, f.SubBold, f.SubItalic, f.SubOutline, f.SubOutlineColor ?? "", f.SubShadow, f.SubSpacing, f.SubEffect ?? "", f.SubHighlightColor ?? "");

    /// <summary>Our own copy of the sound of a WAV past the RIFF header (RF64, BW64), written as RIFF in its place. False when it holds no sound.</summary>
    async Task<bool> Plain(string wav)
    {
        var raw = wav + ".raw.wav"; // the check is made again there, by this extension
        System.IO.File.Move(wav, raw);
        try { return await runner.CleanUpload(raw, wav, HttpContext.RequestAborted); }
        finally { System.IO.File.Delete(raw); }
    }

    [HttpPost, DisableRequestSizeLimit, UploadRoom]
    public async Task<IActionResult> Create([FromForm] CreateJobForm f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var localSrc = !string.IsNullOrEmpty(f.LocalPath);
        if (!localSrc && (f.File is null || f.File.Length == 0)) return I18n.Bad("MISSING_VIDEO_FILE", "Thiếu file video");
        if ((Validate(f) ?? CheckExport(f.ExportDir)) is { } bad) return I18n.Bad(bad);
        if (localSrc && CheckLocal(f.LocalPath!, false, ".mp4", ".mkv", ".mov", ".avi", ".webm", ".m4v", ".flv", ".wmv", ".mp3", ".wav", ".m4a") is { } badSrc) return I18n.Bad(badSrc);
        if (localSrc && JobRunner.MediaKind(f.LocalPath!) is null) return I18n.Bad(JobRunner.NotMedia()); // by what it holds: the name alone lets a list of files in
        if (await runner.MissingAsync(Parts(f)) is { } missing) return I18n.Conflict(missing);

        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid);
        Directory.CreateDirectory(dir);
        var video = localSrc ? Path.GetFullPath(f.LocalPath!) : Path.Combine(dir, VtCore.SafeFilename(f.File!.FileName));
        if (!localSrc)
        {
            var raw = Path.Combine(dir, ".raw");
            await using (var fs = System.IO.File.Create(raw)) await f.File!.CopyToAsync(fs);
            // the pipeline only ever sees our own copy of an upload (Portal), under the name it came with
            if (await runner.TakeUpload(raw, video, HttpContext.RequestAborted) is { } clean) video = clean;
            else { Directory.Delete(dir, true); return I18n.Bad(JobRunner.NotMedia()); }
        }

        string? voice = f.Tts is "piper" or "xtts" or "vieneu" or "vieneu-rust" or "api" ? f.Voice : null, voiceRef = null;
        foreach (var vf in f.VoiceFiles) // imported voice model / reference sample, kept inside the job folder
        {
            var vp = Path.Combine(dir, VtCore.SafeFilename(vf.FileName));
            // a model with its settings or a sample that is a WAV by what it holds, nothing else; and never over the job's own video
            var head = new byte[12];
            await using (var peek = vf.OpenReadStream()) head = head[..await peek.ReadAtLeastAsync(head, head.Length, false)];
            if (!Regex.IsMatch(vp, @"\.(onnx|onnx\.json|wav)$", RegexOptions.IgnoreCase) || (vp.EndsWith(".wav", StringComparison.OrdinalIgnoreCase) && JobRunner.MediaFormat(head, ".wav") is null))
            {
                Directory.Delete(dir, true);
                return I18n.Bad(JobRunner.NotMedia());
            }
            while (System.IO.File.Exists(vp)) vp = Path.Combine(dir, "_" + Path.GetFileName(vp));
            await using (var vs = System.IO.File.Create(vp)) await vf.CopyToAsync(vs);
            // a sample written as RF64 or BW64 becomes an ordinary WAV: the voice engines read it with their own readers, not all of which know the two
            if (JobRunner.Wave64(head) && !await Plain(vp)) { Directory.Delete(dir, true); return I18n.Bad(JobRunner.NotMedia()); }
            if (vp.EndsWith(".onnx", StringComparison.OrdinalIgnoreCase)) voice = vp; else if (vp.EndsWith(".wav", StringComparison.OrdinalIgnoreCase)) voiceRef = vp;
        }
        var refused = f.Dub && f.Tts is "xtts" or "vieneu" && voiceRef is null && !HasProfile(f.Voice) ? (f.Tts == "xtts" ? I18n.Bad("XTTS_NEEDS_SAMPLE_VOICE_FILE_WAV", "XTTS cần file giọng mẫu (.wav) hoặc một giọng đã train") : I18n.Bad("SAMPLE_VOICE_FILE_OR_TRAINED_VOICE_NEEDED", "Cần file giọng mẫu (.wav) hoặc một giọng đã train"))
            : f.Dub && f.Tts == "piper" && voice is null ? I18n.Bad("PIPER_NEEDS_VOICE_NAME_ONNX_FILE", "Piper cần tên giọng hoặc file .onnx") : null;
        if (refused is not null) { Directory.Delete(dir, true); return refused; } // the upload is already on disk and no job will ever own it

        FillKey(f);
        return Ok(Dto(runner.Start(video, jid, Opts(f, voice, voiceRef))));
    }

    /// <summary>Read a multi-role script aloud (dialogue, discussion…): one voice per role.</summary>
    [HttpPost("/api/scripts")]
    public async Task<IActionResult> CreateScript([FromBody] ScriptRequest f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (Blank(f.Script)) return I18n.Bad("SCRIPT_IS_EMPTY", "Kịch bản trống");
        if (f.Script.Length > 200_000) return I18n.Bad("SCRIPT_IS_TOO_LONG", "Kịch bản quá dài");
        if ((Validate(f) ?? CheckExport(f.ExportDir)) is { } bad) return I18n.Bad(bad);
        if (f.EmotionStrength is < 0 or > 2) return I18n.Bad("EMOTION_INTENSITY_0_2", "Cường độ cảm xúc 0–2");
        if (f.Gap is < 0 or > 5) return I18n.Bad("PAUSE_0_5_SECONDS", "Khoảng nghỉ 0–5 giây");
        // every role: name=engine[:voice]; names/voices restricted so nothing odd reaches the command line
        if (f.Roles.Length > 0 && !Regex.IsMatch(f.Roles, @"^[\p{L}\p{N} _.\-]{1,30}=(sapi|piper|xtts|vieneu-rust|vieneu)(:[\w.\-]+)?(,[\p{L}\p{N} _.\-]{1,30}=(sapi|piper|xtts|vieneu-rust|vieneu)(:[\w.\-]+)?)*$")) return I18n.Bad("INVALID_ROLE_LIST", "Danh sách vai không hợp lệ");
        foreach (var r in f.Roles.Split(',', StringSplitOptions.RemoveEmptyEntries))
            // a role without a voice name is refused too: script.py gives it no sample and the job would fail half-way
            if (Regex.Match(r, "=(xtts|vieneu)(?::(.*))?$") is { Success: true } clone && !HasProfile(clone.Groups[2].Value))
                return clone.Groups[1].Value == "xtts" ? I18n.Bad("XTTS_VOICE_NOT_TRAINED", $"Giọng XTTS “{r}” chưa được train ở Giọng → Tạo giọng", r)
                    : I18n.Bad("VOICE_NOT_TRAINED", $"Giọng “{r}” chưa được train ở Giọng → Tạo giọng", r);
        if (f.Tts == "api") return I18n.Bad("INVALID_DUBBING_ENGINE", "Engine lồng tiếng không hợp lệ"); // script.py has no AI voice
        if (f.Tts == "piper" && string.IsNullOrEmpty(f.Voice)) return I18n.Bad("DEFAULT_PIPER_VOICE_NEEDS_VOICE_NAME", "Giọng mặc định Piper cần tên giọng");
        if (f.Tts is "xtts" or "vieneu" && !HasProfile(f.Voice)) return f.Tts == "xtts" ? I18n.Bad("DEFAULT_XTTS_VOICE_NEEDS_TRAINED_VOICE", "Giọng mặc định XTTS cần một giọng đã train") : I18n.Bad("DEFAULT_VOICE_NEEDS_TRAINED_VOICE", "Giọng mặc định cần một giọng đã train");
        var o = new ScriptOptions(f.Tgt, f.Tts, f.Voice, f.Roles, f.Gap, f.Expressive, f.ExportDir, f.ExportName, f.Emotions, f.EmotionStrength);
        if (await runner.MissingAsync(JobRunner.PartsOf(o)) is { } missing) return I18n.Conflict(missing);
        var jid = Guid.NewGuid().ToString("N")[..12];
        return Ok(Dto(runner.StartScript(jid, f.Script, o)));
    }

    [HttpPost("/api/prefetch")]
    public IActionResult Prefetch([FromBody] JobSettings f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        f.Src = string.IsNullOrEmpty(f.Src) ? "en" : f.Src;
        if (Validate(f) is { } bad) return I18n.Bad(bad);
        return Ok(Dto(runner.StartPrefetch(Guid.NewGuid().ToString("N")[..12], f.Src, f.Tgt, f.Model)));
    }

    /// <summary>Comic / manga translation: upload page images or a .zip/.cbz; get a .cbz back.</summary>
    [HttpPost("/api/comics"), DisableRequestSizeLimit]
    public async Task<IActionResult> CreateComic([FromForm] ComicForm f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        var localSrc = !string.IsNullOrEmpty(f.LocalPath);
        if (f.Files.Count == 0 && !localSrc) return I18n.Bad("NO_IMAGE_YET", "Chưa có ảnh");
        f.Src = string.IsNullOrEmpty(f.Src) ? "ja" : f.Src;
        if ((Validate(f) ?? CheckExport(f.ExportDir)) is { } bad) return I18n.Bad(bad);
        if (localSrc && CheckLocal(f.LocalPath!, true, ".zip", ".cbz") is { } badSrc) return I18n.Bad(badSrc);
        if (f.OcrEngine is not ("auto" or "easyocr" or "rapidocr" or "manga-ocr" or "ai") || f.Clean is not ("auto" or "cv2" or "lama") || f.Kind is not ("comic" or "photo" or "document")) return I18n.Bad("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        if (f.OcrEngine == "ai" && string.IsNullOrEmpty(f.Refine)) return I18n.Bad("AI_ENGINE_NEEDS_PROVIDER", "Bộ máy AI cần chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file"); // ai translation: Validate
        // "auto" falls back to EasyOCR / OpenCV when manga-ocr / LaMa are missing
        if (await runner.MissingAsync(JobRunner.PartsOf(new ComicOptions(f.Tgt, f.Src, f.OcrEngine, f.Clean, f.Accents, null, null, Kind: f.Kind))) is { } missing) return I18n.Conflict(missing);

        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid, "in");
        Directory.CreateDirectory(dir);
        var names = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
        foreach (var file in f.Files) // names flattened and sanitized: no path traversal, keeps original page names
        {
            var name = VtCore.SafeFilename(file.FileName);
            while (!names.Add(name)) name = "_" + name;
            await using var fs = System.IO.File.Create(Path.Combine(dir, name));
            await file.CopyToAsync(fs);
        }
        var archive = Directory.GetFiles(dir).FirstOrDefault(p => p.EndsWith(".zip", StringComparison.OrdinalIgnoreCase) || p.EndsWith(".cbz", StringComparison.OrdinalIgnoreCase));
        FillKey(f);
        var job = runner.StartComic(jid, localSrc ? Path.GetFullPath(f.LocalPath!) : archive ?? dir, new(f.Tgt, f.Src, f.OcrEngine, f.Clean, f.Accents,
            string.IsNullOrEmpty(f.Refine) ? null : new(f.Refine, f.RefineModel, f.RefineUrl, f.RefineKey), f.ExportDir, null, f.ExportName, f.Glossary ?? "", f.Kind, f.TranslateEngine));
        return Ok(Dto(job));
    }

    /// <summary>Edit loop: take the JSON a comic job exported, edit the texts, upload it here to re-render the same pages.</summary>
    [HttpPost("/api/comics/{id}/apply"), RequestSizeLimit(20_000_000)]
    public async Task<IActionResult> ApplyComicEdits(string id, [FromForm] IFormFile edits, [FromForm] string? clean, [FromForm] bool accents = true, [FromForm(Name = "export_dir")] string? exportDir = null, [FromForm(Name = "export_name")] string? exportName = null)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!Regex.IsMatch(id, "^[0-9a-f]{12}$")) return NotFound();
        var input = Path.Combine(runner.DataDir, id, "in");
        if (!Directory.Exists(input)) return I18n.NotFound("ORIGINAL_PAGES_JOB_NOT_FOUND", "Không tìm thấy trang gốc của job này");
        if (edits is null || edits.Length == 0) return I18n.Bad("MISSING_JSON_FILE", "Thiếu file JSON");
        clean = string.IsNullOrEmpty(clean) ? "auto" : clean;
        if (clean is not ("auto" or "cv2" or "lama")) return I18n.Bad("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        if (clean == "lama" && await runner.MissingAsync("lama") is { } missing) return I18n.Conflict(missing);
        if (!ValidExportDir(exportDir)) return I18n.Bad("INVALID_EXPORT_DIR", "export_dir không hợp lệ");
        if (CheckExport(exportDir) is { } notHere) return I18n.Bad(notHere);

        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid);
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, "edits.json");
        await using (var fs = System.IO.File.Create(path)) await edits.CopyToAsync(fs);
        try { using var doc = System.Text.Json.JsonDocument.Parse(await System.IO.File.ReadAllBytesAsync(path)); if (!doc.RootElement.TryGetProperty("pages", out _)) return I18n.Bad("JSON_MISSING_PAGES_SECTION", "JSON thiếu mục pages"); }
        catch (System.Text.Json.JsonException) { return I18n.Bad("FILE_IS_NOT_VALID_JSON", "File không phải JSON hợp lệ"); }

        var archive = Directory.GetFiles(input).FirstOrDefault(p => p.EndsWith(".zip", StringComparison.OrdinalIgnoreCase) || p.EndsWith(".cbz", StringComparison.OrdinalIgnoreCase));
        var job = runner.StartComic(jid, archive ?? input, new("vi", "ja", "auto", clean, accents, null, exportDir, path, exportName));
        return Ok(Dto(job));
    }

    /// <summary>Train a voice profile from a recording (your own voice) or a video (its speaker); noise is removed first.</summary>
    [HttpPost("/api/voices"), DisableRequestSizeLimit, UploadRoom]
    public async Task<IActionResult> TrainVoice([FromForm] IFormFile file, [FromForm] string name, [FromForm] string? lang, [FromForm] string? ranges,
        [FromForm] bool denoise = true, [FromForm] bool isolate = false, [FromForm] string model = "small")
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (file is null || file.Length == 0) return I18n.Bad("MISSING_AUDIO_VIDEO_FILE", "Thiếu file âm thanh/video");
        if (!Regex.IsMatch(name ?? "", @"^[\w][\w.\-]{0,40}$")) return I18n.Bad("VOICE_NAME_MAY_CONTAIN_ONLY_LETTERS", "Tên giọng chỉ gồm chữ, số, _ - . (tối đa 41 ký tự)");
        if (Directory.Exists(Path.Combine(runner.VoicesDir, name))) return I18n.Conflict("VOICE_ALREADY_EXISTS", $"Giọng '{name}' đã tồn tại", name);
        if (!Models.Contains(model)) return I18n.Bad("INVALID_MODEL", "Model không hợp lệ");
        if (!string.IsNullOrEmpty(lang) && !Regex.IsMatch(lang, "^[a-z]{2,3}$")) return I18n.Bad("INVALID_LANGUAGE_CODE", "Mã ngôn ngữ không hợp lệ");
        if (!string.IsNullOrEmpty(ranges) && !Regex.IsMatch(ranges, @"^[\d:.,;\s\-]+$")) return I18n.Bad("INVALID_TIME_RANGE_E_G_00", "Khoảng thời gian không hợp lệ (vd 00:10-01:30,03:00-04:10)");
        if (isolate && await runner.MissingAsync("separate") is { } missing) return I18n.Conflict(missing);

        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid);
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, VtCore.SafeFilename(file.FileName));
        var raw = Path.Combine(dir, ".raw");
        await using (var fs = System.IO.File.Create(raw)) await file.CopyToAsync(fs);
        // as a job's video: only our own copy of its sound is trained from, never the file as it arrived
        if (await runner.TakeUpload(raw, path, HttpContext.RequestAborted) is { } clean) path = clean;
        else { Directory.Delete(dir, true); return I18n.Bad(JobRunner.NotMedia()); }
        return Ok(Dto(runner.StartVoice(jid, path, new(name!, lang, ranges ?? "", denoise, isolate, model))));
    }

    /// <summary>Trained voice profiles (name, clips, minutes...) for the dubbing picker.</summary>
    [HttpGet("/api/voices")]
    public IActionResult Voices() => Ok(Directory.Exists(runner.VoicesDir)
        ? Directory.GetDirectories(runner.VoicesDir).Select(d => Path.Combine(d, "profile.json")).Where(System.IO.File.Exists)
            .Select(Profile).Where(p => p is not null).ToList()
        : []);

    // one half-written profile (training cancelled while writing) must not hide every other voice
    static System.Text.Json.JsonElement? Profile(string file)
    {
        try { return System.Text.Json.JsonSerializer.Deserialize<System.Text.Json.JsonElement>(System.IO.File.ReadAllText(file)); }
        catch (Exception e) when (e is IOException or System.Text.Json.JsonException) { return null; }
    }

    // the sample is enough to clone the owner's voice: given to this machine only; another device picks a voice by its name (the list above)
    [HttpGet("/api/voices/{name}/{file}"), LocalOnly]
    public IActionResult VoiceFile(string name, string file)
    {
        if (!Regex.IsMatch(name, @"^[\w][\w.\-]{0,40}$") || file is not ("reference.wav" or "metadata.csv" or "profile.json")) return NotFound();
        var p = Path.Combine(runner.VoicesDir, name, file);
        return System.IO.File.Exists(p) ? PhysicalFile(p, file.EndsWith(".wav") ? "audio/wav" : "text/plain") : NotFound();
    }

    /// <summary>Internal API: give a link (direct file or a video page), the server downloads it, translates it and exports the result.</summary>
    [HttpPost("url")]
    public async Task<IActionResult> CreateFromUrl([FromBody] UrlJobRequest r)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        // a pasted share text ("Look at this! https://…") is fine: its first link is taken
        if (DownloadLinks.Find(r.Url ?? "") is not [var link, ..] || !Uri.TryCreate(link, UriKind.Absolute, out var u)) return I18n.Bad("ONLY_HTTP_HTTPS_LINKS_ACCEPTED", "Chỉ nhận link http/https");
        if ((Validate(r) ?? CheckExport(r.ExportDir)) is { } bad) return I18n.Bad(bad);
        if (r.Dub && r.Tts is "xtts" or "vieneu" && !HasProfile(r.Voice)) return r.Tts == "xtts" ? I18n.Bad("XTTS_NEEDS_TRAINED_VOICE_VOICES_TAB", "XTTS cần một giọng đã train (Giọng → Tạo giọng) hoặc dùng endpoint upload") : I18n.Bad("TRAINED_VOICE_NEEDED_VOICES_TAB", "Cần một giọng đã train (Giọng → Tạo giọng) hoặc dùng endpoint upload");
        if (r.Dub && r.Tts == "piper" && string.IsNullOrEmpty(r.Voice)) return I18n.Bad("PIPER_NEEDS_A_VOICE_NAME", "Piper cần tên giọng");
        if (await runner.MissingAsync(Parts(r)) is { } missing) return I18n.Conflict(missing);

        var jid = Guid.NewGuid().ToString("N")[..12];
        FillKey(r);
        return Ok(Dto(runner.StartUrl(jid, u, Opts(r, r.Tts is "piper" or "xtts" or "vieneu" or "vieneu-rust" or "api" ? r.Voice : null, null))));
    }

    /// <summary>Native folder/file chooser on this machine (local requests only). kind=folder|file; start = initial folder.</summary>
    static readonly SemaphoreSlim OneDialog = new(1);

    [HttpGet("/api/pick")]
    public async Task<IActionResult> Pick(string kind = "folder", string? start = null, CancellationToken ct = default)
    {
        if (!Local || !OperatingSystem.IsWindows()) return I18n.Forbidden("FOLDERS_CAN_ONLY_CHOSEN_WHEN_RUNNING", "Chỉ chọn thư mục được khi chạy trên máy Windows này");
        if (!await OneDialog.WaitAsync(0, ct)) return Ok(new { path = "" }); // one dialog at a time: a second request is as if cancelled
        try
        {
            var psi = new System.Diagnostics.ProcessStartInfo("powershell", "-NoProfile -STA -Command \"Add-Type -AssemblyName System.Windows.Forms; " +
                "$s=$env:VT_START; if($env:VT_KIND -eq 'file'){$d=New-Object Windows.Forms.OpenFileDialog; if($s){$d.InitialDirectory=$s}; $ok=$d.ShowDialog(); $r=$d.FileName}" +
                "else{$d=New-Object Windows.Forms.FolderBrowserDialog; if($s){$d.SelectedPath=$s}; $ok=$d.ShowDialog(); $r=$d.SelectedPath}; if($ok -eq 'OK'){[Console]::Out.Write($r)}\"");
            psi.Environment["VT_KIND"] = kind == "file" ? "file" : "folder"; // passed via env, never spliced into the command
            psi.Environment["VT_START"] = start is { Length: > 0 } && LocalPath.Ok(start) ? start : "";
            return Ok(new { path = (await Proc.RunAsync(psi, ct)).Output.Trim() }); // the dialog goes away with the request
        }
        finally { OneDialog.Release(); }
    }

    /// <summary>The source video of a review job, for the preview player. A file picked from this machine is only served back to this machine.</summary>
    [HttpGet("{id}/source")]
    public IActionResult Source(string id)
    {
        if (!runner.Jobs.TryGetValue(id, out var j) || j.Options is not { Review: true } || !System.IO.File.Exists(j.Video)) return NotFound();
        if (!LocalPath.Under(j.Video!, runner.DataDir) && !Local) return StatusCode(403);
        var ext = Path.GetExtension(j.Video!).ToLowerInvariant();
        return PhysicalFile(Path.GetFullPath(j.Video!), ext == ".webm" ? "video/webm" : ext is ".mp3" ? "audio/mpeg" : ext is ".wav" ? "audio/wav" : "video/mp4", enableRangeProcessing: true);
    }

    public record Line(double Start, double End, string? Source, string? Text);
    public record RenderRequest(List<Line> Segments);

    /// <summary>Nothing to read or show: Python's strip() drops \x1c–\x1f, which C#'s IsNullOrWhiteSpace keeps as text, and other control characters say nothing either.</summary>
    internal static bool Blank(string? s) => s is null || s.All(c => char.IsWhiteSpace(c) || char.IsControl(c));

    /// <summary>Second half of "review first": render the video from the edited lines, with the options of the reviewed job.</summary>
    [HttpPost("{id}/render"), RequestSizeLimit(5_000_000)]
    public async Task<IActionResult> Render(string id, [FromBody] RenderRequest r)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        // the draft is there, the video it was made from is not: said as that, the draft itself can still be read and exported
        if (runner.Jobs.TryGetValue(id, out var kept) && kept is { Status: "done", Options.Review: true, Video: { } source } && !System.IO.File.Exists(source)) return I18n.Reply(404, JobRunner.SourceGoneText(source));
        if (!runner.Jobs.TryGetValue(id, out var j) || j.Options is not { Review: true } o || j.Status != "done" || !System.IO.File.Exists(j.Video))
            return I18n.NotFound("DRAFT_NOT_FOUND_WAS_SERVER_RESTARTED", "Không tìm thấy bản nháp (server đã khởi động lại?)");
        if (r.Segments is not { Count: > 0 and <= 5000 } || r.Segments.Any(x => x.Start < 0 || x.End <= x.Start || x.Text is { Length: > 2000 } || x.Source is { Length: > 4000 }))
            return I18n.Bad("INVALID_SUBTITLE_LINE_LIST_START_TIME", "Danh sách dòng phụ đề không hợp lệ (mốc bắt đầu phải nhỏ hơn mốc kết thúc)");
        if (r.Segments.All(x => Blank(x.Text))) return I18n.Bad("NO_SUBTITLE_LINES_LEFT", "Không còn dòng phụ đề nào");
        // a line past the end of the video would become that much silence before its voice (ffmpeg adelay): hours of work for a typo.
        // A second's slack for the end, which speech recognition may round past the last frame; no length known: a day at most
        double? length = null;
        try { length = await runner.MediaSeconds(j.Video!); } catch (Exception e) when (e is not OperationCanceledException) { }
        if (r.Segments.Any(x => x.End > (length is { } l ? l + 1 : 24 * 3600) || x.Start >= (length ?? double.MaxValue)))
            return I18n.Bad("INVALID_SUBTITLE_LINE_LIST_START_TIME", "Danh sách dòng phụ đề không hợp lệ (mốc bắt đầu phải nhỏ hơn mốc kết thúc)");
        var account = o.Dub && o.Tts == "api" || o.Ocr && o.TranslateEngine == "ai" ? o.Refine : null;
        if (OwnersKey(account) is { } notHere) return notHere;
        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid);
        Directory.CreateDirectory(dir);
        var file = Path.Combine(dir, "segments.json");
        var src = System.Text.Json.JsonDocument.Parse(await System.IO.File.ReadAllTextAsync(Path.Combine(runner.DataDir, id, "out", j.Files["json"]))).RootElement.GetProperty("src").GetString();
        SafeFile.Write(file, System.Text.Json.JsonSerializer.Serialize(
            new { src, segments = r.Segments.Select(x => new { start = x.Start, end = x.End, source = x.Source ?? "", text = x.Text ?? "" }) }));
        // the AI account is still needed by an AI voice or AI-translated on-screen text; its key stays in memory and reaches Python via AddRefine's env var
        return Ok(Dto(runner.Start(j.Video!, jid, o with { Review = false, SegmentsFile = file, Refine = account, Agents = null })));
    }

    /// <summary>Read one line of a dubbed draft with its voice (speaker roles are not applied).</summary>
    [HttpPost("{id}/say"), RequestSizeLimit(20_000)]
    public async Task<IActionResult> Say(string id, [FromBody] SayRequest r, CancellationToken ct)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        if (!runner.Jobs.TryGetValue(id, out var j) || j.Options is not { Dub: true } o) return I18n.NotFound("THIS_JOB_HAS_NO_DUBBING", "Job này không lồng tiếng");
        if (Blank(r.Text) || r.Text.Length > 2000) return I18n.Bad("TEXT_READ_1_2000_CHARACTERS", "Câu cần đọc: 1–2000 ký tự");
        if (OwnersKey(o.Tts == "api" ? o.Refine : null) is { } notHere) return notHere;
        try { return File(await runner.Say(j, o, r.Text, ct), "audio/wav"); }
        catch (Exception e) when (e is not OperationCanceledException) { return I18n.Reply(500, I18n.From(e)); }
    }
    public record SayRequest(string Text);

    /// <summary>
    /// Provider empty = no AI: the text is made from the subtitles on this machine. Lang: another language than the job's (AI only; "vi", "en", "zh").
    /// Platforms: which ones (default all). Fallback: when the AI fails, answer with the local text and aiError instead of an error.
    /// </summary>
    public record MetadataRequest(string? Provider = null, string? Url = null, string? Model = null, string? Key = null, string? Lang = null, string[]? Platforms = null, bool Fallback = false);

    /// <summary>The limits of every platform the app posts to, and the default disclosure line per language: one table for the pages and the Rust window.</summary>
    [HttpGet("/api/post/limits")]
    public IActionResult PostLimits() => Ok(new { platforms = PostText.Limits, disclosure = PostText.Disclosure });

    /// <summary>
    /// Title, description and hashtags of a post for each platform, fitted to its limits. Made from the translated subtitles and the file name with no AI;
    /// with an AI provider (external or local Ollama) one request asks for all platforms and its answer is cut by the same table.
    /// Answer: title and description (the YouTube text: what older callers read), platforms {name: {title, description, tags, cutTitle, cutDescription}}, mode "local" | "ai", lang.
    /// </summary>
    [HttpPost("{id}/metadata"), LocalOnly, RequestSizeLimit(20_000)]
    public async Task<IActionResult> Metadata(string id, [FromBody] MetadataRequest r, CancellationToken ct)
    {
        if (!runner.Jobs.TryGetValue(id, out var j) || !j.Files.TryGetValue("srt", out var name)) return I18n.NotFound("JOB_HAS_NO_SUBTITLES", "Job không có phụ đề");
        var ai = !string.IsNullOrEmpty(r.Provider);
        if (ai && !Crawler.Providers.ContainsKey(r.Provider!)) return I18n.Bad("CHOOSE_AI_PROVIDER_GENERAL_SETTINGS", "Chọn nhà cung cấp AI ở Hệ thống → Dịch & xuất file");
        if (!Crawler.IsAiUrl(r.Url)) return I18n.Bad("AI_BASE_URL_MUST_HTTPS_LOCALHOST", "Base URL của AI phải là https (hoặc localhost)");
        var platforms = (r.Platforms is { Length: > 0 } ? r.Platforms : PostText.Limits.Select(l => l.Platform).ToArray()).Where(p => PostText.For(p) is not null).Distinct().ToArray();
        if (platforms.Length == 0) return I18n.Bad("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        var tgt = string.IsNullOrEmpty(j.Tgt) ? "vi" : j.Tgt;
        var srt = await System.IO.File.ReadAllTextAsync(Path.Combine(runner.DataDir, id, "out", name), ct);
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
                var answer = await Crawler.Chat(new(r.Provider!, r.Model, r.Url, prefs.KeyFor(HttpContext, r.Provider, r.Url, r.Key), ""), PostText.Prompt(lang, platforms, text), ct);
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
        return Ok(new
        {
            title = main.Title.Length > 0 ? main.Title : PostText.Cut(local.Title, 100, false, true),
            description = main.Description,
            mode = made is not null && ai && aiError is null ? "ai" : "local", lang, aiError,
            platforms = made.ToDictionary(x => x.Key, x => new { title = x.Value.Title, description = x.Value.Description, tags = x.Value.Tags, cutTitle = x.Value.CutTitle, cutDescription = x.Value.CutDescription }),
        });
    }

    /// <summary>The one watermark image kept by the app.</summary>
    [HttpGet("/api/logo")]
    public IActionResult Logo() => runner.LogoFile is { } f ? PhysicalFile(Path.GetFullPath(f), f.EndsWith(".png") ? "image/png" : "image/jpeg") : NoContent();

    [HttpPost("/api/logo"), LocalOnly, RequestSizeLimit(5_000_000)]
    public async Task<IActionResult> SaveLogo([FromForm] IFormFile file)
    {
        if (file is null || file.Length is 0 or > 5_000_000) return I18n.Bad("LOGO_MUST_PNG_JPG_IMAGE", "Logo phải là ảnh PNG hoặc JPG");
        using var buf = new MemoryStream((int)file.Length);
        await file.CopyToAsync(buf);
        var bytes = buf.GetBuffer().AsSpan(0, (int)buf.Length);
        var ext = VtCore.ImageFormat(bytes) is var fmt and ("png" or "jpg") ? fmt : null;
        if (ext is null) return I18n.Bad("LOGO_MUST_PNG_JPG_IMAGE", "Logo phải là ảnh PNG hoặc JPG");
        Directory.CreateDirectory(runner.AssetsDir);
        while (runner.LogoFile is { } old) System.IO.File.Delete(old);
        buf.Position = 0;
        await using var to = System.IO.File.Create(Path.Combine(runner.AssetsDir, "logo." + ext));
        await buf.CopyToAsync(to);
        return Ok();
    }

    [HttpGet]
    public IActionResult List()
    {
        var jobs = runner.Jobs.Values.Where(j => !j.Guest).OrderByDescending(j => j.Created); // all of them: a job that is not listed can never be deleted
        if (Local) return Ok(jobs);
        return Ok(jobs.Select(j =>
        {
            var o = System.Text.Json.JsonSerializer.SerializeToNode(j, System.Text.Json.JsonSerializerOptions.Web)!;
            o["exported"] = new System.Text.Json.Nodes.JsonArray([.. Exported(j).Select(n => (System.Text.Json.Nodes.JsonNode)n)]);
            return o;
        }));
    }

    /// <summary>Another device sees which files were exported, not where the export folder is on the owner's disk.</summary>
    List<string> Exported(Job j) => Local ? j.Exported : [.. j.Exported.Select(p => Path.GetFileName(p))];

    /// <summary>A running or queued job is cancelled; a finished one is removed together with its folder under data/ (exported copies stay). ?cancel=true only cancels: 409 when the job has ended.</summary>
    [HttpDelete("{id}")]
    public IActionResult Remove(string id, [FromQuery] bool cancel = false)
    {
        if (!Local) return I18n.Forbidden("CAN_ONLY_CANCELLED_DELETED_FROM_MACHINE", "Chỉ huỷ/xoá được từ máy chạy ứng dụng");
        if (!Regex.IsMatch(id, "^[0-9a-f]{12}$") || !runner.Jobs.TryGetValue(id, out var j)) return NotFound();
        if (j.Status is "queued" or "running") { j.Cancel.Cancel(); return Accepted(); }
        if (cancel) return Conflict(); // ?cancel=true never deletes: the job ended after the page last read the list
        if (!runner.Forget(j)) return NotFound(); // out of the list first: the save at the end of a job that has just ended would write its folder again
        var dir = Path.Combine(runner.DataDir, id);
        try
        {
            if (Directory.Exists(dir))
            {
                // a file copied from a read-only source keeps that mark, and Directory.Delete stopped at it with job.json already gone (a 500).
                // Links inside are skipped: what they point to is not the job's.
                foreach (var e in new DirectoryInfo(dir).EnumerateFileSystemInfos("*", new EnumerationOptions { RecurseSubdirectories = true, AttributesToSkip = FileAttributes.ReparsePoint }))
                    if (e.Attributes.HasFlag(FileAttributes.ReadOnly)) e.Attributes &= ~FileAttributes.ReadOnly;
                // moved aside first: Windows refuses that while a file inside is open (clips cut from the video, a player streaming it), and
                // Directory.Delete would have removed everything else, job.json too, before saying so: a finished job back as "app closed"
                var gone = Path.Combine(runner.DataDir, $".{id}.deleting");
                if (Directory.Exists(gone)) Directory.Delete(gone, recursive: true); // an earlier try that could not put it back
                Directory.Move(dir, gone);
                try { Directory.Delete(gone, recursive: true); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Directory.Move(gone, dir); throw; } // opened in between: what is left stays the job's
            }
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { runner.PutBack(j); return I18n.Conflict("FILE_USE_TRY_AGAIN_LATER", "File đang được dùng, thử lại sau"); }
        return NoContent();
    }

    [HttpGet("{id}")]
    public IActionResult Status(string id) => runner.Jobs.TryGetValue(id, out var j) ? Ok(Dto(j)) : NotFound();

    [HttpGet("{id}/files/{name}")]
    public IActionResult Download(string id, string name)
    {
        // whitelist: only files the job produced, which also blocks path traversal
        if (!runner.Jobs.TryGetValue(id, out var j) || !j.Files.ContainsValue(name)) return NotFound();
        var file = Path.Combine(runner.DataDir, id, "out", name);
        if (!System.IO.File.Exists(file)) return NotFound(); // a voice-training job lists what it wrote into voices/NAME
        return PhysicalFile(file,
            name.EndsWith(".mp4") ? "video/mp4" : name.EndsWith(".wav") ? "audio/wav" : name.EndsWith(".cbz") ? "application/vnd.comicbook+zip" : name.EndsWith(".png") ? "image/png" : name.EndsWith(".vtt") ? "text/vtt" : "text/plain", enableRangeProcessing: true);
    }

    object Dto(Job j) => new { id = j.Id, status = j.Status, step = j.Step, stepCode = j.StepCode, stepArgs = j.StepArgs,
        error = j.Error, errorCode = j.ErrorCode, errorArgs = j.ErrorArgs, note = j.Note, files = j.Files, exported = Exported(j),
        percent = j.Percent, stepSeconds = j.StepSeconds, dub = j.Dub, review = j.Review, clip = j.Clip };
}

/// <summary>
/// An upload is on disk three times at its peak: ASP.NET's copy of the form (in TEMP), the job folder's .raw and our clean copy beside
/// it (JobRunner.TakeUpload). One whose announced length cannot fit is refused before its body is read, as a direct download is (Downloader).
/// </summary>
public class UploadRoomAttribute : Attribute, IResourceFilter
{
    public void OnResourceExecuting(ResourceExecutingContext c)
    {
        if (c.HttpContext.Request.ContentLength is not long length) return;
        var runner = c.HttpContext.RequestServices.GetRequiredService<JobRunner>();
        var temp = Environment.GetEnvironmentVariable("ASPNETCORE_TEMP") is { Length: > 0 } t ? t : Path.GetTempPath();
        var together = string.Equals(Path.GetPathRoot(Path.GetFullPath(temp)), Path.GetPathRoot(Path.GetFullPath(runner.DataDir)), StringComparison.OrdinalIgnoreCase);
        if (together ? runner.FreeSpace(runner.DataDir) < 3 * length : runner.FreeSpace(runner.DataDir) < 2 * length || runner.FreeSpace(temp) < length)
            c.Result = I18n.Reply(507, JobRunner.NoSpace);
    }

    public void OnResourceExecuted(ResourceExecutedContext c) { }
}
