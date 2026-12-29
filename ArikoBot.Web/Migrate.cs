using System.Text.Json;
using Microsoft.Data.Sqlite;

/// <summary>
/// 1.x data to 2.0 (docs/ke-hoach-2.0.md 4.3), once, before the server starts its services: first a backup of the data
/// by the same code as Settings > Backup, then the schema marker in prefs.json, store.db and agent.db. Document formats do not change.
/// </summary>
public static class Migrate
{
    public const int Version = 2;
    /// <summary>For /api/config: the schema the data is at, and the backup this start wrote (null if none).</summary>
    public static int Schema { get; private set; } = 1;
    public static string? Backup { get; private set; }

    // what a 1.x install leaves in the data folder; env/ and use-machine can come from the installer alone
    static readonly string[] OldData = ["prefs.json", "store.db", "agent.db", "bots.json", "limits.json", "social"];

    public static void Run(IServiceProvider sp, ILogger log)
    {
        var runner = sp.GetRequiredService<JobRunner>();
        var prefs = sp.GetRequiredService<PrefStore>();
        var dir = runner.DataDir;
        if (int.TryParse(prefs.Values().GetValueOrDefault(PrefStore.Schema), out var at) && at >= Version) { Schema = at; SeedSkills(dir); return; } // an install already at this schema still seeds the built-in skills (below) once
        if (OldData.Any(n => Path.Exists(Path.Combine(dir, n))))
        {
            var target = Path.Combine(dir, $"backup-1.x-{DateTime.Now:yyyy-MM-dd}.zip");
            try
            {
                // all but keys and tokens (workflow webhook tokens and HTTP headers included, as every backup without a password):
                // those need a password, and nothing below touches them, so prefs.json keeps them as they are; restoring this file
                // onto this machine keeps them too (BackupController.Apply)
                var data = ActivatorUtilities.CreateInstance<BackupController>(sp).Collect(new(["settings", "workflow", "skills", "agents", "agentData", "limits", "affiliate", "bots"], null));
                // the first backup is the one of the 1.x data. A start that wrote it but not the marker (closed in between, a store that
                // cannot be written) has let this version work on the data since: a later start keeps that file, it does not put
                // the data as changed since in its place
                // (one that cannot be read as a backup, cut short or emptied by a power cut or a sync tool, is no copy of the 1.x data)
                // (one that cannot be opened now, held by another program or not ours to read, does not hide a whole one after it; when
                // none is whole it may be the only copy of the 1.x data: nothing is written in its place, the next start tries again)
                string? first = null;
                System.Runtime.ExceptionServices.ExceptionDispatchInfo? shut = null;
                foreach (var file in Directory.EnumerateFiles(dir, "backup-1.x-*.zip").Order())
                {
                    try { if (Whole(file)) { first = file; break; } }
                    catch (Exception e) when (e is IOException or UnauthorizedAccessException) { shut ??= System.Runtime.ExceptionServices.ExceptionDispatchInfo.Capture(e); }
                }
                if (first is not null) Backup = target = first;
                else if (shut is not null) shut.Throw();
                else
                {
                    sp.GetRequiredService<BackupFiles>().Write(target, JsonSerializer.SerializeToUtf8Bytes(data, new JsonSerializerOptions(JsonSerializerDefaults.Web)), []);
                    Backup = target;
                }
                log.LogInformation("1.x data backed up to {Path}", target);
            }
            catch (Exception e)
            {
                // nothing changed: the next start tries again
                log.LogError(e, "1.x data not migrated: the backup to {Path} failed", target);
                return;
            }
        }
        try
        {
            foreach (var db in new[] { "store.db", "agent.db" }) Mark(Path.Combine(dir, db));
            SeedSkills(dir);
            prefs.Merge(new(new() { [PrefStore.Schema] = Version.ToString() }, null), server: true); // last: it says the rest is done
            Schema = Version;
        }
        catch (Exception e) when (e is SqliteException or IOException or UnauthorizedAccessException)
        {
            log.LogError(e, "Schema marker not set in {Dir}; backup: {Path}", dir, Backup ?? "none");
        }
    }

    static bool Whole(string file)
    {
        // data.json against its SHA-256 too: an archive that opens and lists every entry at its size, with damaged bytes inside, restores nothing
        try { using var zip = System.IO.Compression.ZipFile.OpenRead(file); BackupFiles.Verify(zip, BackupFiles.Read(zip), []); return true; }
        // a file held by another program (a sync tool, an antivirus) or not ours to read is no proof it is broken: that throws, the next start tries again
        catch (Exception e) when (e is InvalidDataException or JsonException or EndOfStreamException) { return false; }
    }

    static void Mark(string file)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(file)!);
        using var db = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = file, Pooling = false }.ToString());
        db.Open();
        using var c = db.CreateCommand();
        c.CommandText = $"CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL); INSERT INTO meta(key, value) VALUES('version', '{Version}') ON CONFLICT(key) DO UPDATE SET value = excluded.value";
        c.ExecuteNonQuery();
    }

    /// <summary>
    /// The built-in skills for the default agent, seeded once per install: each skill leaves its own marker ('seed:&#60;id&#62;' in
    /// agent.db meta) behind, so a skill the user later edits or deletes stays that way forever, while a skill this list gains in a
    /// later version reaches old installs at their next start — their databases carry no marker for it yet. Runs on every start, also
    /// the schema-2 early return: an install whose database was held by another program at seed time gets the skills at the next
    /// start. At migration time the Agent service has not opened its database yet, so agent.db and these tables are created here
    /// with the same schema Agent.Open uses.
    /// </summary>
    static readonly (string Id, string Name, string Text)[] BuiltinSkills =
    [
        ("analyze-remake", "Dựng lại từ phân tích cảnh", AnalyzeText), // i18n: word list
        ("one-shot-video", "Một lệnh → video", OneShotText), // i18n: word list
    ];

    const string AnalyzeText = @"You are a remix agent for **F4 Analyze**.

## Goal
Given a scene breakdown from the analyze module, create a new video using existing app blocks (compose, voice, shorts).

## Workflow

1. **Read the analysis**: Each scene has a type (real/ai/code), description, and confidence score. Low-confidence scenes may be unreliable.

2. **Plan the remake**: For each scene, suggest how to rebuild it:
   - Type ""real"" → compose template matching style, voice-over in Vietnamese, optional clip cut
   - Type ""ai"" → replace with a custom composition or use AI image/video generation
   - Type ""code"" → screen recording workflow with voice explanation
   - ""uncertain"" scenes → flag for manual review before auto-remaking

3. **Build with workflow blocks** (in order):
   - `set` node: store target resolution, language, tone
   - `voice` or `translate` block: generate Vietnamese audio track
   - `compose` node: render HTML templates matched to scene types
   - `reframe` node: adjust aspect ratio for platform (9:16 / 16:9 / 1:1)
   - `social` node: schedule posts to chosen platforms
   - `write` node: save metadata for each scene

4. **Output**: A list of scenes ready for remake, each with its recommended blocks, plus a consolidated JSON manifest.

## Rules
- Never call external services directly; use only the compose engine, voice engine, and social scheduler.
- If a scene is too short (< 2s), merge with the next one.
- Always output timestamps aligned with the original video.
- If the user says ""quick"", skip classification and use all real-type defaults.";

    // F5 (docs/ke-hoach-2.1.md): only a text skill coordinating the blocks that already exist — no new infrastructure. It names
    // nothing but real actions of the AgentActions catalogue, and agent_actions_test checks every backticked id against that
    // catalogue, so the text cannot drift away from what an agent may actually propose.
    const string OneShotText =
        """
        You are the **one-command video** agent. The user asks in one sentence for a finished video; you break the ask into the app's real blocks — source → translate → voice → compose → publish — and propose them one at a time.

        ## The chain

        1. **Source**
           - a link to translate → `translate_link` (url, target language)
           - a file in the import or export folder → `translate_file` (path, target language)
           - only fetch a video, no translation → `download_video` (url)
        2. **Voice** — a line to read aloud (a narration, a translated caption) → `read_script` (text up to 5000 characters, language)
        3. **Finish** — the jobs section lists jobs but never shows their ids: you know a 12-hex id only from your own history (the action line that answers an approved proposal carries the id the job started with) or from a page whose context the user shares (it names the job picked there). When a finished job has no id you know, ask the user to open its page and allow the context instead of guessing. With an id of a job that finished:
           - short clips from a translated job (cuts run on its subtitles, so a plain download cannot be cut) → `open_clips` (job)
           - a cover image → `open_thumbnail` (job)
           - a saved pipeline → `run_workflow` (name). A workflow that posts, notifies, calls the web, writes files, spends cloud AI or opens pages is refused for an agent: tell the user to run it by hand, or offer `open_page` (page workflow).
        4. **Publish** — `open_post` (title, description): it fills the Post page in and the user reviews and presses the button. Nothing you do ever posts by itself.

        ## Rules

        - One proposal per answer, and the user approves each one. Wait for their decision before the next step.
        - Never claim a step is done because you proposed it. Read the jobs section and say what is there; build the next step only on a job that finished.
        - Ask for what is missing (the link, the file, the target language) instead of guessing: a refused proposal helps nobody.
        - If the user wants it quick, stop after the translation job: no clips, no cover, no post.
        """;

    static void SeedSkills(string dataDir)
    {
        try
        {
            using var db = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = Path.Combine(dataDir, "agent.db"), Pooling = false }.ToString());
            db.Open(); // sqlite creates the file when it is missing, which is exactly the fresh-install case
            using var c = db.CreateCommand();
            c.CommandText = """
                CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS skill(agent TEXT NOT NULL, id TEXT NOT NULL, name TEXT NOT NULL, text TEXT NOT NULL, PRIMARY KEY(agent, id));
                """;
            c.ExecuteNonQuery();
            foreach (var (id, name, text) in BuiltinSkills)
            {
                c.CommandText = "SELECT 1 FROM meta WHERE key = @k";
                c.Parameters.Clear();
                c.Parameters.AddWithValue("@k", "seed:" + id);
                if (c.ExecuteScalar() is not null) continue; // this install got its one copy of that skill already: what happened to it since is the user's
                using var tx = db.BeginTransaction(); // skill row and marker land together or not at all: a copy the user deletes between two starts must not rise again
                c.Transaction = tx;
                c.CommandText = """
                    INSERT INTO skill(agent, id, name, text) VALUES('main', @id, @name, @text) ON CONFLICT(agent, id) DO NOTHING;
                    INSERT INTO meta(key, value) VALUES(@k, '1') ON CONFLICT(key) DO NOTHING;
                    """;
                c.Parameters.Clear();
                c.Parameters.AddWithValue("@id", id);
                c.Parameters.AddWithValue("@name", name);
                c.Parameters.AddWithValue("@text", text);
                c.Parameters.AddWithValue("@k", "seed:" + id);
                c.ExecuteNonQuery();
                tx.Commit();
                c.Transaction = null;
            }
        }
        catch (Exception e) when (e is SqliteException or IOException or UnauthorizedAccessException)
        {
            // the database is held by another program or not ours to write: nothing changed, the next start seeds it
        }
    }
}
