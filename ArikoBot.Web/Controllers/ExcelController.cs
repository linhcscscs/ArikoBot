using Microsoft.AspNetCore.Mvc;

/// <summary>
/// Excel (.xlsx) export, template, import and in-app sheet of the lists the user fills in bulk: ledger, products, posts, channels.
/// Every row goes through ExcelService (the same checks as a row entered on the page); this controller only carries the rows over HTTP:
/// the routes, the size limits, the uploaded file's bytes and the answers' shape.
/// </summary>
[ApiController, Route("api/excel"), LocalOnly]
public sealed class ExcelController(ExcelService excel) : ControllerBase
{
    const long MaxJson = 30_000_000;

    static IActionResult Unknown() => I18n.NotFound("EXCEL_LIST_UNKNOWN", "Không có danh sách này để nhập/xuất Excel");

    /// <summary>The bytes of an uploaded .xlsx, or the refusal of the file; when No is null, Bytes is not.</summary>
    static async Task<(byte[]? Bytes, IActionResult? No)> Upload(IFormFile? file)
    {
        if (file is null || file.Length == 0) return (null, I18n.Bad("EXCEL_FILE_INVALID", "File không phải bảng tính Excel .xlsx đọc được"));
        if (file.Length > Xlsx.MaxFile) return (null, I18n.Bad("EXCEL_FILE_TOO_LARGE", "File quá lớn: tối đa 10 MB"));
        using var buf = new MemoryStream((int)file.Length);
        await file.CopyToAsync(buf);
        return (buf.ToArray(), null);
    }

    /// <summary>The whole list as an .xlsx, headers in the language asked (?lang=vi|en|zh).</summary>
    [HttpGet("{list}")]
    public IActionResult Export(string list, string? lang) => !ExcelService.Knows(list) ? Unknown() : excel.Export(list, lang);

    /// <summary>The same data as the in-app sheet: { columns: [{ key, title, required, readOnly }], rows: [[text…]] }.</summary>
    [HttpGet("{list}/rows")]
    public IActionResult Rows(string list, string? lang) => !ExcelService.Knows(list) ? Unknown() : excel.Rows(list, lang);

    /// <summary>The header row and two obviously fake rows; they are refused on import until their sample cells are changed.</summary>
    [HttpGet("{list}/template")]
    public IActionResult Template(string list, string? lang) => !ExcelService.Knows(list) ? Unknown() : excel.Template(list, lang);

    /// <summary>Adds the rows of an uploaded .xlsx (form field "file"). Answers { added, skipped, refused: [{ row, code, text, args }] }, row = Excel row.</summary>
    [HttpPost("{list}"), RequestSizeLimit(Xlsx.MaxFile + 100_000)]
    public async Task<IActionResult> Import(string list, [FromForm] IFormFile? file, string? lang)
    {
        if (!ExcelService.Knows(list)) return Unknown();
        var (bytes, no) = await Upload(file);
        return no ?? excel.Import(list, bytes!, lang); // Upload: no refusal means the bytes are there
    }

    /// <summary>Opens an uploaded .xlsx as the in-app sheet without writing anything: { columns, rows, problems } (row = 1-based row of rows).
    /// Columns the list does not know are dropped, missing ones stay empty; problems are those an import would meet now.</summary>
    [HttpPost("{list}/read"), RequestSizeLimit(Xlsx.MaxFile + 100_000)]
    public async Task<IActionResult> Read(string list, [FromForm] IFormFile? file, string? lang)
    {
        if (!ExcelService.Knows(list)) return Unknown();
        var (bytes, no) = await Upload(file);
        return no ?? excel.Read(list, bytes!, lang);
    }

    /// <summary>Imports the rows of the in-app sheet through the same path as a file: { added, skipped, refused } (row = row of the sheet).
    /// ?check=1: a dry run that writes nothing and answers { added, skipped, problems }: what an import would do now.</summary>
    [HttpPost("{list}/rows"), RequestSizeLimit(MaxJson)]
    public IActionResult ImportRows(string list, RowsRequest r, int check = 0) =>
        !ExcelService.Knows(list) ? Unknown() : excel.ImportRows(list, r, check != 0);

    /// <summary>An .xlsx of the rows of the in-app sheet (number columns written as numbers), headers in ?lang=.</summary>
    [HttpPost("{list}/file"), RequestSizeLimit(MaxJson)]
    public IActionResult SaveFile(string list, RowsRequest r, string? lang) => !ExcelService.Knows(list) ? Unknown() : excel.SaveFile(list, r, lang);
}
