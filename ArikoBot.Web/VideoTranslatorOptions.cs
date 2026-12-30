using Microsoft.Extensions.Options;

/// <summary>Strongly-typed configuration bound from the "VideoTranslator" section (settings.user.json / appsettings / CLI args).</summary>
public sealed class VideoTranslatorOptions
{
    public const string SectionName = "VideoTranslator";

    public string? Root { get; set; }
    public string? DataDir { get; set; }
    public string? ImportRoot { get; set; }
    public string? ExportRoot { get; set; }
    public string? LocalStateDir { get; set; }
    public string? Python { get; set; }
    public string? Language { get; set; }
    public string? ComposeBrowser { get; set; }
    public string? SettingsFile { get; set; }
    public bool AutoExport { get; set; }
    public int MaxJobs { get; set; } = 1;
}

/// <summary>Startup validator for <see cref="VideoTranslatorOptions"/> so misconfigured settings fail fast at boot.</summary>
public sealed class VideoTranslatorOptionsValidator : IValidateOptions<VideoTranslatorOptions>
{
    public ValidateOptionsResult Validate(string? name, VideoTranslatorOptions options)
    {
        var failures = new List<string>();
        if (options.MaxJobs < 0)
            failures.Add("VideoTranslator:MaxJobs must be non-negative.");
        if (options.DataDir is { Length: > 0 } d && d.IndexOfAny(Path.GetInvalidPathChars()) >= 0)
            failures.Add("VideoTranslator:DataDir contains invalid path characters.");
        if (options.ExportRoot is { Length: > 0 } e && e.IndexOfAny(Path.GetInvalidPathChars()) >= 0)
            failures.Add("VideoTranslator:ExportRoot contains invalid path characters.");
        return failures.Count > 0 ? ValidateOptionsResult.Fail(failures) : ValidateOptionsResult.Success;
    }
}
