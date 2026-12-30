// The installer window: three floors (docs/research/agy-installer-ui.md). A Header carries the identity; a Body
// scrolls vertically and can never overflow sideways; a Footer is pinned at the bottom so the action button is
// visible at any DPI, any text length, any screen height — the old single scrolling grid pushed it off-screen as
// soon as one extra line appeared. Sizes are 96-DPI logical px multiplied by S(); PerMonitorV2 comes from the csproj.
using System.Diagnostics;
using Microsoft.Win32;

sealed class SetupForm : Form
{
    public int ExitCode = 1; // closed without installing

    readonly TextBox target = new(), export = new(), import = new(), token = new() { UseSystemPasswordChar = true };
    readonly CheckBox desktop = new(), gpu = new(), voice = new(), native = new(), capture = new(), open = new() { Checked = true };
    readonly ComboBox language = new() { DropDownStyle = ComboBoxStyle.DropDownList, FlatStyle = FlatStyle.Flat };
    readonly ComboBox edition = new() { DropDownStyle = ComboBoxStyle.DropDownList, FlatStyle = FlatStyle.Flat };
    readonly Label titleLabel = new(), subtitleLabel = new(), versionLabel = new(), found = new();
    readonly Label deskNote = new(), gpuNote = new(), voiceNote = new(), nativeNote = new(), captureNote = new();
    readonly Label status = new() { AutoEllipsis = true }, eta = new() { AutoEllipsis = true, TextAlign = ContentAlignment.MiddleRight }, disk = new();
    readonly TableLayoutPanel headCols = new();
    readonly Panel rule = new(), body = new(), footer = new(), headerHost = new();
    readonly FlowLayoutPanel flow = new() { FlowDirection = FlowDirection.RightToLeft, WrapContents = false, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Anchor = AnchorStyles.Right, BackColor = Color.Transparent };
    readonly TableLayoutPanel bodyContent = new() { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, ColumnStyles = { new ColumnStyle(SizeType.Percent, 100) } };
    readonly FireProgressBar bar = new() { Visible = false };
    readonly AriesButton installBtn = new() { Variant = "primary" }, cancelBtn = new() { Variant = "secondary" }, moreBtn = new() { Variant = "ghost" };
    readonly MascotBox mascot = new();
    readonly ToolTip tips = new();

    readonly List<(Control Control, string Text)> texts = [];
    readonly List<Label> wrapLabels = [];
    readonly List<Control> wrapBoxes = [];

    readonly Options opt;
    readonly List<Font> ownedFonts = [];                    // every Font this form creates rides here for Dispose (V review notes, review P1-1)
    Font Own(Font f) { ownedFonts.Add(f); return f; }
    AriesTheme? t;
    IntPtr titleIconHandle;                               // HICON from the embedded mascot PNG (owner 27/12: transparent, no white box); destroyed in Dispose
    [System.Runtime.InteropServices.DllImport("user32.dll")] static extern bool DestroyIcon(IntPtr h);
    bool busy, restored, updating, layingHeader;
    bool fitting;                                       // FitHeight → ClientSize → ClientSizeChanged must not chase its own tail (docs/research/agy-installer-review.md P0-1)
    bool diskLow;                                       // the last ShowDiskInfo found the drive short
    System.Windows.Forms.Timer? previewTimer;           // /PREVIEW=extracting's simulator, stopped by /SHOT and on close
    Label? updateLine;                                  // the "Đang cập nhật: …" line, kept so Relabel can translate it
    readonly List<(CheckBox Box, string Name, string Suffix)> compBoxes = []; // names apart from the MB suffix, so Relabel finds them in Texts (review P1-4)
    bool tokenShown;
    string lang = "vi";
    string releaseVersion = "";
    readonly Stopwatch clock = new();
    double ema; long lastDone, lastStamp;

    static readonly (string Code, string Name)[] Languages = [("vi", "Tiếng Việt"), ("en", "English")]; // zh is hidden since 2.0.1; /LANG=zh still works

    string L(string vietnamese) => lang != "vi" && Texts.TryGetValue(vietnamese, out var x) ? (lang == "en" ? x.En : x.Zh) : vietnamese;
    T Said<T>(T control, string vietnamese) where T : Control { texts.Add((control, vietnamese)); control.Text = vietnamese; return control; }
    int S(int logical) => (int)Math.Round(logical * DeviceDpi / 96f);

    public SetupForm(Options o)
    {
        opt = o;
        updating = o.Update || string.Equals(o.Preview, "update", StringComparison.OrdinalIgnoreCase); // /PREVIEW=update paints the update floor without touching disk
        if (!SystemInformation.HighContrast) t = new AriesTheme(o.Dark ?? AriesTheme.FollowsDark());
        // listen in every case: High Contrast can also be switched OFF while the window is open, and only a live
        // subscription catches that to put the Aries palette back (V review F-05)
        try { SystemEvents.UserPreferenceChanged += OnUserPreference; } catch (Exception) { /* a session without the broadcast */ }
        Text = L(updating ? "Đang cập nhật Ariko Bot" : "Cài đặt Ariko Bot");
        // owner 27/12: the titlebar icon rides the embedded ALPHA PNG, not ExtractAssociatedIcon — the exe's ICO entry is
        // flattened on white, which boxed the mascot in white against the dark titlebar (a Bitmap→GetHicon copy keeps PNG alpha)
        try
        {
            using var ms = typeof(SetupForm).Assembly.GetManifestResourceStream("mascot.idle.png");
            if (ms is null) throw new InvalidOperationException("mascot.idle.png not embedded");
            using var art = new System.Drawing.Bitmap(ms); // V recheck note: drawn straight from art — ms outlives it (reverse using order), the extra copy bought nothing
            using var flat = new System.Drawing.Bitmap(32, 32, System.Drawing.Imaging.PixelFormat.Format32bppArgb);
            using (var ig = System.Drawing.Graphics.FromImage(flat))
            {
                ig.InterpolationMode = System.Drawing.Drawing2D.InterpolationMode.HighQualityBicubic;
                ig.PixelOffsetMode = System.Drawing.Drawing2D.PixelOffsetMode.HighQuality;
                ig.DrawImage(art, new System.Drawing.Rectangle(0, 0, 32, 32));
            }
            titleIconHandle = flat.GetHicon();
            Icon = System.Drawing.Icon.FromHandle(titleIconHandle); // FromHandle borrows: the handle dies with DestroyIcon below
        }
        catch (Exception) { Icon = System.Drawing.Icon.ExtractAssociatedIcon(Environment.ProcessPath!); } // any headless/themed box without the resource keeps the old icon
        var families = FontFamily.Families.Select(f => f.Name).ToHashSet();
        Font = Own(new Font(families.Contains("Segoe UI Variable Text") ? "Segoe UI Variable Text" : "Segoe UI", 9.5f));
        var displayFont = Own(new Font(families.Contains("Segoe UI Variable Display") ? "Segoe UI Variable Display" : "Segoe UI", 14.5f, FontStyle.Bold));
        AutoScaleMode = AutoScaleMode.Dpi;
        SuspendLayout();
        BackColor = t?.Bg ?? SystemColors.AppWorkspace;
        ForeColor = t?.Text ?? SystemColors.WindowText;
        StartPosition = FormStartPosition.CenterScreen;
        FormBorderStyle = updating ? FormBorderStyle.FixedDialog : FormBorderStyle.Sizable;
        MaximizeBox = false;
        MinimumSize = new Size(S(540), S(updating ? 240 : 440));
        ClientSize = new Size(S(620), S(updating ? 260 : 560));
        releaseVersion = ReadVersion();

        // ------------------------------------------------------------------ Header
        // the gold rule runs the full window width: the padding lives on headCols, not on headerHost (review P2)
        headerHost.Dock = DockStyle.Top; headerHost.Padding = Padding.Empty; headerHost.Height = S(updating ? 80 : 98);
        titleLabel.Font = displayFont; titleLabel.AutoSize = true; titleLabel.AutoEllipsis = true; // VT-1b: an uncapped bold title shoved the language combo past the window edge at MinimumSize — ellipsize within the same mid budget the subtitle gets
        Said(titleLabel, updating ? "Đang cập nhật Ariko Bot" : "Cài đặt Ariko Bot");
        Said(subtitleLabel, updating ? "Giữ nguyên dữ liệu và thiết lập của bạn" : "Dịch video, truyện tranh và tự động hoá ngay trên máy");
        subtitleLabel.AutoSize = true; // long EN/ZH strings must wrap inside the header, not push the window (review P2) — its budget is the header column, set in UpdateWrapWidths (V review F-04)
        versionLabel.AutoSize = true;
        var titleStack = new TableLayoutPanel { Dock = DockStyle.Fill, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1 };
        titleStack.Controls.Add(titleLabel, 0, 0); titleStack.Controls.Add(subtitleLabel, 0, 1); titleStack.Controls.Add(versionLabel, 0, 2);
        headCols.AutoSize = true; headCols.AutoSizeMode = AutoSizeMode.GrowAndShrink; headCols.Dock = DockStyle.Top; headCols.RowCount = 1; headCols.ColumnCount = updating ? 2 : 3; headCols.Padding = new Padding(S(20), S(14), S(20), S(12));
        headCols.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        headCols.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100));
        if (!updating) headCols.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        mascot.Size = new Size(S(updating ? 48 : 64), S(updating ? 48 : 64));
        mascot.Margin = new Padding(0, S(4), S(14), 0);
        headCols.Controls.Add(mascot, 0, 0);
        headCols.Controls.Add(titleStack, 1, 0);
        if (!updating)
        {
            foreach (var (_, name) in Languages) language.Items.Add(name);
            language.Width = S(130);
            language.Anchor = AnchorStyles.Top | AnchorStyles.Right;
            language.Margin = new Padding(0, S(6), 0, 0);
            headCols.Controls.Add(language, 2, 0);
        }
        rule.Height = S(3); rule.Dock = DockStyle.Bottom;
        headerHost.Controls.Add(headCols); headerHost.Controls.Add(rule);

        // ------------------------------------------------------------------ Body
        body.Dock = DockStyle.Fill; body.AutoScroll = true; body.Padding = new Padding(S(16), S(14), S(16), S(10));
        var docs = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "VideoTranslator");
        if (updating) AddCard(OneLineCard(L("Đang cập nhật: ") + ModuleNames())); // lang is "vi" here: Relabel() runs the same string through the dictionary before painting
        else
        {
            AddCard(ColumnsCard());
            AddCard(ComponentsCard());
            AddCard(StartOptionsCard());
        }
        body.Controls.Add(bodyContent);

        // ------------------------------------------------------------------ Footer
        // One grid in one docked panel: status/eta, the bar, then disk and the buttons. Two Dock=Top panels stacked
        // came out in reverse (buttons above the bar) — z-order, not what the spec's three floors ask (review P0-2).
        footer.Dock = DockStyle.Bottom; footer.AutoSize = true; footer.AutoSizeMode = AutoSizeMode.GrowAndShrink;
        footer.Padding = new Padding(S(16), S(11), S(16), S(12));
        footer.Paint += (_, e) => { using var pen = new Pen(t?.Line ?? SystemColors.ControlDark, 1f); e.Graphics.DrawLine(pen, 0, 0, footer.Width, 0); };
        // P0-2's one-line AutoEllipsis, on rows that never fight each other: status+eta get their own 58/42 grid
        // (sharing one AutoSize column with the buttons pinned eta to its 100px default when /UPDATE hides the
        // buttons — V recheck V2), while the button row keeps an exact-width AutoSize column so a fixed 64/36 %
        // split never clips the pair (shot review), and disk takes only what that pair leaves over (V recheck V1).
        var foot = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, BackColor = Color.Transparent };
        var textRow = new TableLayoutPanel { ColumnCount = 2, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Dock = DockStyle.Fill, Margin = new Padding(0), BackColor = Color.Transparent };
        textRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 58)); textRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 42));
        status.AutoSize = false; status.Height = S(20); status.Dock = DockStyle.Fill; status.TextAlign = ContentAlignment.MiddleLeft; status.AutoEllipsis = true;
        eta.AutoSize = false; eta.Height = S(20); eta.Dock = DockStyle.Fill; eta.TextAlign = ContentAlignment.MiddleRight; eta.AutoEllipsis = true;
        Said(status, "Sẵn sàng.").ForeColor = t?.Text ?? SystemColors.WindowText;
        textRow.Controls.Add(status, 0, 0); textRow.Controls.Add(eta, 1, 0);
        foot.Controls.Add(textRow, 0, 0);
        bar.Dock = DockStyle.Fill; bar.Height = S(8); bar.Margin = new Padding(3, S(6), 3, S(8)); bar.Maximum = 1000;
        foot.Controls.Add(bar, 0, 1);
        Said(installBtn, updating ? "Cập nhật" : "Cài đặt");
        installBtn.Height = S(36); installBtn.Width = S(160); installBtn.Font = Own(new Font(Font.FontFamily,10f, FontStyle.Bold)); installBtn.TabIndex = 10;
        Said(cancelBtn, updating ? "Đóng" : "Huỷ"); cancelBtn.Height = S(36); cancelBtn.Width = S(110); cancelBtn.TabIndex = 11;
        disk.AutoSize = true; disk.Font = Own(new Font(Font.FontFamily,8.5f)); disk.ForeColor = t?.Mute ?? SystemColors.GrayText; disk.Anchor = AnchorStyles.Left;
        var actRow = new TableLayoutPanel { ColumnCount = 2, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Dock = DockStyle.Fill, Margin = new Padding(0), BackColor = Color.Transparent };
        actRow.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); actRow.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        flow.Controls.Add(installBtn);
        if (updating) { cancelBtn.Visible = false; flow.Controls.Add(cancelBtn); } // the app asked for this: no idle "Cập nhật" to press, only "Đóng" when it needs saying
        else flow.Controls.Add(cancelBtn);
        actRow.Controls.Add(disk, 0, 0); actRow.Controls.Add(flow, 1, 0);
        foot.Controls.Add(actRow, 0, 2);
        footer.Controls.Add(foot);

        // Fill first, then Bottom, then Top: WinForms docks in that order.
        Controls.Add(body); Controls.Add(footer); Controls.Add(headerHost);

        AcceptButton = updating ? null : installBtn;
        CancelButton = cancelBtn; // Esc closes when idle (spec §4.2 #9)
        installBtn.Click += async (_, _) => await Install(o);
        cancelBtn.Click += (_, _) => { if (!busy) Close(); };
        FormClosing += (_, e) => e.Cancel = busy;
        target.TextChanged += (_, _) => OnTargetChanged(o, docs);
        // dragging the window re-wraps text and re-sizes cards but never re-forces the height: FitHeight would snap a
        // hand-dragged border back and can oscillate near the scrollbar threshold (review P0-1)
        body.ClientSizeChanged += (_, _) =>
        {
            if (fitting || !IsHandleCreated) return;
            UpdateWrapWidths();
            bodyContent.PerformLayout();
            foreach (var c in bodyContent.Controls.OfType<CardPanel>()) SizeCard(c, (TableLayoutPanel)c.Tag!);
            ClampFooter();   // footer caps ride the window width too, or a resize leaves them stale (V review F-01)
        };

        // one language is always picked before the button lights: no silently dead "Cài đặt" (the old form started grey with nothing said why)
        lang = o.Language ?? ReadStored("Language") ?? (System.Globalization.CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "vi" ? "vi" : "en");
        var at = Array.FindIndex(Languages, l => l.Code == lang);
        if (!updating && at >= 0) language.SelectedIndex = at; // the update window ships no dropdown: an empty ComboBox refuses any index (crash log /PREVIEW=update); /LANG=zh: no row, zh labels from Texts
        installBtn.Enabled = true;
        Relabel();
        language.SelectedIndexChanged += (_, _) => { lang = Languages[language.SelectedIndex].Code; Relabel(); PaintTheme(); };
        if (File.Exists(InstalledExe(target.Text))) ShowFound();
        Shown += (_, _) =>
        {
            UpdateWrapWidths(); FitHeight(); PaintTheme();
            if (o.Preview is { } pv) Preview(pv);           // preview first: it must never let the real installer run (review P0-4)
            else { ShowDiskInfo(); if (updating) _ = Install(o); }
            if (o.Shot is { } shot) BeginInvoke(new Action(async () =>
            {
                await Task.Delay(700);
                using var bmp = new Bitmap(Math.Max(Width, 1), Math.Max(Height, 1));
                DrawToBitmap(bmp, new Rectangle(0, 0, Width, Height));
                Directory.CreateDirectory(Path.GetDirectoryName(Path.GetFullPath(shot))!);
                bmp.Save(Path.GetFullPath(shot), System.Drawing.Imaging.ImageFormat.Png);
                previewTimer?.Stop(); busy = false;          // otherwise FormClosing cancels Close and /SHOT hangs on "extracting"
                ExitCode = 0; Close();                       // a made screenshot is a finished run
            }));
        };
        ResumeLayout(true);
    }

    // ---------------------------------------------------------------- cards

    void AddCard(CardPanel card) { card.Margin = new Padding(0, 0, 0, S(12)); card.Dock = DockStyle.Top; bodyContent.Controls.Add(card); }

    CardPanel OneLineCard(string what)
    {
        var (card, rows) = NewCard();
        updateLine = Said(new Label { AutoSize = true }, what); wrapLabels.Add(updateLine);
        rows.Controls.Add(updateLine, 0, rows.Controls.Count);
        SizeCard(card, rows);
        return card;
    }

    CardPanel ColumnsCard()
    {
        var (card, rows) = NewCard();
        rows.Controls.Add(Said(Bold(""), "Thư mục lưu trữ"), 0, 0);
        var docs = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.MyDocuments), "VideoTranslator");
        Input(rows, "Thư mục cài đặt", target, opt.Target, null);
        Input(rows, "Thư mục xuất kết quả", export, opt.Export ?? ReadStored("ExportRoot") ?? Path.Combine(docs, "Export"), null);
        Input(rows, "Thư mục nhập nguồn", import, opt.Import ?? ReadStored("ImportRoot") ?? Path.Combine(docs, "Import"), "Nơi mở sẵn khi chọn video hoặc ảnh cần dịch");
        found.AutoSize = true; found.ForeColor = t?.Warn ?? SystemColors.WindowText; found.Visible = false; wrapLabels.Add(found);
        Said(found, "Đã thấy bản cài cũ ở đây — dữ liệu và thiết lập sẽ được giữ nguyên.");
        rows.Controls.Add(found, 0, rows.Controls.Count);
        SizeCard(card, rows);
        return card;
    }

    void ApplyEdition(string mode)
    {
        switch (mode)
        {
            case "rust":
                if (desktop.Enabled) desktop.Checked = false;
                if (native.Enabled) native.Checked = true;
                if (capture.Enabled) capture.Checked = true;
                break;
            case "browser":
                if (desktop.Enabled) desktop.Checked = false;
                if (native.Enabled) native.Checked = false;
                break;
            default: // "standard"
                if (desktop.Enabled) desktop.Checked = true;
                break;
        }
        ShowDiskInfo();
    }

    CardPanel ComponentsCard()
    {
        var (card, rows) = NewCard();
        rows.Controls.Add(Said(Bold(""), "Thành phần cài đặt"), 0, 0);
        var sub = Said(new Label { AutoSize = true }, "Phần dịch chính chạy trên máy luôn được cài sẵn."); sub.ForeColor = t?.Mute ?? SystemColors.GrayText; sub.Tag = "mute";
        wrapLabels.Add(sub); rows.Controls.Add(sub, 0, rows.Controls.Count);
        edition.Items.Clear();
        edition.Items.AddRange(["Chuẩn (Electron)", "Rust Native", "Trình duyệt"]);
        edition.SelectedIndex = opt.RustEdition ? 1 : (opt.Desktop ? 0 : 2);
        edition.Width = S(220);
        edition.Margin = new Padding(3, 4, 3, 6);
        edition.SelectedIndexChanged += (_, _) => ApplyEdition(edition.SelectedIndex switch { 1 => "rust", 2 => "browser", _ => "standard" });
        rows.Controls.Add(edition, 0, rows.Controls.Count);
        Comp(rows, desktop, deskNote, "Cửa sổ riêng", "Chạy như ứng dụng độc lập, không cần mở trình duyệt.", "desktop.zip", opt.Desktop);
        Comp(rows, native, nativeNote, "Giao diện Rust", "Cửa sổ desktop nhẹ viết bằng Rust (GPUI).", "native.zip", opt.Native);
        Comp(rows, capture, captureNote, "Quay màn hình", "Chụp và quay màn hình cục bộ (WGC + âm thanh hệ thống).", "capture.zip", opt.Capture);
        Comp(rows, gpu, gpuNote, "Tăng tốc card NVIDIA", "Nhận dạng giọng nói nhanh hơn nhiều. Chỉ cần khi máy có NVIDIA GPU.", "gpu.zip", opt.Gpu);
        Comp(rows, voice, voiceNote, "Đổi giọng trực tiếp", "Biến đổi giọng nói theo thời gian thực.", "voice.zip", opt.Voice);
        SizeCard(card, rows);
        return card;
    }

    CardPanel StartOptionsCard()
    {
        var (card, rows) = NewCard();
        open.AutoSize = true; Said(open, "Mở Ariko Bot sau khi cài"); wrapBoxes.Add(open);
        rows.Controls.Add(open, 0, 0);
        Said(moreBtn, "Tuỳ chọn cập nhật (GitHub token chỉ đọc)");
        moreBtn.TextAlign = ContentAlignment.MiddleLeft; moreBtn.AutoSize = true; moreBtn.Padding = new Padding(0);
        var tokenRow = new TableLayoutPanel { ColumnCount = 1, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, Visible = File.Exists(KeyFile), Anchor = AnchorStyles.Left | AnchorStyles.Right, ColumnStyles = { new ColumnStyle(SizeType.Percent, 100) } };
        moreBtn.Click += (_, _) => { tokenShown = !tokenShown; tokenRow.Visible = tokenShown; moreBtn.Text = L("Tuỳ chọn cập nhật (GitHub token chỉ đọc)") + (tokenShown ? " ▾" : " ▸"); FitHeight(); };
        rows.Controls.Add(moreBtn, 0, 1);
        tokenShown = tokenRow.Visible;
        if (tokenShown) moreBtn.Text += " ▾"; else moreBtn.Text += " ▸";
        var lab = Said(new Label { AutoSize = true }, File.Exists(KeyFile) ? "GitHub token để cập nhật (đã lưu; nhập để thay)" : "GitHub token chỉ đọc để cập nhật (có thể để trống)");
        lab.Margin = new Padding(3, 6, 3, 2); wrapLabels.Add(lab);
        tokenRow.Controls.Add(lab, 0, 0);
        token.Height = S(26); token.Dock = DockStyle.Top; tokenRow.Controls.Add(token, 0, 1);
        wrapBoxes.Add(tokenRow); // VT-1: same overflow risk as the Input() rows once a long token stretches the box
        rows.Controls.Add(tokenRow, 0, 2);
        SizeCard(card, rows);
        return card;
    }

    (CardPanel, TableLayoutPanel) NewCard()
    {
        var card = new CardPanel();
        var rows = new TableLayoutPanel { Dock = DockStyle.Top, AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 1, Padding = new Padding(S(14), S(10), S(14), S(10)), ColumnStyles = { new ColumnStyle(SizeType.Percent, 100) } };
        rows.BackColor = Color.Transparent;
        card.Theme = t; card.BackColor = Color.Transparent;
        card.Controls.Add(rows); card.Tag = rows;
        return (card, rows);
    }
    void SizeCard(CardPanel card, TableLayoutPanel rows) => card.Height = rows.PreferredSize.Height + card.Padding.Vertical; // rows.PreferredSize already carries its own padding
    Label Bold(string text) => new() { Text = text, AutoSize = true, Font = Own(new Font(Font.FontFamily, Font.Size, FontStyle.Bold)), Margin = new Padding(3, 0, 3, 4) };

    void Input(TableLayoutPanel rows, string label, TextBox box, string value, string? note)
    {
        var lab = Said(new Label { AutoSize = true }, label); lab.Margin = new Padding(3, 6, 3, 2); wrapLabels.Add(lab);
        rows.Controls.Add(lab, 0, rows.Controls.Count);
        box.Text = value; box.Height = S(26);
        var pick = Said(new AriesButton { Variant = "secondary", AutoSize = true, Height = S(28), Padding = new Padding(S(12), 2, S(12), 2) }, "Chọn…");
        pick.Click += (_, _) => { using var d = new FolderBrowserDialog { SelectedPath = box.Text }; if (d.ShowDialog(this) == DialogResult.OK) box.Text = d.SelectedPath; };
        var line = new TableLayoutPanel { AutoSize = true, AutoSizeMode = AutoSizeMode.GrowAndShrink, ColumnCount = 2, Anchor = AnchorStyles.Left | AnchorStyles.Right };
        line.ColumnStyles.Add(new ColumnStyle(SizeType.Percent, 100)); line.ColumnStyles.Add(new ColumnStyle(SizeType.AutoSize));
        box.Anchor = AnchorStyles.Left | AnchorStyles.Right;
        line.Controls.Add(box, 0, 0); line.Controls.Add(pick, 1, 0);
        // VT-1: the input row needs the same width budget as the labels, or the textbox's stale preferred width
        // keeps the AutoSize row wide at MinimumSize and shoves "Chọn…" off the card (evidence logs/v/shots/min540.png)
        wrapBoxes.Add(line);
        rows.Controls.Add(line, 0, rows.Controls.Count);
        if (note is not null) { var n = Said(new Label { AutoSize = true }, note); n.ForeColor = t?.Mute ?? SystemColors.GrayText; n.Tag = "mute"; n.Font = Own(new Font(Font.FontFamily,8.5f)); wrapLabels.Add(n); rows.Controls.Add(n, 0, rows.Controls.Count); }
    }

    void Comp(TableLayoutPanel rows, CheckBox box, Label note, string name, string about, string zip, bool wanted)
    {
        var parts = Options.Parts(zip);
        box.AutoSize = true; box.Enabled = parts.Length > 0; box.Checked = box.Enabled && wanted;
        note.AutoSize = true; note.Tag = "mute";
        var suffix = box.Enabled ? $" ({Mb(parts)})" : "";   // the size is not translatable: keep it out of the dictionary key (review P1-4)
        compBoxes.Add((box, name, suffix));
        box.Text = name + suffix;
        Said(note, box.Enabled ? about : "Chưa có gói trong thư mục cài (có thể tải sau trong ứng dụng)");
        note.ForeColor = t?.Mute ?? SystemColors.GrayText; note.Font = Own(new Font(Font.FontFamily,8.5f)); note.Margin = new Padding(S(24), 0, 0, 6);
        box.Margin = new Padding(3, 4, 3, 0);
        wrapBoxes.Add(box); wrapLabels.Add(note);
        rows.Controls.Add(box, 0, rows.Controls.Count); rows.Controls.Add(note, 0, rows.Controls.Count);
        box.CheckedChanged += (_, _) => { ShowDiskInfo(); FitHeight(); };
    }

    // ---------------------------------------------------------------- behaviour

    string ReadVersion()
    {
        try { return (string?)System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(Path.Combine(AppContext.BaseDirectory, "release.json")))["version"] ?? ""; }
        catch (Exception) { return ""; }
    }
    static string Mb(string[] parts)
    {
        try { using var zip = new System.IO.Compression.ZipArchive(new MultiStream(parts), System.IO.Compression.ZipArchiveMode.Read); return $"{zip.Entries.Sum(e => e.Length) / 1e6:0} MB"; }
        catch (Exception) { return ""; }
    }
    string ModuleNames()
    {
        var found = new[] { ("app.zip", "Ứng dụng"), ("ui.zip", "Giao diện"), ("runtime.zip", "Python và thư viện"), ("rust.zip", "Lõi Rust"), ("desktop.zip", "Cửa sổ riêng"), ("gpu.zip", "Thư viện card NVIDIA"), ("voice.zip", "Đổi giọng"), ("capture.zip", "Quay màn hình"), ("native.zip", "Giao diện Rust") }
            .Where(m => Options.Parts(m.Item1).Length > 0).Select(m => L(m.Item2)).ToArray();
        return found.Length == 0 ? "" : string.Join(", ", found);
    }
    string ReadStored(string key) => ReadStoredFrom(target.Text, key);
    static string ReadStoredFrom(string folder, string key)
    {
        try
        {
            folder = folder.Trim().Trim('"');
            if (!File.Exists(Path.Combine(folder, "VideoTranslator.exe")) && !Installer.KeptData(folder)) folder = Path.Combine(folder, "VideoTranslator");
            return (string?)System.Text.Json.Nodes.JsonNode.Parse(File.ReadAllText(Path.Combine(folder, "settings.user.json")))["VideoTranslator"]?[key];
        }
        catch (Exception) { return null!; }
    }
    static string InstalledExe(string folder)
    {
        try { folder = folder.Trim().Trim('"'); return File.Exists(Path.Combine(folder, "VideoTranslator.exe")) ? Path.Combine(folder, "VideoTranslator.exe") : Path.Combine(folder, "VideoTranslator", "VideoTranslator.exe"); }
        catch (Exception) { return ""; }
    }
    void OnTargetChanged(Options o, string docs)
    {
        if (!o.Update)
        {
            if (o.Export is null) export.Text = ReadStored("ExportRoot") ?? Path.Combine(docs, "Export");
            if (o.Import is null) import.Text = ReadStored("ImportRoot") ?? Path.Combine(docs, "Import");
        }
        if (File.Exists(InstalledExe(target.Text))) ShowFound();
        else if (found.Visible) { found.Visible = false; Relabel(); }   // back to an empty folder: the button is "Cài đặt" again (V recheck V6)
        ShowDiskInfo();
        FitHeight();
    }
    void ShowFound()
    {
        if (!found.Visible) { found.Visible = true; if (found.Tag is CardPanel c) SizeCard(c, (TableLayoutPanel)c.Tag); Relabel(); }   // the button says "Cập nhật" from now on (F-06)
    }

    void UpdateHeaderWrap()
    {
        if (layingHeader || !IsHandleCreated) return;
        layingHeader = true;
        try
        {
            // Header budget from the window's live client width minus real sibling column widths (padding + mascot + combo + margins).
            int iconCol = mascot.Width + mascot.Margin.Horizontal;
            int langCol = updating ? 0 : language.Width + language.Margin.Horizontal;
            int mid = Math.Max(ClientSize.Width - headCols.Padding.Horizontal - iconCol - langCol - S(16), S(80));
            var cap = new Size(mid, 0);
            if (subtitleLabel.MaximumSize != cap) subtitleLabel.MaximumSize = cap;
            if (titleLabel.MaximumSize != cap) titleLabel.MaximumSize = cap;
            headCols.PerformLayout();
            int h = headCols.PreferredSize.Height + rule.Height;
            if (headerHost.Height != h) headerHost.Height = h;
        }
        finally { layingHeader = false; }
    }

    protected override void OnLayout(LayoutEventArgs levent)
    {
        // Recompute header wrap & height BEFORE Form docks headerHost and body, so body never covers the bottom of a newly-wrapped header.
        UpdateHeaderWrap();
        base.OnLayout(levent);
    }

    /// <summary>No text line may push the window sideways: every long label is given the width of the column it really
    /// lives in — the body's for cards, the header's middle column for the subtitle (V review F-04).</summary>
    void UpdateWrapWidths()
    {
        // body.ClientSize.Width already excludes the vertical scrollbar when visible; subtract body + card padding
        // and each control's own horizontal margin (e.g. S(24) indent on component notes) so neither labels nor Input()
        // rows overflow the card or leave a dead gap on the right.
        int cardInner = Math.Max(body.ClientSize.Width - body.Padding.Horizontal - S(28) - S(4), S(240));
        foreach (var l in wrapLabels) l.MaximumSize = new Size(Math.Max(cardInner - l.Margin.Horizontal, S(180)), 0);
        foreach (var c in wrapBoxes) c.MaximumSize = new Size(Math.Max(cardInner - c.Margin.Horizontal, S(180)), 0);
        UpdateHeaderWrap();
    }

    /// <summary>Grow to the content, but never past 88% of the work area: then the body scrolls and the floors hold.</summary>
    void FitHeight()
    {
        if (!IsHandleCreated || fitting) return;
        fitting = true;
        try
        {
            // V recheck (VT-1 fresh V, V1 major): budget the wrap at the width we actually measure now, so a scrollbar
            // that SizeCard() flips mid-fit still trips the re-wrap below instead of leaving MaximumSize 17-26 px wide.
            int prevBodyW = body.ClientSize.Width;
            UpdateWrapWidths();
            bodyContent.PerformLayout();
            foreach (var c in bodyContent.Controls.OfType<CardPanel>()) SizeCard(c, (TableLayoutPanel)c.Tag!);
            var work = Screen.FromControl(this).WorkingArea;
            int chrome = Height - ClientSize.Height;
            int want = headerHost.Height + bodyContent.PreferredSize.Height + body.Padding.Vertical + footer.PreferredSize.Height + S(8);
            int min = S(updating ? 240 : 440);
            int max = Math.Max((int)(work.Height * 0.88) - chrome, min);
            ClientSize = new Size(Math.Clamp(ClientSize.Width, S(540), (int)(work.Width * 0.92)), Math.Clamp(want, Math.Min(min, max), Math.Max(min, max)));
            if (body.ClientSize.Width != prevBodyW)
            {
                UpdateWrapWidths();
                bodyContent.PerformLayout();
                foreach (var c in bodyContent.Controls.OfType<CardPanel>()) SizeCard(c, (TableLayoutPanel)c.Tag!);
            }
            ClampFooter();
        }
        finally { fitting = false; }
    }
    double infoWidth() => footer.ClientSize.Width - footer.Padding.Horizontal;
    // status/eta fill their own 58/42 row (P0-2, V review F-01); the disk cap is what the button pair actually
    // leaves in its row — a percentage guess let disk push Cài đặt past the edge at MinimumSize (V recheck V1)
    void ClampFooter() { disk.MaximumSize = new Size((int)Math.Max(infoWidth() - flow.PreferredSize.Width - S(16), S(120)), 0); footer.PerformLayout(); }

    void Relabel()
    {
        foreach (var (control, text) in texts) control.Text = L(text);
        foreach (var (box, name, suffix) in compBoxes) box.Text = L(name) + suffix;   // dictionary keys were registered bare, sizes ride outside them
        // the buttons whose label moves with state must not lose it to the plain table: moreBtn keeps its arrow, install its caption (review P1-4)
        moreBtn.Text = L("Tuỳ chọn cập nhật (GitHub token chỉ đọc)") + (tokenShown ? " ▾" : " ▸");
        if (updateLine is { } ul) ul.Text = L("Đang cập nhật: ") + ModuleNames();
        // spec §3.4's label table: "Cập nhật" whenever an older install sits on the target, not only under /UPDATE (V review F-06)
        installBtn.Text = ExitCode == 0 ? L("Đóng") : updating || found.Visible ? L("Cập nhật") : L("Cài đặt");
        Text = L(updating ? "Đang cập nhật Ariko Bot" : "Cài đặt Ariko Bot");
        versionLabel.Text = releaseVersion.Length == 0 ? "" : L("Phiên bản") + " " + releaseVersion;
        if (opt.Preview is null) ShowDiskInfo();  // the disk line carries translated words too, and preview mode never opens the zips
        FitHeight();
    }

    void ShowDiskInfo()
    {
        // the chosen packages are separate zips: their parts must not share one stream, and the sizes on disk are the
        // compressed ones (entries.Length would be the unpacked size, ×2.2 on top of that double-counts) — review P0-5
        try
        {
            var names = new List<string> { "app.zip", "ui.zip", "runtime.zip", "rust.zip" };
            if (desktop.Checked) names.Add("desktop.zip");
            if (native.Checked) names.Add("native.zip");
            if (capture.Checked) names.Add("capture.zip");
            if (gpu.Checked) names.Add("gpu.zip");
            if (voice.Checked) names.Add("voice.zip");
            var files = names.SelectMany(Options.Parts).ToArray();
            if (files.Length == 0) { disk.Text = ""; return; }
            long need = (long)(files.Sum(f => new FileInfo(f).Exists ? new FileInfo(f).Length : 0L) * 2.2);
            var dir = target.Text.Trim().Trim('"');
            if (!Path.IsPathFullyQualified(dir)) { disk.Text = ""; return; }
            var root = Path.GetPathRoot(Path.GetFullPath(dir)) ?? @"C:\";
            long free = Installer.FreeSpace(Path.GetFullPath(dir));
            disk.Text = L("Cần khoảng ~{0} GB · {1} còn {2} GB").Replace("{0}", (need / 1e9).ToString("0.0")).Replace("{1}", root).Replace("{2}", (free / 1e9).ToString("0.#"));
            diskLow = free < need;
            disk.ForeColor = diskLow ? t?.Err ?? SystemColors.WindowText : t?.Mute ?? SystemColors.GrayText;
        }
        catch (Exception) { disk.Text = ""; diskLow = false; }
    }

    void OnUserPreference(object? s, UserPreferenceChangedEventArgs e)
    {
        if (e.Category is not (UserPreferenceCategory.General or UserPreferenceCategory.Color or UserPreferenceCategory.Accessibility)) return;
        try
        {
            // High Contrast can also be switched off while the window is open: put the theme back on, take it off, and repaint (review P1-4)
            BeginInvoke(new Action(() => { t = SystemInformation.HighContrast ? null : new AriesTheme(opt.Dark ?? AriesTheme.FollowsDark()); PaintTheme(); }));
        }
        catch (Exception) { /* closing */ }
    }

    protected override void OnHandleCreated(EventArgs e)
    {
        base.OnHandleCreated(e);
        if (t is not null) AriesTheme.PaintTitleBar(Handle, t.Dark, t.HeaderBg, t.HeaderText); // before this the bar flashes system-coloured for a frame (review P1-2)
    }

    protected override void OnDpiChanged(DpiChangedEventArgs e)
    {
        base.OnDpiChanged(e);   // PerMonitorV2 moves us between screens: every S() size has to be recomputed, not just the fonts (review P1-4)
        if (e.DeviceDpiOld == e.DeviceDpiNew) return;
        mascot.Size = new Size(S(updating ? 48 : 64), S(updating ? 48 : 64)); // fonts rescale with the control on their own, plain sizes do not
        mascot.Margin = new Padding(0, S(4), S(14), 0);
        headCols.Padding = new Padding(S(20), S(14), S(20), S(12));
        if (!updating) { language.Width = S(130); language.Margin = new Padding(0, S(6), 0, 0); }
        rule.Height = S(3);
        bar.Height = S(8);
        installBtn.Height = S(36); installBtn.Width = S(160);
        cancelBtn.Height = S(36); cancelBtn.Width = S(110);
        target.Height = export.Height = import.Height = token.Height = S(26);
        footer.Padding = new Padding(S(16), S(11), S(16), S(12));
        status.Height = eta.Height = Math.Max(S(20), Font.Height + S(4));   // fixed-height footer rows must follow the DPI too (V recheck V7)
        MinimumSize = new Size(S(540), S(updating ? 240 : 440));
        FitHeight();
        Invalidate(true);
    }

    protected override void Dispose(bool disposing)
    {
        if (disposing)
        {
            try { SystemEvents.UserPreferenceChanged -= OnUserPreference; } catch (Exception) { }   // a static event holding a dead form (review P1-1)
            previewTimer?.Dispose();
            tips.Dispose();
        }
        base.Dispose(disposing);
        // V recheck (VT-1 fresh V, V2 minor): the HWND is gone by now, so the icon teardown no longer yanks WM_SETICON
        // out from under a live window; DestroyIcon sits outside if(disposing) so the finalizer path can't leak the HICON
        if (disposing) Icon?.Dispose();
        if (titleIconHandle != IntPtr.Zero) { DestroyIcon(titleIconHandle); titleIconHandle = IntPtr.Zero; } // HICON from GetHicon is not owned by Icon (V review P1-1 discipline)
        if (disposing) foreach (var f in ownedFonts) f.Dispose();   // after the handle teardown: child paints may still measure with these fonts (V recheck)
    }

    void PaintTheme()
    {
        if (t is null)
        {
            // High Contrast now: hand EVERY surface back to SystemColors — headers, cards, buttons, fields, the bar —
            // or half the window keeps stale night colours on a contrast theme (V review F-05)
            BackColor = SystemColors.Control; ForeColor = SystemColors.WindowText;
            headerHost.BackColor = SystemColors.Control;
            titleLabel.BackColor = subtitleLabel.BackColor = versionLabel.BackColor = headCols.BackColor = Color.Transparent;
            titleLabel.ForeColor = SystemColors.WindowText; subtitleLabel.ForeColor = versionLabel.ForeColor = SystemColors.GrayText;
            rule.BackColor = SystemColors.ControlDark;
            body.BackColor = bodyContent.BackColor = footer.BackColor = SystemColors.Control;
            status.ForeColor = eta.ForeColor = disk.ForeColor = found.ForeColor = SystemColors.WindowText;
            language.BackColor = SystemColors.Control; language.ForeColor = SystemColors.WindowText;
            foreach (var box in new[] { target, export, import, token }) { box.BackColor = SystemColors.Window; box.ForeColor = SystemColors.WindowText; }
            foreach (var c in bodyContent.Controls.OfType<CardPanel>()) { c.Theme = null; c.BackColor = Color.Transparent; Plain(((TableLayoutPanel)c.Tag!).Controls); c.Invalidate(); }
            foreach (var b in new[] { installBtn, cancelBtn, moreBtn }) { b.Theme = null; b.Invalidate(); }
            bar.Theme = null; bar.Invalidate();
            void Plain(Control.ControlCollection cs)
            {
                foreach (Control c in cs) switch (c)
                {
                    case Label l: l.BackColor = Color.Transparent; l.ForeColor = SystemColors.WindowText; break;
                    case CheckBox cb: cb.BackColor = Color.Transparent; cb.ForeColor = SystemColors.WindowText; break;
                    case TableLayoutPanel tp: tp.BackColor = Color.Transparent; Plain(tp.Controls); break;
                    case AriesButton ab: ab.Theme = null; ab.Invalidate(); break;
                }
            }
            Invalidate(true);
            return;
        }
        BackColor = t.Bg; ForeColor = t.Text;
        AriesTheme.PaintTitleBar(Handle, t.Dark, t.HeaderBg, t.HeaderText);
        headerHost.BackColor = t.HeaderBg;
        headCols.BackColor = titleLabel.BackColor = subtitleLabel.BackColor = versionLabel.BackColor = Color.Transparent;
        titleLabel.ForeColor = t.HeaderText; subtitleLabel.ForeColor = t.HeaderSub; versionLabel.ForeColor = t.HeaderSub;
        rule.BackColor = t.Cue;
        body.BackColor = t.Bg; bodyContent.BackColor = Color.Transparent;
        foreach (var c in bodyContent.Controls.OfType<CardPanel>()) { c.Theme = t; c.BackColor = Color.Transparent; Repaint(((TableLayoutPanel)c.Tag!).Controls); c.Invalidate(); }
        footer.BackColor = t.Panel;
        status.ForeColor = t.Text; eta.ForeColor = t.Mute; disk.ForeColor = diskLow ? t.Err : t.Mute;   // a red "không đủ chỗ" must survive a theme repaint (review P1-4)
        language.BackColor = t.Field; language.ForeColor = t.Text;
        foreach (var box in new[] { target, export, import, token }) { box.BackColor = t.Field; box.ForeColor = t.Text; }
        foreach (var b in new[] { installBtn, cancelBtn, moreBtn }) { b.Theme = t; b.Invalidate(); }
        bar.Theme = t; bar.Invalidate();
        void Repaint(Control.ControlCollection cs)
        {
            foreach (Control c in cs) switch (c)
            {
                case Label l: l.BackColor = Color.Transparent; l.ForeColor = ReferenceEquals(l, found) ? t.Warn : l.Tag as string == "mute" ? t.Mute : t.Text; break;
                case CheckBox cb: cb.BackColor = Color.Transparent; cb.ForeColor = t.Text; break;
                case TableLayoutPanel tp: tp.BackColor = Color.Transparent; Repaint(tp.Controls); break;
                case AriesButton ab: ab.Theme = t; ab.Invalidate(); break;
            }
        }
    }

    static string KeyFile => Environment.GetEnvironmentVariable("VT_KEY_FILE") ?? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "VideoTranslator", "github.key");
    static void SaveToken(string value)
    {
        Directory.CreateDirectory(Path.GetDirectoryName(KeyFile)!);
        File.WriteAllText(KeyFile, Convert.ToBase64String(System.Security.Cryptography.ProtectedData.Protect(System.Text.Encoding.UTF8.GetBytes(value), null, System.Security.Cryptography.DataProtectionScope.CurrentUser)));
    }

    /// <summary>One honest bar: bytes through every chosen package, monotonic, never back to 0 between them.</summary>
    void OnProgress(InstallProgress p)
    {
        if (!busy) return;   // Progress<T> delivers late: a queued line must not overwrite the finished/failed state (review P0-6)
        if (p.Phase == InstallPhase.Done) { bar.SetBusy(false); return; }
        if (!bar.Visible) bar.Visible = true;
        string verb = p.Phase switch
        {
            InstallPhase.Checking => L("Đang kiểm tra gói cài đặt và dung lượng trống…"),
            InstallPhase.Stopping => L("Đang đóng Ariko Bot đang chạy…"),
            InstallPhase.BackingUp => L("Đang sao lưu tạm bản cũ để đảm bảo an toàn…"),
            InstallPhase.Extracting => L("Đang giải nén") + (p.Count > 1 ? $" ({p.Index + 1}/{p.Count})" : "") + ": " + L(p.Label),
            InstallPhase.Finalizing => L("Đang ghi cấu hình và tạo lối tắt…"),
            _ => L("Đã cài xong vào"),
        };
        if (p.Phase == InstallPhase.Extracting && p.BytesTotal > 0)
        {
            bar.SetBusy(false);
            var perMille = (int)(p.BytesDone * 1000 / Math.Max(p.BytesTotal, 1));
            bar.Value = perMille;
            status.Text = verb + $" · {perMille / 10}%"; tips.SetToolTip(status, verb);   // spec §3.4 sample line: "Đang giải nén … · 64%" (V review F-03)
            var mb = $"{p.BytesDone / 1e6:0} / {p.BytesTotal / 1e6:0} MB · ";              // right line: "412 / 640 MB · còn ~12 giây"
            var now = Environment.TickCount64;
            // the EMA window only moves when a sample is taken (≥ 250 ms apart, spec §3.4): two callbacks inside one
            // millisecond at a package edge must not wipe a known ETA back to "đang ước tính…" (V review F-03)
            if (clock.ElapsedMilliseconds > 1500 && p.BytesDone > lastDone && now - lastStamp >= 250)
            {
                var inst = (p.BytesDone - lastDone) * 1000.0 / (now - lastStamp);
                ema = ema == 0 ? inst : ema * 0.75 + inst * 0.25;
                lastDone = p.BytesDone; lastStamp = now;
            }
            var leftMs = ema > 0 ? (p.BytesTotal - p.BytesDone) / Math.Max(ema, 1) * 1000.0 : -1;
            eta.Text = leftMs >= 0 && p.BytesDone >= 5_000_000
                ? mb + (leftMs < 60000 ? L("còn ~{0} giây").Replace("{0}", Math.Max(1, (long)(leftMs / 1000)).ToString())
                    : L("còn ~{0} phút").Replace("{0}", ((int)Math.Ceiling(leftMs / 60000.0)).ToString()))
                : mb + L("đang ước tính…");
        }
        else
        {
            bar.SetBusy(true); status.Text = verb; tips.SetToolTip(status, verb);
            lastStamp = Environment.TickCount64; lastDone = 0; ema = 0;   // stopping/backup seconds must never ride into the first extraction sample (V recheck V3)
        }
    }

    static void RelaunchApp(string dir, string mode)
    {
        var nativeExe = Path.Combine(dir, "ui-native.exe");
        var desktopExe = Path.Combine(dir, "desktop-app", "VideoTranslator Desktop.exe");
        var exe = string.Equals(mode, "native", StringComparison.OrdinalIgnoreCase) && File.Exists(nativeExe)
            ? nativeExe
            : string.Equals(mode, "desktop", StringComparison.OrdinalIgnoreCase) && File.Exists(desktopExe)
                ? desktopExe
                : Path.Combine(dir, "VideoTranslator.exe");
        if (File.Exists(exe)) Process.Start(new ProcessStartInfo(exe) { UseShellExecute = true, WorkingDirectory = Path.GetDirectoryName(exe) });
    }

    async Task Install(Options o)
    {
        if (ExitCode == 0) { Close(); return; }   // after a finished (or simulated) install the one button is "Đóng"
        if (opt.Preview is not null) return;   // the preview floors show states; pressing anything must never install for real (review P0-4)
        if (!updating)
        {
            o.Target = target.Text.Trim().Trim('"');
            o.Export = export.Text.Trim().Trim('"') is { Length: > 0 } x ? x : null;
            o.Import = import.Text.Trim().Trim('"') is { Length: > 0 } y ? y : null;
            o.Language = lang;
            o.Desktop = desktop.Checked; o.Native = native.Checked; o.Capture = capture.Checked; o.Gpu = gpu.Checked; o.Voice = voice.Checked;
            o.RustEdition = edition.SelectedIndex == 1;
            if (Path.IsPathFullyQualified(o.Target) && (Installer.Running(o.Target).Count > 0 || Installer.Running(Path.Combine(o.Target, "VideoTranslator")).Count > 0)
                && MessageBox.Show(this, L("Ứng dụng đang chạy và sẽ bị đóng để cài. Việc đang xử lý dở sẽ mất. Tiếp tục?"), L("Cài đặt Ariko Bot"),
                    MessageBoxButtons.OKCancel, MessageBoxIcon.Warning, MessageBoxDefaultButton.Button2) != DialogResult.OK) return;
        }
        // /NONATIVE stays honoured in update mode too: Options.From already sets Native for /UPDATE unless /NONATIVE said otherwise (review P0-3)
        busy = true; installBtn.Enabled = false; cancelBtn.Enabled = false;
        mascot.SetWorking(true);
        clock.Restart(); ema = 0; lastDone = 0; lastStamp = Environment.TickCount64;   // lastStamp=0 divided the first sample by the machine's uptime (V recheck V3)
        bar.Value = 0; bar.Visible = true;
        var report = new Progress<InstallProgress>(OnProgress);
        string where = ""; string launch = "";
        try
        {
            (where, launch) = await Task.Run(() => Installer.Run(o, p => ((IProgress<InstallProgress>)report).Report(p)));
            if (token.Text.Trim() is { Length: > 0 } key)
                try { SaveToken(key); } catch (Exception) { /* installed already: a key file that will not write must not undo the run (review P0-6) */ }
            ExitCode = 0;
            busy = false;
            bar.SetBusy(false); bar.Maximum = 100; bar.Value = 100;
            status.Text = L("Đã cài xong vào") + " " + where; tips.SetToolTip(status, status.Text);
            eta.Text = "";
            mascot.SetWorking(false); mascot.SetMood("happy");
            installBtn.Text = L("Đóng");
            if (updating) // the app asked for this: put it back up (from the folder the installer really used) and hide ourselves
            {
                RelaunchApp(where, o.Relaunch);
                Close();
                return;
            }
            if (open.Checked) Process.Start(new ProcessStartInfo(launch) { UseShellExecute = true, WorkingDirectory = Path.GetDirectoryName(launch) });
        }
        catch (Exception e)
        {
            busy = false;
            ExitCode = e is ArgumentException ? 1 : e is RolledBack { Restored: false } ? 3 : 2;
            restored = e is RolledBack { Restored: true };
            status.Text = L("Chưa cài được.");
            eta.Text = "";
            bar.SetBusy(false);
            mascot.SetWorking(false); mascot.SetMood("error");
            // the app already stopped for this update, so nobody else can tell the owner what failed: say it here, and
            // when the old version came back whole (restored), let them take it up again (Program.cs's old contract)
            if (updating)
            {
                MessageBox.Show(this, e.Message, L("Lỗi cài đặt"), MessageBoxButtons.OK, MessageBoxIcon.Error);
                if (restored) RelaunchApp(o.Target, o.Relaunch);
                cancelBtn.Visible = true; cancelBtn.Enabled = true;
                FitHeight();
                return;
            }
            MessageBox.Show(this, e.Message, L("Lỗi cài đặt"), MessageBoxButtons.OK, MessageBoxIcon.Error);
        }
        installBtn.Enabled = true; cancelBtn.Enabled = true;
        FitHeight();
    }

    /// <summary>/PREVIEW=ready|extracting|done|error|update paints the states for screenshots without touching disk (docs/research/agy-installer-ui.md §4).</summary>
    void Preview(string mode)
    {
        bar.Visible = mode is not ("ready" or null);
        switch (mode)
        {
            case "extracting":
            case "update":   // /PREVIEW=update was a required state but had no case: it painted an empty "Đang cập nhật:"
                             // line with a dead 0% bar and an idle mascot (V review F-02) — now it runs the same progress sim
            {
                busy = true; installBtn.Enabled = false; cancelBtn.Enabled = false;
                clock.Restart(); ema = 0; lastDone = 0; lastStamp = Environment.TickCount64;
                mascot.SetWorking(true);   // the flame ring has to spin in the preview too, like the real run (V review F-02)
                long total = 640_000_000, done = 0;
                var labels = new[] { "Ứng dụng", "Giao diện", "Python và thư viện" };
                if (mode == "update" && updateLine is { } ul && ModuleNames().Length == 0)
                    ul.Text = L("Đang cập nhật: ") + string.Join(", ", labels.Select(L));   // a dev folder has no zips: the previewed floor still names its modules (V recheck V5)
                var sim = previewTimer = new System.Windows.Forms.Timer { Interval = 90 };
                sim.Tick += (_, _) =>
                {
                    done += 11_000_000;
                    if (done >= total)
                    {
                        sim.Stop(); sim.Dispose(); previewTimer = null; busy = false;   // dropped undisposed before: the timer held a window handle (review P0-4)
                        bar.SetBusy(false); bar.Maximum = 100; bar.Value = 100;
                        status.Text = L("Đã cài xong vào") + " C:\\Users\\You\\AppData\\Local\\Programs\\VideoTranslator"; tips.SetToolTip(status, status.Text);
                        eta.Text = "";   // an "còn ~1 giây" left beside "Đã cài xong" read as a stuck run (V review F-02)
                        if (updating) cancelBtn.Visible = true;   // the /UPDATE flow has no install button: "Đóng" rides cancelBtn (V recheck V5)
                        installBtn.Text = L("Đóng"); installBtn.Enabled = true; cancelBtn.Enabled = true;
                        mascot.SetWorking(false); mascot.SetMood("happy"); ExitCode = 0;
                        return;
                    }
                    OnProgress(new InstallProgress(InstallPhase.Extracting, labels[Math.Min((int)(done * 3 / total), 2)], (int)(done * 3 / total), 3, done, total));
                };
                sim.Start();
                break;
            }
            case "done":
                status.Text = L("Đã cài xong vào") + " C:\\Users\\You\\AppData\\Local\\Programs\\VideoTranslator";
                installBtn.Text = L("Đóng"); bar.SetBusy(false); bar.Maximum = 100; bar.Value = 100; mascot.SetMood("happy");
                ExitCode = 0;   // so "Đóng" really closes the preview instead of doing nothing (V review F-02)
                break;
            case "error":
                status.Text = L("Chưa cài được."); eta.Text = ""; bar.SetBusy(false); bar.Maximum = 100; bar.Value = 41; mascot.SetMood("error");
                break;
        }
        FitHeight();
    }
}

