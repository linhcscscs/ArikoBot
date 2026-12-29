/// <summary>"About N minutes on this machine": from this machine's own finished jobs, never a guess.</summary>
public record PastJob(string? Status, Dictionary<string, double>? Steps, double? InputMinutes, string? Model, bool? Dub, string? Tts, bool? Ocr);

public static class Estimate
{
    public const int MinJobs = 2;

    /// <summary>Sum over steps of median(seconds per input minute) x minutes, from finished jobs run with the same model, dubbing, voice engine and OCR setting. Null with fewer than <see cref="MinJobs"/> such jobs.</summary>
    public static double? Seconds(IEnumerable<PastJob> past, string model, bool dub, string tts, bool ocr, double minutes)
    {
        if (minutes <= 0) return null;
        var same = past.Where(p => p.Status == "done" && p.Steps is { Count: > 0 } && p.InputMinutes is > 0
            && p.Model == model && (p.Dub ?? false) == dub && (p.Ocr ?? false) == ocr && (!dub || p.Tts == tts)).ToList();
        if (same.Count < MinJobs) return null;
        double total = 0;
        foreach (var step in same.SelectMany(p => p.Steps!.Keys).Distinct())
            total += Median(same.Where(p => p.Steps!.ContainsKey(step)).Select(p => p.Steps![step] / p.InputMinutes!.Value)) * minutes;
        return Math.Round(total, 1);
    }

    static double Median(IEnumerable<double> v)
    {
        var s = v.Order().ToList();
        return s.Count % 2 == 1 ? s[s.Count / 2] : (s[s.Count / 2 - 1] + s[s.Count / 2]) / 2;
    }

    /// <summary>Reads data/*/job.json, read-only; a folder that cannot be read or parsed is skipped.</summary>
    public static List<PastJob> Load(string dataDir)
    {
        var list = new List<PastJob>();
        if (!Directory.Exists(dataDir)) return list;
        var opt = new System.Text.Json.JsonSerializerOptions { PropertyNameCaseInsensitive = true };
        foreach (var dir in Directory.GetDirectories(dataDir))
            try { if (System.Text.Json.JsonSerializer.Deserialize<PastJob>(File.ReadAllText(Path.Combine(dir, "job.json")), opt) is { } p) list.Add(p); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException or System.Text.Json.JsonException) { }
        return list;
    }
}
