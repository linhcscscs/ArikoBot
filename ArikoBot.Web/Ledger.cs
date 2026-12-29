using System.Globalization;
using System.Text.Json;
using System.Text.RegularExpressions;

/// <summary>
/// One line of the income/expense book. Kind: "in" (thu) or "out" (chi). Amount is a plain decimal string ("1234567.5", at most 4 decimals):
/// it is never a float, and totals are summed by the page with integers. Currency is a 3-letter code, nothing is converted.
/// </summary>
public record LedgerEntry(string Id, string Date, string Kind, string Amount, string Currency, string Channel, string Category, string Note,
    [property: System.Text.Json.Serialization.JsonIgnore(Condition = System.Text.Json.Serialization.JsonIgnoreCondition.WhenWritingNull)] string? Seen = null); // Seen: see Stamp; never stored

/// <summary>The income/expense book, in the document store of the data folder (store.db). Part of Settings > Backup ("ledger"): a restore adds the entries it does not have yet (BackupController.RestoreLedger).</summary>
public class Ledger(JobRunner runner)
{
    public const int MaxImport = 5000, MaxEntries = 100_000;
    internal static readonly object Gate = new();
    Docs Store => new(Path.Combine(runner.DataDir, "store.db"));

    static string Cut(string? s, int max) => (s ?? "").Trim() is var t && t.Length > max ? t[..max] : t;

    /// <summary>The entry as it will be stored, or ArgumentException with a language code.</summary>
    public static LedgerEntry Clean(LedgerEntry e)
    {
        if (!DateTime.TryParseExact(e.Date?.Trim(), "yyyy-MM-dd", CultureInfo.InvariantCulture, DateTimeStyles.None, out var day))
            throw new ArgumentException("Ngày không hợp lệ, cần dạng năm-tháng-ngày.").With("LEDGER_BAD_DATE");
        var kind = (e.Kind ?? "").Trim().ToLowerInvariant();
        if (kind is not ("in" or "out")) throw new ArgumentException("Loại khoản phải là thu hoặc chi.").With("LEDGER_BAD_KIND");
        var amount = (e.Amount ?? "").Trim();
        if (!Regex.IsMatch(amount, @"^[0-9]{1,12}(\.[0-9]{1,4})?$") || decimal.Parse(amount, CultureInfo.InvariantCulture) <= 0)
            throw new ArgumentException("Số tiền không hợp lệ: lớn hơn 0, tối đa 4 số lẻ.").With("LEDGER_BAD_AMOUNT");
        var currency = (e.Currency ?? "").Trim().ToUpperInvariant();
        if (!Regex.IsMatch(currency, "^[A-Z]{3}$")) throw new ArgumentException("Đơn vị tiền phải gồm đúng 3 chữ cái.").With("LEDGER_BAD_CURRENCY");
        return new(e.Id ?? "", day.ToString("yyyy-MM-dd", CultureInfo.InvariantCulture), kind, decimal.Parse(amount, CultureInfo.InvariantCulture).ToString("0.####", CultureInfo.InvariantCulture),
            currency, Cut(e.Channel, 80), Cut(e.Category, 80), Cut(e.Note, 500));
    }

    public List<LedgerEntry> All() { lock (Gate) return [.. Store.List<LedgerEntry>("ledger").OrderBy(x => x.Date, StringComparer.Ordinal)]; }
    /// <summary>As All, each with its Seen stamp: for the page, which sends it back with an edit (an import compares entries without it).</summary>
    public List<LedgerEntry> AllStamped() => [.. All().Select(Stamped)];
    static LedgerEntry Stamped(LedgerEntry e) => e with { Seen = Stamp.Of(e with { Seen = null }) };

    /// <summary>Adds the entry, or changes the one with this id. With Seen, InvalidOperationException when the stored entry changed
    /// since it was read (Stamp): an edit form left open in another window never saves its older copy over the newer one.</summary>
    public LedgerEntry Save(LedgerEntry e)
    {
        var c = Clean(e);
        lock (Gate)
        {
            var store = Store;
            if (c.Id == "") { c = c with { Id = Guid.NewGuid().ToString("N")[..12] }; if (store.List<LedgerEntry>("ledger").Count >= MaxEntries) throw new ArgumentException("Sổ đã đầy.").With("LEDGER_FULL"); }
            else Stamp.Check(e.Seen, store.Get<LedgerEntry>("ledger", c.Id) ?? throw new KeyNotFoundException("Không thấy khoản này.").With("LEDGER_ENTRY_NOT_FOUND"));
            store.Put("ledger", c.Id, c);
            return Stamped(c);
        }
    }

    public void Delete(string id) { lock (Gate) Store.Delete("ledger", id); }

    /// <summary>
    /// All or nothing: one bad line refuses the whole file, and the rows are written in one transaction. A row equal in every
    /// field to an entry already in the book, or to an earlier row of the file, is left out (importing a file twice adds nothing).
    /// The new ones get new ids. Returns how many were added; the rest were skipped.
    /// </summary>
    public int Import(List<LedgerEntry> list)
    {
        if (list.Count > MaxImport) throw new ArgumentException("Mỗi lần nhập tối đa 5000 dòng.").With("LEDGER_TOO_MANY_ROWS");
        if (list.Contains(null!)) throw new ArgumentException("File không đúng định dạng").With("WRONG_FILE_FORMAT"); // an empty item in the JSON
        var clean = list.Select(x => Clean(x with { Id = "" })).ToList();
        lock (Gate)
        {
            var store = Store;
            var have = store.List<LedgerEntry>("ledger");
            var seen = have.Select(x => x with { Id = "" }).ToHashSet(); // record equality: every field but the id
            var add = clean.Where(seen.Add).Select(c => c with { Id = Guid.NewGuid().ToString("N")[..12] }).ToList();
            if (have.Count + add.Count > MaxEntries) throw new ArgumentException("Sổ đã đầy.").With("LEDGER_FULL");
            store.PutMany("ledger", add.Select(n => (n.Id, n)));
            return add.Count;
        }
    }
}

/// <summary>The definition of the link-in-bio page (one JSON text) and the saving of its finished html into the export folder.</summary>
public record BioDoc(string Json);

public class BioStore(JobRunner runner)
{
    public const int MaxJson = 3_000_000, MaxHtml = 4_000_000;
    static readonly object Gate = new();
    Docs Store => new(Path.Combine(runner.DataDir, "store.db"));

    public string? Get() { lock (Gate) return Store.Get<BioDoc>("bio", "main")?.Json; }

    public void Put(JsonElement def)
    {
        var text = def.GetRawText();
        if (def.ValueKind != JsonValueKind.Object || text.Length > MaxJson) throw new ArgumentException("Dữ liệu trang link quá lớn hoặc không đúng.").With("BIO_BAD_DATA");
        lock (Gate) Store.Put("bio", "main", new BioDoc(text));
    }

    /// <summary>Writes exports/bio/index.html, under the export folder only; returns the path.</summary>
    public string SaveHtml(string? html)
    {
        if (string.IsNullOrEmpty(html) || html.Length > MaxHtml) throw new ArgumentException("Trang quá lớn hoặc trống.").With("BIO_BAD_HTML");
        var dir = Path.Combine(Path.GetFullPath(runner.ExportRoot), "bio");
        Directory.CreateDirectory(dir);
        var path = Path.Combine(dir, "index.html");
        SafeFile.Write(path, html); // UTF-8 without BOM, through a temp file: a crash never leaves half a page
        return path;
    }
}
