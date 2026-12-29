using System.Text.RegularExpressions;
using Microsoft.AspNetCore.Mvc;

public record ProductPageRequest(string Url);

/// <summary>"Video sản phẩm": pictures + selling text -> short video (ProductVideos.cs). Everything runs on this machine.</summary>
[ApiController, Route("api/product-videos"), LocalOnly]
public class ProductVideosController(JobRunner runner, SetupService setup, IConfiguration cfg) : ControllerBase
{
    public class ProductVideoForm
    {
        public List<IFormFile> Pictures { get; set; } = [];
        public IFormFile? Music { get; set; }
        // string?: an empty form field binds as null, and the page always sends these three
        public string? Title { get; set; }
        public string? Text { get; set; }            // one line per picture (or more: they are grouped)
        public string Format { get; set; } = "9:16"; // 9:16 | 1:1 | 16:9
        public string Seconds { get; set; } = "3";   // per picture when there is no voice; a string: form numbers bind by the server culture, "2.5" must not depend on it
        public string? Tts { get; set; }             // "" (no voice) | sapi | piper
        public string? Voice { get; set; }
        public string Lang { get; set; } = "vi";
    }

    bool AllowPrivate => cfg["VideoTranslator:Download:AllowPrivate"] == "true"; // tests with a local fake site only

    [HttpPost, RequestSizeLimit(250_000_000), RequestFormLimits(MultipartBodyLengthLimit = 250_000_000)]
    public async Task<IActionResult> Create([FromForm] ProductVideoForm f)
    {
        if (setup.State != "ready") return I18n.Reply(503, setup.MessageInfo);
        string title = (f.Title ?? "").Trim(), text = f.Text ?? "", tts = f.Tts ?? "";
        if (f.Pictures.Count is < ProductVideo.MinPictures or > ProductVideo.MaxPictures)
            return I18n.Bad("ADD_2_12_PICTURES", $"Thêm {ProductVideo.MinPictures}–{ProductVideo.MaxPictures} ảnh sản phẩm", ProductVideo.MinPictures.ToString(), ProductVideo.MaxPictures.ToString());
        // "2,5" is how a Vietnamese user types 2.5; "NaN" parses as a double and passes every comparison
        if (f.Format is not ("9:16" or "1:1" or "16:9") || !double.TryParse((f.Seconds ?? "").Replace(',', '.'), System.Globalization.NumberStyles.Float, System.Globalization.CultureInfo.InvariantCulture, out var seconds)
            || !double.IsFinite(seconds) || seconds is < 1.5 or > 10 || tts is not ("" or "sapi" or "piper")
            || !Regex.IsMatch(f.Lang, @"^[a-z]{2,3}(-[A-Za-z]{2,4})?$") || (f.Voice is { Length: > 0 } v && !Regex.IsMatch(v, @"^[\w.\-]{1,100}$")))
            return I18n.Bad("INVALID_OPTION", "Tuỳ chọn không hợp lệ");
        if (tts == "piper" && string.IsNullOrEmpty(f.Voice)) return I18n.Bad("PIPER_NEEDS_VOICE_NAME_ONNX_FILE", "Piper cần tên giọng hoặc file .onnx");
        var lines = text.Split('\n').Select(l => l.Trim()).Where(l => l != "").ToArray();
        if (title.Length + text.Length > ProductVideo.MaxTextChars || lines.Append(title).Any(l => l.Length > ProductVideo.MaxLineChars))
            return I18n.Bad("PRODUCT_TEXT_TOO_LONG", $"Lời quá dài: tối đa {ProductVideo.MaxLineChars} ký tự mỗi dòng, {ProductVideo.MaxTextChars} ký tự tất cả", ProductVideo.MaxLineChars.ToString(), ProductVideo.MaxTextChars.ToString());
        if (f.Music is { Length: > ProductVideo.MaxMusicBytes }) return I18n.Bad("MUSIC_FILE_TOO_LARGE", "File nhạc quá lớn (tối đa 50 MB)");
        if (f.Music is not null && !Regex.IsMatch(Path.GetExtension(f.Music.FileName).ToLowerInvariant(), @"^\.(mp3|wav|m4a|aac|ogg|flac)$"))
            return I18n.Bad("MUSIC_MP3_WAV_M4A_AAC_OGG_FLAC", "Nhạc nền: file .mp3, .wav, .m4a, .aac, .ogg hoặc .flac");
        if (f.Music is not null) // by what it holds, before anything is stored: the name alone lets a list of files in
        {
            var start = new byte[JobRunner.MediaHead];
            int read;
            await using (var s = f.Music.OpenReadStream()) read = JobRunner.ReadHead(s, start);
            if (JobRunner.MediaKind(start.AsSpan(0, read), Path.GetExtension(f.Music.FileName)) is null) return I18n.Bad(JobRunner.NotMedia());
        }

        var jid = Guid.NewGuid().ToString("N")[..12];
        var dir = Path.Combine(runner.DataDir, jid);
        Directory.CreateDirectory(dir);
        var pictures = new List<string>();
        for (int i = 0; i < f.Pictures.Count; i++)
        {
            var pic = f.Pictures[i];
            var head = new byte[Math.Min(pic.Length, ProductVideo.PictureHead)];
            int got;
            await using (var s = pic.OpenReadStream()) got = await s.ReadAtLeastAsync(head, head.Length, false);
            var (kind, pixels) = ProductVideo.Picture(head.AsSpan(0, got));
            if (pic.Length > ProductVideo.MaxPictureBytes || kind is not { } ext)
            {
                Directory.Delete(dir, true); // nothing will own the upload
                return pic.Length > ProductVideo.MaxPictureBytes ? I18n.Bad("PICTURE_TOO_LARGE", $"Ảnh “{pic.FileName}” quá lớn (tối đa 15 MB)", pic.FileName)
                    : pixels ? I18n.Bad("PICTURE_HAS_TOO_MANY_PIXELS", $"Ảnh “{pic.FileName}” có quá nhiều điểm ảnh (tối đa {ProductVideo.MaxPixels / 1_000_000} triệu)", pic.FileName, (ProductVideo.MaxPixels / 1_000_000).ToString())
                    : I18n.Bad("FILE_IS_NOT_A_PICTURE", $"“{pic.FileName}” không phải ảnh (JPG, PNG, WEBP, GIF, BMP)", pic.FileName);
            }
            var to = Path.Combine(dir, $"p{i + 1:00}{ext}");
            await using (var o = System.IO.File.Create(to)) await pic.CopyToAsync(o);
            pictures.Add(to);
        }
        string? music = null;
        if (f.Music is not null)
        {
            music = Path.Combine(dir, "music" + Path.GetExtension(f.Music.FileName).ToLowerInvariant());
            await using var o = System.IO.File.Create(music);
            await f.Music.CopyToAsync(o);
        }
        var job = runner.StartProductVideo(jid, pictures, music, new(title, lines, f.Format, seconds, tts, tts == "" ? null : f.Voice, f.Lang));
        return Ok(new { job.Id });
    }

    /// <summary>A product page's pictures (og:image, JSON-LD Product.image, large &lt;img&gt;), fetched here so the page can show and upload them.</summary>
    [HttpPost("page"), RequestSizeLimit(10_000)]
    public async Task<IActionResult> Page(ProductPageRequest r)
    {
        if (!Crawler.IsWebUrl(r.Url ?? "", out var url)) return I18n.Bad("ENTER_PRODUCT_PAGE_LINK", "Dán link trang sản phẩm (http/https)");
        using var http = ProductVideo.Client(AllowPrivate);
        using var stop = CancellationTokenSource.CreateLinkedTokenSource(HttpContext.RequestAborted);
        stop.CancelAfter(TimeSpan.FromMinutes(2));
        try
        {
            if (await ProductVideo.Get(http, url, 2_000_000, stop.Token) is not { } page || !page.Type.Contains("html"))
                return I18n.Bad("PAGE_GIVES_NO_PICTURES", "Trang này không cho ảnh sản phẩm nào: tải ảnh lên thay thế");
            var html = System.Text.Encoding.UTF8.GetString(page.Body);
            var row = Crawler.Extract(page.Url.AbsoluteUri, html);
            var images = new List<object>();
            foreach (var src in ProductVideo.PageImages(page.Url, html))
                try
                {
                    if (await ProductVideo.Get(http, new Uri(src), (int)ProductVideo.MaxProposedBytes, stop.Token) is not { } img) continue;
                    if (ProductVideo.ImageExt(img.Body) is not { } ext) continue;
                    images.Add(new { url = src, data = $"data:image/{(ext == ".jpg" ? "jpeg" : ext[1..])};base64,{Convert.ToBase64String(img.Body)}" });
                }
                catch (Exception e) when (e is HttpRequestException or TaskCanceledException && !stop.IsCancellationRequested) { } // one broken picture does not lose the others
            if (images.Count == 0) return I18n.Bad("PAGE_GIVES_NO_PICTURES", "Trang này không cho ảnh sản phẩm nào: tải ảnh lên thay thế");
            return Ok(new { page = page.Url.AbsoluteUri, row.Title, row.Description, row.Price, images });
        }
        catch (Exception e) when (!HttpContext.RequestAborted.IsCancellationRequested)
        {
            var err = I18n.From(e);
            return err.Code is null ? I18n.Bad("COULD_NOT_READ_PAGE", $"Không đọc được trang: {e.Message}", e.Message) : I18n.Bad(err);
        }
    }
}
