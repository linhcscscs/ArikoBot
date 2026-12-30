using System.ComponentModel.DataAnnotations;

public sealed class BotsOptions
{
    public const string SectionName = "VideoTranslator:Bots";

    [Range(0.1, 2_592_000)]
    public double OffsetKeptSeconds { get; set; } = 3600;
}

/// <summary>
/// The bots feature: Telegram and Discord bots that chat with the agent, plus the per-bot command log.
/// One instance of Bots for the whole app.
/// </summary>
public static class BotsServiceCollectionExtensions
{
    public static IServiceCollection AddBotsServices(this IServiceCollection services)
    {
        services.AddOptions<BotsOptions>()
            .BindConfiguration(BotsOptions.SectionName)
            .ValidateDataAnnotations()
            .ValidateOnStart();

        services.AddSingleton<Bots>();
        services.AddHostedService(sp => sp.GetRequiredService<Bots>());
        return services;
    }
}
