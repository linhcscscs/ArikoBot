using System.Security.Cryptography;
using System.Text;
using System.Text.Json;
using System.Text.Json.Nodes;
using Microsoft.AspNetCore.DataProtection;

/// <summary>Values: the interface's choices by name. Keys: API keys, one per "provider|url" so a key is only offered back for that server.</summary>
public record Prefs(Dictionary<string, string>? Values, Dictionary<string, string>? Keys);

/// <summary>GET /api/prefs: Prefs with the keys masked, and Notice when the store was found damaged (text, code, args as
/// every coded sentence; the page shows it, then sends DELETE /api/prefs/notice).</summary>
public record PrefsReply(Dictionary<string, string> Values, Dictionary<string, string> Keys, I18nText? Notice);

/// <summary>A named AI account (vt-accounts holds a list of them, without keys). Its key is in the slot "acct:{Id}".</summary>
public record AiAccount(string Id, string? Name, string? Refine, string? Rurl, string? Rmodel);

/// <summary>DataDir/prefs.json: what the user chose in the interface; the keys are stored encrypted.</summary>
public sealed class PrefStore(JobRunner runner, IDataProtectionProvider dp)
{
    readonly Lock _gate = new();
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);
    readonly IDataProtector _protector = dp.CreateProtector("VideoTranslator.Prefs");
    string Store => Path.Combine(runner.DataDir, "prefs.json");

    /// <summary>strict: a file that cannot be opened (another program holds it) throws IOException instead of reading as an empty store.
    /// A file that does not parse is never read as an empty store: see Recover.</summary>
    Prefs Load(bool strict = false, bool saving = false)
    {
        string text;
        try
        {
            if (!File.Exists(Store)) return new([], []);
            text = File.ReadAllText(Store);
        }
        catch (IOException) when (!strict) { return new([], []); }
        try { if (JsonSerializer.Deserialize<Prefs>(text, Json) is { } p) return Clean(p); }
        catch (JsonException) { }
        return Recover(text, strict, saving);
    }

    /// <summary>What GET /api/prefs tells the page after a damaged store, until the page says it was shown (Shown).</summary>
    record Damage(string File, int Values, int Keys);
    string DamageNote => Path.Combine(runner.DataDir, "prefs.damaged.json");

    /// <summary>prefs.json does not parse (cut short by a crash, two copies joined by a sync tool, a hand edit): the file is kept
    /// as prefs.json.bad (then prefs.json.2.bad, ...: none is deleted or written over), the store starts again from every
    /// complete value and key before the damage, encrypted keys as they are, and the page is told on its next read.
    /// saving: the write that met it is refused once (IOException with a code), as for any damaged store (SafeFile.Load).
    /// A store that cannot be written: strict throws, otherwise what was salvaged is used for this read only.</summary>
    Prefs Recover(string text, bool strict, bool saving)
    {
        var found = Salvage(Encoding.UTF8.GetBytes(text));
        string kept;
        try
        {
            kept = Keep();
            SafeFile.Write(DamageNote, JsonSerializer.Serialize(new Damage(kept, found.Values!.Count, found.Keys!.Count), Json));
            SafeFile.Write(Store, JsonSerializer.Serialize(found, Json));
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException)
        {
            if (strict) throw new IOException(e.Message, e);
            return found;
        }
        if (!saving) return found;
        string name = Path.GetFileName(Store), stem = kept[..^".bad".Length];
        throw new IOException($"{name} bị hỏng nên chưa lưu được. File cũ được giữ lại thành {stem}.bad; hãy thử lại.").With("FILE_DAMAGED_NOT_SAVED_OLD_KEPT_AS_BAD", name, stem);
    }

    /// <summary>Copies the damaged store beside itself under the first free name and returns that name; the same bytes already
    /// kept (the recovery was interrupted, a sync tool put its copy back) are not kept twice.</summary>
    string Keep()
    {
        var bytes = File.ReadAllBytes(Store);
        for (var n = 1; ; n++)
        {
            var bad = n == 1 ? Store + ".bad" : $"{Store}.{n}.bad";
            if (!File.Exists(bad)) { File.Copy(Store, bad); return Path.GetFileName(bad); }
            if (new FileInfo(bad).Length == bytes.Length && File.ReadAllBytes(bad).AsSpan().SequenceEqual(bytes)) return Path.GetFileName(bad);
        }
    }

    /// <summary>Every complete text pair of "values" and "keys" up to the first place the text stops being JSON.</summary>
    static Prefs Salvage(byte[] utf8)
    {
        Dictionary<string, string> values = [], keys = [];
        try
        {
            var reader = new Utf8JsonReader(utf8, new JsonReaderOptions { AllowTrailingCommas = true, CommentHandling = JsonCommentHandling.Skip });
            Dictionary<string, string>? into = null; // the object being read, of the two
            while (reader.Read())
                if (reader.CurrentDepth == 1 && reader.TokenType == JsonTokenType.PropertyName)
                {
                    var name = reader.GetString();
                    into = "values".Equals(name, StringComparison.OrdinalIgnoreCase) ? values : "keys".Equals(name, StringComparison.OrdinalIgnoreCase) ? keys : null;
                    if (!reader.Read()) break;
                    if (into is null || reader.TokenType != JsonTokenType.StartObject) { into = null; reader.Skip(); }
                }
                else if (reader.CurrentDepth == 2 && reader.TokenType == JsonTokenType.PropertyName && into is not null)
                {
                    var name = reader.GetString()!;
                    if (!reader.Read()) break;
                    if (reader.TokenType == JsonTokenType.String) into[name] = reader.GetString()!;
                    else reader.Skip(); // null or another type: read as not there, like Clean
                }
        }
        catch (Exception e) when (e is JsonException or InvalidOperationException) { } // the damage: what was complete before it stays
        return new(values, keys);
    }

    /// <summary>The notice of a damaged store for the page, or null. Code and args for the page's language.</summary>
    I18nText? Notice()
    {
        try
        {
            if (!File.Exists(DamageNote) || JsonSerializer.Deserialize<Damage>(File.ReadAllText(DamageNote), Json) is not { File: { } file } d) return null;
            return d.Values + d.Keys > 0
                ? I18n.Of("PREFS_DAMAGED_RECOVERED", $"File lưu cài đặt bị hỏng và được giữ lại thành {file}. Đã lấy lại {d.Values} cài đặt và {d.Keys} key API còn đọc được; hãy kiểm tra lại cài đặt và các key API.", file, d.Values.ToString(), d.Keys.ToString())
                : I18n.Of("PREFS_DAMAGED_NOTHING_RECOVERED", $"File lưu cài đặt bị hỏng và được giữ lại thành {file}. Không lấy lại được gì từ nó: hãy đặt lại cài đặt và nhập lại các key API.", file);
        }
        catch (Exception e) when (e is JsonException or IOException or UnauthorizedAccessException) { return null; }
    }

    /// <summary>DELETE /api/prefs/notice: the page showed the notice. The kept file stays.</summary>
    public void Shown() { lock (_gate) File.Delete(DamageNote); }

    /// <summary>A value or key that is null (a hand edit, a sync conflict) is read as not there: every reader takes them as text.</summary>
    static Prefs Clean(Prefs p) => new(p.Values?.Where(v => v.Value is not null).ToDictionary(), p.Keys?.Where(k => k.Value is not null).ToDictionary());

    string Open(string secret)
    {
        try { return _protector.Unprotect(secret); }
        catch (CryptographicException) { return ""; } // copied from another machine or user: type it again
    }

    /// <summary>With the keys readable.</summary>
    public Prefs Read(bool strict = false)
    {
        lock (_gate)
        {
            var p = Load(strict);
            return new(p.Values ?? [], (p.Keys ?? []).ToDictionary(k => k.Key, k => Open(k.Value)));
        }
    }

    /// <summary>Without the keys: nothing is decrypted.</summary>
    public Dictionary<string, string> Values() { lock (_gate) return Load().Values ?? []; }

    /// <summary>What a page sees in place of a saved key; sent back, it means "the saved one".</summary>
    public const string Mask = "********";

    /// <summary>For GET /api/prefs: the keys never leave the server, a page only learns which slots have one.</summary>
    public PrefsReply Masked()
    {
        FirstAccount();
        var p = Read(strict: true); // read as empty, the page would hand its own older copy over (lib/prefs.js loadPrefs)
        lock (_gate) return new(p.Values!, p.Keys!.Where(k => k.Value != "").ToDictionary(k => k.Key, _ => Mask), Notice());
    }

    /// <summary>The key a request uses: one typed in the request as is; the mask or none means the one saved for
    /// provider|url (which holds the key of the account in use, see Merge), or with an account id that account's own key when
    /// its provider and address are these; only for a request from this machine (loopback address and host, as LocalOnly).</summary>
    public string? KeyFor(HttpContext http, string? provider, string? url, string? given, string? account = null)
    {
        if (!string.IsNullOrEmpty(given) && given != Mask) return given;
        if (string.IsNullOrEmpty(provider) || !LocalOnlyAttribute.Here(http)) return "";
        // never pick another account here when a key is refused or out of quota: switching accounts is only ever the user's click
        if (string.IsNullOrEmpty(account)) return Read().Keys!.GetValueOrDefault($"{provider}|{url ?? ""}") ?? "";
        return Account(account) is { } a && a.Refine == provider && (a.Rurl ?? "") == (url ?? "") ? Read().Keys!.GetValueOrDefault(Slot(a.Id)) ?? "" : "";
    }

    /// <summary>The non-secret list of AI accounts; the one in use is vt-settings.racct, and vt-settings keeps its provider,
    /// address and model under the names every page and the server already read (refine, rurl, rmodel).</summary>
    public const string Accounts = "vt-accounts";
    public static string Slot(string account) => "acct:" + account;

    public AiAccount? Account(string id) => Find(Values(), id);

    static AiAccount? Find(Dictionary<string, string> values, string id) => id == "" ? null : List(values)?.FirstOrDefault(a => a.Id == id);

    /// <summary>The accounts as saved; null when there is no list yet or it does not parse (then no key is judged by it).</summary>
    static AiAccount[]? List(Dictionary<string, string> values)
    {
        try { return values.TryGetValue(Accounts, out var v) ? JsonSerializer.Deserialize<AiAccount?[]>(v, Json)?.OfType<AiAccount>().ToArray() : null; }
        catch (JsonException) { return null; }
    }

    static JsonNode? Settings(Dictionary<string, string> values)
    {
        try { return JsonNode.Parse(values.GetValueOrDefault("vt-settings") ?? "null"); }
        catch (JsonException) { return null; }
    }

    /// <summary>The account in use and the provider|url slot it fills; ("", "") when none is, or when the settings name another
    /// provider or address than the account has (a page from before accounts changed them): its key never follows there.</summary>
    static (string Id, string Slot) Active(Dictionary<string, string> values)
    {
        var s = Settings(values) as JsonObject;
        string V(string k) => s?[k]?.ToString() ?? "";
        return V("refine") != "" && Find(values, V("racct")) is { } a && a.Refine == V("refine") && (a.Rurl ?? "") == V("rurl")
            ? (a.Id, $"{V("refine")}|{V("rurl")}") : ("", "");
    }

    /// <summary>Once, for data from before accounts: the provider chosen then becomes the first account, with the same encrypted
    /// key copied to its slot (nothing is decrypted or encrypted again). Runs only while vt-accounts is absent; vt-settings is
    /// left as it is, the page marks the account in use (lib/accounts.js adopt).</summary>
    void FirstAccount()
    {
        lock (_gate)
        {
            var p = Load(); // an unreadable store gives no settings, so nothing is written
            if (p.Values is not { } values || values.ContainsKey(Accounts) || Settings(values) is not JsonObject s) return;
            string V(string k) => s[k]?.ToString() ?? "";
            if (!Crawler.Providers.ContainsKey(V("refine"))) return;
            var id = Guid.NewGuid().ToString("N")[..8];
            values[Accounts] = JsonSerializer.Serialize(new[] { new AiAccount(id, "", V("refine"), V("rurl"), V("rmodel")) }, Json);
            var keys = p.Keys ?? [];
            if (keys.TryGetValue($"{V("refine")}|{V("rurl")}", out var sealedKey)) keys[Slot(id)] = sealedKey;
            try { SafeFile.Write(Store, JsonSerializer.Serialize(new Prefs(values, keys), Json)); }
            catch (IOException) { } // read-only or held by another program: the page still gets its settings, the account is made on a later read
        }
    }

    /// <summary>The data's schema version, set by Migrate: a page (even one still open from 1.x) cannot change it.</summary>
    public const string Schema = "vt-schema";

    /// <summary>The most key slots prefs.json holds.</summary>
    public const int MaxKeys = 50;

    /// <summary>Merges: what is not named stays; an empty key removes it; the mask keeps the saved one. False: a new key did not
    /// fit (MaxKeys) and was left out; the rest is saved.</summary>
    public bool Merge(Prefs change, bool server = false)
    {
        lock (_gate)
        {
            var p = Load(strict: true, saving: true); // an unreadable store is never saved as an empty one: this throws
            Dictionary<string, string> values = p.Values ?? [], keys = p.Keys ?? [];
            var before = Active(values);
            var old = List(values);
            var fitted = true;
            // an account's key goes with every provider|url copy of it (the same encrypted string)
            void Drop(string slot)
            {
                if (keys.Remove(slot, out var gone) && slot.StartsWith("acct:"))
                    foreach (var copy in keys.Where(k => k.Value == gone).Select(k => k.Key).ToList()) keys.Remove(copy);
            }
            bool Given(string slot) => change.Keys?.GetValueOrDefault(slot) is { Length: > 0 } k && k != Mask;
            foreach (var (name, value) in change.Values ?? [])
                if (name.StartsWith("vt-") && name.Length <= 40 && value is not null && (server || name != Schema)) values[name] = value;
            foreach (var (slot, key) in change.Keys ?? [])
                if (key == Mask) continue;
                else if (string.IsNullOrEmpty(key)) Drop(slot);
                else if (slot.Length > 300 || key.Length > 1000) continue;
                else if (!keys.ContainsKey(slot) && keys.Count >= MaxKeys) fitted = false;
                else
                {
                    // a replaced account key takes its lent copies along: an old copy left in a provider|url slot would look like a typed key
                    // and be handed to the next account picked there (see below)
                    if (slot.StartsWith("acct:")) Drop(slot);
                    keys[slot] = _protector.Protect(key);
                }
            // a key is only ever sent to the provider and address it was given for: an account moved to another one loses it, unless
            // this same request gives it a new key (the page clears it too, but a page is not where this can be enforced). An account
            // the old list does not have (or an old list that did not parse) has no known address, so a key already in its slot goes too.
            var now = List(values);
            foreach (var a in now ?? [])
                if (!Given(Slot(a.Id)) && (old?.FirstOrDefault(x => x.Id == a.Id) is not { } o || (o.Refine ?? "") != (a.Refine ?? "") || (o.Rurl ?? "") != (a.Rurl ?? "")))
                    Drop(Slot(a.Id));
            // the account in use lends its key (the same encrypted bytes) to its provider|url slot: every caller that sends the mask,
            // a watched folder and a workflow then get that account's key with no change of theirs
            var (id, legacy) = Active(values);
            // a key typed with no account in use is in the provider|url slot only (no acct:* holds the same encrypted string, as
            // every lent copy does): switching to an account must not drop or overwrite it. The account switched to takes it when
            // it has none (same provider and address, so the key reaches no new server); otherwise it is kept as a new account.
            if (id != "" && (id, legacy) != before && keys.TryGetValue(legacy, out var typed) && !keys.Any(k => k.Key.StartsWith("acct:") && k.Value == typed))
                if (!keys.ContainsKey(Slot(id))) keys[Slot(id)] = typed;
                else
                {
                    var target = Find(values, id)!; // Active found it, so the list parses
                    var list = JsonSerializer.Deserialize<List<AiAccount?>>(values[Accounts], Json)!;
                    var kept = Guid.NewGuid().ToString("N")[..8];
                    list.Add(new AiAccount(kept, "", target.Refine, target.Rurl, ""));
                    values[Accounts] = JsonSerializer.Serialize(list, Json);
                    keys[Slot(kept)] = typed;
                }
            if (id != "" && ((id, legacy) != before || change.Keys?.ContainsKey(Slot(id)) == true))
                if (keys.TryGetValue(Slot(id), out var sealedKey)) keys[legacy] = sealedKey; else keys.Remove(legacy);
            // no account in use any more: the last one's lent copy is withdrawn, a watched folder or workflow no longer gets its key
            if (before.Id != "" && id == "" && keys.TryGetValue(before.Slot, out var lent) && keys.GetValueOrDefault(Slot(before.Id)) == lent)
                keys.Remove(before.Slot);
            // keys of accounts no longer in the list (a delete whose key request was lost, a stale page saving an older list) go, with
            // their lent copies, so such a copy is never taken for a typed key by the rule above; a key this request gives is kept
            if (List(values) is { } listed)
                foreach (var slot in keys.Keys.Where(k => k.StartsWith("acct:") && !listed.Any(a => Slot(a.Id) == k) && !Given(k)).ToList())
                    Drop(slot);
            Directory.CreateDirectory(runner.DataDir);
            SafeFile.Write(Store, JsonSerializer.Serialize(new Prefs(values, keys), Json));
            return fitted;
        }
    }
}
