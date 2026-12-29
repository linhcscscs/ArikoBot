using System.Net;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;
using Microsoft.AspNetCore.Mvc.Infrastructure;

/// <summary>One argument of an action. Kind: url (public http/https), link (one url that is fetched: kept as the address the download opens),
/// lang (2-3 letters), path (a file in the import or export folder), page (one of AgentActions.Pages), text (Max characters),
/// flow (the name of a saved workflow; its step types are kept beside it as "steps"), job (the 12 hex id of a job in the history).</summary>
public record ActionArg(string Name, string Kind, bool Required = true, int Max = 0);

/// <summary>
/// One app action the agent may propose. Risk "open" only opens a page with fields filled in (the user presses the page's own button);
/// "run" starts work. Summary is the language code of the sentence the user approves; Text is its Vietnamese words (frontend/src/lang/vi.json).
/// </summary>
public record ActionSpec(string Id, string Group, string Risk, string Summary, string Text, ActionArg[] Args);

/// <summary>
/// What the in-app agent may ask the user to let it do. The model only proposes; the server checks the proposal here, the user
/// decides, and the action then runs through the page's own controller (same checks, same parts gate). Nothing here publishes,
/// deletes, changes settings or keys, or reaches outside the app's folders: those are not in the catalogue.
/// </summary>
public class AgentActions(HttpContext http)
{
    static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);
    public static readonly TimeSpan Lifetime = TimeSpan.FromMinutes(10);
    public const int PerWindow = 5; // proposals one agent may make within Lifetime

    static readonly ActionArg Url = new("url", "url"), Link = new("url", "link"), Tgt = new("tgt", "lang"), Lang = new("tgt", "lang", false), Job = new("job", "job");

    public static readonly ActionSpec[] Catalogue =
    [
        new("open_page", "open", "open", "AGENT_ACT_SUM_OPEN_PAGE", "Mở trang {0}", [new("page", "page")]),
        new("open_video", "open", "open", "AGENT_ACT_SUM_OPEN_VIDEO", "Mở trang Video, điền sẵn link {0} và ngôn ngữ đích {1}; bạn tự bấm dịch", [Url, Tgt]),
        new("open_post", "open", "open", "AGENT_ACT_SUM_OPEN_POST", "Mở trang Lịch đăng, điền sẵn tiêu đề “{0}” và mô tả ({1} ký tự); bạn tự bấm đăng",
            [new("title", "text", true, 100), new("description", "text", false, 3000)]),
        new("open_clips", "open", "open", "AGENT_ACT_SUM_OPEN_CLIPS", "Mở trang Cắt clip ngắn, chọn sẵn việc {0}; bạn tự bấm cắt", [Job]),
        new("open_thumbnail", "open", "open", "AGENT_ACT_SUM_OPEN_THUMBNAIL", "Mở trang Ảnh bìa, chọn sẵn việc {0}; bạn tự làm ảnh", [Job]),
        new("open_product_video", "open", "open", "AGENT_ACT_SUM_OPEN_PRODUCT_VIDEO", "Mở trang Video sản phẩm; bạn tự chọn ảnh và bấm tạo", []),
        new("translate_link", "translate", "run", "AGENT_ACT_SUM_TRANSLATE_LINK", "Tải video từ {0} và dịch phụ đề sang {1} (cài đặt mặc định)", [Link, Tgt]),
        new("translate_file", "translate", "run", "AGENT_ACT_SUM_TRANSLATE_FILE", "Dịch phụ đề file {0} sang {1} (cài đặt mặc định)", [new("path", "path"), Tgt]),
        new("download_video", "download", "run", "AGENT_ACT_SUM_DOWNLOAD_VIDEO", "Tải video từ {0} về máy (không dịch)", [Link]),
        new("read_script", "voice", "run", "AGENT_ACT_SUM_READ_SCRIPT", "Đọc thành tiếng đoạn {0} ký tự bắt đầu bằng “{1}” (giọng mặc định, ngôn ngữ {2})",
            [new("text", "text", true, 5000), Lang]),
        new("crawl_page", "crawl", "run", "AGENT_ACT_SUM_CRAWL_PAGE", "Đọc trang web {0} (một trang, không dùng AI)", [Url]),
        new("run_workflow", "workflow", "run", "AGENT_ACT_SUM_RUN_WORKFLOW", "Chạy workflow đã lưu “{0}”", [new("name", "flow", true, 80)]),
    ];

    public static readonly string[] Groups = [.. Catalogue.Select(c => c.Group).Distinct()];

    /// <summary>Pages that may be opened: none of them changes settings, accounts or keys by being opened.</summary>
    public static readonly string[] Pages = ["home", "history", "guide", "video", "download", "shorts", "comic", "thumbnail", "screen", "live", "library", "voice", "script", "changer", "sounds",
        "workflow", "watch", "agent", "skills", "market", "post", "calendar", "stats", "aff", "products", "pvideo", "crawl", "bio", "ledger"];

    /// <summary>Workflow steps that publish, reach outside the app, spend on a cloud AI or write files: a workflow with one of them is run by hand only.</summary>
    static readonly string[] Outward = ["social", "notify", "http", "write", "ai", "agent", "page"]; // page: its address is filled in from data

    public static ActionSpec? Spec(string? id) => Catalogue.FirstOrDefault(c => c.Id == id);

    /// <summary>The prompt lines that teach the model the actions of the groups it was given.</summary>
    public static string Prompt(string[] groups) => string.Join("\n", Catalogue.Where(c => groups.Contains(c.Group)).Select(c =>
        $"- {c.Id} {{{string.Join(", ", c.Args.Select(a => $"\"{a.Name}\": {Hint(a)}"))}}}"));

    static string Hint(ActionArg a) => (a.Kind switch
    {
        "url" or "link" => "\"https://...\"", "lang" => "\"vi\"", "path" => "\"C:\\\\...\\\\file.mp4 (import or export folder)\"", "page" => $"\"{string.Join(" | ", Pages)}\"",
        "flow" => "\"saved workflow name\"", "job" => "\"12-hex job id\"", _ => $"\"text up to {a.Max} characters\"",
    }) + (a.Required ? "" : " (optional)");

    /// <summary>The sentence the user approves, built from the checked arguments only, never from what the model wrote about them.</summary>
    public static I18nText Summary(ActionSpec spec, JsonObject args)
    {
        string S(string k) => args[k]?.GetValue<string>() ?? "";
        var text = S("text");
        string[] values = spec.Id switch
        {
            "open_post" => [S("title"), S("description").Length.ToString()],
            "read_script" => [text.Length.ToString(), text.Length > 40 ? text[..40] + "…" : text, S("tgt") is { Length: > 0 } l ? l : "vi"],
            _ => [.. spec.Args.Select(a => S(a.Name))],
        };
        return I18n.Of(spec.Summary, string.Format(spec.Text, values), values);
    }

    /// <summary>Checks one proposal from the model against the catalogue and what this agent may do. Returns the clean arguments, or why not.</summary>
    public (ActionSpec? Spec, JsonObject? Args, I18nText? Refused) Check(JsonNode call, string[] groups)
    {
        if (call["actions"] is not null) return (null, null, I18n.Of("AGENT_ACT_ONE_PER_ANSWER", "Mỗi câu trả lời chỉ được đề xuất một thao tác"));
        var id = call["action"] is JsonValue v && v.GetValueKind() == JsonValueKind.String ? v.GetValue<string>() : "";
        if (Spec(id) is not { } spec) { var shown = Cut(id, 40); return (null, null, I18n.Of("AGENT_ACT_UNKNOWN_ACTION", $"Không có thao tác “{shown}”", shown)); }
        if (!groups.Contains(spec.Group)) return (spec, null, I18n.Of("AGENT_ACT_NOT_ALLOWED_FOR_AGENT", $"Agent này không được đề xuất thao tác “{id}”", id));
        var given = call["args"] ?? new JsonObject();
        if (given is not JsonObject o) return (spec, null, Bad("args"));
        var (args, why) = Args(spec, o);
        return why is null ? (spec, args, null) : (spec, null, why);
    }

    (JsonObject? Args, I18nText? Why) Args(ActionSpec spec, JsonObject given)
    {
        // "steps" is written here, never taken from the model: a stored proposal carries it back to Run
        bool Known(string k) => spec.Args.Any(a => a.Name == k) || k == Steps && spec.Args.Any(a => a.Kind == "flow");
        if (given.Select(p => p.Key).FirstOrDefault(k => !Known(k)) is { } extra) return (null, Bad(Cut(extra, 40)));
        var clean = new JsonObject();
        foreach (var a in spec.Args)
        {
            var node = given[a.Name];
            if (node is null) { if (a.Required) return (null, I18n.Of("AGENT_ACT_MISSING_ARGUMENT", $"Thiếu tham số “{a.Name}”", a.Name)); continue; }
            if (node is not JsonValue jv || jv.GetValueKind() != JsonValueKind.String) return (null, Bad(a.Name));
            var s = jv.GetValue<string>().Trim();
            if (s == "" && !a.Required) continue;
            if (a.Kind == "link") { if (OneLink(s) is not { } link) return (null, Bad(a.Name)); s = link; }
            if (Value(a, s) is { } why) return (null, why);
            clean[a.Name] = s;
            if (a.Kind == "flow") clean[Steps] = string.Join(",", (Flow(s)?.Nodes ?? []).Select(n => n.Type).Distinct());
        }
        return (clean, null);
    }

    const string Steps = "steps";

    /// <summary>
    /// The one address a download will open, or null: the text must be a single link (no second link or Bilibili id the downloads page
    /// would also find in it), and a redirect wrapper (…?origin_link=…) is opened here so the card shows what is fetched. A wrapper
    /// inside a wrapper is refused: the download would open the inner one again.
    /// </summary>
    static string? OneLink(string s)
    {
        if (s.Length > 2000 || !Crawler.IsWebUrl(s, out var u) || DownloadLinks.Find(s) is not [var only] || only != u.AbsoluteUri) return null;
        var inner = DownloadLinks.Unwrap(u);
        return DownloadLinks.Unwrap(inner) == inner ? inner.AbsoluteUri : null;
    }

    static I18nText Bad(string name) => I18n.Of("AGENT_ACT_BAD_ARGUMENT", $"Tham số “{name}” không hợp lệ", name);
    static string Cut(string s, int max) => s.Length > max ? s[..max] : s;

    I18nText? Value(ActionArg a, string s)
    {
        switch (a.Kind)
        {
            case "url" or "link":
                if (s.Length > 2000 || !Crawler.IsWebUrl(s, out var u)) return Bad(a.Name);
                return Internal(u) ? I18n.Of("AGENT_ACT_INTERNAL_ADDRESS", "Link trỏ vào máy này hoặc mạng nội bộ") : null;
            case "lang": return Regex.IsMatch(s, "^[a-z]{2,3}$") ? null : Bad(a.Name);
            case "page": return Pages.Contains(s) ? null : Bad(a.Name);
            case "path":
                if (s.Length > 400 || !LocalPath.Ok(s) || s.Split('\\', '/').Contains("..")) return Bad(a.Name);
                var runner = http.RequestServices.GetRequiredService<JobRunner>();
                return new[] { runner.ImportRoot, runner.ExportRoot }.Any(root => root != "" && LocalPath.Ok(root) && LocalPath.Under(s, root)) ? null
                    : I18n.Of("AGENT_ACT_PATH_NOT_ALLOWED", "Chỉ dùng được file trong thư mục nhập hoặc thư mục xuất của app");
            case "flow":
                if (s.Length > a.Max) return Bad(a.Name);
                return Flow(s) switch
                {
                    null => I18n.Of("AGENT_ACT_WORKFLOW_NOT_FOUND", $"Không thấy workflow “{s}”", s),
                    // off is the user's choice (a workflow restored from a backup comes back off): only their own press runs it then
                    { Enabled: false } => I18n.Of("AGENT_ACT_WORKFLOW_OFF", $"Workflow “{s}” đang tắt: hãy chạy nó ở trang Workflow", s),
                    var f when (f.Nodes ?? []).Any(n => Outward.Contains(n.Type)) =>
                        I18n.Of("AGENT_ACT_WORKFLOW_SENDS_OUT", $"Workflow “{s}” có bước đăng bài, gửi tin, gọi web, hỏi AI hoặc ghi file: hãy chạy nó ở trang Workflow", s),
                    var f when ForeignAi(f) =>
                        I18n.Of("AGENT_ACT_WORKFLOW_FOREIGN_AI", $"Workflow “{s}” gửi video hoặc phụ đề tới một địa chỉ AI khác địa chỉ đã lưu: hãy chạy nó ở trang Workflow", s),
                    _ => null,
                };
            case "job": // the rule of AgentController.Seen: a guest's job is the same as none
                if (!Regex.IsMatch(s, "^[0-9a-f]{12}$")) return Bad(a.Name);
                return http.RequestServices.GetRequiredService<JobRunner>().Jobs.TryGetValue(s, out var j) && !j.Guest ? null
                    : I18n.Of("AGENT_ACT_JOB_NOT_FOUND", $"Không có việc {s} trong lịch sử", s);
            default: // text: no control characters but line breaks
                return s.Length > a.Max || s.Any(c => char.IsControl(c) && c is not ('\n' or '\r' or '\t')) ? Bad(a.Name) : null;
        }
    }

    /// <summary>The video settings of the workflow name an AI provider or address other than the one saved in the settings: the job would
    /// send the transcript or the audio there (FlowEngine only lends the saved key, it does not stop the call).</summary>
    bool ForeignAi(Flow f)
    {
        var settings = f.Job?.Settings;
        string Of(JsonNode? o, string k) => o?[k] is JsonValue v && v.GetValueKind() == JsonValueKind.String ? v.GetValue<string>() : o?[k]?.ToJsonString() ?? "";
        if (Of(settings, "refine") == "") return false;
        JsonNode? saved = null;
        try { saved = JsonNode.Parse(http.RequestServices.GetRequiredService<PrefStore>().Values().GetValueOrDefault("vt-settings") ?? "null"); } catch (JsonException) { }
        return Of(settings, "refine") != Of(saved, "refine") || Of(settings, "refine_url") != Of(saved, "rurl");
    }

    Flow? Flow(string name) => http.RequestServices.GetRequiredService<FlowEngine>().Flows().FirstOrDefault(f => f.Name == name);

    /// <summary>This machine, the local network and names without a dot. Names are not resolved here: the download refuses those at connect time.</summary>
    static bool Internal(Uri u)
    {
        var host = u.IdnHost.Trim('[', ']').TrimEnd('.').ToLowerInvariant();
        if (IPAddress.TryParse(host, out var ip)) return !Crawler.IsPublic(ip);
        return !host.Contains('.') || host.EndsWith(".localhost") || host.EndsWith(".local") || host.EndsWith(".internal") || host.EndsWith(".lan") || host.EndsWith(".home.arpa");
    }

    /// <summary>
    /// Runs an approved proposal: the arguments are checked again (folders or workflows may have changed), then the page's own controller
    /// does the work. Result: {open: {...}} for the browser to apply, {ok, id, page} for started work, or {ok: false, code, text, args}.
    /// </summary>
    public async Task<JsonObject> Run(ActionSpec spec, JsonObject stored)
    {
        var (args, why) = Args(spec, stored);
        if (why is { } bad) return Fail(bad);
        string S(string k) => args![k]?.GetValue<string>() ?? "";
        switch (spec.Id)
        {
            case "open_page": return new() { ["open"] = new JsonObject { ["page"] = S("page") } };
            case "open_video": return new() { ["open"] = new JsonObject { ["page"] = "video", ["video"] = new JsonObject { ["srcMode"] = "link", ["url"] = S("url"), ["tgt"] = S("tgt") } } };
            case "open_post": return new() { ["open"] = new JsonObject { ["page"] = "post", ["draft"] = new JsonObject { ["title"] = S("title"), ["description"] = S("description") } } };
            // the Shorts and cover pages read these draft fields (translate/ShortsPage.jsx, ThumbnailPage.jsx); cutting stays the user's press
            case "open_clips": return new() { ["open"] = new JsonObject { ["page"] = "shorts", ["draft"] = new JsonObject { ["jobId"] = S("job") } } };
            case "open_thumbnail": return new() { ["open"] = new JsonObject { ["page"] = "thumbnail", ["draft"] = new JsonObject { ["thumbJob"] = S("job") } } };
            case "open_product_video": return new() { ["open"] = new JsonObject { ["page"] = "pvideo" } };
            case "download_video": // exactly the one address on the card: the downloads page would look for more links in it
                var setup = http.RequestServices.GetRequiredService<SetupService>();
                if (setup.State != "ready") return Outcome(I18n.Reply(503, setup.MessageInfo), "download");
                var job = http.RequestServices.GetRequiredService<JobRunner>().StartDownload(Guid.NewGuid().ToString("N")[..12], new Uri(S("url")));
                return Started(new JsonObject { ["id"] = job.Id }, "download");
            case "translate_link":
                return Outcome(await Make<JobsController>().CreateFromUrl(new() { Url = S("url"), Tgt = S("tgt") }), "history");
            case "translate_file":
                return Outcome(await Make<JobsController>().Create(new() { LocalPath = S("path"), Tgt = S("tgt") }), "history");
            case "read_script":
                return Outcome(await Make<JobsController>().CreateScript(new() { Script = S("text"), Tgt = S("tgt") is { Length: > 0 } t ? t : "vi" }), "history");
            case "crawl_page":
                return Outcome(Make<CrawlController>().Start(new CrawlRequest([S("url")], false, 1, null)), "history");
            case "run_workflow":
                var name = S("name");
                if (stored[Steps]?.ToString() != S(Steps))
                    return Fail(I18n.Of("AGENT_ACT_WORKFLOW_CHANGED", $"Workflow “{name}” đã thay đổi sau khi được đề xuất: hãy hỏi lại agent", name));
                return Flow(name) is { } flow ? Outcome(Make<FlowsController>().Run(flow.Id, new JsonObject()), "workflow")
                    : Fail(I18n.Of("AGENT_ACT_WORKFLOW_NOT_FOUND", $"Không thấy workflow “{name}”", name));
            default: return Fail(I18n.Of("AGENT_ACT_UNKNOWN_ACTION", $"Không có thao tác “{spec.Id}”", spec.Id));
        }
    }

    // the page's controller on this very request: LocalOnly, local paths and saved keys judge the same person
    T Make<T>() where T : ControllerBase
    {
        var c = ActivatorUtilities.CreateInstance<T>(http.RequestServices);
        c.ControllerContext = new ControllerContext { HttpContext = http };
        return c;
    }

    static JsonObject Fail(I18nText t) => new() { ["ok"] = false, ["code"] = t.Code, ["text"] = t.Text, ["args"] = t.Args is { } a ? new JsonArray(a.Select(x => (JsonNode?)x).ToArray()) : null };

    static JsonObject Outcome(IActionResult r, string page) => r switch
    {
        I18nResult e => Fail(e.I18n),
        ObjectResult { StatusCode: null or 200 } ok => Started(JsonSerializer.SerializeToNode(ok.Value, Web), page),
        ObjectResult o => Fail(new(o.Value?.ToString() ?? o.StatusCode.ToString()!)),
        IStatusCodeActionResult s => Fail(new((s.StatusCode ?? 500).ToString())),
        _ => Fail(new("?")),
    };

    static JsonObject Started(JsonNode? v, string page) => new() { ["ok"] = true, ["id"] = (v?["id"] ?? v?["ids"]?[0])?.ToString(), ["page"] = page };
}
