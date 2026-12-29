using System.Globalization;
using System.Security.Cryptography;
using System.Text;
using System.Text.RegularExpressions;

public record Product(string? Id, string? Name, string? Url, string? Shop, decimal? Price, decimal? Commission, string? Note, string[]? Tags,
    [property: System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)] string? Seen = null); // Seen: see Stamp; never stored
/// <summary>One tracking link made for a product: its sub id, and the post it went into once that is known.</summary>
public record MadeLink(string Id, string ProductId, string ProductName, string Sub, string Platform, string PostId, string PostLink, string Template, DateTime At);
/// <summary>Currency: 3-letter code chosen at import; null on rows imported before currencies were kept (shown as unknown, never guessed).</summary>
public record ReportRow(string Sub, long Clicks, long Orders, decimal Commission, string Date, string Product, string? Currency = null);
public record ReportDoc(string Network, Dictionary<string, ReportRow> Rows);
/// <summary>Column numbers of a report file (-1 = none); RowOrder: every row is one order when there is no orders column;
/// Order: the order id column, when there is one a re-exported row replaces the older row of the same order.</summary>
public record ColIdx(int Sub, int Clicks, int Orders, int Commission, int Date, int Product, bool RowOrder, int Order = -1);
/// <summary>The same choice kept by header names, so a file with the columns in another order still maps. Order: "" = none chosen, null = kept by a version that did not ask for it.</summary>
public record ColNames(string Sub, string Clicks, string Orders, string Commission, string Date, string Product, bool RowOrder, string? Order = null);

/// <summary>CSV the way the affiliate networks export it: any of ; , tab, quotes, BOM, UTF-8 / UTF-16 / ANSI.</summary>
public static class Csv
{
    public static string Decode(byte[] b)
    {
        if (b.Length >= 2 && b[0] == 0xFF && b[1] == 0xFE) return Encoding.Unicode.GetString(b, 2, b.Length - 2);
        if (b.Length >= 2 && b[0] == 0xFE && b[1] == 0xFF) return Encoding.BigEndianUnicode.GetString(b, 2, b.Length - 2);
        var skip = b.Length >= 3 && b[0] == 0xEF && b[1] == 0xBB && b[2] == 0xBF ? 3 : 0;
        try { return new UTF8Encoding(false, true).GetString(b, skip, b.Length - skip); }
        catch (DecoderFallbackException) { return Encoding.Latin1.GetString(b, skip, b.Length - skip); } // shortcut: ANSI read as Latin-1, other code pages show wrong letters
    }

    /// <summary>The delimiter that appears most in the first line outside quotes (a "sep=;" line of Excel counts too).</summary>
    public static char Delimiter(string text)
    {
        var first = text.TrimStart('\uFEFF').Split('\n', 3);
        if (Regex.Match(first[0], @"^\s*sep=(.)\s*$") is { Success: true } m) return m.Groups[1].Value[0];
        int[] n = new int[3]; bool q = false;
        foreach (var c in first[0])
        {
            if (c == '"') q = !q;
            else if (!q) { var i = ",;\t".IndexOf(c); if (i >= 0) n[i]++; }
        }
        var best = Array.IndexOf(n, n.Max());
        return n[best] == 0 ? ',' : ",;\t"[best];
    }

    /// <summary>Rows with something in them; stops once max are read (the caller refuses a file that long anyway).</summary>
    public static List<string[]> Parse(string text, int max = int.MaxValue)
    {
        var d = Delimiter(text);
        text = Regex.Replace(text.TrimStart('\uFEFF'), @"^\s*sep=.[ \t]*\r?\n", ""); // Excel's hint line is not a row
        var rows = new List<string[]>(); var row = new List<string>(); var f = new StringBuilder();
        bool q = false, quoted = false;
        void EndField() { row.Add(f.ToString()); f.Clear(); quoted = false; }
        void EndRow() { EndField(); if (row.Any(x => x.Trim() != "")) rows.Add([.. row]); row = []; }
        for (int i = 0; i < text.Length && rows.Count < max; i++)
        {
            var c = text[i];
            if (q)
            {
                if (c != '"') f.Append(c);
                else if (i + 1 < text.Length && text[i + 1] == '"') { f.Append('"'); i++; }
                else q = false;
            }
            else if (c == '"' && f.Length == 0 && !quoted) q = quoted = true;
            else if (c == d) EndField();
            else if (c == '\r' || c == '\n') { if (c == '\r' && i + 1 < text.Length && text[i + 1] == '\n') i++; EndRow(); }
            else if (c != '\uFEFF') f.Append(c);
        }
        if (f.Length > 0 || row.Count > 0) EndRow();
        return rows;
    }

    /// <summary>A number as people write it: 1,234.50 / 1.234,50 / 1 234 / 12.5% / ₫1.200 / 1,200 VND. Not a number = 0.</summary>
    /// <remarks>12.345 alone may be 12345 or 12.345: thousands, unless mark (<see cref="DecimalMark"/> of its column) says that sign is the decimal one.</remarks>
    public static decimal Num(string? s, char? mark = null)
    {
        var t = Regex.Replace(s ?? "", @"[^\d.,\-]", "");
        var neg = t.StartsWith('-') || Regex.IsMatch(s ?? "", @"^\s*\(.*\d.*\)\s*$", RegexOptions.NonBacktracking); // a long cell would backtrack for minutes
        t = t.Replace("-", "");
        if (t == "") return 0;
        int dot = t.LastIndexOf('.'), com = t.LastIndexOf(','), at = Math.Max(dot, com);
        string whole = t, frac = "";
        if (dot >= 0 && com >= 0) { whole = t[..at]; frac = t[(at + 1)..]; }                  // both: the last one is the decimal mark
        else if (at >= 0)
        {
            var sep = t[at]; var tail = t[(at + 1)..]; var head = t[..at];
            var thousands = t.Count(x => x == sep) > 1 || (tail.Length == 3 && head.Length is >= 1 and <= 3 && head != "0" && sep != mark);
            if (!thousands) { whole = head; frac = tail; }
        }
        whole = whole.Replace(".", "").Replace(",", "");
        var ok = decimal.TryParse(whole + (frac == "" ? "" : "." + frac), NumberStyles.Number, CultureInfo.InvariantCulture, out var v);
        return !ok ? 0 : neg ? -v : v;
    }

    // digits with group/decimal signs, a sign or (accounting) brackets, a currency or % before or after: "500k" or "12 đơn" is not one
    static readonly Regex Number = new(@"^\s*\(?\s*-?\s*(₫|đ|vnd|usd|\$|€|£|¥)?\s*-?[0-9][0-9.,\s\u00a0\u202f]*(%|₫|đ|vnd|usd|\$|€|£|¥)?\s*\)?\s*$", RegexOptions.IgnoreCase | RegexOptions.NonBacktracking); // i18n: word list
    /// <summary>The cell is a plain number <see cref="Num"/> reads in full, not one it would read only partly (500k as 500).</summary>
    public static bool IsNumber(string? s) => Number.IsMatch(s ?? "");

    /// <summary>The decimal sign of a whole column, when its cells settle it: one is written like 0.5, 12.34 or 1,234.50 and none contradicts it. Null = unknown.</summary>
    public static char? DecimalMark(IEnumerable<string> cells)
    {
        bool dotDecimal = false, comDecimal = false, dotGroups = false, comGroups = false;
        foreach (var c in cells)
        {
            var t = Regex.Replace(c, @"[^\d.,]", "");
            int dot = t.LastIndexOf('.'), com = t.LastIndexOf(','), at = Math.Max(dot, com), tail = t.Length - at - 1;
            if (at < 0) continue;
            var many = t.Count(x => x == t[at]) > 1;
            var isDecimal = !many && (dot >= 0 && com >= 0 || (tail > 0 && (tail != 3 || at is 0 or > 3 || t[..at] == "0")));
            if (isDecimal) { dotDecimal |= at == dot; comDecimal |= at == com; }
            dotGroups |= (many && at == dot) || (dot >= 0 && com > dot); comGroups |= (many && at == com) || (com >= 0 && dot > com);
        }
        return dotDecimal && !comDecimal && !dotGroups ? '.' : comDecimal && !dotDecimal && !comGroups ? ',' : null;
    }

    /// <summary>yyyy-MM-dd of a date as written (2024-01-05, 5/1/2024, 05.01.2024 13:00, 2024年1月5日, 20240105); "" when none.</summary>
    /// <remarks>xx/yy/yyyy is read day first unless monthFirst; decide that once per column with <see cref="DayOrder"/>.</remarks>
    public static string Day(string? s, bool monthFirst = false)
    {
        s = (s ?? "").Trim();
        static int Y(string x) => int.Parse(x);
        string Make(int y, int m, int d) => m is >= 1 and <= 12 && d is >= 1 and <= 31 && y is >= 1990 and <= 2200 ? $"{y:D4}-{m:D2}-{d:D2}" : "";
        if (Regex.Match(s, @"^(\d{4})[-/.年](\d{1,2})[-/.月](\d{1,2})") is { Success: true } a) return Make(Y(a.Groups[1].Value), Y(a.Groups[2].Value), Y(a.Groups[3].Value));
        if (TwoPart.Match(s) is { Success: true } b)
        {
            int p1 = Y(b.Groups["a"].Value), p2 = Y(b.Groups["b"].Value), y = Y(b.Groups["y"].Value) + (ShortYear(s) ? 2000 : 0);
            return monthFirst ? Make(y, p1, p2) : Make(y, p2, p1);
        }
        if (Regex.Match(s, @"^(\d{4})(\d{2})(\d{2})(?!\d)") is { Success: true } c) return Make(Y(c.Groups[1].Value), Y(c.Groups[2].Value), Y(c.Groups[3].Value));
        return "";
    }

    static readonly Regex TwoPart = new(@"^(?<a>\d{1,2})(?:[-/.](?<b>\d{1,2})[-/.](?<y>\d{4})|[/.](?<b>\d{1,2})[/.](?<y>\d{2})(?!\d))");
    /// <summary>5/1/24 or 05.01.24. With dashes (24-01-05) the year may come first, so that is not read.</summary>
    public static bool ShortYear(string? s) => TwoPart.Match((s ?? "").Trim()) is { Success: true } m && m.Groups["y"].Length == 2;

    /// <summary>Day/month order of a whole date column, so one file is never read half one way, half the other:
    /// a second part over 12 = month first, a first part over 12 = day first, both = refused.
    /// Assumed: some xx/yy/yyyy cells but none settles it, read day first.</summary>
    public static (bool MonthFirst, bool Assumed) DayOrder(IEnumerable<string> cells)
    {
        bool any = false, md = false, dm = false;
        foreach (var c in cells)
            if (TwoPart.Match(c.Trim()) is { Success: true } x) { any = true; md |= int.Parse(x.Groups["b"].Value) > 12; dm |= int.Parse(x.Groups["a"].Value) > 12; }
        if (md && dm) throw new InvalidDataException("Cột ngày lẫn cả kiểu ngày/tháng và tháng/ngày: hãy xuất lại báo cáo với một kiểu ngày").With("PRODUCTS_REPORT_DATE_ORDER_MIXED");
        return (md, any && !md && !dm);
    }
}

/// <summary>The product book, the links made from it and the networks' reports, in the document store of the data folder (store.db).</summary>
public class Products(JobRunner runner)
{
    internal static readonly object Gate = new();
    static readonly string Letters = "abcdefghjkmnpqrstuvwxyz23456789"; // no look-alikes, lower case: networks may change the case
    Docs Store => new(Path.Combine(runner.DataDir, "store.db"));
    static string NewId() => Guid.NewGuid().ToString("N")[..10];
    static string Cut(string? s, int max) => (s ?? "").Trim() is var t && t.Length > max ? t[..max] : t;
    static readonly Regex SubOk = new(@"^[A-Za-z0-9._-]{1,50}$");

    public List<Product> All() { lock (Gate) return [.. Store.List<Product>("products").Select(Stamped)]; }
    static Product Stamped(Product p) => p with { Seen = Stamp.Of(p with { Seen = null }) };
    public List<MadeLink> Links() { lock (Gate) return Store.List<MadeLink>("links"); }

    /// <summary>The product as it will be stored (id as given), or ArgumentException with a language code.</summary>
    public static Product Clean(Product p)
    {
        if (Cut(p.Name, 200) == "") throw new ArgumentException("Nhập tên sản phẩm").With("PRODUCTS_NAME_REQUIRED");
        var url = Cut(p.Url, 2000);
        if (url != "" && !(Uri.TryCreate(url, UriKind.Absolute, out var u) && u.Scheme is "http" or "https"))
            throw new ArgumentException("Link sản phẩm phải bắt đầu bằng http(s)://").With("PRODUCT_LINK_MUST_START_HTTP_S");
        if (p.Price is < 0 || p.Commission is < 0 or > 100) throw new ArgumentException("Giá không âm, hoa hồng từ 0 đến 100").With("PRODUCTS_NUMBER_INVALID");
        var tags = (p.Tags ?? []).Select(t => Cut(t, 30)).Where(t => t != "").Distinct(StringComparer.OrdinalIgnoreCase).Take(20).ToArray();
        return new Product(p.Id, Cut(p.Name, 200), url, Cut(p.Shop, 100), p.Price, p.Commission, Cut(p.Note, 2000), tags);
    }

    /// <summary>Adds a product (no id), or changes the one with this id. One that is not there any more (deleted in another
    /// window) is not made again under a new id: KeyNotFoundException. With Seen, InvalidOperationException when the stored
    /// product changed since it was read (Stamp).</summary>
    public Product Save(Product p)
    {
        var c = Clean(p);
        lock (Gate)
        {
            var id = NewId();
            if (p.Id is { Length: > 0 })
            {
                var old = Store.Get<Product>("products", p.Id) ?? throw new KeyNotFoundException("Không có sản phẩm này").With("PRODUCTS_NOT_FOUND");
                Stamp.Check(p.Seen, old with { Seen = null });
                id = p.Id;
            }
            Store.Put("products", id, c with { Id = id });
            return Stamped(Store.Get<Product>("products", id)!);
        }
    }

    /// <summary>What makes two products the same for an import: name, link and shop, case aside.</summary>
    public static string Key(Product p) => $"{p.Name}\n{p.Url}\n{p.Shop}".ToLowerInvariant();

    /// <summary>Adds cleaned products (Clean) in one write, each with a new id. One with the same name, link and shop as a product
    /// already in the book, or as an earlier one of the list, is left out. Returns how many were added.</summary>
    public int Import(List<Product> list)
    {
        lock (Gate)
        {
            var store = Store;
            var seen = store.List<Product>("products").Select(Key).ToHashSet();
            var add = list.Where(p => seen.Add(Key(p))).Select(p => p with { Id = NewId() }).ToList();
            store.PutMany("products", add.Select(p => (p.Id!, p)));
            return add.Count;
        }
    }

    public void Delete(string id) { lock (Gate) Store.Delete("products", id); } // the links made keep the product name they were made with

    /// <summary>Records a link for a product and returns it. A post that already has a link of this product keeps its sub id.</summary>
    public MadeLink MakeLink(string productId, string platform, string postId, string postLink, string template, string? sub)
    {
        lock (Gate)
        {
            var p = Store.Get<Product>("products", productId) ?? throw new KeyNotFoundException("Không có sản phẩm này").With("PRODUCTS_NOT_FOUND");
            platform = Cut(platform, 30).ToLowerInvariant(); postId = Cut(postId, 200); postLink = Cut(postLink, 2000);
            var links = Store.List<MadeLink>("links");
            var same = postId == "" ? null : links.Find(l => l.ProductId == p.Id && l.Platform == platform && l.PostId == postId);
            sub = Cut(sub, 100);
            if (sub != "" && !SubOk.IsMatch(sub)) throw new ArgumentException("Mã theo dõi chỉ gồm chữ, số, dấu - _ . (tối đa 50 ký tự)").With("PRODUCTS_SUB_ID_INVALID");
            if (sub == "") sub = same?.Sub ?? NewSub(links);
            else if (links.Find(l => l.Sub.Equals(sub, StringComparison.OrdinalIgnoreCase)) is { } used)
            {
                if (used.ProductId != p.Id || (postId != "" && used.PostId != "" && used.PostId != postId))
                    throw new InvalidOperationException("Mã theo dõi này đã dùng cho sản phẩm hoặc bài khác").With("PRODUCTS_SUB_ID_IN_USE");
                same = used;
            }
            // made again without naming a post: the post it already went into stays
            if (same is not null && postId == "" && postLink == "" && (same.PostId != "" || same.PostLink != "")) (platform, postId, postLink) = (same.Platform, same.PostId, same.PostLink);
            else if (same is not null && postLink == "" && postId == same.PostId) postLink = same.PostLink;
            var link = new MadeLink(same?.Id ?? NewId(), p.Id!, p.Name!, sub, platform, postId, postLink, Cut(template, 100), same?.At ?? DateTime.Now);
            Store.Put("links", link.Id, link);
            return link;
        }
    }

    static string NewSub(List<MadeLink> links)
    {
        while (true)
        {
            var s = new string([.. Enumerable.Range(0, 8).Select(_ => Letters[RandomNumberGenerator.GetInt32(Letters.Length)])]);
            if (!links.Any(l => l.Sub.Equals(s, StringComparison.OrdinalIgnoreCase))) return s;
        }
    }

    /// <summary>Tells the app which post a link went into, once the post exists.</summary>
    public MadeLink SetPost(string id, string? platform, string? postId, string? postLink)
    {
        lock (Gate)
        {
            var l = Store.Get<MadeLink>("links", id) ?? throw new KeyNotFoundException("Không có link này").With("PRODUCTS_LINK_NOT_FOUND");
            l = l with { Platform = platform is null ? l.Platform : Cut(platform, 30).ToLowerInvariant(), PostId = postId is null ? l.PostId : Cut(postId, 200), PostLink = postLink is null ? l.PostLink : Cut(postLink, 2000) };
            Store.Put("links", id, l);
            return l;
        }
    }

    public void DeleteLink(string id) { lock (Gate) Store.Delete("links", id); }

    // ---- reports ----
    static string NetKey(string network) => Cut(network, 60).ToLowerInvariant();
    static string Norm(string h) => Regex.Replace(h.Normalize(NormalizationForm.FormD).Replace('đ', 'd').Replace('Đ', 'D'), @"\p{Mn}|[^\p{L}\p{N}]", "").ToLowerInvariant();

    static readonly (string Field, string[] Names)[] Words =
    [
        ("sub", ["sub", "subid", "sub1", "subid1", "subids", "tracking", "trackingid", "trackingcode", "utmcontent", "affsub", "clickref", "mathedoi", "matheodoi", "masub", "mathoidoi", "子id", "子渠道", "追踪", "跟踪", "渠道id"]),
        ("date", ["date", "day", "time", "ngay", "thoigian", "日期", "时间", "下单时间"]),
        ("product", ["product", "item", "sanpham", "tensanpham", "商品", "产品", "商品名称"]),
        ("commission", ["commission", "earning", "payout", "hoahong", "tienhoahong", "佣金", "预估佣金", "收益"]),
        // before "orders": an order id column must not be taken for the count
        ("order", ["orderid", "ordernumber", "orderno", "ordercode", "ordersn", "madonhang", "madon", "iddonhang", "订单号", "订单编号", "订单id"]),
        ("orders", ["orders", "order", "conversions", "conversion", "purchases", "donhang", "sodon", "sodonhang", "订单", "订单数", "成交"]),
        ("clicks", ["clicks", "click", "luotclick", "luotnhap", "luotnhan", "luotxem", "点击", "点击数", "访问"]),
    ];

    /// <summary>Guesses the columns from the header names (vi / en / zh); an exact name beats one that only contains it.</summary>
    public static ColIdx Guess(string[] headers)
    {
        var norm = headers.Select(Norm).ToArray(); var used = new HashSet<int>(); var pick = new Dictionary<string, int>();
        foreach (var (field, names) in Words)
        {
            int best = -1, score = 0;
            for (int i = 0; i < norm.Length; i++)
            {
                if (used.Contains(i) || norm[i] == "") continue;
                if (field == "orders" && Regex.IsMatch(norm[i], @"(id|number|so|ma)$") && norm[i] != "sodon" && norm[i] != "sodonhang") continue; // an order number is not a count
                var s = names.Contains(norm[i]) ? 2 : names.Any(w => w.Length > 2 && norm[i].Contains(w)) ? 1 : 0;
                if (s > score) { score = s; best = i; }
            }
            pick[field] = best; if (best >= 0) used.Add(best);
        }
        return new(pick["sub"], pick["clicks"], pick["orders"], pick["commission"], pick["date"], pick["product"], pick["orders"] < 0 && pick["clicks"] < 0, pick["order"]);
    }

    static ColNames Names(ColIdx m, string[] h)
    {
        string N(int i) => i >= 0 && i < h.Length ? h[i] : "";
        return new(N(m.Sub), N(m.Clicks), N(m.Orders), N(m.Commission), N(m.Date), N(m.Product), m.RowOrder, N(m.Order));
    }

    static ColIdx Indices(ColNames n, string[] h)
    {
        int I(string? name) => string.IsNullOrEmpty(name) ? -1 : Array.IndexOf(h, name);
        return new(I(n.Sub), I(n.Clicks), I(n.Orders), I(n.Commission), I(n.Date), I(n.Product), n.RowOrder, I(n.Order));
    }

    const long MaxFile = 20 * 1024 * 1024;
    const int MaxRows = 200_000;
    // a cell like 99999999999999999999 would throw on the cast to long, or overflow the decimal sums of Report() on every later view
    static decimal Capped(string s, char? mark = null) => Math.Clamp(Csv.Num(s, mark), -1_000_000_000_000m, 1_000_000_000_000m);
    static List<string[]> Read(string? path)
    {
        if (path is not { Length: > 0 } || !LocalPath.Ok(path) || path.Split('\\', '/').Contains("..") || Path.GetExtension(path).ToLowerInvariant() is not (".csv" or ".tsv" or ".txt")
            || !File.Exists(path) || new FileInfo(path).Length > MaxFile)
            throw new InvalidDataException("Chọn file .csv, .tsv hoặc .txt có trên máy này (tối đa 20 MB)").With("PRODUCTS_REPORT_FILE_INVALID");
        var rows = Csv.Parse(Csv.Decode(File.ReadAllBytes(path)), MaxRows + 2); // header + one too many is enough to refuse
        if (rows.Count < 2) throw new InvalidDataException("File không có dòng dữ liệu nào").With("PRODUCTS_REPORT_EMPTY");
        // 20 MB of short rows is millions of them, all kept in one stored document
        if (rows.Count - 1 > MaxRows) throw new InvalidDataException("File có quá nhiều dòng: mỗi lần nhập tối đa 200 000 dòng").With("PRODUCTS_REPORT_TOO_MANY_ROWS");
        return rows;
    }

    public object Preview(string? path, string? network)
    {
        var rows = Read(path); var h = rows[0].Select(x => x.Trim()).ToArray();
        ColIdx map; var saved = false;
        lock (Gate)
        {
            var s = string.IsNullOrWhiteSpace(network) ? null : Store.Get<ColNames>("reportmap", NetKey(network)); saved = s is not null;
            map = s is null ? Guess(h) : Indices(s, h);
            // a choice from before order ids were asked for: without the column a re-exported order would be added a second time
            if (s is { Order: null } && Guess(h).Order is var o && !new[] { map.Sub, map.Clicks, map.Orders, map.Commission, map.Date, map.Product }.Contains(o)) map = map with { Order = o };
        }
        return new { headers = h, sample = rows.Skip(1).Take(5), rows = rows.Count - 1, map, saved };
    }

    /// <summary>The currency the app uses when none is typed (as the ledger page's default).</summary>
    public const string DefaultCurrency = "VND";

    public object Import(string? path, string? network, ColIdx m, string? currency = null)
    {
        if (NetKey(network ?? "") == "") throw new ArgumentException("Nhập tên mạng affiliate").With("PRODUCTS_NETWORK_REQUIRED");
        currency = string.IsNullOrWhiteSpace(currency) ? DefaultCurrency : currency.Trim().ToUpperInvariant();
        if (!Regex.IsMatch(currency, "^[A-Z]{3}$")) throw new ArgumentException("Đơn vị tiền phải gồm đúng 3 chữ cái").With("PRODUCTS_BAD_CURRENCY");
        var rows = Read(path); var h = rows[0].Select(x => x.Trim()).ToArray();
        bool Has(int i) => i >= 0 && i < h.Length;
        if (!Has(m.Sub) || !(Has(m.Clicks) || Has(m.Orders) || Has(m.Commission) || m.RowOrder))
            throw new ArgumentException("Chọn ít nhất cột mã theo dõi và một cột số liệu (click, đơn hoặc hoa hồng)").With("PRODUCTS_MAPPING_INVALID");
        string Cell(string[] r, int i) => Has(i) && i < r.Length ? r[i].Trim() : "";
        var (monthFirst, assumed) = Has(m.Date) ? Csv.DayOrder(rows.Skip(1).Select(r => Cell(r, m.Date))) : (false, false);
        var mark = Has(m.Commission) ? Csv.DecimalMark(rows.Skip(1).Select(r => Cell(r, m.Commission))) : null; // counts are whole numbers: 1.200 clicks is 1200
        var seen = new Dictionary<string, int>(); var lines = new Dictionary<string, int>(); var parsed = new List<(string Key, string? Old, string? Misread, ReportRow Row)>(); int skipped = 0;
        string Hash(string s) => Convert.ToHexString(SHA256.HashData(Encoding.UTF8.GetBytes(s)))[..24];
        // the same content twice in one file is two rows (two orders alike): the key counts them
        string ByContent(ReportRow x)
        {
            var content = $"{x.Sub.ToLowerInvariant()}|{x.Date}|{x.Product}|{x.Clicks}|{x.Orders}|{x.Commission.ToString(CultureInfo.InvariantCulture)}";
            seen[content] = seen.GetValueOrDefault(content) + 1;
            return Hash(content + "#" + seen[content]);
        }
        var line = 1;
        foreach (var r in rows.Skip(1))
        {
            line++;
            // refused before anything is stored: a cell read only partly (500k as 500) would be a wrong commission kept silently
            foreach (var i in new[] { m.Clicks, m.Orders, m.Commission })
                if (Cell(r, i) is { Length: > 0 } c && !Csv.IsNumber(c))
                    throw new InvalidDataException($"Dòng {line}: “{Cut(c, 40)}” không phải là số. Hãy sửa ô này trong file rồi nhập lại").With("PRODUCTS_REPORT_NUMBER_INVALID", line.ToString(), Cut(c, 40));
            var orders = Has(m.Orders) ? (long)Capped(Cell(r, m.Orders)) : m.RowOrder ? 1 : 0;
            var row = new ReportRow(Cell(r, m.Sub), Has(m.Clicks) ? (long)Capped(Cell(r, m.Clicks)) : 0, orders, Capped(Cell(r, m.Commission), mark), Csv.Day(Cell(r, m.Date), monthFirst), Cell(r, m.Product), currency);
            if (row.Sub == "" && row.Clicks == 0 && row.Orders == 0 && row.Commission == 0) { skipped++; continue; }
            var byContent = ByContent(row);
            // the row as versions before this one read it (no date for a two-digit year, 12.345 always as 12345): importing the file again corrects it instead of adding a second one
            var before = row with { Date = Csv.ShortYear(Cell(r, m.Date)) ? "" : row.Date, Commission = Capped(Cell(r, m.Commission)) };
            var misread = before == row ? null : ByContent(before);
            // with an order id the key is the order (its n-th line, for orders of several items): a re-export with a new status or commission replaces it
            var order = Cell(r, m.Order);
            if (order == "") { parsed.Add((byContent, null, misread, row)); continue; }
            lines[order] = lines.GetValueOrDefault(order) + 1;
            parsed.Add((Hash("order|" + order + "#" + lines[order]), byContent, misread, row));
        }
        lock (Gate)
        {
            var doc = Store.Get<ReportDoc>("report", NetKey(network!)) ?? new(Cut(network, 60), []);
            int added = 0, same = 0, replaced = 0;
            foreach (var (k, old, misread, row) in parsed)
            {
                var corrected = misread is not null && doc.Rows.Remove(misread);
                if (old is null)
                {
                    if (doc.Rows.TryAdd(k, row)) { if (corrected) replaced++; else added++; continue; }
                    if (doc.Rows[k].Currency is { } c && c != row.Currency) replaced++; else same++;
                    doc.Rows[k] = row; // the currency named now: the row was kept before currencies, or imported with the wrong one
                    continue;
                }
                var legacy = doc.Rows.Remove(old); // the same row, imported before there was an order id column: moved to the order key
                if (doc.Rows.TryGetValue(k, out var was)) { if (was == row) same++; else { doc.Rows[k] = row; replaced++; } }
                else { doc.Rows[k] = row; if (corrected) replaced++; else if (legacy) same++; else added++; }
            }
            Store.Put("report", NetKey(network!), doc);
            Store.Put("reportmap", NetKey(network!), Names(m, h));
            return new { rows = parsed.Count, added, duplicates = same, replaced, skipped, currency, dateOrder = monthFirst ? "mdy" : "dmy", dateOrderAssumed = assumed };
        }
    }

    public void ClearReport(string network) { lock (Gate) Store.Delete("report", NetKey(network)); }

    public List<string> Networks() { lock (Gate) return Store.Field("report", "network"); }

    /// <summary>Clicks and orders add up across networks; commission is kept per currency ("" = rows of unknown currency) and never added across them.</summary>
    sealed class Sum
    {
        long clicks, orders;
        readonly SortedDictionary<string, decimal> money = new(StringComparer.Ordinal);
        public Sum Add(ReportRow r) { clicks += r.Clicks; orders += r.Orders; var c = r.Currency ?? ""; money[c] = money.GetValueOrDefault(c) + r.Commission; return this; }
        // commission / currency: one number only when every row had the same currency, else null and the page shows commissions
        public object Out() => new
        {
            clicks, orders,
            commission = money.Count switch { 0 => 0m, 1 => money.First().Value, _ => (decimal?)null },
            currency = money.Count == 1 ? money.First().Key : null,
            commissions = money,
            conversion = clicks > 0 ? Math.Round((decimal)orders / clicks, 4) : (decimal?)null,
        };
    }

    static readonly Regex Split = new(@"\s*(?:-{3,}|[,|;\s]+)\s*");

    /// <summary>Report rows against the links made, by sub id, inside the date range (yyyy-MM-dd, either end open).</summary>
    public object Report(string? from, string? to)
    {
        List<Product> products; List<MadeLink> links; List<ReportDoc> docs;
        lock (Gate) { products = Store.List<Product>("products"); links = Store.List<MadeLink>("links"); docs = Store.List<ReportDoc>("report"); }
        var bySub = new Dictionary<string, MadeLink>(StringComparer.OrdinalIgnoreCase);
        foreach (var l in links) bySub[l.Sub] = l;
        var perLink = links.ToDictionary(l => l.Id, _ => new Sum());
        var perProduct = new Dictionary<string, Sum>(); var names = new Dictionary<string, string>();
        Sum total = new(), loose = new(), all = new();
        var perCurrency = new SortedDictionary<string, (Sum Matched, Sum Unmatched, Sum All)>(StringComparer.Ordinal);
        var unmatched = new List<object>(); int unmatchedCount = 0, inRange = 0;
        bool from_ = from is { Length: > 0 }, to_ = to is { Length: > 0 };
        foreach (var d in docs)
            foreach (var r in d.Rows.Values)
            {
                if ((from_ || to_) && (r.Date == "" || (from_ && string.CompareOrdinal(r.Date, from) < 0) || (to_ && string.CompareOrdinal(r.Date, to) > 0))) continue;
                inRange++; all.Add(r);
                if (!perCurrency.TryGetValue(r.Currency ?? "", out var cur)) perCurrency[r.Currency ?? ""] = cur = (new Sum(), new Sum(), new Sum());
                cur.All.Add(r);
                var hit = bySub.GetValueOrDefault(r.Sub) ?? Split.Split(r.Sub).Select(t => bySub.GetValueOrDefault(t)).FirstOrDefault(x => x is not null);
                if (hit is null)
                {
                    unmatchedCount++; loose.Add(r); cur.Unmatched.Add(r);
                    if (unmatched.Count < 500) unmatched.Add(new { network = d.Network, sub = r.Sub, date = r.Date, product = r.Product, clicks = r.Clicks, orders = r.Orders, commission = r.Commission, currency = r.Currency ?? "" });
                    continue;
                }
                total.Add(r); cur.Matched.Add(r);
                perLink[hit.Id].Add(r);
                perProduct[hit.ProductId] = perProduct.GetValueOrDefault(hit.ProductId, new()).Add(r);
                names[hit.ProductId] = hit.ProductName;
            }
        foreach (var p in products) names[p.Id!] = p.Name!;
        foreach (var l in links) names.TryAdd(l.ProductId, l.ProductName);
        return new
        {
            products = names.Select(n => new { id = n.Key, name = n.Value, links = links.Count(l => l.ProductId == n.Key), sum = perProduct.GetValueOrDefault(n.Key, new()).Out() })
                .Where(x => x.links > 0 || perProduct.ContainsKey(x.id)),
            posts = links.Select(l => new { id = l.Id, productId = l.ProductId, product = l.ProductName, sub = l.Sub, platform = l.Platform, postId = l.PostId, postLink = l.PostLink, at = l.At, sum = perLink[l.Id].Out() }),
            totals = new
            {
                matched = total.Out(), unmatched = loose.Out(), all = all.Out(), rows = inRange,
                currencies = perCurrency.Select(c => new { currency = c.Key, matched = c.Value.Matched.Out(), unmatched = c.Value.Unmatched.Out(), all = c.Value.All.Out() }),
            },
            unmatched = new { count = unmatchedCount, rows = unmatched },
        };
    }
}
