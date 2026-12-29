using System.Globalization;
using System.IO.Compression;
using System.Text;
using System.Text.RegularExpressions;
using System.Xml;

/// <summary>One row of the first sheet: its Excel row number, the cells by column (a gap stays an empty cell), and which cells were numbers.</summary>
public record XlsxRow(int Number, string[] Cells, bool[] IsNumber);
/// <summary>The rows, and the columns (0-based) where a data row (after the first row) holds a value Excel did not show:
/// Unseen, a hidden or near-zero-width column; Blanked, a cell whose number format shows nothing (;;;). Whether that matters is the caller's call.</summary>
public record XlsxSheet(List<XlsxRow> Rows, int[] Unseen, int[] Blanked);

/// <summary>
/// A minimal .xlsx reader and writer (an .xlsx is a zip of XML): one sheet, text and numbers. Dates are written as ISO text;
/// date-styled number cells are read back as "yyyy-MM-dd" or "yyyy-MM-dd HH:mm:ss". The reader takes the cached value of a formula.
/// </summary>
public static class Xlsx
{
    public const long MaxFile = 10_000_000;     // the upload
    const long MaxEntry = 60_000_000;           // one unpacked part (the sheet, the shared strings): a zip bomb stops here
    const long MaxSmall = 1_000_000, MaxStyles = 5_000_000; // the parts that hold no data: workbook, its links, content types; styles
    const int MaxRowNumber = 1_048_576;         // Excel's last row
    public const int MaxRows = 5000, MaxCols = 50, MaxText = 32_767;
    const long MaxChars = 20_000_000;           // all the cells read together (shared strings are named, not copied, in the file)
    static readonly XmlReaderSettings Safe = new() { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null, CloseInput = true, MaxCharactersInDocument = MaxEntry };
    const string Main = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";

    static InvalidDataException Macro() => new InvalidDataException("File có macro (.xlsm) không được nhận: hãy lưu thành .xlsx").With("EXCEL_MACRO_FILE");
    static InvalidDataException Bad() => new InvalidDataException("File không phải bảng tính Excel .xlsx đọc được").With("EXCEL_FILE_INVALID");

    // ---------------- reader ----------------

    /// <summary>The non-empty rows of the first visible worksheet. InvalidDataException with a language code when the file cannot be taken.</summary>
    public static XlsxSheet Read(byte[] file)
    {
        if (file.Length > MaxFile) throw new InvalidDataException("File quá lớn: tối đa 10 MB").With("EXCEL_FILE_TOO_LARGE");
        // an encrypted workbook, and the old .xls, are an OLE compound file, not a zip
        if (file.Length >= 8 && file.AsSpan(0, 8).SequenceEqual(new byte[] { 0xD0, 0xCF, 0x11, 0xE0, 0xA1, 0xB1, 0x1A, 0xE1 }))
            throw new InvalidDataException("File có mật khẩu hoặc là dạng .xls cũ: hãy lưu lại thành .xlsx không mật khẩu").With("EXCEL_ENCRYPTED_OR_OLD");
        try
        {
            using var zip = new ZipArchive(new MemoryStream(file, false), ZipArchiveMode.Read);
            if (zip.Entries.Count > 1000) throw Bad();
            if (zip.Entries.Any(e => e.FullName.EndsWith("vbaProject.bin", StringComparison.OrdinalIgnoreCase))) throw Macro();
            var types = Text(zip, "[Content_Types].xml") ?? throw Bad();
            if (types.Contains("macroEnabled", StringComparison.OrdinalIgnoreCase))
                throw Macro();
            var (sheet, sharedPart, stylesPart, date1904) = Parts(zip);
            var shared = Shared(zip, sharedPart ?? "xl/sharedStrings.xml");
            var (styles, blank) = Styles(zip, stylesPart ?? "xl/styles.xml");
            return Rows(Open(zip, sheet) ?? throw Bad(), shared, styles, blank, date1904);
        }
        catch (Exception e) when (e is InvalidDataException or XmlException or IOException or FormatException or OverflowException or ArgumentException)
        {
            if (e is InvalidDataException && e.Data["i18n.code"] is not null) throw;
            throw Bad();
        }
    }

    /// <summary>The zip entry of a part: part names are not case-sensitive, and some zip tools write \ for /.</summary>
    static ZipArchiveEntry? Entry(ZipArchive zip, string name)
    {
        static string Norm(string s) => s.Replace('\\', '/').TrimStart('/').ToLowerInvariant();
        return zip.GetEntry(name) ?? zip.Entries.FirstOrDefault(e => Norm(e.FullName) == Norm(name));
    }

    /// <summary>The unpacked part, refused past MaxEntry whatever size the zip claims.</summary>
    static Stream? Open(ZipArchive zip, string name, long max = MaxEntry)
    {
        var e = Entry(zip, name);
        if (e is null) return null;
        if (e.Length > max) throw new InvalidDataException("File giải nén ra quá lớn").With("EXCEL_FILE_TOO_LARGE_UNPACKED");
        var mem = new MemoryStream();
        using (var s = e.Open())
        {
            var buf = new byte[81920];
            for (int n; (n = s.Read(buf, 0, buf.Length)) > 0;)
            {
                mem.Write(buf, 0, n);
                if (mem.Length > max) throw new InvalidDataException("File giải nén ra quá lớn").With("EXCEL_FILE_TOO_LARGE_UNPACKED");
            }
        }
        mem.Position = 0;
        return mem;
    }

    static string? Text(ZipArchive zip, string name) { using var s = Open(zip, name, MaxSmall); return s is null ? null : new StreamReader(s).ReadToEnd(); }
    /// <summary>A small part as a document (workbook, its links): at most MaxSmall unpacked, so the tree stays small.</summary>
    static XmlDocument? Doc(ZipArchive zip, string name)
    {
        using var s = Open(zip, name, MaxSmall);
        if (s is null) return null;
        var d = new XmlDocument { XmlResolver = null };
        using var r = XmlReader.Create(s, Safe);
        d.Load(r);
        return d;
    }

    // the namespaces of Transitional OOXML (what Excel saves by default) and of Strict OOXML ("Strict Open XML Spreadsheet")
    static readonly string[] Mains = [Main, "http://purl.oclc.org/ooxml/spreadsheetml/main"];
    static readonly string[] RelNs = ["http://schemas.openxmlformats.org/officeDocument/2006/relationships", "http://purl.oclc.org/ooxml/officeDocument/relationships"];

    /// <summary>The relationships of a part (Id, type, target part path), targets resolved from the part's folder; a target that
    /// leaves the zip is refused, external links are left out. Null when the part has no relationships.</summary>
    static List<(string Id, string Type, string Target)>? Rels(ZipArchive zip, string part)
    {
        var slash = part.LastIndexOf('/');
        var dir = slash < 0 ? "" : part[..(slash + 1)];
        if (Doc(zip, dir + "_rels/" + part[(slash + 1)..] + ".rels") is not { } doc) return null;
        var list = new List<(string, string, string)>();
        foreach (var rel in doc.DocumentElement?.ChildNodes.OfType<XmlElement>().Where(e => e.LocalName == "Relationship") ?? [])
        {
            if (rel.GetAttribute("TargetMode") == "External") continue;
            var target = Uri.UnescapeDataString(rel.GetAttribute("Target")).Replace('\\', '/');
            var path = new List<string>();
            foreach (var seg in (target.StartsWith('/') ? target : dir + target).Split('/'))
                if (seg == "..") { if (path.Count == 0) throw Bad(); path.RemoveAt(path.Count - 1); }
                else if (seg is not ("" or ".")) path.Add(seg);
            list.Add((rel.GetAttribute("Id"), rel.GetAttribute("Type"), string.Join('/', path)));
        }
        return list;
    }

    /// <summary>The workbook part, the sheet to read, the shared strings and styles parts, and whether the workbook counts days from 1904.
    /// The sheet read is the first worksheet in tab order that is not hidden (a hidden first sheet often holds lookup lists);
    /// chart sheets have no cells and are passed over.</summary>
    static (string Sheet, string? Shared, string? Styles, bool Date1904) Parts(ZipArchive zip)
    {
        var book = Rels(zip, "")?.FirstOrDefault(r => r.Type.EndsWith("/officeDocument")).Target is { Length: > 0 } t ? t : "xl/workbook.xml";
        var wb = Doc(zip, book)?.DocumentElement ?? throw Bad();
        if (!Mains.Contains(wb.NamespaceURI)) throw Bad();
        XmlElement? Child(XmlElement e, string name) => e.ChildNodes.OfType<XmlElement>().FirstOrDefault(c => c.LocalName == name && c.NamespaceURI == wb.NamespaceURI);
        var date1904 = (Child(wb, "workbookPr")?.GetAttribute("date1904") ?? "") is "1" or "true";
        var rels = Rels(zip, book) ?? throw Bad();
        var sheets = (Child(wb, "sheets")?.ChildNodes.OfType<XmlElement>().Where(e => e.LocalName == "sheet") ?? []).Select(s =>
        {
            var rid = RelNs.Select(ns => s.GetAttribute("id", ns)).FirstOrDefault(v => v != "");
            var rel = rels.FirstOrDefault(r => r.Id == rid && r.Type.EndsWith("/worksheet"));
            return (Path: rel.Target, Hidden: s.GetAttribute("state") is "hidden" or "veryHidden");
        }).Where(s => !string.IsNullOrEmpty(s.Path)).ToList();
        if (sheets.Count == 0) throw Bad();
        var sheet = sheets.FirstOrDefault(s => !s.Hidden).Path ?? sheets[0].Path;
        string? Part(string type) => rels.FirstOrDefault(r => r.Type.EndsWith(type)).Target;
        return (sheet, Part("/sharedStrings"), Part("/styles"), date1904);
    }

    static List<string> Shared(ZipArchive zip, string part)
    {
        var list = new List<string>();
        using var s = Open(zip, part);
        if (s is null) return list;
        using var r = XmlReader.Create(s, Safe);
        while (r.Read())
            if (r.NodeType == XmlNodeType.Element && r.LocalName == "si") list.Add(Cut(InnerText(r)));
        return list;
    }

    /// <summary>The text of an si / is element (runs: only what is inside its t elements, rich-text runs too, without the phonetic
    /// (rPh) ones; the line breaks and indents of a pretty-printed file between them are not text), or of a v element (all of it).</summary>
    static string InnerText(XmlReader r, bool runs = true)
    {
        if (r.IsEmptyElement) return "";
        var sb = new StringBuilder(); int depth = r.Depth, skip = -1, inT = runs ? -1 : depth; var chunk = new char[4096];
        while (r.Read() && r.Depth > depth)
        {
            if (r.NodeType == XmlNodeType.Element && r.LocalName == "rPh" && !r.IsEmptyElement) skip = r.Depth;
            else if (r.NodeType == XmlNodeType.EndElement && r.Depth == skip) skip = -1;
            else if (runs && r.NodeType == XmlNodeType.Element && r.LocalName == "t" && !r.IsEmptyElement) inT = r.Depth;
            else if (runs && r.NodeType == XmlNodeType.EndElement && r.Depth == inT) inT = -1;
            else if (skip < 0 && inT >= 0 && r.NodeType is XmlNodeType.Text or XmlNodeType.SignificantWhitespace or XmlNodeType.Whitespace or XmlNodeType.CDATA)
            {
                // in chunks: one huge text node never becomes one string; past MaxText the rest is read and dropped
                for (int n; (n = r.ReadValueChunk(chunk, 0, chunk.Length)) > 0;)
                    if (sb.Length <= MaxText) sb.Append(chunk, 0, Math.Min(n, MaxText + 1 - sb.Length));
            }
        }
        return sb.ToString();
    }

    // built-in number formats: dates, dates with a time (or a time alone), percents (CJK ids included)
    static readonly HashSet<int> BuiltInDates = [14, 15, 16, 17, 27, 28, 29, 30, 31, 36, 50, 51, 52, 53, 54, 57, 58];
    static readonly HashSet<int> BuiltInTimes = [18, 19, 20, 21, 22, 32, 33, 34, 35, 45, 46, 47, 55, 56];
    static readonly HashSet<int> BuiltInPercents = [9, 10];

    /// <summary>How each cell style (cellXfs index) shows a number: 'd' date, 't' date with time (or time), '%' percent; others are left out.
    /// Blank: the sections of each cell style whose format shows nothing for some values (";;;"). Read as a stream (no document tree), at most MaxStyles unpacked.</summary>
    static (Dictionary<int, char> Kinds, Dictionary<int, string[]> Blank) Styles(ZipArchive zip, string part)
    {
        var kinds = new Dictionary<int, char>(); var blank = new Dictionary<int, string[]>();
        using var s = Open(zip, part, MaxStyles);
        if (s is null) return (kinds, blank);
        var custom = new Dictionary<int, char>(); var defined = new HashSet<int>(); var blankFmt = new Dictionary<int, string[]>();
        using var r = XmlReader.Create(s, Safe);
        int xfs = -1, i = 0; // xfs: depth of cellXfs while inside it
        while (r.Read())
        {
            if (r.NodeType == XmlNodeType.EndElement && r.LocalName == "cellXfs") xfs = -1;
            if (r.NodeType != XmlNodeType.Element) continue;
            if (r.LocalName == "numFmt" && int.TryParse(r.GetAttribute("numFmtId"), out var fid))
            {
                defined.Add(fid);
                var code = r.GetAttribute("formatCode") ?? "";
                if (Kind(code) is { } k) custom[fid] = k;
                if (Sections(code) is { } sec) blankFmt[fid] = sec;
            }
            else if (r.LocalName == "cellXfs" && !r.IsEmptyElement) xfs = r.Depth;
            else if (r.LocalName == "xf" && xfs >= 0 && r.Depth == xfs + 1)
            {
                if (int.TryParse(r.GetAttribute("numFmtId"), out var id))
                {
                    // a format the file defines wins over the built-in one of that id (a writer may give 27, a CJK date elsewhere, any code)
                    char? kind = custom.TryGetValue(id, out var c) ? c : defined.Contains(id) ? null
                        : BuiltInDates.Contains(id) ? 'd' : BuiltInTimes.Contains(id) ? 't' : BuiltInPercents.Contains(id) ? '%' : null;
                    if (kind is { } kk) kinds[i] = kk;
                    if (blankFmt.TryGetValue(id, out var sec)) blank[i] = sec;
                }
                i++;
            }
        }
        return (kinds, blank);
    }

    /// <summary>The sections (positive;negative;zero;text) of a format code when one of them shows nothing, else null.
    /// Empty quotes, padding (_x), a fill of spaces (* ) and colours ([Red]) show nothing. A condition ([>100]) stays in its section, for ShowsNothing.</summary>
    static string[]? Sections(string code)
    {
        // quoted text and escapes show something (and their ; does not split); a currency [$€-407] shows its symbol, [h] is elapsed time
        var t = Regex.Replace(code, "\"\"|_.|\\*.|\\[(?![hHmMsS]+\\])[^\\]$]*\\]|\"[^\"]*\"|\\\\.",
            m => m.Value[0] == '[' ? (m.Value[1] is '<' or '>' or '=' ? m.Value : "") : m.Value is "\"\"" or "* " || m.Value[0] == '_' ? "" : "x");
        var sec = t.Split(';');
        return sec.Length > 1 && sec.Any(Nothing) ? sec : null;
    }

    /// <summary>Whether a section as Sections left it (its condition aside) shows nothing.</summary>
    static bool Nothing(string section) => string.IsNullOrWhiteSpace(Regex.Replace(section, @"\[[<>=][^\]]*\]", ""));

    /// <summary>Whether a format of these sections shows nothing for this cell value: text and booleans use the 4th section
    /// (none: shown as is), a date the 1st, a number the 1st or 2nd (negative). Errors show whatever the format. A zero is never
    /// counted: hiding zeros (0;-0;;@) is a common look, and a blank 0 hides no data worth refusing a file for. With conditions
    /// ([<0], [>=100]) a number or date takes the first section whose condition holds, else the first without one.</summary>
    static bool ShowsNothing(string[] sec, string type, string? v)
    {
        if (type is "s" or "inlineStr" or "str" or "b") return sec.Length >= 4 && Nothing(sec[3]);
        if (type == "e") return false;
        double d;
        if (type == "d") d = DateTime.TryParse(v, CultureInfo.InvariantCulture, DateTimeStyles.None, out var day) ? day.ToOADate() : 1; // a date is its serial to Excel
        else if (!double.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out d) || d == 0) return false;
        var cond = sec.Take(3).Select(s => Regex.Match(s, @"\[(<=|>=|<>|<|>|=)\s*(-?[0-9.]+)\]")).ToArray();
        if (cond.Any(m => m.Success))
        {
            for (var k = 0; k < cond.Length; k++)
                if (cond[k].Success && double.TryParse(cond[k].Groups[2].Value, NumberStyles.Float, CultureInfo.InvariantCulture, out var x)
                    && cond[k].Groups[1].Value switch { "<" => d < x, ">" => d > x, "<=" => d <= x, ">=" => d >= x, "<>" => d != x, _ => d == x })
                    return Nothing(sec[k]);
            var other = Array.FindIndex(cond, m => !m.Success);
            return other >= 0 && Nothing(sec[other]);
        }
        return Nothing(sec[d < 0 ? 1 : 0]);
    }

    /// <summary>The kind of a custom format code: 'd' / 't' (with h or s) for a date, '%' for a percent, else null.</summary>
    static char? Kind(string code)
    {
        var t = Regex.Replace(code, "\"[^\"]*\"|\\[[^\\]]*\\]|\\\\.|_.|\\*.", "");
        if (IsDateCode(code)) return Regex.IsMatch(t, "[hsHS]") ? 't' : 'd';
        return t.Contains('%') ? '%' : null;
    }

    /// <summary>A format code with d, m, y, h or s outside quotes, brackets and escapes ("[$-409]d/m/yyyy" yes, "0.00" and "[Red]0" no).</summary>
    static bool IsDateCode(string code)
    {
        var t = Regex.Replace(code, "\"[^\"]*\"|\\[[^\\]]*\\]|\\\\.|_.|\\*.", "");
        return Regex.IsMatch(t, "[dmyhsDMYHS]") && !t.Contains("General", StringComparison.OrdinalIgnoreCase);
    }

    static int Column(string reference)
    {
        int col = 0;
        foreach (var ch in reference)
        {
            if (ch is >= 'A' and <= 'Z') col = col * 26 + (ch - 'A' + 1);
            else if (ch is >= 'a' and <= 'z') col = col * 26 + (ch - 'a' + 1);
            else break;
            if (col > 20_000) return int.MaxValue;
        }
        return col - 1;
    }

    static string Cut(string s) => s.Length <= MaxText ? s : char.IsHighSurrogate(s[MaxText - 1]) ? s[..(MaxText - 1)] : s[..MaxText];

    // below these a row (points) or a column (characters) shows no readable text: as good as hidden
    const double MinRowHeight = 3, MinColWidth = 1;

    static XlsxSheet Rows(Stream sheet, List<string> shared, Dictionary<int, char> styles, Dictionary<int, string[]> blank, bool date1904)
    {
        var rows = new List<XlsxRow>();
        using var r = XmlReader.Create(sheet, Safe);
        int rowNo = 0; long chars = 0;
        // what Excel did not show is never taken (a hidden row could schedule a post the user never saw): hidden rows refuse the file,
        // see the end; unseen columns are named to the caller, which refuses them only when it imports them
        var hiddenRows = new List<int>(); var colHidden = new bool?[MaxCols]; var used = new bool[MaxCols]; var unseen = new bool[MaxCols];
        bool narrowDefault = false;
        static bool Yes(string? v) => v is "1" or "true";
        static bool Below(string? size, double min, bool none) => double.TryParse(size, NumberStyles.Float, CultureInfo.InvariantCulture, out var d) ? d < min : none;
        while (r.Read())
        {
            if (r.NodeType != XmlNodeType.Element) continue;
            // <sheetFormatPr> and <cols> come before the rows: a column no col names has the default width; Excel hides the unused
            // columns to the right as one col up to 16384. zeroHeight hides only the rows not written: Excel 16 writes a row it hides
            // with hidden="1" and one it shows without a height, and shows that one under zeroHeight too
            if (r.LocalName == "sheetFormatPr")
                narrowDefault = Below(r.GetAttribute("defaultColWidth"), MinColWidth, false);
            if (r.LocalName == "col" && int.TryParse(r.GetAttribute("min"), out var min) && int.TryParse(r.GetAttribute("max"), out var max))
                for (var i = Math.Max(min, 1); i <= Math.Min(max, MaxCols); i++)
                    colHidden[i - 1] = Yes(r.GetAttribute("hidden")) || Below(r.GetAttribute("width"), MinColWidth, narrowDefault);
            if (r.LocalName != "row") continue;
            rowNo = int.TryParse(r.GetAttribute("r"), out var n) && n > rowNo ? n : rowNo + 1;
            if (rowNo > MaxRowNumber) throw Bad(); // also keeps rowNo + 1 from overflowing
            // hidden by hand, by a filter or a collapsed group (all three write hidden), or of (near) no height
            var hidden = Yes(r.GetAttribute("hidden")) || Below(r.GetAttribute("ht"), MinRowHeight, false);
            var cells = new string[MaxCols]; var nums = new bool[MaxCols]; var blanked = new bool[MaxCols]; var any = false;
            if (!r.IsEmptyElement)
            {
                int depth = r.Depth, next = 0;
                while (r.Read() && r.Depth > depth)
                {
                    if (r.NodeType != XmlNodeType.Element || r.LocalName != "c") continue;
                    var col = r.GetAttribute("r") is { } a ? Column(a) : next;
                    next = col == int.MaxValue ? col : col + 1;
                    var type = r.GetAttribute("t") ?? "n";
                    var style = int.TryParse(r.GetAttribute("s"), out var s) ? s : 0;
                    string? v = null, inline = null; var formula = false;
                    if (!r.IsEmptyElement)
                    {
                        int cd = r.Depth;
                        while (r.Read() && r.Depth > cd)
                        {
                            if (r.NodeType != XmlNodeType.Element) continue;
                            if (r.LocalName == "v") v = InnerText(r, false); // not ReadElementContentAsString: it would step onto the next cell
                            else if (r.LocalName == "is") inline = InnerText(r);
                            else if (r.LocalName == "f") formula = true; // its text is skipped: the cached value in v is what the user saw
                        }
                    }
                    if (col < 0 || col >= MaxCols) continue; // columns past the last one read are ignored
                    // a formula without a cached value (a file written by a program, never opened and saved in Excel) holds nothing
                    // the user saw: reading it as an empty cell would lose the value
                    if (formula && v is null && type != "inlineStr")
                    {
                        var at = Ref(col) + rowNo.ToString(CultureInfo.InvariantCulture);
                        throw new InvalidDataException($"Ô {at} có công thức chưa được tính: hãy mở file bằng Excel rồi lưu lại").With("EXCEL_FORMULA_NOT_COMPUTED", at);
                    }
                    var (text, isNum) = type switch
                    {
                        // an index past the shared strings is a broken file, not an empty cell
                        "s" => (v is null ? "" : int.TryParse(v, out var k) && k >= 0 && k < shared.Count ? shared[k] : throw Bad(), false),
                        "inlineStr" => (inline ?? "", false),
                        "str" => (v ?? "", false),
                        "b" => (v == "1" ? "TRUE" : v == "0" ? "FALSE" : "", false),
                        "e" => (v ?? "", false), // #N/A, #DIV/0!: what the cell shows
                        "d" => IsoDate(v, styles.GetValueOrDefault(style)), // Strict Open XML: a date as ISO text
                        _ => Number(v, styles.GetValueOrDefault(style), date1904),
                    };
                    cells[col] = Cut(text); nums[col] = isNum;
                    any |= text.Trim() != "";
                    blanked[col] = blank.TryGetValue(style, out var sec) && ShowsNothing(sec, type, v);
                    // one long shared string named by every cell would unpack to gigabytes in the answer
                    if ((chars += cells[col].Length) > MaxChars) throw new InvalidDataException("File giải nén ra quá lớn").With("EXCEL_FILE_TOO_LARGE_UNPACKED");
                }
            }
            if (!any) continue;
            if (hidden) { hiddenRows.Add(rowNo); continue; }
            if (rows.Count > MaxRows) throw new InvalidDataException($"File có quá nhiều dòng: tối đa {MaxRows} dòng mỗi lần").With("EXCEL_TOO_MANY_ROWS", MaxRows.ToString());
            if (rows.Count > 0) // a data row (the first row is the header)
                for (var i = 0; i < MaxCols; i++)
                    if (cells[i] is { } c && c.Trim() != "") { used[i] = true; unseen[i] |= blanked[i]; }
            var width = Array.FindLastIndex(cells, c => c is not null) + 1;
            rows.Add(new XlsxRow(rowNo, [.. cells.Take(width).Select(c => c ?? "")], nums[..width]));
        }
        // refused, not skipped: after a filter the user would lose rows without seeing it, and a notice under the result is easy to miss
        if (hiddenRows.Count > 0)
        {
            string count = hiddenRows.Count.ToString(CultureInfo.InvariantCulture), named = hiddenRows.Count <= 10 ? string.Join(", ", hiddenRows) : string.Join(", ", hiddenRows.Take(9)) + ", …, " + hiddenRows[^1];
            throw new InvalidDataException($"File có {count} dòng đang ẩn mà có dữ liệu (dòng {named}): hãy hiện lại các dòng đó (bỏ bộ lọc nếu đang lọc) hoặc xoá chúng, rồi lưu lại").With("EXCEL_HIDDEN_ROWS", count, named);
        }
        return new XlsxSheet(rows, [.. Enumerable.Range(0, MaxCols).Where(i => used[i] && (colHidden[i] ?? narrowDefault))], [.. Enumerable.Range(0, MaxCols).Where(i => unseen[i])]);
    }

    /// <summary>A t="d" cell (Strict Open XML writes dates so): its ISO text as Number writes a date, the time kept unless it is 00:00 of a format without one.</summary>
    static (string, bool) IsoDate(string? v, char kind)
    {
        if (!DateTime.TryParse(v, CultureInfo.InvariantCulture, DateTimeStyles.AssumeUniversal | DateTimeStyles.AdjustToUniversal, out var at)) return (v ?? "", false);
        return (kind != 't' && at.TimeOfDay == TimeSpan.Zero ? at.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture) : at.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture), false);
    }

    /// <summary>A number cell: as a decimal without exponent (15 digits, as Excel shows it), or a date-styled one as ISO text.</summary>
    static (string, bool) Number(string? v, char kind, bool date1904)
    {
        if (string.IsNullOrWhiteSpace(v) || !double.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out var d) || !double.IsFinite(d)) return (v ?? "", false);
        if (kind is 'd' or 't' && d is >= 0 and < 2_958_466) // up to 9999-12-31
        {
            // 1900 system: serial 1 = 1900-01-01 and Excel counts a 29 Feb 1900 that never was (serial 60)
            var origin = date1904 ? new DateTime(1904, 1, 1) : d < 60 ? new DateTime(1899, 12, 31) : new DateTime(1899, 12, 30);
            var at = origin.AddSeconds(Math.Round(d * 86400));
            // a format with a time keeps it, 00:00 too (a post time at midnight)
            return (kind == 'd' && at.TimeOfDay == TimeSpan.Zero ? at.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture) : at.ToString("yyyy-MM-dd HH:mm:ss", CultureInfo.InvariantCulture), false);
        }
        // up to 16 digits the text is taken exactly (the ledger's 12 + 4); longer is float noise as 0.30000000000000004, and
        // (decimal)double keeps 15 significant digits, as Excel shows it
        // a percent cell shows 10% and holds 0.1: it is read as the number shown
        var scale = kind == '%' ? 100m : 1m;
        if (v.Count(char.IsDigit) <= 16 && decimal.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out var exact)) return ((exact * scale).ToString(CultureInfo.InvariantCulture), true);
        try { return (((decimal)d * scale).ToString(CultureInfo.InvariantCulture), true); }
        catch (OverflowException) { return (v, false); }
    }

    // ---------------- writer ----------------

    /// <summary>One sheet: a bold header row, then the rows. A number (int, long, decimal, double) is written as a number, anything else as text.</summary>
    public static byte[] Write(string sheetName, IReadOnlyList<string> header, IEnumerable<IReadOnlyList<object?>> rows)
    {
        var mem = new MemoryStream();
        using (var zip = new ZipArchive(mem, ZipArchiveMode.Create, true))
        {
            void Put(string name, string xml) { using var w = new StreamWriter(zip.CreateEntry(name, CompressionLevel.Optimal).Open(), new UTF8Encoding(false)); w.Write(xml); }
            Put("[Content_Types].xml", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/><Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/><Override PartName="/xl/worksheets/sheet1.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/><Override PartName="/xl/styles.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml"/></Types>""");
            Put("_rels/.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="xl/workbook.xml"/></Relationships>""");
            Put("xl/_rels/workbook.xml.rels", """<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet1.xml"/><Relationship Id="rId2" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/styles" Target="styles.xml"/></Relationships>""");
            Put("xl/workbook.xml", $"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?><workbook xmlns="{Main}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="{System.Security.SecurityElement.Escape(sheetName)}" sheetId="1" r:id="rId1"/></sheets></workbook>""");
            Put("xl/styles.xml", $"""<?xml version="1.0" encoding="UTF-8" standalone="yes"?><styleSheet xmlns="{Main}"><fonts count="2"><font><sz val="11"/><name val="Calibri"/></font><font><b/><sz val="11"/><name val="Calibri"/></font></fonts><fills count="2"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="2"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="0" borderId="0" xfId="0" applyFont="1"/></cellXfs></styleSheet>""");
            using var w = XmlWriter.Create(zip.CreateEntry("xl/worksheets/sheet1.xml", CompressionLevel.Optimal).Open(), new XmlWriterSettings { Encoding = new UTF8Encoding(false), CloseOutput = true });
            w.WriteStartDocument(true);
            w.WriteStartElement("worksheet", Main);
            w.WriteStartElement("sheetData", Main);
            var n = 0;
            void Row(IReadOnlyList<object?> cells, bool bold)
            {
                n++;
                w.WriteStartElement("row", Main); w.WriteAttributeString("r", n.ToString(CultureInfo.InvariantCulture));
                for (var i = 0; i < cells.Count; i++)
                {
                    var c = cells[i];
                    if (c is null || c is string { Length: 0 }) continue;
                    w.WriteStartElement("c", Main);
                    w.WriteAttributeString("r", Ref(i) + n.ToString(CultureInfo.InvariantCulture));
                    if (bold) w.WriteAttributeString("s", "1");
                    if (c is int or long or decimal or double)
                    {
                        w.WriteElementString("v", Main, Convert.ToString(c, CultureInfo.InvariantCulture));
                    }
                    else
                    {
                        w.WriteAttributeString("t", "inlineStr");
                        w.WriteStartElement("is", Main); w.WriteStartElement("t", Main);
                        w.WriteAttributeString("xml", "space", null, "preserve");
                        w.WriteString(Clean(Convert.ToString(c, CultureInfo.InvariantCulture) ?? ""));
                        w.WriteEndElement(); w.WriteEndElement();
                    }
                    w.WriteEndElement();
                }
                w.WriteEndElement();
            }
            Row([.. header], true);
            foreach (var r in rows) Row(r, false);
            w.WriteEndElement(); w.WriteEndElement(); w.WriteEndDocument();
        }
        return mem.ToArray();
    }

    public static string Ref(int col) { var s = ""; for (col++; col > 0; col = (col - 1) / 26) s = (char)('A' + (col - 1) % 26) + s; return s; }

    /// <summary>Text without the characters XML 1.0 cannot hold, at most what one Excel cell holds.</summary>
    static string Clean(string s)
    {
        var sb = new StringBuilder(s.Length);
        for (var i = 0; i < s.Length; i++)
            if (XmlConvert.IsXmlChar(s[i])) sb.Append(s[i]);
            else if (i + 1 < s.Length && XmlConvert.IsXmlSurrogatePair(s[i + 1], s[i])) { sb.Append(s, i, 2); i++; } // an emoji, kept whole
        return Cut(sb.ToString());
    }
}
