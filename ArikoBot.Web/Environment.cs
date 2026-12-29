using System.Diagnostics;
using System.Text.Json;

public record PackageState(string Name, string? Installed, string? Tested, string Status, string Spec); // Status: ok | missing | old | conflict

/// <summary>
/// Which Python libraries are missing or older than the tested ones, and where they come from: the app's own Python,
/// or the machine's (a private environment on top of it, so nothing installed on the machine is ever changed).
/// </summary>
public partial class JobRunner
{
    string MachineMarker => Path.Combine(DataDir, "use-machine");
    public string EnvDir => Path.Combine(DataDir, "env");
    public string EnvPython => Path.Combine(EnvDir, "Scripts", "python.exe");
    public bool UsesMachine => File.Exists(MachineMarker) && File.Exists(EnvPython);

    public void UseMachine(bool machine)
    {
        Directory.CreateDirectory(DataDir);
        if (machine) File.WriteAllText(MachineMarker, ""); else File.Delete(MachineMarker);
    }

    // pip carries "packaging", so this works on any Python that can install something
    const string CheckScript = """
        import json, sys, importlib.metadata as md
        from pathlib import Path
        from pip._vendor.packaging.requirements import Requirement
        from pip._vendor.packaging.version import Version
        def read(p):
            p = Path(p)
            return [s for l in p.read_text(encoding="utf-8").splitlines() if (s := l.split("#")[0].strip())] if p.exists() else []
        tested = dict(l.split("==") for l in read(sys.argv[2]))
        out = []
        for line in read(sys.argv[1]):
            r = Requirement(line)
            if r.name.startswith("nvidia-") or (r.marker and not r.marker.evaluate()): continue
            want = tested.get(r.name)
            try: have = md.version(r.name)
            except md.PackageNotFoundError: have = None
            status = "missing" if have is None else "conflict" if not r.specifier.contains(have, prereleases=True) else "old" if want and Version(have) < Version(want) else "ok"
            name = r.name + ("[" + ",".join(sorted(r.extras)) + "]" if r.extras else "")
            out.append({"name": r.name, "installed": have, "tested": want, "status": status, "spec": name + ("==" + want if want else str(r.specifier))})
        print(json.dumps(out))
        """;

    /// <summary>exe and pre: the interpreter to look at, e.g. the app's own, or "py -3" for the machine's.</summary>
    public async Task<List<PackageState>> CheckPackagesAsync(string exe, string[] pre)
    {
        var folder = Packaged ? Path.Combine(Root, "python") : Root;
        var psi = new ProcessStartInfo(exe, [.. pre, "-c", CheckScript, Path.Combine(folder, "requirements.txt"), Path.Combine(folder, "requirements.lock")]);
        var run = await Proc.RunAsync(psi, TimeSpan.FromMinutes(2));
        if (run.Code != 0)
        {
            var detail = run.LastError ?? "";
            throw new InvalidOperationException("Không kiểm tra được thư viện: " + detail).With("COULD_NOT_CHECK_LIBRARY", detail);
        }
        return JsonSerializer.Deserialize<List<PackageState>>(run.Output, new JsonSerializerOptions(JsonSerializerDefaults.Web)) ?? [];
    }

    /// <summary>Downloads what is missing or old into the chosen place, then switches the app to it.</summary>
    public Job StartLibraries(string jid, bool machine, SetupService setup)
    {
        var job = new Job { Id = jid, Status = "running", Tgt = "", Stem = "thu-vien" };
        Jobs[jid] = job;
        _ = Task.Run(async () =>
        {
            try
            {
                var outDir = Path.Combine(DataDir, jid, "out");
                Directory.CreateDirectory(outDir);
                if (machine) { job.SetStep("CREATING_PYTHON_ENVIRONMENT", "Tạo môi trường Python…"); await setup.BuildMachineEnvAsync(job.Cancel.Token); }
                else if (!File.Exists(AppPython)) throw new InvalidOperationException("App không có Python riêng ở " + AppPython).With("APP_HAS_NO_PRIVATE_PYTHON_AT", AppPython);
                var python = machine ? EnvPython : AppPython;
                var wanted = (await CheckPackagesAsync(python, [])).Where(x => x.Status != "ok").Select(x => x.Spec).ToArray();
                if (wanted.Length > 0)
                {
                    var psi = NewPsi();
                    psi.FileName = python;
                    foreach (var a in new[] { "-u", "-m", "pip", "install", "--disable-pip-version-check", "--use-feature=truststore", "--no-warn-script-location" }.Concat(wanted)) psi.ArgumentList.Add(a);
                    await Exec(job, psi, outDir, null);
                    if (job.Status != "done") return;
                }
                UseMachine(machine);
                job.Status = "done";
            }
            catch (Exception e) when (e is not OperationCanceledException) { job.SetError(e); job.Status = "error"; }
            catch (OperationCanceledException) { job.SetError("CANCELLED", "Đã huỷ"); job.Status = "error"; }
            finally { Save(job); } // or its folder would come back after a restart as a job the app was closed on
        });
        return job;
    }
}
