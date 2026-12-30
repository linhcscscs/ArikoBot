using Microsoft.Extensions.Options;

/// <summary>Composable DI extension methods for ArikoBot.Web so Program.cs stays concise and testable.</summary>
public static class AppServiceCollectionExtensions
{
    public static IServiceCollection AddCoreServices(this IServiceCollection services)
    {
        services.AddOptions<VideoTranslatorOptions>()
            .BindConfiguration(VideoTranslatorOptions.SectionName)
            .ValidateOnStart();
        services.AddSingleton<IValidateOptions<VideoTranslatorOptions>, VideoTranslatorOptionsValidator>();

        services.AddDataProtection();
        services.AddSingleton<JobRunner>();
        services.AddSingleton<Downloader>();
        services.AddSingleton<SetupService>();
        services.AddHostedService(sp => sp.GetRequiredService<SetupService>());
        services.AddSingleton<Updater>();
        services.AddHostedService(sp => sp.GetRequiredService<Updater>());
        services.AddSingleton<PrefStore>();
        services.AddSingleton<Portal>();
        services.AddHostedService(sp => sp.GetRequiredService<Portal>());
        services.AddSingleton<BackupFiles>();
        services.AddSingleton<FontStore>();
        return services;
    }

    public static IServiceCollection AddJobsServices(this IServiceCollection services)
    {
        services.AddSingleton<JobMetadataService>();
        services.AddSingleton<ShortsService>();
        services.AddSingleton<ScreenTranslator>();
        services.AddSingleton<VoiceTranslator>();
        services.AddSingleton<VoiceEngine>();
        services.AddHostedService(sp => sp.GetRequiredService<VoiceEngine>());
        return services;
    }

    public static IServiceCollection AddAutomationServices(this IServiceCollection services)
    {
        services.AddSingleton<Crawler>();
        services.AddSingleton<Agent>();
        services.AddSingleton<Watcher>();
        services.AddHostedService(sp => sp.GetRequiredService<Watcher>());
        services.AddSingleton<Channels>();
        services.AddHostedService(sp => sp.GetRequiredService<Channels>());
        return services;
    }
}
