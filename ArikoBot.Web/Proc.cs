using System.Diagnostics;
using System.Runtime.InteropServices;

/// <summary>Runs a program to its end without a window and collects both outputs. Cancelling kills it with its children.</summary>
public static class Proc
{
    public record Result(int Code, string Output, string Error)
    {
        /// <summary>The last line it wrote to stderr: what a person needs to read of a failure. Null when it wrote nothing.</summary>
        public string? LastError => Error.Split('\n').LastOrDefault(l => l.Trim().Length > 0)?.Trim();
    }

    /// <summary>For short helper scripts: one that hangs must not hold a request or a job for good.</summary>
    public static async Task<Result> RunAsync(ProcessStartInfo psi, TimeSpan limit)
    {
        using var stop = new CancellationTokenSource(limit);
        try { return await RunAsync(psi, stop.Token); }
        catch (OperationCanceledException)
        {
            var exe = Path.GetFileName(psi.FileName);
            var secs = $"{limit.TotalSeconds:0}";
            throw new TimeoutException($"{exe} không trả lời sau {secs} giây").With("PROGRAM_DID_NOT_ANSWER_AFTER_SECONDS", exe, secs);
        }
    }

    public static async Task<Result> RunAsync(ProcessStartInfo psi, CancellationToken ct = default)
    {
        psi.RedirectStandardOutput = psi.RedirectStandardError = true;
        psi.UseShellExecute = false;
        psi.CreateNoWindow = true;
        using var p = Start(psi);
        using var kill = ct.Register(() => { try { p.Kill(entireProcessTree: true); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { } });
        var output = p.StandardOutput.ReadToEndAsync(CancellationToken.None);
        var error = p.StandardError.ReadToEndAsync(CancellationToken.None);
        await p.WaitForExitAsync(ct);
        var result = new Result(p.ExitCode, await output.WaitAsync(ct), await error.WaitAsync(ct));
        ct.ThrowIfCancellationRequested();
        return result;
    }

    /// <summary>
    /// Starts a child that cannot outlive this process: Python, ffmpeg, yt-dlp, the voice tool and whatever they start. On Windows it goes
    /// into a job object that only this process holds open; when the server ends in any way (killed, crashed, closed) Windows closes the job
    /// and ends everything in it. What must outlive the app (the updater's Setup, Explorer, the browser, the Rust window) is started with
    /// Process.Start and is not in the job. Elsewhere unchanged.
    /// </summary>
    public static Process Start(ProcessStartInfo psi)
    {
        var p = Process.Start(psi)!;
        // right after the start: what the child starts from here on is in the job from its birth. Refused when it has already ended.
        if (OperatingSystem.IsWindows() && Job.Value != 0)
            try { AssignProcessToJobObject(Job.Value, p.Handle); } catch (Exception e) when (e is InvalidOperationException or System.ComponentModel.Win32Exception) { }
        return p;
    }

    // never closed and not inheritable: the handle goes away with this process, and only then
    static readonly Lazy<nint> Job = new(() =>
    {
        var job = CreateJobObjectW(0, null);
        if (job == 0) return 0;
        // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_BREAKAWAY_OK. No child of ours asks to leave the job; a setup that Windows starts
        // with administrator rights for one of them (the voice tool's virtual cable driver) may, so that it is not ended half-way
        var info = new JOBOBJECT_EXTENDED_LIMIT_INFORMATION { LimitFlags = 0x2000 | 0x800 };
        return SetInformationJobObject(job, 9 /* JobObjectExtendedLimitInformation */, ref info, (uint)Marshal.SizeOf<JOBOBJECT_EXTENDED_LIMIT_INFORMATION>()) ? job : 0;
    });

    // JOBOBJECT_BASIC_LIMIT_INFORMATION, IO_COUNTERS and the four memory fields; only the flags are used
    [StructLayout(LayoutKind.Sequential)]
    struct JOBOBJECT_EXTENDED_LIMIT_INFORMATION
    {
        public long PerProcessUserTimeLimit, PerJobUserTimeLimit;
        public uint LimitFlags;
        public nuint MinimumWorkingSetSize, MaximumWorkingSetSize;
        public uint ActiveProcessLimit;
        public nuint Affinity;
        public uint PriorityClass, SchedulingClass;
        public ulong ReadOperations, WriteOperations, OtherOperations, ReadBytes, WriteBytes, OtherBytes;
        public nuint ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemoryUsed, PeakJobMemoryUsed;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] static extern nint CreateJobObjectW(nint attributes, string? name);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool SetInformationJobObject(nint job, int kind, ref JOBOBJECT_EXTENDED_LIMIT_INFORMATION info, uint size);
    [DllImport("kernel32.dll", SetLastError = true)] static extern bool AssignProcessToJobObject(nint job, nint process);
}
