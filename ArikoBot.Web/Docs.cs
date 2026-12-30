using System.Text.Json;
using Microsoft.Data.Sqlite;

/// <summary>
/// A small local document store (one SQLite file in the data folder): collections of JSON documents by id, the shape a
/// Mongo-like server can take over later. A file that is there but cannot be read stops the call (IOException):
/// it is never treated as empty and written over.
/// </summary>
public class Docs(string file)
{
    static readonly JsonSerializerOptions Json = new(JsonSerializerDefaults.Web);

    T Use<T>(Func<SqliteConnection, T> run)
    {
        try
        {
            Directory.CreateDirectory(Path.GetDirectoryName(file)!);
            using var db = new SqliteConnection(new SqliteConnectionStringBuilder { DataSource = file, Pooling = false }.ToString());
            db.Open();
            // what is deleted or replaced is wiped from the file: a removed bot's token must not stay readable in it
            Run(db, "PRAGMA secure_delete = ON; CREATE TABLE IF NOT EXISTS doc(collection TEXT NOT NULL, id TEXT NOT NULL, json TEXT NOT NULL, PRIMARY KEY(collection, id))");
            return run(db);
        }
        catch (Exception e) when (e is SqliteException or JsonException)
        {
            throw new IOException($"Không đọc được {Path.GetFileName(file)} nên chưa lưu gì; file được giữ nguyên.", e).With("COULD_NOT_READ_STORE_NOTHING_SAVED", Path.GetFileName(file));
        }
    }

    static int Run(SqliteConnection db, string sql, SqliteTransaction? tx, params object[] args)
    {
        using var c = db.CreateCommand();
        c.Transaction = tx;
        c.CommandText = sql;
        for (int i = 0; i < args.Length; i++) c.Parameters.AddWithValue("$" + i, args[i]);
        return c.ExecuteNonQuery();
    }

    static int Run(SqliteConnection db, string sql, params object[] args) => Run(db, sql, null, args);

    /// <summary>In the order they were first put, with an optional SQL row limit.</summary>
    public List<T> List<T>(string collection, int? limit = null) => Use(db =>
    {
        using var c = db.CreateCommand();
        c.CommandText = limit is > 0
            ? "SELECT json FROM doc WHERE collection = $0 ORDER BY rowid LIMIT $1"
            : "SELECT json FROM doc WHERE collection = $0 ORDER BY rowid";
        c.Parameters.AddWithValue("$0", collection);
        if (limit is > 0) c.Parameters.AddWithValue("$1", limit.Value);
        using var r = c.ExecuteReader();
        var list = new List<T>();
        while (r.Read()) list.Add(JsonSerializer.Deserialize<T>(r.GetString(0), Json) ?? throw new JsonException("null"));
        return list;
    });

    /// <summary>Number of documents in a collection without deserializing their JSON payloads.</summary>
    public int Count(string collection) => Use(db =>
    {
        using var c = db.CreateCommand();
        c.CommandText = "SELECT COUNT(*) FROM doc WHERE collection = $0";
        c.Parameters.AddWithValue("$0", collection);
        return Convert.ToInt32(c.ExecuteScalar());
    });

    /// <summary>One top-level text field of every document, without reading the documents themselves into memory.</summary>
    public List<string> Field(string collection, string name, int? limit = null) => Use(db =>
    {
        using var c = db.CreateCommand();
        c.CommandText = limit is > 0
            ? "SELECT json_extract(json, $1) FROM doc WHERE collection = $0 ORDER BY rowid LIMIT $2"
            : "SELECT json_extract(json, $1) FROM doc WHERE collection = $0 ORDER BY rowid";
        c.Parameters.AddWithValue("$0", collection);
        c.Parameters.AddWithValue("$1", "$." + name);
        if (limit is > 0) c.Parameters.AddWithValue("$2", limit.Value);
        using var r = c.ExecuteReader();
        var list = new List<string>();
        while (r.Read()) if (!r.IsDBNull(0)) list.Add(r.GetString(0));
        return list;
    });

    public T? Get<T>(string collection, string id) where T : class => Use(db =>
    {
        using var c = db.CreateCommand();
        c.CommandText = "SELECT json FROM doc WHERE collection = $0 AND id = $1";
        c.Parameters.AddWithValue("$0", collection);
        c.Parameters.AddWithValue("$1", id);
        return c.ExecuteScalar() is string json ? JsonSerializer.Deserialize<T>(json, Json) ?? throw new JsonException("null") : null;
    });

    public void Put<T>(string collection, string id, T doc) => Use(db =>
        Run(db, "INSERT INTO doc(collection, id, json) VALUES($0, $1, $2) ON CONFLICT(collection, id) DO UPDATE SET json = $2", collection, id, JsonSerializer.Serialize(doc, Json)));

    /// <summary>Puts many documents in one transaction: all are written or none (and one disk sync, not one per document).</summary>
    public void PutMany<T>(string collection, IEnumerable<(string Id, T Doc)> docs) => Use(db =>
    {
        using var t = db.BeginTransaction();
        using var c = db.CreateCommand();
        c.Transaction = t;
        c.CommandText = "INSERT INTO doc(collection, id, json) VALUES($0, $1, $2) ON CONFLICT(collection, id) DO UPDATE SET json = $2";
        c.Parameters.AddWithValue("$0", collection);
        var (id, json) = (c.Parameters.Add("$1", SqliteType.Text), c.Parameters.Add("$2", SqliteType.Text));
        foreach (var d in docs) { id.Value = d.Id; json.Value = JsonSerializer.Serialize(d.Doc, Json); c.ExecuteNonQuery(); }
        t.Commit();
        return 0;
    });

    public void Delete(string collection, string id) => Use(db => Run(db, "DELETE FROM doc WHERE collection = $0 AND id = $1", collection, id));

    /// <summary>Adds a document and keeps only the newest ones of its collection.</summary>
    public void Append<T>(string collection, string id, T doc, int keep) => Use(db =>
    {
        using var t = db.BeginTransaction();
        Run(db, "INSERT INTO doc(collection, id, json) VALUES($0, $1, $2) ON CONFLICT(collection, id) DO UPDATE SET json = $2", t, collection, id, JsonSerializer.Serialize(doc, Json));
        var deleted = Run(db, "DELETE FROM doc WHERE collection = $0 AND rowid NOT IN (SELECT rowid FROM doc WHERE collection = $0 ORDER BY rowid DESC LIMIT $1)", t, collection, keep);
        t.Commit();
        return deleted;
    });

    public void Clear(string collection) => Use(db => Run(db, "DELETE FROM doc WHERE collection = $0", collection));
}
