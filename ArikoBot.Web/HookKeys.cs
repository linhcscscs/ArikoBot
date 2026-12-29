using System.Text.Json;
using System.Text.Json.Nodes;

/*
 * Webhook calls sent twice (a caller that retries after a lost answer) must not start two runs, and so two posts. The caller may name its call:
 * header Idempotency-Key or ?idempotency-key= (not ?key=: callers already send that as data), at most 200 characters. The same key for the same workflow within 24 hours answers with the first run's id
 * and starts nothing. No key: every call starts a run, as before. The keys are kept OUTSIDE the data folder (LocalState, beside
 * started-posts.json): a data folder that went back to an older copy must not forget them. The newest 1000 per workflow are kept.
 */
public partial class FlowEngine
{
    public const int HookKeyMax = 200, HookKeysKept = 1000;
    static readonly TimeSpan HookKeyLife = TimeSpan.FromHours(24);
    public record HookKey(string Key, string Run, DateTimeOffset At);
    readonly Lock hookGate = new();
    Dictionary<string, List<HookKey>>? hookKeys; // read once: only this process writes the file
    string HookKeysFile => LocalState.File(cfg, runner.DataDir, "hook-keys.json");

    Dictionary<string, List<HookKey>> HookKeys()
    {
        if (hookKeys is not null) return hookKeys;
        try { hookKeys = File.Exists(HookKeysFile) ? JsonSerializer.Deserialize<Dictionary<string, List<HookKey>>>(File.ReadAllText(HookKeysFile), Web) : null; }
        catch (Exception e) when (e is IOException or JsonException or UnauthorizedAccessException) { }
        return hookKeys ??= [];
    }

    /// <summary>A webhook call. Earlier: the id of the run an earlier call with the same key started (nothing started now). Both null: the queue is full.</summary>
    public (FlowRun? Run, string? Earlier) StartHook(Flow flow, string node, JsonObject item, string? key)
    {
        if (string.IsNullOrEmpty(key)) return (Start(flow, node, [item], "webhook"), null);
        lock (hookGate) // the look and the start together: two calls with the same key at once start one run
        {
            var now = DateTimeOffset.Now;
            var keys = HookKeys();
            var list = keys.TryGetValue(flow.Id, out var had) ? had : keys[flow.Id] = [];
            list.RemoveAll(k => k is null || k.Key is null || k.Run is null || now - k.At >= HookKeyLife);
            if (list.Find(k => k.Key == key) is { } seen) return (null, seen.Run);
            var run = Start(flow, node, [item], "webhook");
            if (run is null) return (null, null);
            list.Insert(0, new(key, run.Id, now));
            if (list.Count > HookKeysKept) list.RemoveRange(HookKeysKept, list.Count - HookKeysKept);
            try { Directory.CreateDirectory(Path.GetDirectoryName(HookKeysFile)!); SafeFile.Write(HookKeysFile, JsonSerializer.Serialize(keys, Web)); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { } // the run started: the key is still known until the app closes
            return (run, null);
        }
    }
}
