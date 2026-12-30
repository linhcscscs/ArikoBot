/// <summary>
/// The social feature: the store, the account sessions, the platform APIs, the scheduler that posts due items,
/// the statistics, the OAuth sign-in and the Post page's rules. One instance of each for the whole app.
/// </summary>
public static class SocialServiceCollectionExtensions
{
    public static IServiceCollection AddSocialServices(this IServiceCollection services)
    {
        services.AddSingleton<SocialStore>();
        services.AddSingleton<SocialSessions>();
        services.AddHostedService(sp => sp.GetRequiredService<SocialSessions>());
        services.AddSingleton<SocialApi>();
        services.AddSingleton<SocialScheduler>();
        services.AddHostedService(sp => sp.GetRequiredService<SocialScheduler>());
        services.AddSingleton<SocialStats>();
        services.AddHostedService(sp => sp.GetRequiredService<SocialStats>());
        services.AddSingleton<SocialOAuthService>();
        services.AddSingleton<PostSchedulingService>();
        return services;
    }
}
