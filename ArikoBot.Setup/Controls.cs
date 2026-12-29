using System.Drawing.Drawing2D;

// The four owner-drawn pieces of the installer, kept tiny on purpose: no new package (the exe is a single-file publish),
// no native DLL, only System.Drawing. Every size is logical px scaled by the form (device px = logical * DeviceDpi / 96).

/// <summary>A card: rounded panel surface with a hairline border, like the web's .card.</summary>
sealed class CardPanel : Panel
{
    public AriesTheme? Theme;
    public CardPanel() { DoubleBuffered = true; SetStyle(ControlStyles.ResizeRedraw, true); }
    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        var r = new RectangleF(0.5f, 0.5f, Width - 2f, Height - 2f);
        using var path = Round(r, 10 * (DeviceDpi / 96f)); // every repaint made one of these: undisposed paths leak GDI+ handles (review P1-1)
        using var fill = new SolidBrush(Theme?.Panel ?? SystemColors.Window);
        using var pen = new Pen(Theme?.Line ?? SystemColors.ControlDark, 1f);
        g.FillPath(fill, path);
        g.DrawPath(pen, path);
        base.OnPaint(e);
    }
    internal static GraphicsPath Round(RectangleF r, float radius)
    {
        float d = radius * 2;
        var p = new GraphicsPath();
        p.AddArc(r.X, r.Y, d, d, 180, 90);
        p.AddArc(r.Right - d, r.Y, d, d, 270, 90);
        p.AddArc(r.Right - d, r.Bottom - d, d, d, 0, 90);
        p.AddArc(r.X, r.Bottom - d, d, d, 90, 90);
        p.CloseFigure();
        return p;
    }
}

/// <summary>A progress bar in the app's fire gradient instead of the Win32 green, 8 logical px on a thin track.</summary>
sealed class FireProgressBar : Control
{
    public AriesTheme? Theme;
    int value, maximum = 100;
    public bool Busy; // an indeterminate shimmer for phases that cannot be measured (stopping the app, backups)
    readonly System.Windows.Forms.Timer shimmer = new() { Interval = 33 };
    float phase;

    public FireProgressBar()
    {
        DoubleBuffered = true;
        Height = 8;
        shimmer.Tick += (_, _) => { phase = (phase + 0.012f) % 1f; Invalidate(); };
    }

    [System.ComponentModel.Browsable(false), System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public int Maximum { get => maximum; set { maximum = Math.Max(1, value); this.value = Math.Clamp(this.value, 0, maximum); Update(); } }
    [System.ComponentModel.Browsable(false), System.ComponentModel.DesignerSerializationVisibility(System.ComponentModel.DesignerSerializationVisibility.Hidden)]
    public int Value
    {
        get => value;
        set { this.value = Math.Clamp(value, 0, maximum); if (!Busy) Invalidate(); }
    }
    void Update() => Invalidate();

    public void SetBusy(bool on)
    {
        Busy = on;
        if (on && SystemInformation.UIEffectsEnabled) shimmer.Start(); else { shimmer.Stop(); Invalidate(); } // reduced motion keeps the still block
    }
    protected override void Dispose(bool disposing) { if (disposing) shimmer.Dispose(); base.Dispose(disposing); }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        float s = DeviceDpi / 96f;
        float h = Math.Max(4f * s, Math.Min(Height, 6f * s));   // a real 4–6 logical px bar at any DPI, not 4 device px (review P1-3)
        float y = (Height - h) / 2f, rad = h / 2f;
        var full = new RectangleF(0.5f, y, Math.Max(Width - 1f, h), h);
        using (var trackPath = CardPanel.Round(full, rad))
        using (var track = new SolidBrush(Theme?.Line ?? SystemColors.ControlDark)) g.FillPath(track, trackPath); // a rounded rail, not an ellipse, and not the panel colour
        var r = new RectangleF(full.X, y, full.Width * (Busy ? 0.24f : (float)value / maximum), h);
        if (Busy) r.X = full.X + (full.Width - r.Width) * phase;
        if (r.Width < h) return;
        using var path = CardPanel.Round(r, rad);
        var t = Theme;
        using Brush brush = t is null ? new SolidBrush(SystemColors.HotTrack)
            : new LinearGradientBrush(new RectangleF(r.X - 1f, 0, Math.Max(r.Width + 2f, 2f), 1f),
                ColorTranslator.FromHtml(t.Fire.From), ColorTranslator.FromHtml(t.Fire.To), 0f);
        if (t is not null) SetBlend(brush, t);
        g.FillPath(brush, path);
    }
    static void SetBlend(LinearGradientBrush b, AriesTheme t)
        => b.InterpolationColors = new ColorBlend(3) { Colors = [.. (new[] { t.Fire.From, t.Fire.Mid, t.Fire.To }).Select(ColorTranslator.FromHtml)], Positions = [0f, .55f, 1f] };
    static void SetBlend(Brush b, AriesTheme t) { if (b is LinearGradientBrush g) SetBlend(g, t); }
}

/// <summary>A button with the app's look: a flame-filled primary, a soft secondary, or a flat ghost; always rounded, with a visible keyboard focus ring.</summary>
sealed class AriesButton : Button
{
    public AriesTheme? Theme;
    public string Variant = "secondary"; // "primary" | "secondary" | "ghost"
    RectangleF Box => new(0.5f, 0.5f, Width - 2f, Height - 2f);
    GraphicsPath Path => CardPanel.Round(Box, 8 * (DeviceDpi / 96f));

    bool hovered, pressed; // FlatAppearance paints nothing on its own: the button tracks the mouse for a hover lift and a press shade (review P1-3)
    public AriesButton()
    {
        FlatStyle = FlatStyle.Flat;
        FlatAppearance.BorderSize = 0;
        FlatAppearance.MouseDownBackColor = Color.Transparent;
        FlatAppearance.MouseOverBackColor = Color.Transparent;
        SetStyle(ControlStyles.OptimizedDoubleBuffer | ControlStyles.SupportsTransparentBackColor, true);
    }

    protected override void OnMouseEnter(EventArgs e) { hovered = true; Invalidate(); base.OnMouseEnter(e); }
    protected override void OnMouseLeave(EventArgs e) { hovered = false; pressed = false; Invalidate(); base.OnMouseLeave(e); }
    protected override void OnMouseDown(MouseEventArgs e) { if (e.Button == MouseButtons.Left) { pressed = true; Invalidate(); } base.OnMouseDown(e); }
    protected override void OnMouseUp(MouseEventArgs e) { if (pressed) { pressed = false; Invalidate(); } base.OnMouseUp(e); }
    protected override void OnEnabledChanged(EventArgs e) { Invalidate(); base.OnEnabledChanged(e); }

    protected override void OnPaint(PaintEventArgs pe)
    {
        var g = pe.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        using var path = Path;
        var t = Theme;
        if (Variant == "primary" && Enabled)
        {
            if (t is not null)
                using (var b = new LinearGradientBrush(new Rectangle(0, 0, Math.Max(Width, 2), Math.Max(Height, 2)), ColorTranslator.FromHtml(t.Primary.From), ColorTranslator.FromHtml(t.Primary.To), LinearGradientMode.Vertical))
                    g.FillPath(b, path);
            else using (var b = new SolidBrush(SystemColors.Highlight)) g.FillPath(b, path);
        }
        else if (Variant != "primary") // a disabled primary keeps its plate too: without a fill High Contrast loses the button (review P1-3)
            using (var b = new SolidBrush(Variant switch { "ghost" => Color.Transparent, _ => t?.Panel2 ?? SystemColors.Control }))
                g.FillPath(b, path);
        else if (!Enabled)
            using (var b = new SolidBrush(t?.Panel2 ?? SystemColors.Control)) g.FillPath(b, path);
        if (Variant == "secondary")
            using (var pen = new Pen(t?.Line ?? SystemColors.ControlDark, 1f)) g.DrawPath(pen, path);
        if (Enabled && hovered && Variant != "ghost") // a hair of light on hover, a shade of dark while pressed, like the web's .btn
            using (var b = new SolidBrush(pressed ? Color.FromArgb(24, 0, 0, 0) : Color.FromArgb(18, 255, 255, 255))) g.FillPath(b, path);
        var ink = Variant switch
        {
            "primary" when !Enabled => t?.Mute ?? SystemColors.GrayText,
            "primary" => t?.PrimaryText ?? SystemColors.HighlightText,
            _ => Enabled ? t?.Text ?? SystemColors.ControlText : t?.Mute ?? SystemColors.GrayText,
        };
        var flags = TextAlign switch
        {
            ContentAlignment.TopLeft or ContentAlignment.MiddleLeft or ContentAlignment.BottomLeft => TextFormatFlags.Left | TextFormatFlags.VerticalCenter,
            ContentAlignment.TopRight or ContentAlignment.MiddleRight or ContentAlignment.BottomRight => TextFormatFlags.Right | TextFormatFlags.VerticalCenter,
            _ => TextFormatFlags.HorizontalCenter | TextFormatFlags.VerticalCenter,
        } | TextFormatFlags.SingleLine;
        TextRenderer.DrawText(g, Text, Font, ClientRectangle, ink, flags);
        if (Variant == "ghost" && !Focused) // the ghost link: one accent line at the baseline, like the web's text actions
            using (var pen = new Pen(t?.Accent ?? SystemColors.HotTrack, 1f)) g.DrawLine(pen, Box.X + 4, Box.Bottom - 2, Box.Right - 4, Box.Bottom - 2);
        float s = DeviceDpi / 96f;
        if (Focused) // the ring must sit inside the control box, or GDI+ clips it (review P1-1)
            using (var fp = CardPanel.Round(new RectangleF(1.5f * s, 1.5f * s, Width - 3f * s, Height - 3f * s), 7f * s))
            using (var pen = new Pen(t?.Accent ?? SystemColors.HotTrack, 2f * s)) g.DrawPath(pen, fp);
    }
}

/// <summary>The mascot from icon.svg pre-rendered to PNG, with a slow fire ring while work runs and a look per outcome.</summary>
sealed class MascotBox : Control
{
    Bitmap? idle, happy, error;
    readonly System.Windows.Forms.Timer spin = new() { Interval = 33 };
    float angle;
    public bool Working;
    public string Mood = "idle"; // idle | happy | error

    public MascotBox()
    {
        DoubleBuffered = true;
        Size = new Size(64, 64);
        spin.Tick += (_, _) => { angle += 3.6f; if (angle >= 360) angle -= 360; if (Working) Invalidate(); };
        Load();
    }
    void Load()
    {
        idle = Read("mascot.idle.png");
        happy = Read("mascot.happy.png") ?? idle;   // an older payload with one asset still shows the plain face
        error = Read("mascot.error.png") ?? idle;
    }
    /// <summary>GetManifestResourceStream hands a stream the image must outlive: Image.FromStream keeps using it, so copy to a detached bitmap.</summary>
    static Bitmap? Read(string name)
    {
        using var s = typeof(MascotBox).Assembly.GetManifestResourceStream(name);
        if (s is null) return null;
        using var img = Image.FromStream(s);
        return new Bitmap(img);
    }
    public void SetWorking(bool on) { Working = on; if (on && SystemInformation.UIEffectsEnabled) spin.Start(); else { spin.Stop(); Invalidate(); } }
    public void SetMood(string mood) { Mood = mood; Working = false; spin.Stop(); Invalidate(); }
    protected override void Dispose(bool disposing)
    {
        if (disposing) { spin.Dispose(); idle?.Dispose(); happy?.Dispose(); error?.Dispose(); }
        base.Dispose(disposing);
    }

    protected override void OnPaint(PaintEventArgs e)
    {
        var g = e.Graphics;
        g.SmoothingMode = SmoothingMode.AntiAlias;
        g.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic; // 256→64 on Bilinear smears the face (review P1-3)
        g.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.HighQuality;
        // the flares reach about 5% past the box (styles.css): keep that air, scaled, when shrinking
        int air = (int)Math.Round(4 * DeviceDpi / 96f);
        var art = Mood switch { "happy" => happy, "error" => error, _ => idle };
        if (art is not null) g.DrawImage(art, air, air, Math.Max(Width - air * 2, 1), Math.Max(Height - air * 2, 1));
        float pw = Math.Max(2f, Width / 24f);
        var r = new RectangleF(pw / 2f, pw / 2f, Width - pw, Height - pw);
        if (!Working)
        {
            if (Mood == "happy") // spec §3.3: the finished face carries a soft green "#4FD69C" ring, not just the art (V review F-06)
                using (var done = new Pen(Color.FromArgb(120, 79, 214, 156), pw) { StartCap = LineCap.Round, EndCap = LineCap.Round })
                    g.DrawArc(done, r, 0, 360);
            return;
        }
        using var pen = new Pen(Color.FromArgb(200, 255, 138, 31), pw) { StartCap = LineCap.Round, EndCap = LineCap.Round };
        g.DrawArc(pen, r, angle, 240);
    }
}
