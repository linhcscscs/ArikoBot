using System.ComponentModel.DataAnnotations;
using Microsoft.Extensions.Options;

public sealed class FlowsOptions
{
    public const string SectionName = "VideoTranslator:Flows";

    [Range(0.05, 86400)]
    public double PollSeconds { get; set; } = 5;
}

/// <summary>
/// The flows (workflow) feature: the engine that runs workflows and the webhook / run controller.
/// One instance of each for the whole app.
/// </summary>
public static class FlowsServiceCollectionExtensions
{
    public static IServiceCollection AddFlowsServices(this IServiceCollection services)
    {
        services.AddOptions<FlowsOptions>()
            .BindConfiguration(FlowsOptions.SectionName)
            .ValidateDataAnnotations()
            .ValidateOnStart();

        services.AddSingleton<FlowEngine>();
        services.AddHostedService(sp => sp.GetRequiredService<FlowEngine>());
        return services;
    }
}
