/// <summary>
/// The Excel feature: the import/export path and the two books it writes. Ledger and Products hold no state of their
/// own (their locks are static, the data is in store.db); the other pages still construct them directly, the import
/// path shares these instances.
/// </summary>
public static class ExcelServiceCollectionExtensions
{
    public static IServiceCollection AddExcelServices(this IServiceCollection services)
    {
        services.AddSingleton<Ledger>();
        services.AddSingleton<Products>();
        services.AddSingleton<ExcelService>();
        return services;
    }
}
