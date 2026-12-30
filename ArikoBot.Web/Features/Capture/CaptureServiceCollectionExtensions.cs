using Microsoft.Extensions.Options;

/// <summary>
/// Registers the local screen/window capture feature (Features/Capture).
/// </summary>
public static class CaptureServiceCollectionExtensions
{
    public static IServiceCollection AddCaptureServices(this IServiceCollection services)
    {
        services.AddOptions<CaptureOptions>()
            .BindConfiguration(CaptureOptions.SectionName)
            .ValidateDataAnnotations()
            .ValidateOnStart();

        services.AddSingleton<CaptureService>();
        services.AddHostedService(sp => sp.GetRequiredService<CaptureService>());
        return services;
    }
}
