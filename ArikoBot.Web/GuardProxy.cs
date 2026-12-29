using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;

/// <summary>
/// A forward proxy on 127.0.0.1 for one yt-dlp run: every connection yt-dlp opens, redirects and later lookups included,
/// goes through Crawler.ConnectPublicAsync, the same connect-time rule as the direct download.
/// Takes CONNECT host:port and plain absolute-URI requests for http, asks for a per-run password, and logs nothing.
/// </summary>
public sealed class GuardProxy : IDisposable
{
    const int MaxHead = 16 * 1024;
    readonly TcpListener listener = new(IPAddress.Loopback, 0);
    readonly CancellationTokenSource stop = new();
    readonly byte[] auth;
    volatile bool refused;

    /// <summary>Pass to yt-dlp as --proxy. Holds the password: never log it.</summary>
    public string Url { get; }
    /// <summary>True once a connection to this machine or the local network was refused.</summary>
    public bool Refused => refused;

    GuardProxy()
    {
        var token = Convert.ToHexString(RandomNumberGenerator.GetBytes(16)).ToLowerInvariant();
        auth = Encoding.ASCII.GetBytes("Basic " + Convert.ToBase64String(Encoding.ASCII.GetBytes("vt:" + token)));
        listener.Start();
        Url = $"http://vt:{token}@127.0.0.1:{((IPEndPoint)listener.LocalEndpoint).Port}";
        _ = AcceptLoop();
    }

    public static GuardProxy Start() => new();

    public void Dispose()
    {
        stop.Cancel(); // ends the open tunnels too
        listener.Stop();
    }

    async Task AcceptLoop()
    {
        while (!stop.IsCancellationRequested)
        {
            Socket client;
            try { client = await listener.AcceptSocketAsync(stop.Token); }
            catch { return; }
            _ = Serve(client);
        }
    }

    async Task Serve(Socket client)
    {
        Socket? upstream = null;
        try
        {
            using var _ = client;
            if (client.RemoteEndPoint is not IPEndPoint { Address: var from } || !IPAddress.IsLoopback(from)) return;
            using var head = CancellationTokenSource.CreateLinkedTokenSource(stop.Token);
            head.CancelAfter(TimeSpan.FromSeconds(30));
            var (lines, rest) = await ReadHead(client, head.Token);
            if (lines is null) return;
            var parts = lines[0].Split(' ');
            if (parts.Length != 3) { await Reply(client, "400 Bad Request"); return; }
            var authLine = lines.Skip(1).FirstOrDefault(l => l.StartsWith("Proxy-Authorization:", StringComparison.OrdinalIgnoreCase));
            var given = Encoding.ASCII.GetBytes(authLine?["Proxy-Authorization:".Length..].Trim() ?? "");
            if (!CryptographicOperations.FixedTimeEquals(given, auth))
            {
                await Reply(client, "407 Proxy Authentication Required", "Proxy-Authenticate: Basic realm=\"vt\"\r\n");
                return;
            }

            string host; int port; byte[] first;
            if (parts[0] == "CONNECT")
            {
                if (!Uri.TryCreate("tcp://" + parts[1], UriKind.Absolute, out var at) || at.Port <= 0 || at.UserInfo != "") { await Reply(client, "400 Bad Request"); return; }
                (host, port, first) = (at.IdnHost, at.Port, rest);
            }
            else if (Uri.TryCreate(parts[1], UriKind.Absolute, out var url) && url.Scheme == "http" && url.UserInfo == "")
            {
                (host, port) = (url.IdnHost, url.Port);
                // origin-form to the server, without the proxy's own headers; one request per connection
                var sb = new StringBuilder($"{parts[0]} {url.PathAndQuery} {parts[2]}\r\n");
                foreach (var l in lines.Skip(1))
                    if (!l.StartsWith("Proxy-", StringComparison.OrdinalIgnoreCase) && !l.StartsWith("Connection:", StringComparison.OrdinalIgnoreCase)
                        && !l.StartsWith("Keep-Alive:", StringComparison.OrdinalIgnoreCase)) sb.Append(l).Append("\r\n");
                sb.Append("Connection: close\r\n\r\n");
                first = [.. Encoding.Latin1.GetBytes(sb.ToString()), .. rest];
            }
            else { await Reply(client, "400 Bad Request"); return; }

            using (var connect = CancellationTokenSource.CreateLinkedTokenSource(stop.Token))
            {
                connect.CancelAfter(TimeSpan.FromSeconds(30));
                try { upstream = await Crawler.ConnectPublicAsync(host, port, false, connect.Token); }
                catch when (!stop.IsCancellationRequested) { await Reply(client, "502 Bad Gateway"); return; }
            }
            if (upstream is null) { refused = true; await Reply(client, "403 Forbidden"); return; }

            if (parts[0] == "CONNECT") await Reply(client, "200 Connection established", close: false);
            if (first.Length > 0) await upstream.SendAsync(first, SocketFlags.None, stop.Token);
            using var a = new NetworkStream(client, false);
            using var b = new NetworkStream(upstream, false);
            using var done = CancellationTokenSource.CreateLinkedTokenSource(stop.Token);
            await Task.WhenAny(a.CopyToAsync(b, done.Token), b.CopyToAsync(a, done.Token));
            done.Cancel();
        }
        catch { } // a broken connection ends only itself
        finally { upstream?.Dispose(); }
    }

    /// <summary>The request line and headers (Latin-1, as sent) and whatever bytes came after them.</summary>
    static async Task<(string[]? Lines, byte[] After)> ReadHead(Socket s, CancellationToken ct)
    {
        var buf = new byte[MaxHead];
        var n = 0;
        while (n < buf.Length)
        {
            var got = await s.ReceiveAsync(buf.AsMemory(n), SocketFlags.None, ct);
            if (got == 0) return (null, []);
            n += got;
            var end = buf.AsSpan(0, n).IndexOf("\r\n\r\n"u8);
            if (end >= 0) return (Encoding.Latin1.GetString(buf, 0, end).Split("\r\n"), buf[(end + 4)..n]);
        }
        return (null, []);
    }

    static Task Reply(Socket s, string status, string headers = "", bool close = true) =>
        s.SendAsync(Encoding.ASCII.GetBytes($"HTTP/1.1 {status}\r\n{headers}{(close ? "Content-Length: 0\r\nConnection: close\r\n" : "")}\r\n"), SocketFlags.None);
}
