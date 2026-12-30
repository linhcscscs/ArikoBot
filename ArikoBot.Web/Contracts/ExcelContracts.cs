/// <summary>A refused row (or, Soft, a note: the row is already in the app and will be skipped): its row number and the reason.</summary>
public record SheetProblem(int Row, string? Code, string Text, string[]? Args, bool Soft = false);

/// <summary>The in-app sheet: rows of text cells in the order of the list's columns (as GET rows gives them).</summary>
public record RowsRequest(List<List<string?>>? Rows);
