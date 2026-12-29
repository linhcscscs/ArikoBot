using System.Diagnostics;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;

/// <summary>Keeps a child process alive and talks to it one JSON line at a time. Any error, timeout or mismatched reply kills it so later calls stay in sync.</summary>
public class LineWorker(Func<Process> start, string stopped, string? desync = null, TimeSpan? idleAfter = null, string? stoppedCode = null, string? desyncCode = null) : IDisposable
{
    readonly SemaphoreSlim one = new(1);
    Process? process;
    Timer? idle;
    long next;
    int disposed;

    /// <summary>Starts a child with UTF-8 pipes (no BOM on stdin) and drains stderr so a full pipe cannot stall it.</summary>
    public static Process Start(ProcessStartInfo psi, Action<Process>? configure = null)
    {
        psi.RedirectStandardInput = psi.RedirectStandardOutput = psi.RedirectStandardError = true;
        psi.UseShellExecute = false;
        psi.CreateNoWindow = true;
        psi.StandardInputEncoding = new UTF8Encoding(false);
        psi.StandardOutputEncoding = psi.StandardErrorEncoding = Encoding.UTF8;
        var p = Proc.Start(psi);
        try { configure?.Invoke(p); }
        catch
        {
            try { p.Kill(true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
            p.Dispose();
            throw;
        }
        p.ErrorDataReceived += (_, _) => { }; // drained, or a full pipe would stop the worker
        p.BeginErrorReadLine();
        return p;
    }

    /// <summary>Sends one line and returns the reply, or null if a request is already in flight (drop-when-busy).</summary>
    public async Task<string?> TryAsk(string line, TimeSpan timeout, CancellationToken ct)
    {
        if (!await one.WaitAsync(0, ct)) return null;
        try { return await Run(_ => Exchange(line, timeout, ct)); }
        finally { one.Release(); }
    }

    /// <summary>Waits its turn, attaches a monotonic id, and checks that the reply carries the same id.</summary>
    public async Task<JsonObject> AskJson(JsonObject request, TimeSpan timeout, CancellationToken ct,
        Func<Func<JsonObject, Task<JsonObject>>, Task>? onStart = null)
    {
        await one.WaitAsync(ct);
        try
        {
            return await Run(async fresh =>
            {
                if (fresh && onStart is not null) await onStart(req => ExchangeJson(req, timeout, ct));
                return await ExchangeJson(request, timeout, ct);
            });
        }
        finally { one.Release(); }
    }

    async Task<T> Run<T>(Func<bool, Task<T>> work)
    {
        CancelIdle();
        try
        {
            var fresh = process is null || process.HasExited;
            if (fresh)
            {
                ObjectDisposedException.ThrowIf(disposed != 0, this);
                Kill();
                process = start();
                if (disposed != 0) { Kill(); throw new ObjectDisposedException(nameof(LineWorker)); }
            }
            var result = await work(fresh);
            ArmIdle();
            return result;
        }
        catch
        {
            Kill(); // replies would no longer line up with requests
            throw;
        }
    }

    IOException Fail(string text, string? code, Exception? inner = null)
    {
        var ex = inner is null ? new IOException(text) : new IOException(text, inner);
        return string.IsNullOrEmpty(code) ? ex : ex.With(code);
    }

    async Task<string> Exchange(string line, TimeSpan timeout, CancellationToken ct)
    {
        var p = process ?? throw new ObjectDisposedException(nameof(LineWorker));
        await p.StandardInput.WriteLineAsync(line.AsMemory(), ct).WaitAsync(timeout, ct);
        await p.StandardInput.FlushAsync(ct).WaitAsync(timeout, ct);
        return await p.StandardOutput.ReadLineAsync(ct).AsTask().WaitAsync(timeout, ct)
            ?? throw Fail(stopped, stoppedCode);
    }

    async Task<JsonObject> ExchangeJson(JsonObject request, TimeSpan timeout, CancellationToken ct)
    {
        var id = ++next;
        request["id"] = id;
        var line = await Exchange(request.ToJsonString(), timeout, ct);
        JsonObject reply;
        try { reply = JsonNode.Parse(line)!.AsObject(); }
        catch (Exception e) when (e is JsonException or InvalidOperationException or NullReferenceException) { throw Fail(desync ?? stopped, desyncCode ?? stoppedCode, e); }
        if (reply["id"] is not JsonValue v || !v.TryGetValue<long>(out var got) || got != id)
            throw Fail(desync ?? stopped, desyncCode ?? stoppedCode);
        reply.Remove("id");
        return reply;
    }

    void CancelIdle() => Interlocked.Exchange(ref idle, null)?.Dispose();

    void ArmIdle()
    {
        if (idleAfter is not { } delay || disposed != 0) return;
        var nextTimer = new Timer(_ => Stop(), null, delay, Timeout.InfiniteTimeSpan);
        Interlocked.Exchange(ref idle, nextTimer)?.Dispose();
        if (disposed != 0) CancelIdle();
    }

    void Kill()
    {
        if (Interlocked.Exchange(ref process, null) is not { } p) return;
        try { p.Kill(true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        try { p.Dispose(); } catch (ObjectDisposedException) { }
    }

    /// <summary>Closes the child if no request is running right now.</summary>
    public void Stop()
    {
        if (!one.Wait(0)) return; // busy: not idle after all
        try
        {
            CancelIdle();
            Kill();
        }
        finally { one.Release(); }
    }

    public void Dispose()
    {
        Interlocked.Exchange(ref disposed, 1);
        CancelIdle();
        Kill();
    }
}
