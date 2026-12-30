using System.Globalization;
using System.Text.Json;
using System.Text.Json.Nodes;
using System.Text.Json.Serialization;

public partial class FlowEngine
{
    /* ---------------- triggers ---------------- */

    class Seen
    {
        public DateTimeOffset Last { get; set; }
        public string Watching { get; set; } = "";
        public HashSet<string> Files { get; set; } = [];
        public Dictionary<string, DateTimeOffset> Missing { get; set; } = []; // file key -> first scan it was not there (LocalPath.Forget)
        /// <summary>
        /// File key -> what its bytes hash to ("" = was there when the folder was first watched: left alone, never read). A key is name, size and
        /// time, and a sync tool that touches a file or writes the same bytes over it gives it a new time: by its key alone the file would run
        /// again, and a post block post the same video again. A key without an entry is from a state file written before this: read one a round.
        /// </summary>
        public Dictionary<string, string> Hashed { get; set; } = [];
        /// <summary>What the bytes of the files this trigger started hash to, as kept OUTSIDE the data folder when the app started (flow-files.json), oldest first.</summary>
        [JsonIgnore] public List<string> Ran { get; set; } = [];
    }

    /// <summary>Not on this disk (OneDrive "online-only", an archive): reading its bytes would download it, a whole watched folder in time.</summary>
    const FileAttributes Away = FileAttributes.Offline | (FileAttributes)0x40000 | (FileAttributes)0x400000; // recall on open, recall on data access

    readonly HashSet<string> unread = []; // files whose bytes could not be read, not tried again before the next start

    /// <summary>What the file's bytes hash to; null when it cannot be read now.</summary>
    static string? Bytes(FileInfo file)
    {
        try { using var bytes = file.Open(FileMode.Open, FileAccess.Read, FileShare.Read); return Convert.ToHexString(System.Security.Cryptography.SHA256.HashData(bytes))[..32]; }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return null; }
    }

    readonly Dictionary<string, Dictionary<string, long>> sizes = []; // per trigger: a second flow on the same folder must wait a scan too
    Func<bool> saveState = () => true;     // writes flow-state.json now; false when it could not
    readonly HashSet<string> untold = [];  // flows already told that it could not, until it can again

    /// <summary>
    /// A trigger's run starts only after what it changed (the file's key, the schedule's last run) is on disk: started first, a state file
    /// that cannot be written (read-only, held by a backup tool) would let the next start of the app run it again, and a post block post twice.
    /// False when it could not be written: nothing starts, and the flow's runs say why once.
    /// </summary>
    bool Saved(Flow flow, string why)
    {
        if (saveState()) return true;
        if (untold.Add(flow.Id)) Tell(flow, why, I18n.Of("WORKFLOW_STATE_NOT_SAVED_NOT_STARTED", "Không ghi được file flow-state.json nên workflow chưa được chạy (để không chạy trùng sau khi mở lại app). Kiểm tra quyền ghi thư mục dữ liệu; workflow sẽ chạy khi ghi được."));
        return false;
    }

    /// <summary>A run that did not start, kept in the flow's history so that its page says why.</summary>
    void Tell(Flow flow, string why, I18nText error)
    {
        var run = new FlowRun { Id = Guid.NewGuid().ToString("N")[..12], Flow = flow.Id, Name = flow.Name, Trigger = why, Started = DateTimeOffset.Now, Finished = DateTimeOffset.Now, Status = "error" };
        run.SetError(error);
        lock (gate) History().Insert(0, run);
        try { SaveHistory(); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow history: " + e.Message); }
    }

    /// <summary>Room in the flow's queue (Start's own limit): checked before a trigger saves its state, so a key or a slot is never on disk for a run that was not queued.</summary>
    bool Room(Flow flow) { lock (gate) return History().Count(r => r.Flow == flow.Id && r.Status is "queued" or "running") < MaxPending; }

    readonly HashSet<string> skippedTold = []; // files told once that their name looks like the flow's own result

    protected override async Task ExecuteAsync(CancellationToken stop)
    {
        stopping = stop;
        var pollSec = flowOptions?.Value.PollSeconds is > 0 and var opt ? opt
            : (double.TryParse(cfg["VideoTranslator:Flows:PollSeconds"], CultureInfo.InvariantCulture, out var s) && s > 0 ? s : 5);
        var every = TimeSpan.FromSeconds(pollSec);
        Dictionary<string, Seen> state = [];
        var loaded = false;
        // each trigger's last run is also kept OUTSIDE the data folder (LocalState, as the videos a channel check found): a flow-state.json
        // that went back to an older copy (a data folder in a cloud folder, a copy put back) says the slot has not run, and it would run
        // again at this start (a post block: a second post). The later of the two is the last run.
        var ranFile = LocalState.File(cfg, runner.DataDir, "flow-ran.json");
        // so are the bytes of the files a folder trigger started: by an older flow-state.json a file that ran (and was posted) is a new file
        var filesFile = LocalState.File(cfg, runner.DataDir, "flow-files.json");
        // needed: IOException when another program holds the file, else it is read as nothing kept
        static Dictionary<string, T> Outside<T>(string file, bool needed)
        {
            try { return File.Exists(file) ? JsonSerializer.Deserialize<Dictionary<string, T>>(File.ReadAllText(file)) ?? [] : []; }
            catch (Exception e) when (e is JsonException or UnauthorizedAccessException || e is IOException && !needed) { Console.Error.WriteLine("workflow triggers: " + e.Message); return []; }
        }
        // A flow-state.json another program holds (an antivirus, a sync tool) is not read as "no trigger seen yet": IOException, the round is
        // skipped and it is read again at the next. Read as empty it was written over: every file in a watched folder counted as there from the
        // start (one that came while the app was closed never ran) and the bytes of those that ran were forgotten (touched, they ran again).
        // One that is damaged is kept as flow-state.json.bad, and one this account may not read cannot be: the triggers then start from what is
        // kept outside the data folder, each one's last run and the bytes of the files it started. Access denied must not end the loop for good.
        // kept for a trigger flow-state.json does not have at all (the file deleted): it is seen anew, and touched later its files ran again
        Dictionary<string, List<string>> ranBefore = [];
        void Load()
        {
            Dictionary<string, Seen>? read = [];
            var lost = false;
            try { if (File.Exists(StateFile)) read = JsonSerializer.Deserialize<Dictionary<string, Seen>>(File.ReadAllText(StateFile), Web); }
            catch (Exception e) when (e is JsonException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow triggers: flow-state.json cannot be read: " + e.Message); read = null; }
            if (read is null) (read, lost) = ([], true);
            // an empty entry or field (a sync conflict, a hand edit) is a trigger seen for the first time, not an error every round
            read = read.Where(p => p.Value is not null).ToDictionary(p => p.Key, p => { p.Value.Watching ??= ""; p.Value.Files ??= []; p.Value.Files.Remove(null!); p.Value.Missing ??= []; p.Value.Hashed ??= []; return p.Value; });
            var last = Outside<DateTimeOffset>(ranFile, lost);
            var ran = Outside<List<string>>(filesFile, lost);
            if (lost)
            {
                // read before the file is moved: with one of them held, the next round starts here again
                var watching = Flows(strict: true).Where(f => f.Enabled && (f.Nodes ?? []).Any(n => n?.Type == "t_folder")).ToList(); // prefs.json held: IOException, before anything is moved
                var bad = File.Exists(StateFile + ".bad") ? $"{StateFile}.{DateTime.Now:yyyyMMddHHmmssfff}.bad" : StateFile + ".bad";
                try { File.Move(StateFile, bad); }
                catch (UnauthorizedAccessException) { bad = StateFile; }
                foreach (var key in last.Keys.Concat(ran.Keys).Distinct()) read[key] = new() { Last = last.GetValueOrDefault(key, DateTimeOffset.Now) };
                // which files were in a watched folder before is not known any more: every file there now counts as there from the start, also
                // one that came while the app was closed. Said once in each watching workflow's runs, or that file is left out without a word.
                foreach (var f in watching)
                    Tell(f, "folder", I18n.Of("WORKFLOW_STATE_DAMAGED_FILES_NOT_RUN", $"Không đọc được file flow-state.json (file cũ: {Path.GetFileName(bad)}) nên không còn biết file nào đã đến thư mục theo dõi trong lúc app đóng: các file đó không được chạy. Chép lại file vào thư mục nếu muốn chạy nó.", Path.GetFileName(bad)));
            }
            foreach (var (key, at) in last) if (read.TryGetValue(key, out var seen) && at > seen.Last) seen.Last = at;
            ranBefore = ran.Where(p => p.Value is not null).ToDictionary(p => p.Key, p => p.Value.OfType<string>().ToList());
            foreach (var (key, seen) in read) seen.Ran = [.. ranBefore.GetValueOrDefault(key) ?? []];
            state = read;
        }
        saveState = () =>
        {
            try { Directory.CreateDirectory(runner.DataDir); SafeFile.Write(StateFile, JsonSerializer.Serialize(state, Web)); untold.Clear(); }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow triggers: " + e.Message); return false; }
            // after the state file: a slot it could not take is not run, and must not count as run at the next start
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(ranFile)!);
                SafeFile.Write(ranFile, JsonSerializer.Serialize(state.ToDictionary(p => p.Key, p => p.Value.Last)));
                // what was known at the start and what the state file holds now; the newest 5000 of a trigger
                SafeFile.Write(filesFile, JsonSerializer.Serialize(state.Where(p => p.Value.Ran.Count + p.Value.Hashed.Count > 0)
                    .ToDictionary(p => p.Key, p => p.Value.Ran.Concat(p.Value.Hashed.Values.Where(h => h != "")).Distinct().TakeLast(5000))));
            }
            catch (Exception e) when (e is IOException or UnauthorizedAccessException) { Console.Error.WriteLine("workflow triggers: " + e.Message); }
            return true;
        };
        while (!stop.IsCancellationRequested)
        {
            try
            {
                var changed = false;
                var active = new HashSet<string>();
                HistoryReady(); // the history is held: no trigger marks a file or a slot as run in this round
                if (!loaded) { Load(); loaded = true; } // held: tried again next round
                var flows = Flows();
                // none may be prefs.json held by another program: then this round is skipped (IOException), or every trigger would start afresh
                if (flows.Count == 0 && state.Count > 0) flows = Flows(strict: true);
                foreach (var flow in flows.Where(f => f.Enabled))
                    foreach (var node in flow.Nodes ?? [])
                    {
                        if (node?.Type is not ("t_schedule" or "t_folder")) continue; // an empty entry in the stored list is not a trigger
                        var key = flow.Id + "/" + node.Id;
                        active.Add(key);
                        if (!state.TryGetValue(key, out var seen)) { state[key] = seen = new() { Last = DateTimeOffset.Now, Ran = [.. ranBefore.GetValueOrDefault(key) ?? []] }; changed = true; }
                        // one trigger that fails (a folder it may not list) must not stop the others
                        try { changed |= node.Type == "t_schedule" ? Due(flow, node, seen) : Folder(flow, node, seen); }
                        catch (Exception e) { Console.Error.WriteLine($"workflow trigger {key}: " + e.Message); }
                    }
                // switched off and on again starts afresh: what piled up meanwhile is not run all at once
                foreach (var gone in state.Keys.Where(k => !active.Contains(k)).ToList()) { state.Remove(gone); ranBefore.Remove(gone); changed = true; } // or switched on again it got the start's bytes back, and a file dropped again never ran
                if (changed) saveState();
            }
            catch (Exception e) { Console.Error.WriteLine("workflow triggers: " + e.Message); }
            try { await Task.Delay(every, stop); } catch (OperationCanceledException) { break; }
        }
    }

    /// <summary>Daily at HH:mm when "at" is set, else every "every" minutes.</summary>
    public static bool IsDue(string at, double everyMinutes, DateTimeOffset last, DateTimeOffset now)
    {
        // also by the clock on the wall: on the night an hour comes twice (or after the time zone is set west) today's slot is a later
        // moment than the one it ran at, and a slot that already ran at 02:30 would run at the second 02:30 too
        if (Slot(at, now) is { } today) return now >= today && last < today && last.DateTime < today.DateTime;
        return everyMinutes > 0 && now - last >= TimeSpan.FromMinutes(Math.Max(everyMinutes, 0.01));
    }

    static DateTimeOffset? Slot(string at, DateTimeOffset now) =>
        TimeOnly.TryParseExact(at, ["H:mm", "HH:mm"], CultureInfo.InvariantCulture, DateTimeStyles.None, out var time) ? new DateTimeOffset(now.Date + time.ToTimeSpan(), now.Offset) : null;

    /// <summary>
    /// A last run "in the future" (the clock was set back) is a run that just happened, never one that did not: the same slot is not run
    /// twice. It is brought back to now (or to today's "at" slot it covered), so a clock that was days ahead does not hold the schedule for ever.
    /// </summary>
    public static DateTimeOffset Clamp(string at, DateTimeOffset last, DateTimeOffset now) =>
        last <= now ? last : (Slot(at, now) is { } today && last >= today && today > now ? today : now);

    bool Due(Flow flow, FlowNode node, Seen seen)
    {
        var now = DateTimeOffset.Now;
        double.TryParse(Str(node, "every"), CultureInfo.InvariantCulture, out var minutes);
        // an edited schedule starts afresh, as a new one does: "daily at 08:00" typed at 09:00 must not run at once because the slot it
        // was moved to has passed today. "" is a schedule saved before this was kept: its last run stays.
        if (Str(node, "at").Trim() + "|" + Str(node, "every").Trim() is var plan && seen.Watching != plan)
        {
            if (seen.Watching != "") seen.Last = now;
            seen.Watching = plan;
            return true;
        }
        if (Clamp(Str(node, "at").Trim(), seen.Last, now) is var last && last != seen.Last) { seen.Last = last; return true; } // saved, not run
        if (!IsDue(Str(node, "at").Trim(), minutes, seen.Last, now) || !Room(flow)) return false; // queue full: tried again next round
        var before = seen.Last;
        seen.Last = now;
        if (!Saved(flow, "schedule")) { seen.Last = before; return false; } // due again next round, once it can be written
        // queue full: tried again next round, as a folder's file is, or today's slot would be lost without a word
        if (Start(flow, node.Id, [new() { ["time"] = now.ToString("yyyy-MM-ddTHH:mm:sszzz") }], "schedule") is null) seen.Last = before;
        return true;
    }

    static bool OnFixedDisk(string folder)
    {
        try { return new DriveInfo(Path.GetPathRoot(Path.GetFullPath(folder))!).DriveType == DriveType.Fixed; }
        catch (Exception e) when (e is ArgumentException or IOException or UnauthorizedAccessException) { return false; }
    }

    bool Folder(Flow flow, FlowNode node, Seen seen)
    {
        var folder = Str(node, "folder").Trim();
        if (folder == "" || !LocalPath.Ok(folder) || !Directory.Exists(folder)) return false;
        var ext = Str(node, "ext").Split(',', StringSplitOptions.RemoveEmptyEntries | StringSplitOptions.TrimEntries).Select(e => "." + e.TrimStart('.')).ToHashSet(StringComparer.OrdinalIgnoreCase);
        var files = new DirectoryInfo(folder).EnumerateFiles().Where(f => ext.Count == 0 || ext.Contains(f.Extension)).ToList(); // all of them: a cap would never see a new file past it
        string Key(FileInfo f) => $"{f.Name}|{f.Length}|{f.LastWriteTimeUtc.Ticks}";
        if (seen.Watching != folder + "|" + Str(node, "ext")) // newly watched: what is already there is left alone
        {
            seen.Watching = folder + "|" + Str(node, "ext");
            // bytes already known stay known (only the list of endings may have changed); a file that ran before its bytes were kept is still to be read
            seen.Hashed = files.Select(Key).Where(k => seen.Hashed.ContainsKey(k) || !seen.Files.Contains(k)).ToDictionary(k => k, k => seen.Hashed.GetValueOrDefault(k, ""));
            seen.Files = [.. files.Select(Key)];
            seen.Missing = [];
            return true;
        }
        // an inbox that is cleared is empty most of the time: on a disk of this machine that is believed, or a file taken out and dropped
        // again (same name, size and time) would never run again, not after a day either
        var changed = LocalPath.Forget(seen.Files, seen.Missing, files.Select(Key).ToHashSet(), OnFixedDisk(folder));
        foreach (var k in seen.Hashed.Keys.Where(k => !seen.Files.Contains(k))) seen.Ran.Remove(seen.Hashed[k]); // forgotten outside the data folder too
        foreach (var k in seen.Hashed.Keys.Where(k => !seen.Files.Contains(k)).ToList()) changed |= seen.Hashed.Remove(k); // forgotten with its key
        if (!sizes.TryGetValue(flow.Id + "/" + node.Id, out var size)) sizes[flow.Id + "/" + node.Id] = size = [];
        foreach (var file in files)
        {
            var key = Key(file);
            if (seen.Files.Contains(key)) continue;
            // the flow's own results (name.vi.mp4), when they are written into the watched folder, must not start it again
            if (flow.Job?.Settings?["tgt"]?.ToString() is { Length: > 0 } tgt && file.Name.Contains($".{tgt}.", StringComparison.OrdinalIgnoreCase))
            {
                // a user's file with such a name (no source "name.*" beside it) is never started either: said once, so it is not skipped without a word
                var stem = file.Name[..file.Name.IndexOf($".{tgt}.", StringComparison.OrdinalIgnoreCase)] + ".";
                if (!files.Any(f => f != file && f.Name.StartsWith(stem, StringComparison.OrdinalIgnoreCase) && !f.Name.Contains($".{tgt}.", StringComparison.OrdinalIgnoreCase))
                    && skippedTold.Add(flow.Id + "|" + file.FullName))
                {
                    // known from now on, on disk too: the next start of the app does not say it again for every such file (the lines
                    // pushed the real runs out of the history). "" = never read: its bytes are not those of a file that ran.
                    // On disk before it is said, as a file's key is before its run: said first, an app killed before the end of the round said it again.
                    seen.Files.Add(key);
                    seen.Hashed[key] = "";
                    if (!Saved(flow, "folder")) { seen.Files.Remove(key); seen.Hashed.Remove(key); skippedTold.Remove(flow.Id + "|" + file.FullName); break; }
                    Tell(flow, "folder", I18n.Of("WORKFLOW_FILE_NAMED_LIKE_RESULT_SKIPPED", $"File {file.Name} có tên giống file kết quả của workflow (.{tgt}.) nên không được chạy. Đổi tên file nếu muốn chạy nó.", file.Name, tgt));
                    changed = true;
                }
                continue;
            }
            if (!LocalPath.Settled(file, size)) continue;
            if (!Room(flow)) break; // queue full: try again next round, before its key is on disk
            if (Bytes(file) is not { } bytes) continue;
            // ran before the state file went back to an older copy (its bytes are known outside the data folder): known again, not run
            if (seen.Ran.Contains(bytes) && !seen.Hashed.ContainsValue(bytes)) { seen.Files.Add(key); seen.Hashed[key] = bytes; size.Remove(file.FullName); changed = true; continue; }
            // the bytes of a file that is known here under another time or name (touched, written over with the same, renamed): known, not run
            var known = seen.Hashed.ContainsValue(bytes);
            // a key from before the bytes were kept, of this name and size, whose bytes were not read yet (one a round, or it was held) or
            // never will be (touched while the app was closed for the update): the same file touched, not run. Its old key is of no file now.
            // Gone from the folder this round with the same size: the same file renamed (one in the cloud only is never read, so never known by its bytes).
            // Not for a file known by its bytes: it is another file, and took the key the renamed one (seen a round later, or listed after it) is known by.
            if (seen.Files.FirstOrDefault(k => !seen.Hashed.ContainsKey(k) && (k.StartsWith($"{file.Name}|{file.Length}|", StringComparison.OrdinalIgnoreCase)
                || !known && seen.Missing.ContainsKey(k) && k.Split('|')[1] == file.Length.ToString(CultureInfo.InvariantCulture))) is { } before)
            {
                known = true;
                seen.Files.Remove(before);
                seen.Missing.Remove(before);
            }
            seen.Files.Add(key);
            seen.Hashed[key] = bytes;
            if (known)
            {
                // under the same name nothing is said (a touch); a copy or a renamed file is said once, or it would be left out without a word
                if (seen.Hashed.FirstOrDefault(h => h.Value == bytes && h.Key != key).Key?.Split('|')[0] is { } twin && !twin.Equals(file.Name, StringComparison.OrdinalIgnoreCase))
                    Tell(flow, "folder", I18n.Of("WORKFLOW_FILE_SAME_BYTES_NOT_RUN_AGAIN", $"File {file.Name} giống hệt file {twin} đã chạy ở thư mục này nên không chạy lại (để không đăng trùng).", file.Name, twin));
                size.Remove(file.FullName);
                changed = true;
                continue;
            }
            if (!Saved(flow, "folder")) { seen.Files.Remove(key); seen.Hashed.Remove(key); break; } // the file starts once its key can be written
            var item = new JsonObject { ["path"] = file.FullName, ["name"] = Path.GetFileNameWithoutExtension(file.Name), ["ext"] = file.Extension.TrimStart('.') };
            if (Start(flow, node.Id, [item], "folder") is null) { seen.Files.Remove(key); seen.Hashed.Remove(key); changed = true; break; } // queue full: try again next round
            size.Remove(file.FullName);
            changed = true;
        }
        // a file known before its bytes were kept (a state file of an older version): one a round is read, so that it is known when it is
        // touched later. None of them runs: its key is known. One that is not on this disk is not read: touched, it is known by its name and size.
        if (files.FirstOrDefault(f => seen.Files.Contains(Key(f)) && !seen.Hashed.ContainsKey(Key(f)) && !unread.Contains(f.FullName) && (f.Attributes & Away) == 0) is { } old)
        {
            if (Bytes(old) is { } bytes) { seen.Hashed[Key(old)] = bytes; changed = true; }
            else unread.Add(old.FullName);
        }
        return changed;
    }
}
