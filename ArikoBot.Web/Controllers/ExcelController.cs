using System.Globalization;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;

/// <summary>
/// Excel (.xlsx) export, template, import and in-app sheet of the lists the user fills in bulk: ledger, products, posts, channels.
/// A file and the in-app sheet both become grid rows (text cells by column key) and go through one path (Apply): the same checks
/// as a row entered on the page; bad rows are reported by their row number and the good ones are kept; a check (dry run) writes
/// nothing. Posts are only ever scheduled, never published at once: a row without a future time is refused. An untouched sample
/// row of the template is refused.
/// </summary>
[ApiController, Route("api/excel"), LocalOnly]
public class ExcelController(JobRunner runner, SocialStore social, SocialApi api, SocialScheduler scheduler, Channels channels, FlowEngine flows, SetupService setup) : ControllerBase
{
    /// <summary>A column: its key, its header in vi / en / zh (any of them, or the key, is accepted on import), whether the import needs it,
    /// and whether it is only shown (export / sheet) and never read back.</summary>
    record Col(string Key, string Vi, string En, string Zh, bool Required = false, bool ExportOnly = false)
    {
        public string Name(string lang) => lang switch { "en" => En, "zh" => Zh, _ => Vi };
    }
    /// <summary>A refused row (or, Soft, a note: the row is already in the app and will be skipped): its row number and the reason.</summary>
    public record SheetProblem(int Row, string? Code, string Text, string[]? Args, bool Soft = false);
    /// <summary>The in-app sheet: rows of text cells in the order of the list's columns (as GET rows gives them).</summary>
    public record RowsRequest(List<List<string?>>? Rows);
    /// <summary>One row to check or import: its number (Excel row, or row of the in-app sheet) and its text cells by column key.</summary>
    record GridRow(int Row, Dictionary<string, string> Cells)
    {
        public string this[string key] => Cells.TryGetValue(key, out var v) ? v : "";
    }

    static readonly Dictionary<string, Col[]> Lists = new()
    {
        ["ledger"] =
        [
            new("date", "Ngày", "Date", "日期", true), new("kind", "Loại", "Type", "类型", true), new("amount", "Số tiền", "Amount", "金额", true), // i18n: word list
            new("currency", "Tiền tệ", "Currency", "币种", true), new("channel", "Kênh", "Channel", "渠道"), new("category", "Hạng mục", "Category", "类别"), // i18n: word list
            new("note", "Ghi chú", "Note", "备注"), // i18n: word list
        ],
        ["products"] =
        [
            new("name", "Tên sản phẩm", "Product name", "商品名称", true), new("url", "Link sản phẩm", "Product link", "商品链接"), new("shop", "Cửa hàng", "Shop", "店铺"), // i18n: word list
            new("price", "Giá", "Price", "价格"), new("commission", "Hoa hồng (%)", "Commission (%)", "佣金 (%)"), new("note", "Ghi chú", "Note", "备注"), // i18n: word list
            new("tags", "Thẻ", "Tags", "标签"), // i18n: word list
        ],
        ["posts"] =
        [
            new("platform", "Nền tảng", "Platform", "平台", true), new("time", "Giờ đăng", "Publish time", "发布时间", true), new("title", "Tiêu đề", "Title", "标题", true), // i18n: word list
            new("description", "Mô tả", "Description", "描述"), new("video", "Video (đường dẫn hoặc mã job)", "Video (path or job id)", "视频（路径或任务 ID）"), // i18n: word list
            new("video_url", "Link video (Threads)", "Video link (Threads)", "视频链接（Threads）"), new("comment", "Bình luận", "Comment", "评论"), // i18n: word list
            new("privacy", "Quyền xem", "Privacy", "可见性"), new("synthetic", "Nội dung AI", "AI content", "AI 内容"), // i18n: word list
            new("kids", "Dành cho trẻ em", "Made for kids", "面向儿童"), // i18n: word list
            new("status", "Trạng thái", "Status", "状态", ExportOnly: true), new("link", "Link bài", "Post link", "帖子链接", ExportOnly: true), // i18n: word list
        ],
        ["channels"] =
        [
            new("url", "Link kênh", "Channel link", "频道链接", true), new("name", "Tên", "Name", "名称"), // i18n: word list
            new("every", "Kiểm tra mỗi (phút)", "Check every (minutes)", "检查间隔（分钟）"), new("action", "Việc làm với video mới", "Action for new videos", "新视频操作"), // i18n: word list
            new("enabled", "Bật", "On", "启用"), // i18n: word list
            new("last_checked", "Lần kiểm tra cuối", "Last checked", "上次检查", ExportOnly: true), new("error", "Lỗi", "Error", "错误", ExportOnly: true), // i18n: word list
        ],
    };
    static readonly HashSet<string> NumberCols = ["amount", "price", "commission", "every"];

    static string Lang(string? lang) => lang is "en" or "zh" ? lang : "vi";
    static string L(string lang, string vi, string en, string zh) => lang switch { "en" => en, "zh" => zh, _ => vi };
    static string YesNo(string lang, bool v) => v ? L(lang, "có", "yes", "是") : L(lang, "không", "no", "否"); // i18n: word list
    static string Inv(DateTimeOffset t, string f) => t.ToLocalTime().ToString(f, CultureInfo.InvariantCulture);
    const string XlsxType = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
    const long MaxJson = 30_000_000;

    /// <summary>A number as sheet text: invariant, and never exactly 3 decimals, which the typed-text rule reads as thousands (1.234 is "1.2340").</summary>
    static string NumText(decimal d) { var s = d.ToString(CultureInfo.InvariantCulture); return Regex.IsMatch(s, @"\.\d{3}$") ? s + "0" : s; }
    static string Text(object? v) => v switch { null => "", decimal d => NumText(d), _ => Convert.ToString(v, CultureInfo.InvariantCulture) ?? "" };

    static object Columns(string list, string lang) => Lists[list].Select(c => new { key = c.Key, title = c.Name(lang), required = c.Required, readOnly = c.ExportOnly });

    IActionResult Sheet(string list, string lang, IEnumerable<IReadOnlyList<object?>> rows, string file) =>
        File(Xlsx.Write(list, [.. Lists[list].Select(c => c.Name(lang))], rows), XlsxType, file);

    static I18nResult Unknown() => I18n.NotFound("EXCEL_LIST_UNKNOWN", "Không có danh sách này để nhập/xuất Excel");

    /// <summary>What the app holds now, as export writes it.</summary>
    IEnumerable<IReadOnlyList<object?>> Current(string list, string l) => list switch
    {
        "ledger" => new Ledger(runner).All().Select(e => (IReadOnlyList<object?>)[e.Date, KindWord(l, e.Kind), decimal.Parse(e.Amount, CultureInfo.InvariantCulture), e.Currency, e.Channel, e.Category, e.Note]),
        "products" => new Products(runner).All().Select(p => (IReadOnlyList<object?>)[p.Name, p.Url, p.Shop, p.Price, p.Commission, p.Note, string.Join(", ", p.Tags ?? [])]),
        "posts" => social.Posts().OrderBy(p => p.PublishAt).Select(p => (IReadOnlyList<object?>)[p.Platform, Inv(p.PublishAt, "yyyy-MM-dd HH:mm"), p.Title, p.Description,
            p.Video, p.VideoUrl, p.Comment, p.Privacy, YesNo(l, p.Synthetic), YesNo(l, p.MadeForKids), StatusWord(l, p.Status), p.Link]),
        _ => channels.Export().Select(c => (IReadOnlyList<object?>)[c.Url, c.Name, c.EveryMinutes, c.Action, YesNo(l, c.Enabled),
            c.LastChecked is { } t ? Inv(t, "yyyy-MM-dd HH:mm") : "", c.Error ?? ""]),
    };

    /// <summary>The whole list as an .xlsx, headers in the language asked (?lang=vi|en|zh).</summary>
    [HttpGet("{list}")]
    public IActionResult Export(string list, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        var l = Lang(lang);
        return Sheet(list, l, Current(list, l), list + ".xlsx");
    }

    /// <summary>The same data as the in-app sheet: { columns: [{ key, title, required, readOnly }], rows: [[text…]] }.</summary>
    [HttpGet("{list}/rows")]
    public IActionResult Rows(string list, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        var l = Lang(lang);
        return Ok(new { columns = Columns(list, l), rows = Current(list, l).Select(r => r.Select(Text).ToArray()) });
    }

    // ---- the template and its sample rows: what identifies them (note, name, title, link) in every language ----
    static string SampleNote(string l) => L(l, "Dòng mẫu: xoá trước khi dùng", "Sample row: delete before use", "示例行：使用前请删除"); // i18n: word list
    static string SampleProduct(string l, int i) => L(l, "Sản phẩm mẫu ", "Sample product ", "示例商品 ") + i; // i18n: word list
    static string SamplePost(string l, int i) => L(l, "Bài mẫu ", "Sample post ", "示例帖子 ") + i; // i18n: word list
    static string SampleChannel(string l, int i) => L(l, "Kênh mẫu ", "Sample channel ", "示例频道 ") + i; // i18n: word list
    static string SampleProductUrl(int i) => "https://example.com/san-pham-mau-" + i;
    static string SampleChannelUrl(int i) => $"https://example.com/kenh-mau-{i}/feed.xml";
    const string SampleVideoUrl = "https://example.com/video-mau.mp4";
    static readonly HashSet<string> Samples = new(new[] { "vi", "en", "zh" }.SelectMany(l => new[]
    {
        SampleNote(l), SampleProduct(l, 1), SampleProduct(l, 2), SamplePost(l, 1), SamplePost(l, 2), SampleChannel(l, 1), SampleChannel(l, 2),
    }).Concat([SampleProductUrl(1), SampleProductUrl(2), SampleChannelUrl(1), SampleChannelUrl(2), SampleVideoUrl]), StringComparer.OrdinalIgnoreCase);
    /// <summary>The cells that tell a sample row, per list: a row still holding one of them is refused, whatever else was changed.</summary>
    static readonly Dictionary<string, string[]> SampleKeys = new()
    {
        ["ledger"] = ["note"], ["products"] = ["name", "url", "note"], ["posts"] = ["title", "description", "video_url"], ["channels"] = ["url", "name"],
    };

    /// <summary>The header row and two obviously fake rows; they are refused on import until their sample cells are changed.</summary>
    [HttpGet("{list}/template")]
    public IActionResult Template(string list, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        var l = Lang(lang);
        var sample = SampleNote(l);
        var today = DateTime.Today.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture);
        // a year ahead at 09:00: once its sample cells are changed it imports as it is
        var later = Inv(new DateTimeOffset(DateTime.Today.AddDays(365).AddHours(9)), "yyyy-MM-dd HH:mm");
        IReadOnlyList<object?>[] rows = list switch
        {
            "ledger" =>
            [
                [today, KindWord(l, "in"), 1500000m, "VND", L(l, "Kênh mẫu", "Sample channel", "示例渠道"), L(l, "Hoa hồng", "Affiliate", "佣金"), sample], // i18n: word list
                [today, KindWord(l, "out"), 250000.5m, "VND", L(l, "Kênh mẫu", "Sample channel", "示例渠道"), L(l, "Công cụ", "Tools", "工具"), sample], // i18n: word list
            ],
            "products" =>
            [
                [SampleProduct(l, 1), SampleProductUrl(1), L(l, "Cửa hàng mẫu", "Sample shop", "示例店铺"), 199000m, 10m, sample, "demo, mau"], // i18n: word list
                [SampleProduct(l, 2), SampleProductUrl(2), L(l, "Cửa hàng mẫu", "Sample shop", "示例店铺"), 45000m, 7.5m, sample, "demo"], // i18n: word list
            ],
            "posts" =>
            [
                ["threads", later, SamplePost(l, 1), sample, "", "", "", "public", YesNo(l, false), YesNo(l, false)],
                ["threads", later, SamplePost(l, 2), sample, "", SampleVideoUrl, "", "public", YesNo(l, true), YesNo(l, false)],
            ],
            _ =>
            [
                // switched off: a sample must not start checking anything
                [SampleChannelUrl(1), SampleChannel(l, 1), 60, "", YesNo(l, false)],
                [SampleChannelUrl(2), SampleChannel(l, 2), 120, "download", YesNo(l, false)],
            ],
        };
        return Sheet(list, l, rows, list + "-mau.xlsx");
    }

    // ---- files and sheets into grid rows ----

    /// <summary>The rows of an uploaded .xlsx, or the refusal of the file.</summary>
    static async Task<(XlsxSheet? Sheet, IActionResult? No)> Upload(IFormFile? file)
    {
        if (file is null || file.Length == 0) return (null, I18n.Bad("EXCEL_FILE_INVALID", "File không phải bảng tính Excel .xlsx đọc được"));
        if (file.Length > Xlsx.MaxFile) return (null, I18n.Bad("EXCEL_FILE_TOO_LARGE", "File quá lớn: tối đa 10 MB"));
        using var buf = new MemoryStream((int)file.Length);
        await file.CopyToAsync(buf);
        try { return (Xlsx.Read(buf.ToArray()), null); }
        catch (InvalidDataException e) { return (null, I18n.Bad(e)); }
    }

    /// <summary>The data rows of a sheet by column key (Excel row numbers). The header row finds each column by any of its names, case and
    /// spaces aside; other columns are ignored. Strict (a file import): no data row, or a required column missing (named in ?lang=), is refused.
    /// A column taken whose data Excel did not show (hidden, of no width, ;;;) refuses the file; a hidden helper column no field takes does not.</summary>
    static List<GridRow> FromSheet(string list, XlsxSheet file, bool strict, string lang = "vi")
    {
        var sheet = file.Rows;
        if (strict && sheet.Count < 2) throw new InvalidDataException("Bảng tính không có dòng dữ liệu nào").With("EXCEL_EMPTY");
        static string Norm(string s) => Regex.Replace(s.Trim().ToLowerInvariant(), @"\s+", " ");
        var head = sheet.Count > 0 ? sheet[0].Cells.Select(Norm).ToArray() : Array.Empty<string>();
        var at = new Dictionary<string, int>();
        foreach (var c in Lists[list].Where(c => !c.ExportOnly))
        {
            var i = Array.FindIndex(head, h => h != "" && (h == c.Key || h == Norm(c.Vi) || h == Norm(c.En) || h == Norm(c.Zh)));
            if (i >= 0) at[c.Key] = i;
            else if (c.Required && strict) throw new ArgumentException($"Thiếu cột {c.Vi}").With("EXCEL_MISSING_COLUMN", c.Name(lang)); // named in the language of the page that sent the file
        }
        if (file.Unseen.Where(at.ContainsValue).Select(Xlsx.Ref).ToList() is { Count: > 0 } hidden)
        {
            var named = string.Join(", ", hidden);
            throw new InvalidDataException($"File có cột đang ẩn mà có dữ liệu (cột {named}): hãy hiện lại hoặc xoá cột đó, rồi lưu lại").With("EXCEL_HIDDEN_COLUMNS", named);
        }
        // a cell whose number format shows nothing (;;;) in a column that is not hidden: named as what it is, or the user looks for a hidden column
        if (file.Blanked.Where(at.ContainsValue).Select(Xlsx.Ref).ToList() is { Count: > 0 } blanked)
        {
            var named = string.Join(", ", blanked);
            throw new InvalidDataException($"File có ô mà định dạng số làm ẩn giá trị (cột {named}): hãy đổi định dạng số của các ô đó để thấy giá trị, rồi lưu lại").With("EXCEL_HIDDEN_VALUES", named);
        }
        // a number cell becomes text the typed-text rules read back as the same number
        return [.. sheet.Skip(1).Select(r => new GridRow(r.Number, at.ToDictionary(kv => kv.Key, kv => kv.Value >= r.Cells.Length ? ""
            : r.IsNumber[kv.Value] ? NumText(decimal.Parse(r.Cells[kv.Value], NumberStyles.Float, CultureInfo.InvariantCulture)) : r.Cells[kv.Value].Trim())))];
    }

    /// <summary>The rows of the in-app sheet (row = 1-based row of the sheet); wholly empty rows are left out.</summary>
    static List<GridRow> FromGrid(string list, RowsRequest? r)
    {
        var rows = r?.Rows ?? [];
        if (rows.Count > Xlsx.MaxRows) throw new InvalidDataException($"File có quá nhiều dòng: tối đa {Xlsx.MaxRows} dòng mỗi lần").With("EXCEL_TOO_MANY_ROWS", Xlsx.MaxRows.ToString());
        var cols = Lists[list];
        var grid = new List<GridRow>();
        for (var i = 0; i < rows.Count; i++)
        {
            var cells = new Dictionary<string, string>();
            for (var c = 0; c < cols.Length && c < (rows[i]?.Count ?? 0); c++)
            {
                var v = (rows[i]![c] ?? "").Trim();
                cells[cols[c].Key] = v.Length > Xlsx.MaxText ? v[..Xlsx.MaxText] : v;
            }
            if (cells.Values.Any(v => v != "")) grid.Add(new GridRow(i + 1, cells));
        }
        return grid;
    }

    static string[] Line(string list, GridRow g) => [.. Lists[list].Select(c => g[c.Key])];

    // ---- endpoints that take rows ----

    /// <summary>Adds the rows of an uploaded .xlsx (form field "file"). Answers { added, skipped, refused: [{ row, code, text, args }] }, row = Excel row.</summary>
    [HttpPost("{list}"), RequestSizeLimit(Xlsx.MaxFile + 100_000)]
    public async Task<IActionResult> Import(string list, [FromForm] IFormFile? file, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        var (sheet, no) = await Upload(file);
        if (no is not null) return no;
        return Guard(() => Answer(Apply(list, FromSheet(list, sheet!, true, Lang(lang)), false), false));
    }

    /// <summary>Opens an uploaded .xlsx as the in-app sheet without writing anything: { columns, rows, problems } (row = 1-based row of rows).
    /// Columns the list does not know are dropped, missing ones stay empty; problems are those an import would meet now.</summary>
    [HttpPost("{list}/read"), RequestSizeLimit(Xlsx.MaxFile + 100_000)]
    public async Task<IActionResult> Read(string list, [FromForm] IFormFile? file, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        var (sheet, no) = await Upload(file);
        if (no is not null) return no;
        return Guard(() =>
        {
            var grid = FromSheet(list, sheet!, false).Select((g, i) => g with { Row = i + 1 }).ToList();
            var (_, _, problems) = Apply(list, grid, true);
            return Ok(new { columns = Columns(list, Lang(lang)), rows = grid.Select(g => Line(list, g)), problems });
        });
    }

    /// <summary>Imports the rows of the in-app sheet through the same path as a file: { added, skipped, refused } (row = row of the sheet).
    /// ?check=1: a dry run that writes nothing and answers { added, skipped, problems }: what an import would do now.</summary>
    [HttpPost("{list}/rows"), RequestSizeLimit(MaxJson)]
    public IActionResult ImportRows(string list, RowsRequest r, int check = 0) =>
        !Lists.ContainsKey(list) ? Unknown() : Guard(() => Answer(Apply(list, FromGrid(list, r), check != 0), check != 0));

    /// <summary>An .xlsx of the rows of the in-app sheet (number columns written as numbers), headers in ?lang=.</summary>
    [HttpPost("{list}/file"), RequestSizeLimit(MaxJson)]
    public IActionResult SaveFile(string list, RowsRequest r, string? lang)
    {
        if (!Lists.ContainsKey(list)) return Unknown();
        return Guard(() =>
        {
            object? Cell(string key, string v) => NumberCols.Contains(key) && Regex.IsMatch(v, @"^-?[0-9][0-9.,]*$") ? Csv.Num(v) : v;
            var rows = FromGrid(list, r).Select(g => (IReadOnlyList<object?>)[.. Lists[list].Select(c => Cell(c.Key, g[c.Key]))]);
            return Sheet(list, Lang(lang), rows, list + ".xlsx");
        });
    }

    static IActionResult Guard(Func<IActionResult> run)
    {
        try { return run(); }
        catch (Exception e) when (e is ArgumentException or InvalidDataException or IOException or UnauthorizedAccessException) { return I18n.Bad(e); }
    }

    IActionResult Answer((int Added, int Skipped, List<SheetProblem> Problems) a, bool check) => check
        ? Ok(new { added = a.Added, skipped = a.Skipped, problems = a.Problems, notice })
        : Ok(new { added = a.Added, skipped = a.Skipped, refused = a.Problems.Where(p => !p.Soft), notice });

    /// <summary>What the page must show besides the counts: the posts scheduled (how many, where, the earliest, which rows), or that channels came in switched off.</summary>
    I18nText? notice;

    // ---- the one path every row takes ----

    static readonly object WriteGate = new();
    static readonly I18nText Already = I18n.Of("EXCEL_ROW_ALREADY_THERE", "Dòng này đã có trong ứng dụng: sẽ bỏ qua");

    /// <summary>Checks the rows and, unless dry, adds them. Added, skipped (already there), and the problems by row (refusals, and soft notes for skipped rows).</summary>
    (int, int, List<SheetProblem>) Apply(string list, List<GridRow> rows, bool dry)
    {
        var problems = new List<SheetProblem>();
        void Refuse(GridRow r, I18nText t, bool soft = false) => problems.Add(new(r.Row, t.Code, t.Text, t.Args, soft));
        // an untouched sample row never goes in: a sample post would be published, sample money would count in the totals
        var body = rows.Where(r =>
        {
            if (!SampleKeys[list].Any(k => Samples.Contains(r[k]))) return true;
            Refuse(r, I18n.Of("EXCEL_SAMPLE_ROW", "Đây là dòng mẫu: hãy sửa hoặc xoá dòng này"));
            return false;
        }).ToList();
        (int, int) Run() => list switch
        {
            "ledger" => ApplyLedger(body, dry, Refuse),
            "products" => ApplyProducts(body, dry, Refuse),
            "posts" => ApplyPosts(body, dry, Refuse),
            _ => ApplyChannels(body, dry, Refuse),
        };
        int added, skipped;
        if (dry) (added, skipped) = Run();
        else lock (WriteGate) (added, skipped) = Run(); // one import at a time: two at once would each miss the other's rows and add them twice
        return (added, skipped, problems.OrderBy(p => p.Row).ToList());
    }

    /// <summary>The state of a post as the Post page says it (SCHEDULED_2, POSTING, POSTED, ERROR_2, OVERDUE_APP_WAS_OFF); the column is only shown, never read back.</summary>
    static string StatusWord(string lang, string status) => status switch
    {
        "scheduled" => L(lang, "Đã hẹn", "Scheduled", "已排期"), "uploading" => L(lang, "Đang đăng…", "Posting…", "发布中…"), "done" => L(lang, "Đã đăng", "Posted", "已发布"), // i18n: word list
        "error" => L(lang, "Lỗi", "Error", "错误"), "missed" => L(lang, "Quá giờ (app đang tắt)", "Overdue (app was off)", "已超时（应用当时关闭）"), _ => status, // i18n: word list
    };
    static string KindWord(string lang, string kind) => kind == "in" ? L(lang, "thu", "in", "收入") : L(lang, "chi", "out", "支出");
    static readonly Dictionary<string, string> Kinds = new(StringComparer.OrdinalIgnoreCase)
    { ["thu"] = "in", ["in"] = "in", ["income"] = "in", ["收入"] = "in", ["chi"] = "out", ["out"] = "out", ["expense"] = "out", ["支出"] = "out" };

    static bool? Bool(string s) => s.Trim().ToLowerInvariant() switch
    {
        "" => null,
        "có" or "co" or "yes" or "y" or "true" or "1" or "x" or "bật" or "on" or "是" => true, // i18n: word list
        _ => false,
    };

    /// <summary>yyyy-MM-dd of a cell: ISO (a date cell reads as that), or a written date with the day/month order of its whole column
    /// (Csv.DayOrder); else as it is, for Clean to refuse.</summary>
    static string Day(string s, bool monthFirst)
    {
        if (Regex.Match(s, @"^(\d{4}-\d{2}-\d{2})([ T].*)?$") is { Success: true } iso) return iso.Groups[1].Value;
        return Csv.Day(s, monthFirst) is { Length: > 0 } d ? d : s;
    }

    /// <summary>An amount as the pages read typed text (1.234.567 / 1,234.5 / 12,5; a number cell arrives as "1000" or "1.2340"); else as it is, for Clean to refuse.
    /// "500k", "1tr5" or a date are not numbers (<see cref="Csv.IsNumber"/>): Csv.Num alone would keep their digits.</summary>
    static string Amount(string s) => s != "" && Csv.IsNumber(s) && Csv.Num(s) is var n && n > 0 ? n.ToString(CultureInfo.InvariantCulture) : s;

    (int, int) ApplyLedger(List<GridRow> body, bool dry, Action<GridRow, I18nText, bool> refuse)
    {
        var ledger = new Ledger(runner);
        var seen = ledger.All().Select(x => x with { Id = "" }).ToHashSet(); // record equality: every field but the id
        var fresh = new List<LedgerEntry>(); int skipped = 0;
        var (monthFirst, _) = Csv.DayOrder(body.Select(r => r["date"]));
        foreach (var r in body)
        {
            LedgerEntry e;
            try { e = Ledger.Clean(new LedgerEntry("", Day(r["date"], monthFirst), Kinds.GetValueOrDefault(r["kind"], r["kind"]), Amount(r["amount"]), r["currency"], r["channel"], r["category"], r["note"])); }
            catch (ArgumentException x) { refuse(r, I18n.From(x), false); continue; }
            if (seen.Add(e)) fresh.Add(e); else { skipped++; refuse(r, Already, true); }
        }
        if (dry || fresh.Count == 0) return (fresh.Count, skipped);
        var added = ledger.Import(fresh); // the book's own bulk write, under its lock
        return (added, skipped + fresh.Count - added);
    }

    (int, int) ApplyProducts(List<GridRow> body, bool dry, Action<GridRow, I18nText, bool> refuse)
    {
        var products = new Products(runner);
        var seen = products.All().Select(Products.Key).ToHashSet();
        var fresh = new List<Product>(); int skipped = 0;
        foreach (var r in body)
        {
            Product p;
            try
            {
                decimal? Dec(string key)
                {
                    var s = r[key];
                    if (s == "") return null;
                    if (!Csv.IsNumber(s)) throw new ArgumentException("Giá không âm, hoa hồng từ 0 đến 100").With("PRODUCTS_NUMBER_INVALID");
                    return Csv.Num(s);
                }
                var tags = r["tags"].Split([',', ';'], StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
                p = Products.Clean(new Product(null, r["name"], r["url"], r["shop"], Dec("price"), Dec("commission"), r["note"], tags));
            }
            catch (ArgumentException x) { refuse(r, I18n.From(x), false); continue; }
            if (seen.Add(Products.Key(p))) fresh.Add(p); else { skipped++; refuse(r, Already, true); }
        }
        if (dry || fresh.Count == 0) return (fresh.Count, skipped);
        var added = products.Import(fresh);
        return (added, skipped + fresh.Count - added);
    }

    static readonly string[] TimeFormats = ["yyyy-MM-dd HH:mm:ss", "yyyy-MM-dd HH:mm", "yyyy-MM-dd H:mm", "yyyy-MM-ddTHH:mm:ss", "yyyy-MM-ddTHH:mm", "d/M/yyyy H:mm", "d/M/yyyy H:mm:ss", "d/M/yyyy HH:mm"];
    static readonly string[] TimeFormatsMonthFirst = [.. TimeFormats.Select(f => f.Replace("d/M/yyyy", "M/d/yyyy"))];

    /// <summary>The time of a cell, in this machine's time zone unless it names its own offset; null when it cannot be read.
    /// A written d/M/yyyy takes the day/month order of its whole column.</summary>
    static DateTimeOffset? Time(string s, bool monthFirst)
    {
        if (DateTime.TryParseExact(s, monthFirst ? TimeFormatsMonthFirst : TimeFormats, CultureInfo.InvariantCulture, DateTimeStyles.AssumeLocal, out var d)) return new DateTimeOffset(d);
        return Regex.IsMatch(s, @"^\d{4}-\d{2}-\d{2}T.*([+-]\d{2}:?\d{2}|Z)$") && DateTimeOffset.TryParse(s, CultureInfo.InvariantCulture, DateTimeStyles.None, out var o) ? o : null;
    }

    (int, int) ApplyPosts(List<GridRow> body, bool dry, Action<GridRow, I18nText, bool> refuse)
    {
        int added = 0, skipped = 0;
        var post = new SocialController(social, api, scheduler, runner); // the Post page's own checks (as the workflow's post block does)
        var have = social.Posts();
        var planned = new HashSet<string>(); // posts of earlier rows, a check (dry) adds none to the store
        var would = new List<SocialPost>(); // the posts a check would have stored so far
        var done = new List<(int Row, string[] Platforms, DateTimeOffset At)>();
        // the title as the Post page compares it (SocialController.SameTitle): the same title typed another way is the same post
        static string Key(string platform, string title, DateTimeOffset at) => $"{platform}\n{SocialController.TitleKey(title)}\n{at.ToUnixTimeSeconds() / 60}";
        var (monthFirst, _) = Csv.DayOrder(body.Select(r => r["time"]));
        foreach (var r in body)
        {
            // never "now": a row without a readable future time is refused, so an import cannot publish anything at once
            if (Time(r["time"], monthFirst) is not { } at) { refuse(r, I18n.Of("EXCEL_POST_TIME_INVALID", "Giờ đăng không đọc được: cần dạng năm-tháng-ngày giờ:phút"), false); continue; }
            if (at <= DateTimeOffset.Now) { refuse(r, I18n.Of("POST_TIME_HAS_PASSED", "Giờ đăng đã qua"), false); continue; }
            var title = r["title"];
            var platforms = r["platform"].ToLowerInvariant().Split([',', ';', ' '], StringSplitOptions.RemoveEmptyEntries).Distinct().ToArray();
            // the look at what is there and the store step of this row are one step in the Post page's lock, on the list as it is now: a post the
            // page (or a workflow) schedules while a long import runs is seen by the rows after it, and the page sees every row stored
            lock (SocialController.Scheduling)
            {
                if (!dry) have = social.Posts();
                // the same post already planned (platform, title, minute): importing a file twice schedules nothing twice
                var left = platforms.Where(p => !planned.Contains(Key(p, title, at)) && !have.Any(h => h.Platform == p && SocialController.SameTitle(h.Title, title) && Math.Abs((h.PublishAt - at).TotalMinutes) < 1)).ToArray();
                if (platforms.Length > 0 && left.Length == 0) { skipped++; refuse(r, Already, true); continue; }
                var video = r["video"].Trim('"');
                var job = Regex.IsMatch(video, "^[0-9a-f]{12}$") && runner.Jobs.ContainsKey(video) ? video : null;
                // a sheet may come from someone else: it must not name any private video of this PC, only a job or a file in the app's own folders
                if (job is null && video != "" && !OursToPost(video))
                { refuse(r, I18n.Of("EXCEL_POST_VIDEO_NOT_IN_APP_FOLDERS", "Video phải là mã job hoặc file trong thư mục nhập, thư mục xuất hay thư mục dữ liệu của ứng dụng"), false); continue; }
                var req = new PostRequest(left, job, job is null ? video : null, title, r["description"], r["comment"], r["privacy"].ToLowerInvariant(),
                    Bool(r["kids"]) ?? false, Bool(r["synthetic"]) ?? true, at, r["video_url"]); // empty = the Post page's defaults
                IActionResult? res;
                // within 10 minutes of the same post the Post page asks; a file cannot answer, so the row is refused (SocialController.Add), in the check as well
                try
                {
                    if (!dry) res = post.Add(req);
                    else if ((res = post.Plan(req, out var posts)) is null)
                    {
                        if (posts.Select(p => SocialController.Double([.. have, .. would], p, p.PublishAt, true)).FirstOrDefault(x => x is not null) is { } old) res = SocialController.Doubled(old);
                        else would.AddRange(posts);
                    }
                }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { res = I18n.Bad("EXCEL_ROW_REFUSED", "Dòng này không nhập được"); } // the rows before stay counted
                if (res is null or AcceptedResult) { added++; foreach (var p in left) planned.Add(Key(p, title, at)); done.Add((r.Row, left, at)); }
                else refuse(r, res is I18nResult ir ? ir.I18n : I18n.Of("COULD_NOT_SCHEDULE_THE_POST", "Không xếp được lịch đăng."), false);
            }
        }
        // every scheduled row is named, so one far down shows (a file with hidden rows or columns that hold data never gets here: Xlsx.Read refuses it)
        if (done.Count > 0)
        {
            var rows = done.Select(d => d.Row).ToList();
            var named = rows.Count <= 20 ? string.Join(", ", rows) : string.Join(", ", rows.Take(19)) + ", …, " + rows[^1];
            string count = done.Sum(d => d.Platforms.Length).ToString(), where = string.Join(", ", done.SelectMany(d => d.Platforms).Distinct()), first = Inv(done.Min(d => d.At), "yyyy-MM-dd HH:mm");
            notice = I18n.Of("EXCEL_POSTS_SCHEDULED", $"Đã xếp lịch {count} bài lên {where}, bài sớm nhất lúc {first}, ở các dòng: {named}", count, where, first, named);
        }
        return (added, skipped);
    }

    /// <summary>A video path a sheet may name: a local file inside the import, export or data folder of the app.</summary>
    bool OursToPost(string path) => LocalPath.Ok(path) && !path.Split('\\', '/').Contains("..")
        && new[] { runner.ImportRoot, runner.ExportRoot, runner.DataDir }.Any(root => root != "" && LocalPath.Ok(root) && LocalPath.Under(path, root));

    static readonly Dictionary<string, string> Actions = new(StringComparer.OrdinalIgnoreCase)
    { ["tải về"] = "download", ["tai ve"] = "download", ["下载"] = "download", ["download"] = "download", ["không"] = "", ["none"] = "", ["无"] = "" }; // i18n: word list

    (int, int) ApplyChannels(List<GridRow> body, bool dry, Action<GridRow, I18nText, bool> refuse)
    {
        int added = 0, skipped = 0;
        var page = new ChannelsController(channels, runner, flows, setup); // the Channels page's own checks
        var seen = new HashSet<string>(); // links of earlier rows, a check (dry) adds none to the list
        foreach (var r in body)
        {
            var every = r["every"];
            int? minutes = null;
            if (every != "")
            {
                if (!decimal.TryParse(every, NumberStyles.Number, CultureInfo.InvariantCulture, out var m) || m < 0 || m > 1_000_000)
                { refuse(r, I18n.Of("EXCEL_BAD_NUMBER", $"Số không hợp lệ: {every}", every), false); continue; }
                minutes = (int)m;
            }
            // always switched off (as Channels.Restore): a sheet from someone else must not start downloading from the channels it names
            var req = new ChannelsController.ChannelRequest(r["url"], r["name"], minutes, Actions.GetValueOrDefault(r["action"], r["action"]), false);
            IActionResult? res;
            if (dry)
            {
                res = page.Check(req, out var url);
                if (res is null && !seen.Add(url!.AbsoluteUri)) res = I18n.Conflict("CHANNEL_ALREADY_IN_LIST", "Kênh này đã có trong danh sách");
            }
            else
            {
                try { res = page.Add(req); }
                catch (Exception e) when (e is IOException or UnauthorizedAccessException) { res = I18n.Bad("EXCEL_ROW_REFUSED", "Dòng này không nhập được"); } // the rows before stay counted
            }
            if (res is null or OkObjectResult) added++;
            else if (res is I18nResult { I18n.Code: "CHANNEL_ALREADY_IN_LIST" }) { skipped++; refuse(r, Already, true); }
            else refuse(r, res is I18nResult ir ? ir.I18n : I18n.Of("EXCEL_ROW_REFUSED", "Dòng này không nhập được"), false);
        }
        if (added > 0) notice = I18n.Of("EXCEL_CHANNELS_IMPORTED_OFF", "Các kênh vừa nhập đều đang tắt: kiểm tra rồi bật từng kênh trên trang Theo dõi kênh");
        return (added, skipped);
    }
}
