using System.Collections.Concurrent;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

/*
 * Workflows that run on the server, without a browser. The editor stores them in the "vt-workflow" preference:
 *   { current, flows: [ { id, name, enabled, nodes: [ {id, type, config} ], edges: [ [from, to, port?] ], job } ] }
 * Data passes from node to node as a list of JSON objects ("items"). "job" is the video part of the graph, already
 * turned into job settings by the editor (lib/workflow.js). There is deliberately no node that runs code or commands.
 */

public record FlowNode(string Id, string Type, JsonObject? Config);
public record FlowJob(string? Error, string? Kind, string? Source, JsonObject? Settings);
public record Flow(string Id, string Name, bool Enabled, List<FlowNode>? Nodes, List<JsonElement[]>? Edges, FlowJob? Job);
public record FlowList(List<Flow>? Flows);

public class NodeRun
{
    I18nText? _error;

    public string Status { get; set; } = "running"; // running | ok | error | skipped
    public int Items { get; set; }
    public long Ms { get; set; }
    [JsonIgnore] public I18nText? ErrorInfo { get => _error; set => _error = value; }
    public string? Error
    {
        get => _error?.Text;
        set => _error = value is null ? null : new(value, _error?.Code, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode
    {
        get => _error?.Code;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", value, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string[]? ErrorArgs
    {
        get => _error?.Args;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", _error?.Code, value);
    }
    public string? Sample { get; set; }              // the first items it gave out, shortened
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingDefault)] public bool Posts { get; set; } // a post block: what it did stays known when the flow is edited later
    public void SetError(I18nText t) => _error = t;
}

public class FlowRun
{
    I18nText? _error;

    public string Id { get; set; } = "";
    public string Flow { get; set; } = "";
    public string Name { get; set; } = "";
    public string Trigger { get; set; } = "";
    public DateTimeOffset Started { get; set; }
    public DateTimeOffset? Finished { get; set; }
    public string Status { get; set; } = "queued";   // queued | running | ok | error
    [JsonIgnore] public I18nText? ErrorInfo { get => _error; set => _error = value; }
    public string? Error
    {
        get => _error?.Text;
        set => _error = value is null ? null : new(value, _error?.Code, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)] public string? ErrorNode { get; set; }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string? ErrorCode
    {
        get => _error?.Code;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", value, _error?.Args);
    }
    [JsonIgnore(Condition = JsonIgnoreCondition.WhenWritingNull)]
    public string[]? ErrorArgs
    {
        get => _error?.Args;
        set => _error = value is null && _error is null ? null : new(_error?.Text ?? "", _error?.Code, value);
    }
    public ConcurrentDictionary<string, NodeRun> Nodes { get; set; } = new();
    [JsonIgnore] public CancellationTokenSource Cancel { get; } = new();
    public void SetError(I18nText t, string? node = null)
    {
        ErrorNode = node;
        _error = node is null ? t : t with { Text = $"{node}: {t.Text}" };
    }
}
