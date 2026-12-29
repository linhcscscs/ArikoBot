using System.Diagnostics;
using System.Text.Json;

/// <summary>How much of the machine a job may take. Threads 0 = all of them.</summary>
public record ResourceLimits(int Threads = 0, int MaxJobs = 1, bool LowPriority = false, bool Gpu = true);

public partial class JobRunner
{
    string LimitsFile => Path.Combine(DataDir, "limits.json");

    public ResourceLimits Limits
    {
        get
        {
            try { if (File.Exists(LimitsFile) && JsonSerializer.Deserialize<ResourceLimits>(File.ReadAllText(LimitsFile)) is { } l) return Clamp(l); }
            catch (Exception e) when (e is IOException or JsonException) { }
            return Clamp(new(MaxJobs: int.TryParse(cfg["VideoTranslator:MaxJobs"], out var n) ? n : 1));
        }
        set { Directory.CreateDirectory(DataDir); SafeFile.Write(LimitsFile, JsonSerializer.Serialize(Clamp(value))); }
    }

    static ResourceLimits Clamp(ResourceLimits l) => l with { Threads = Math.Clamp(l.Threads, 0, Environment.ProcessorCount), MaxJobs = Math.Clamp(l.MaxJobs, 1, 8) };

    void LimitEnvironment(ProcessStartInfo psi)
    {
        var l = Limits;
        if (l.Threads > 0) psi.Environment["OMP_NUM_THREADS"] = psi.Environment["MKL_NUM_THREADS"] = l.Threads.ToString();
        if (!l.Gpu)
        {
            psi.Environment["CUDA_VISIBLE_DEVICES"] = psi.Environment["HIP_VISIBLE_DEVICES"] = "-1";
            psi.Environment["VT_GPU"] = "0";
        }
    }

    // ffmpeg and demucs started by the job inherit both
    void LimitProcess(Process p)
    {
        var l = Limits;
        try
        {
            if (l.LowPriority) p.PriorityClass = ProcessPriorityClass.BelowNormal;
            if (l.Threads is > 0 and < 64 && (OperatingSystem.IsWindows() || OperatingSystem.IsLinux())) p.ProcessorAffinity = (nint)((1L << l.Threads) - 1);
        }
        catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { } // already finished
    }

    int _running;
    readonly object _slotLock = new();

    // shortcut: waiting jobs are not served strictly first come, first served; a queue if that ever matters
    async Task TakeSlotAsync(CancellationToken ct)
    {
        for (;;)
        {
            var max = Limits.MaxJobs;
            lock (_slotLock) if (_running < max) { _running++; return; }
            await Task.Delay(300, ct);
        }
    }

    void FreeSlot() { lock (_slotLock) _running--; }
}
