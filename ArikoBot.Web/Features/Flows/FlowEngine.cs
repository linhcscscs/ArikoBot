using System.Collections.Concurrent;
using System.Globalization;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Hosting.Server;
using Microsoft.Extensions.Options;

public partial class FlowEngine(JobRunner runner, SetupService setup, PrefStore prefs, Crawler crawler, Bots bots,
    SocialStore social, SocialApi api, SocialScheduler scheduler, VoiceEngine voices, Downloader downloader, IConfiguration cfg, IServer server,
    IOptions<FlowsOptions>? flowOptions = null) : BackgroundService
{
    static readonly JsonSerializerOptions Web = new(JsonSerializerDefaults.Web);
    // for people and for the model to read: accented text stays text
    static readonly JsonSerializerOptions Readable = new() { Encoder = System.Text.Encodings.Web.JavaScriptEncoder.UnsafeRelaxedJsonEscaping };
    const int MaxItems = 100, MaxJobs = 20, MaxPending = 20, Kept = 50;
    readonly Lock gate = new();
    readonly ConcurrentDictionary<string, SemaphoreSlim> turns = new(); // one run of a flow at a time
    List<FlowRun>? runs;
    CancellationToken stopping;

    string RunsFile => Path.Combine(runner.DataDir, "flow-runs.json");
    string StateFile => Path.Combine(runner.DataDir, "flow-state.json");

    /// <summary>strict: prefs.json that cannot be opened (another program holds it) throws IOException instead of reading as no workflows.</summary>
    public List<Flow> Flows(bool strict = false)
    {
        try
        {
            return (strict ? prefs.Read(strict: true).Values! : prefs.Values()).TryGetValue("vt-workflow", out var text) // read every few seconds: no key is decrypted for it
                ? JsonSerializer.Deserialize<FlowList>(text, Web)?.Flows?.Where(f => f is { Id.Length: > 0 })
                    // an empty node (a sync conflict, a hand edit) is left out: it must not stop the run, the webhook or the agent check of its flow
                    .Select(f => f! with { Name = f.Name ?? "", Nodes = f.Nodes?.Where(n => n is { Id: not null, Type: not null }).ToList() }).ToList() ?? [] : [];
        }
        catch (JsonException) { return []; }
    }

    /* ---------------- history ---------------- */

    /// <summary>
    /// A file another program holds (an antivirus, a sync tool) at the first read is not read as empty: IOException, and it is read again at the
    /// next call. Kept as empty, the next start of a run would write over it, and the Run button would not ask about a run cut after its post block.
    /// </summary>
    List<FlowRun> History()
    {
        if (runs is not null) return runs;
        List<FlowRun>? read = null;
        try
        {
            try { read = File.Exists(RunsFile) ? JsonSerializer.Deserialize<List<FlowRun>>(File.ReadAllText(RunsFile), Web) ?? throw new JsonException("null") : null; }
            catch (Exception e) when (e is JsonException or UnauthorizedAccessException) { read = Lost(); } // access denied: or no run could start, and none be listed
        }
        catch (IOException e) { throw new IOException("File đang được dùng, thử lại sau", e).With("FILE_USE_TRY_AGAIN_LATER"); }
        // an empty entry, a run without its steps or one listed twice (a sync conflict, a hand edit) must not stop every list of runs
        runs = [.. (read ?? []).OfType<FlowRun>().Where(r => r.Id is not null).DistinctBy(r => r.Id)];
        foreach (var r in runs) { r.Flow ??= ""; r.Name ??= ""; r.Trigger ??= ""; r.Status ??= "error"; r.Nodes ??= new(); }
        foreach (var r in runs.Where(r => r.Status is "queued" or "running")) { r.Status = "error"; r.SetError(I18n.Of("APP_CLOSED_DURING_RUN", "App tắt giữa lúc chạy.")); }
        return runs;
    }

    /// <summary>
    /// A history that is damaged (cut short, not JSON) is kept as flow-runs.json.bad, not written over by the next run, and the app goes on
    /// with a new one; so it does with one this account may not read (that one cannot be kept). Which run was cut after its post block is not known any more: each workflow with a post
    /// block gets one run that says so, on disk at once, and the Run button asks before it schedules the posts again (CutAfterPosting).
    /// </summary>
    List<FlowRun> Lost()
    {
        List<Flow> flows = [];
        var kept = RunsFile;
        try
        {
            flows = Flows(strict: true); // before the file is moved: with prefs.json held too (IOException) the next call starts here again
            var bad = Path.Exists(RunsFile + ".bad") ? $"{RunsFile}.{DateTime.Now:yyyyMMddHHmmssfff}.bad" : RunsFile + ".bad"; // an earlier copy stays
            File.Move(RunsFile, bad);
            kept = bad;
        }
        catch (UnauthorizedAccessException e) { Console.Error.WriteLine("workflow history: cannot move unreadable file: " + e.Message); } // a file this account may not read can be neither moved nor copied: the new history takes its place
        var name = Path.GetFileName(kept);
        Console.Error.WriteLine($"workflow history: {Path.GetFileName(RunsFile)} cannot be read, the old file is {name}");
        var lost = new List<FlowRun>();
        foreach (var f in flows)
        {
            var posts = (f.Nodes ?? []).Where(n => n.Type == "social").ToList();
            if (posts.Count == 0) continue;
            var r = new FlowRun { Id = Guid.NewGuid().ToString("N")[..12], Flow = f.Id, Name = f.Name, Started = DateTimeOffset.Now, Finished = DateTimeOffset.Now, Status = "error" };
            r.SetError(I18n.Of("RUN_HISTORY_UNREADABLE_CHECK_SCHEDULE_BEFORE_RUNNING", $"Không đọc được lịch sử chạy cũ (file {name}). Không còn biết lượt chạy trước đã xếp lịch đăng bài hay chưa: xem Lịch đăng trước khi chạy lại để tránh đăng trùng.", name));
            foreach (var n in posts) r.Nodes[n.Id] = new NodeRun { Posts = true }; // "running": cut at a moment when it may have posted (MayHavePosted)
            lost.Add(r);
        }
        // the next start finds no file any more, and would ask nothing
        if (lost.Count > 0) try { SafeFile.Write(RunsFile, JsonSerializer.Serialize(lost, Web)); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow history: " + e.Message); }
        return lost;
    }

    /// <summary>IOException while the history is held by another program: what starts runs by itself (a trigger, a channel check) waits for its next round.</summary>
    public void HistoryReady() { lock (gate) History(); }

    public List<FlowRun> Runs(string? flow) { lock (gate) return [.. History().Where(r => flow is null || r.Flow == flow)]; }

    /// <summary>The run's post block scheduled posts, or was cut (the app closed) at a moment when it may have: the whole flow run again would schedule them twice.</summary>
    public static bool MayHavePosted(Flow flow, FlowRun run) =>
        run.Nodes.Any(n => (n.Value.Posts || (flow.Nodes ?? []).Any(x => x.Id == n.Key && x.Type == "social")) && (n.Value.Status is "ok" or "running" || n.Value.Items > 0));

    /// <summary>
    /// The newest run of the flow that reached a block, when it did not end well (Stop, the app closing, or a block that failed: the post block itself
    /// after some of its posts, or one after it) and may have scheduled posts: the Run button then asks first ("sure"). The post block stores without
    /// the Post page's look for the same post (SocialController.Add), so nothing else stops the second copy.
    /// </summary>
    public FlowRun? CutAfterPosting(Flow flow) =>
        Runs(flow.Id).FirstOrDefault(r => !r.Nodes.IsEmpty) is { Status: "error" } last && MayHavePosted(flow, last) ? last : null;

    /// <summary>The run CutAfterPosting asks about, by what the run itself holds: it stays in the history however many newer runs of other flows there are.</summary>
    static bool AskedAbout(List<FlowRun> history, FlowRun r) => r.Status == "error" && r.Nodes.Values.Any(n => n.Posts && (n.Status is "ok" or "running" || n.Items > 0))
        && history.Find(x => x.Flow == r.Flow && !x.Nodes.IsEmpty) == r;

    public bool Stop(string runId)
    {
        lock (gate)
        {
            var r = History().FirstOrDefault(r => r.Id == runId && r.Status is "queued" or "running");
            r?.Cancel.Cancel();
            return r is not null;
        }
    }

    void SaveHistory()
    {
        lock (gate)
        {
            Directory.CreateDirectory(runner.DataDir);
            SafeFile.Write(RunsFile, JsonSerializer.Serialize(History(), Web));
        }
    }

    /* ---------------- running ---------------- */

    /// <summary>Queues a run. trigger null = started by hand: every trigger and every node without input starts.
    /// again: the user was asked about the posts of the run before (CutAfterPosting) and wants the run all the same: its post block does not look for the same post.</summary>
    public FlowRun? Start(Flow flow, string? triggerNode, List<JsonObject>? seed, string why, bool again = false)
    {
        var run = new FlowRun { Id = Guid.NewGuid().ToString("N")[..12], Flow = flow.Id, Name = flow.Name, Trigger = why, Started = DateTimeOffset.Now };
        lock (gate)
        {
            var history = History();
            if (history.Count(r => r.Flow == flow.Id && r.Status is "queued" or "running") >= MaxPending) return null;
            history.Insert(0, run);
            // oldest finished ones only: a run still waiting or running must stay visible and stoppable
            for (var i = history.Count - 1; i >= 0 && history.Count > Kept; i--) if (history[i].Status is not ("queued" or "running") && !AskedAbout(history, history[i])) history.RemoveAt(i);
        }
        // on disk while it waits: a trigger has already saved the file's key or the slot, and an app killed before the run ends would
        // start again knowing nothing of it. History() then says "app closed during the run", and the user can run it again.
        try { SaveHistory(); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow history: " + e.Message); }
        _ = Task.Run(async () =>
        {
            var turn = turns.GetOrAdd(flow.Id, _ => new SemaphoreSlim(1));
            using var linked = CancellationTokenSource.CreateLinkedTokenSource(run.Cancel.Token, stopping);
            var held = false;
            try
            {
                await turn.WaitAsync(linked.Token);
                held = true;
                run.Status = "running";
                await Execute(flow, run, triggerNode, seed, linked.Token, again);
                run.Status = run.Error is null ? "ok" : "error";
            }
            catch (OperationCanceledException) { run.Status = "error"; run.SetError(I18n.Of("STOPPED", "Đã dừng.")); }
            catch (Exception e) { run.Status = "error"; run.SetError(I18n.From(e)); }
            finally
            {
                if (held) turn.Release();
                run.Finished = DateTimeOffset.Now;
                try { SaveHistory(); } catch (IOException e) { Console.Error.WriteLine("workflow history: " + e.Message); }
            }
        });
        return run;
    }

    static readonly HashSet<string> Media = ["source_local", "source_link", "source_file", "translate", "subs", "burn", "ocr", "frame", "dub", "agent", "export", "voice", "analyze"];

    async Task Execute(Flow flow, FlowRun run, string? triggerNode, List<JsonObject>? seed, CancellationToken ct, bool again = false)
    {
        var nodes = (flow.Nodes ?? []).Take(60).DistinctBy(n => n.Id).ToDictionary(n => n.Id);
        var edges = (flow.Edges ?? []).Where(e => e is { Length: >= 2 } && e[0].ValueKind == JsonValueKind.String && e[1].ValueKind == JsonValueKind.String)
            .Select(e => (From: e[0].GetString()!, To: e[1].GetString()!, Port: e.Length > 2 && e[2].ValueKind == JsonValueKind.Number && e[2].TryGetInt32(out var p) && p == 1 ? 1 : 0))
            .Where(e => nodes.ContainsKey(e.From) && nodes.ContainsKey(e.To)).Distinct().ToList();

        // topological order; what is left over is on a loop
        var waiting = nodes.Keys.ToDictionary(id => id, id => edges.Count(e => e.To == id));
        var order = new List<string>();
        var ready = new Queue<string>(waiting.Where(w => w.Value == 0).Select(w => w.Key));
        while (ready.TryDequeue(out var id))
        {
            order.Add(id);
            foreach (var e in edges.Where(e => e.From == id)) if (--waiting[e.To] == 0) ready.Enqueue(e.To);
        }
        if (order.Count != nodes.Count) throw new Exception("Workflow có vòng lặp dây nối.").With("WORKFLOW_HAS_WIRING_LOOP");

        var wanted = nodes.Keys.ToHashSet();
        if (triggerNode is not null)
        {
            wanted = [triggerNode];
            foreach (var id in order) if (wanted.Contains(id)) foreach (var e in edges.Where(e => e.From == id)) wanted.Add(e.To);
        }

        var output = new Dictionary<string, List<JsonObject>[]>();
        foreach (var id in order.Where(wanted.Contains))
        {
            ct.ThrowIfCancellationRequested();
            var node = nodes[id];
            var state = run.Nodes[id] = new NodeRun();
            var inbound = edges.Where(e => e.To == id).ToList();
            var input = inbound.SelectMany(e => output.TryGetValue(e.From, out var o) ? o[e.Port] : []).Distinct().Take(MaxItems).ToList();
            if (node.Type.StartsWith("t_"))
                input = node.Id == triggerNode && seed is not null ? seed : [ManualSeed(node)];
            else if (inbound.Count == 0) input = [new JsonObject()];
            if (input.Count == 0) { state.Status = "skipped"; output[id] = [[], []]; continue; }

            var clock = System.Diagnostics.Stopwatch.StartNew();
            try
            {
                // on disk before the first post is scheduled and again after the last (below): history is otherwise written when a run ends,
                // and an app that died in between would start again knowing nothing of the posts, so a retry would schedule them twice
                if (node.Type == "social")
                {
                    state.Posts = true;
                    try { SaveHistory(); }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException) // in the app's words, not the system's with its path
                    { throw new IOException("Không ghi được lịch sử chạy nên chưa xếp lịch đăng bài nào. Thử chạy lại.", e).With("RUN_HISTORY_NOT_WRITABLE_NOTHING_SCHEDULED"); }
                }
                output[id] = await RunNode(flow, node, input, state, ct, run.Trigger == "manual", again);
                if (state.Status == "running") state.Status = "ok";
            }
            catch (OperationCanceledException) { state.Status = "error"; state.SetError(I18n.Of("STOPPED", "Đã dừng.")); throw; }
            catch (Exception e)
            {
                var err = I18n.From(e);
                state.Status = "error"; state.SetError(err);
                run.SetError(err, node.Type);
                return;
            }
            finally
            {
                state.Ms = clock.ElapsedMilliseconds;
                if (output.TryGetValue(id, out var o))
                {
                    state.Items = o[0].Count + o[1].Count;
                    var text = new JsonArray([.. o.SelectMany(x => x).Take(3).Select(x => x.DeepClone())]).ToJsonString(Readable);
                    state.Sample = text.Length > 2000 ? text[..2000] + "…" : text;
                }
                if (state.Posts) try { SaveHistory(); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow history: " + e.Message); }
            }
        }
    }

    static JsonObject? TryParseObject(string text)
    {
        try { return JsonNode.Parse(text) as JsonObject; }
        catch (JsonException) { return null; }
    }

    static JsonNode? TryParseJson(string text)
    {
        try { return JsonNode.Parse(text); }
        catch (JsonException) { return null; }
    }

    static JsonObject ManualSeed(FlowNode node) =>
        TryParseObject(Str(node, "data")) ?? new() { ["time"] = DateTimeOffset.Now.ToString("yyyy-MM-ddTHH:mm:sszzz") };

    static string Str(FlowNode n, string key) => n.Config?[key] is JsonValue v ? v.ToString() : "";
    static bool Flag(FlowNode n, string key) => n.Config?[key] is JsonValue v && v.TryGetValue(out bool b) && b;
    static int Int(FlowNode n, string key, int max) => int.TryParse(Str(n, key), out var x) ? Math.Clamp(x, 0, max) : 0;

    [GeneratedRegex(@"\{\{\s*(\$?[\w\-]+(?:\.[\w\-]+)*)\s*\}\}")]
    private static partial Regex Placeholder();

    /// <summary>{{name}} and {{a.b.0}} are taken from the item. Plain substitution: nothing is evaluated.</summary>
    public static string Fill(string text, JsonObject item) => Placeholder().Replace(text, m =>
    {
        var path = m.Groups[1].Value;
        if (path == "$now") return DateTimeOffset.Now.ToString("yyyy-MM-ddTHH:mm:sszzz");
        if (path == "$date") return DateTime.Now.ToString("yyyy-MM-dd");
        JsonNode? at = item;
        foreach (var part in path.Split('.'))
            at = at switch
            {
                JsonObject o => o[part],
                JsonArray a when int.TryParse(part, out var i) && i >= 0 && i < a.Count => a[i],
                _ => null,
            };
        return at is JsonObject or JsonArray ? at.ToJsonString(Readable) : at?.ToString() ?? "";
    });

    /// <summary>Fill for an address. A field that is one placeholder only passes its value through (a link node's {{url}});
    /// a value past the host is percent-encoded ('/' kept in the path), so a title like "a&amp;key=x#" cannot add or cut parameters.</summary>
    public static string FillUrl(string text, JsonObject item)
    {
        var t = text.Trim();
        if (Placeholder().Match(t) is { Success: true, Index: 0 } whole && whole.Length == t.Length) return Fill(text, item);
        var built = new StringBuilder();
        var at = 0;
        foreach (Match m in Placeholder().Matches(text))
        {
            built.Append(text, at, m.Index - at);
            var value = Fill(m.Value, item);
            var s = built.ToString();
            var host = s.IndexOf("://", StringComparison.Ordinal) is var i and >= 0 ? s.IndexOfAny(['/', '?', '#'], i + 3) : -1;
            built.Append(host < 0 ? value : s.IndexOfAny(['?', '#'], host) >= 0 ? Uri.EscapeDataString(value) : Uri.EscapeDataString(value).Replace("%2F", "/"));
            at = m.Index + m.Length;
        }
        return built.Append(text, at, text.Length - at).ToString();
    }

    [GeneratedRegex(@"^[A-Za-z0-9_\-]+(\.[A-Za-z0-9_\-]+)*$")]
    private static partial Regex HostNames();

    [GeneratedRegex(@"^(?:(?:[A-Za-z0-9+.\-]|\{\{\s*\$?[\w\-]+(?:\.[\w\-]+)*\s*\}\})*:(?:\{\{\s*\$?[\w\-]+(?:\.[\w\-]+)*\s*\}\})*|(?:\{\{\s*\$?[\w\-]+(?:\.[\w\-]+)*\s*\}\})+)[/\\]{2}")]
    private static partial Regex SchemePart();

    /// <summary>False when a value put into the address changed where it goes: the scheme, host and port the owner wrote must be the ones
    /// of the filled address (parsed, as the request will use it). A value may be the names in front of a written domain ({{shop}}.example.com)
    /// when it is letters, digits, '-', '_' and '.' only; a value anywhere else before the path is taken to begin the path.
    /// An address whose host is wholly the item's ({{url}}, {{base}}/items, https://{{host}}/x) is the owner's choice and passes.
    /// The scheme part is read as the parser reads it ('\' for '/': http:\\host is http://host); a value in it may only be scheme characters
    /// ({{proto}}://host), and an address that begins with written text has to begin with a scheme and its two slashes.
    /// Values at the start with two slashes right after them ({{proto}}//host) stand for the scheme too, its ':' included.
    /// A value at the start followed by anything else ({{base}}/items, {{base}}api/items) begins the address: the item picks the server.</summary>
    public static bool KeepsHost(string text, JsonObject item, Uri url)
    {
        var t = text.Trim();
        if (Placeholder().Match(t) is not { Success: true } first) return true;
        if (SchemePart().Match(t) is not { Success: true } head) return first.Index == 0;
        var end = t.IndexOfAny(['/', '?', '#'], head.Length) is var e and >= 0 ? e : t.Length;
        var host = t[head.Length..end];
        if (host != "" && Placeholder().Replace(host, "").Trim('.') == "") return true;
        var scheme = Fill(head.Value[..^2], item);
        var names = (scheme.EndsWith(':') ? scheme[..^1] : scheme).All(c => char.IsAsciiLetterOrDigit(c) || c is '+' or '-' or '.');
        var user = host.LastIndexOf('@');
        var wrote = Placeholder().Replace(host, m =>
        {
            // a value in the user name or password (https://user:{{token}}@host): the host is the one written after '@'. Not "/": that made the
            // text before the value the owner's host, and a value of "/" really ends the address there, so the request went to that name
            if (m.Index < user) return "";
            if (m.Index > 0 && host[m.Index - 1] != '.' || m.Index + m.Length == host.Length || host[m.Index + m.Length] != '.') return "/";
            var value = Fill(m.Value, item);
            names &= HostNames().IsMatch(value);
            return value;
        });
        try { return names && Crawler.IsWebUrl(scheme + head.Value[^2..] + wrote, out var own) && own.Scheme == url.Scheme && own.IdnHost == url.IdnHost && own.Port == url.Port; }
        catch (UriFormatException) { return false; }   // IdnHost throws on a host no name can be made of
    }

    public static bool Compare(string left, string op, string right)
    {
        bool Numbers(out double a, out double b)
        {
            b = 0;
            return double.TryParse(left, CultureInfo.InvariantCulture, out a) && double.TryParse(right, CultureInfo.InvariantCulture, out b);
        }
        return op switch
        {
            "eq" => left == right,
            "ne" => left != right,
            "contains" => left.Contains(right, StringComparison.OrdinalIgnoreCase),
            "gt" => Numbers(out var a, out var b) && a > b,
            "lt" => Numbers(out var c, out var d) && c < d,
            "empty" => left.Trim() == "",
            "notempty" => left.Trim() != "",
            _ => false,
        };
    }

    static JsonObject With(JsonObject item, params (string Key, JsonNode? Value)[] add)
    {
        var copy = (JsonObject)item.DeepClone();
        foreach (var (key, value) in add) copy[key] = value;
        return copy;
    }
}
