using System.Globalization;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

/// <summary>
/// The subtitle style of the Video tab as a real ASS v4.00+ document — the byte-for-byte C# twin of
/// arikobot/sub_ass.py (docs/design/agy-subs-ass-plan.md §2), so the Python-free Shorts path burns
/// exactly what the Python pipeline burns. tests/sub_style_test.js feeds both the same segments and style
/// and compares the two documents byte by byte; every rounding here is the Python one (half-to-even).
/// </summary>
public static partial class SubAss
{
    /// <summary>Flat mirror of the sub_* fields (SubStyle in sub_ass.py). null/"" means "the automatic choice".</summary>
    public record SubStyle(
        string Font = "", int Size = 0, string Color = "", int Align = 0, bool Top = false,
        double? MarginV = null, bool Bold = false, bool Italic = false,
        double? Outline = null, string OutlineColor = "", double? Shadow = null, double Spacing = 0,
        string Bg = "", double BgOpacity = 0.6, string Effect = "", string HighlightColor = "");

    // families that carry the marks of each target script when the user did not pick a font (the core.py table)
    static readonly Dictionary<string, string> AutoFont = new()
    { ["zh"] = "Microsoft YaHei", ["ja"] = "Yu Gothic", ["ko"] = "Malgun Gothic", ["th"] = "Leelawadee UI", ["hi"] = "Nirmala UI" };

    static readonly CultureInfo Inv = CultureInfo.InvariantCulture;

    public static string ResolveFont(SubStyle st, string tgt)
    {
        var name = (st.Font ?? "").Trim();
        var tt = tgt ?? "";
        var t = (tt.Length >= 2 ? tt[..2] : tt).ToLowerInvariant();
        return name != "" && GoodFontName().IsMatch(name) ? name : AutoFont.TryGetValue(t, out var f) ? f : "Arial";
    }

    [GeneratedRegex(@"^[\w .\-]{1,80}$")] private static partial Regex GoodFontName();
    [GeneratedRegex(@"^#[0-9a-fA-F]{6}$")] private static partial Regex HexColor();

    public static int ResolveAlign(SubStyle st) => st.Align is >= 1 and <= 9 ? st.Align : (st.Top ? 8 : 2);

    /// <summary>ASS colors are &amp;HAABBGGRR, AA being transparency (00 opaque, FF invisible); the hex digits keep their case.</summary>
    public static string AssColor(string rgb, int alpha = 0)
    {
        rgb = (rgb ?? "").Trim();
        if (!HexColor().IsMatch(rgb)) rgb = "#FFFFFF";
        return $"&H{alpha & 0xFF:X2}{rgb[5]}{rgb[6]}{rgb[3]}{rgb[4]}{rgb[1]}{rgb[2]}";
    }

    /// <summary>Escape everything ASS would read as markup, before any effect tag is added around it (plan §2.5).</summary>
    public static string AssText(string text)
    {
        var t = (text ?? "").Normalize(NormalizationForm.FormC);
        t = Regex.Replace(t, "\r\n|[\r\u2028\u2029]", "\n");
        t = Regex.Replace(t, @"\\(?=[Nnh{}\n]|$)", "\\\u2060");   // a lone \ before a tag letter, or at line end before our \N: doubled, then a word-joiner keeps libass from reading the tag
        t = t.Replace("{", "\\{").Replace("}", "\\}");
        t = Regex.Replace(t, @"\\\{(\\an[1-9])\\\}", "{$1}"); // the one tag a user may type: {\an8} lifts that cue (kept from burn.srt)
        return t.Replace("\n", "\\N");
    }

    static string Ts(double seconds)
    {
        var cs = (long)Math.Round(Math.Max(0, seconds) * 100);
        return $"{cs / 360000}:{cs / 6000 % 60:00}:{cs / 100 % 60:00}.{cs % 100:00}";
    }

    /// <summary>ASS takes a dot decimal; trailing zeros go so the file stays close to hand-written (the Python f"{v:.2f}" strip).</summary>
    static string Num(double value)
    {
        var s = value.ToString("0.00", Inv).TrimEnd('0').TrimEnd('.');
        return s.Length == 0 ? "0" : s;
    }

    /// <summary>Python's round(v, digits): the EXACT binary value rounded (Math.Round(v, d) scales by 10^d first, so
    /// 2.675 becomes 267.5 and rounds to 2.68 where Python says 2.67 — a byte-parity breaker, V review M4-V8).
    /// G33, not G17: 17 digits re-rounds 1.114999999999999991… back up to the 1.115 midpoint and the tie goes the
    /// wrong way (V recheck V8-R1); 33 digits keep the side of the midpoint the binary value really sits on.</summary>
    static double RoundPy(double v, int digits)
    {
        if (!double.IsFinite(v)) return v;
        var exact = decimal.Parse(v.ToString("G33", Inv), NumberStyles.Float, Inv);
        return (double)decimal.Round(exact, digits, MidpointRounding.ToEven);
    }
    static double Round2(double v) => RoundPy(v, 2);
    static double Clamp(double v, double lo, double hi) => Math.Min(hi, Math.Max(lo, v));

    public static string Build(List<SubLine> segs, int width, int height, string tgt, SubStyle? style = null)
    {
        var st = style ?? new SubStyle();
        int w = width, h = height;
        if (w <= 0 || h <= 0) { w = 1280; h = 720; }

        var size288 = st.Size > 0 ? st.Size : (h > w ? 9 : 16);          // what the old force_style path measured
        var fontsize = Math.Max(12, (int)Math.Round(size288 * (double)h / 288));
        var scale = Math.Min(w, h) / 540.0;
        var outlineVal = st.Outline ?? (st.Bg != "" ? 0.0 : 2.0);
        var shadowVal = st.Shadow ?? (st.Bg != "" ? 0.0 : 1.0);
        var outlinePx = Round2(Clamp(outlineVal, 0, 6) * scale);
        var shadowPx = Round2(Clamp(shadowVal, 0, 6) * scale);
        var spacingPx = Round2(Clamp(double.IsFinite(st.Spacing) ? st.Spacing : 0, 0, 10) * scale);
        var align = ResolveAlign(st);
        var marginL = Math.Max(16, (int)Math.Round(w * 0.04));
        var marginR = marginL;
        var mvPct = st.MarginV ?? (h > w ? 16.0 : 5.5);
        var marginV = Math.Max(0, (int)Math.Round(h * Clamp(mvPct, 0, 35) / 100.0));

        var font = ResolveFont(st, tgt);
        var textAss = AssColor(st.Color != "" ? st.Color : "#FFFFFF");
        var outlineAss = AssColor(st.OutlineColor != "" ? st.OutlineColor : "#000000");
        var alpha = (int)Math.Round((1 - Clamp(double.IsFinite(st.BgOpacity) ? st.BgOpacity : 0.6, 0, 1)) * 255);
        var boxAss = st.Bg != "" ? AssColor(st.Bg, alpha) : "";
        var boxPad = st.Bg != "" ? Math.Max(4, (int)Math.Round(fontsize * 0.18)) : 0;

        // which styles this document needs: Default always; Box only when a background rides under stroked text (case 3);
        // Halo only for the glow effect (plan §2.4 and §2.6)
        var glow = st.Effect == "glow";
        var glowC = AssColor(st.Color != "" ? st.Color : "#FFFFFF");
        var glowB = Round2(outlinePx + 3.5 * scale);
        var glowBlur = RoundPy(6.0 * scale, 1);
        var head = "[Script Info]\n"
            + "ScriptType: v4.00+\n"
            + $"PlayResX: {w}\nPlayResY: {h}\n"
            + "WrapStyle: 0\nScaledBorderAndShadow: yes\n\n"
            + "[V4+ Styles]\n"
            + "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
            + "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n";

        string StyleLine(string name, string primary, string secondary, string outline, string back, int border, double outPx, double sh, bool? bold = null, bool? italic = null) =>
            $"Style: {name},{font},{fontsize},{primary},{secondary},{outline},{back},"
            + $"{(bold ?? st.Bold ? -1 : 0)},{(italic ?? st.Italic ? -1 : 0)},0,0,100,100,{Num(spacingPx)},0,{border},"
            + $"{Num(outPx)},{Num(sh)},{align},{marginL},{marginR},{marginV},1\n";

        var styles = new StringBuilder();
        var hasBox = st.Bg != "" && (outlinePx > 0 || shadowPx > 0);
        if (st.Bg != "" && !hasBox)     // case 2: the box IS the border, nothing to layer
            styles.Append(StyleLine("Default", textAss, textAss, boxAss, boxAss, 3, boxPad, 0));
        else
        {
            if (hasBox)                 // case 3 layer 0: the box, its own text invisible
                styles.Append(StyleLine("Box", "&HFF000000", "&HFF000000", boxAss, boxAss, 3, boxPad, 0));
            styles.Append(StyleLine("Default", textAss, textAss, outlineAss, "&H80000000", 1, outlinePx, shadowPx));
        }
        if (glow)                       // the halo sits under the crisp text (plan §2.6 glow)
            styles.Append(StyleLine("Halo", textAss, textAss, outlineAss, "&H80000000", 1, outlinePx, 0));

        var body = new List<string> { "[Events]", "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text" };
        void Dialogue(int layer, double a, double b, string styleName, string text) =>
            body.Add($"Dialogue: {layer},{Ts(a)},{Ts(b)},{styleName},,0,0,0,,{text}");

        foreach (var seg in segs)
        {
            var a = Math.Max(0.0, seg.Start);
            var b = Math.Max(a + 0.05, seg.End);
            var text = (seg.Text ?? "").Trim();
            if (text == "") continue;
            var durMs = Math.Max(50, (int)Math.Round((b - a) * 1000));
            var boxText = Effect(st.Effect, text, durMs, w, h, align, marginL, marginR, marginV, st, tgt);
            if (hasBox)                 // the plate keeps the whole sentence settled; only the text layer animates (plan trap #11) —
                Dialogue(0, a, b, "Box", st.Effect is "fade" or "pop" or "slide" ? boxText : BoxStatic(st.Effect, text));   // fade, pop and slide move the whole cue, so the plate rides the same tag (§2.6)
            var layer = hasBox ? 1 : 0;
            if (glow)
            {
                var halo = $"{{\\1a&HFF&\\3c{glowC}&\\3a&H55&\\bord{Num(glowB)}\\blur{Num(glowBlur)}\\shad0}}"
                    + Effect(st.Effect, text, durMs, w, h, align, marginL, marginR, marginV, st, tgt);
                Dialogue(layer, a, b, "Halo", halo);
                layer += 1;
            }
            Dialogue(layer, a, b, "Default", boxText);
        }
        return head + styles + "\n" + string.Join("\n", body) + "\n";
    }

    /// <summary>Under an animated text layer the plate either fades in (short cues look solid) or simply holds.</summary>
    static string BoxStatic(string effect, string text) => effect == "typewriter" ? $"{{\\fad(100,100)}}{AssText(text)}" : AssText(text);

    /// <summary>The NFC + newline fold AssText() does, applied to the WHOLE cue before an effect splits it (§2.6).</summary>
    static string Prep(string text) => Regex.Replace((text ?? "").Normalize(NormalizationForm.FormC), "\r\n|[\r\u2028\u2029]", "\n");

    [GeneratedRegex(@"^\{\\an[1-9]\}")] private static partial Regex AnPrefix();

    /// <summary>The one tag a user may type leads the cue (the burn.srt convention): an effect that cuts the text
    /// into pieces hands it to both layers whole, or the plate and the text would sit at different anchors (§2.5).</summary>
    static (string An, string Tail) SplitAn(string t) =>
        AnPrefix().Match(t) is { Success: true } m ? (m.Value, t[m.Length..]) : ("", t);

    /// <summary>`text` is the RAW cue text: every piece is AssText()-escaped on its way out, so a tag never lands
    /// inside an escape and an escape never lands inside a tag (trap #5, V review 26/12).</summary>
    static string Effect(string effect, string text, int durMs, int w, int h, int align, int ml, int mr, int mv, SubStyle st, string tgt)
    {
        switch (effect)
        {
            case "fade":
            { var t = Math.Min(200, durMs / 3); return $"{{\\fad({t},{t})}}{AssText(text)}"; }
            case "pop":
            { var t = Math.Min(130, durMs / 2); return $"{{\\fscx82\\fscy82\\t(0,{t},0.6,\\fscx100\\fscy100)}}{AssText(text)}"; }
            case "slide":
            {
                var col = (align - 1) % 3; var row = (align - 1) / 3;
                var x2 = new[] { ml, w / 2, w - mr }[col];
                var y2 = new[] { h - mv, h / 2, mv }[row];
                var dy = (int)Math.Round(h * 0.035);
                var y1 = row == 2 ? Math.Max(0, y2 - dy) : y2 + dy;
                var t = Math.Min(180, durMs / 2);
                return $"{{\\move({x2},{y1},{x2},{y2},0,{t})\\fad({t},120)}}{AssText(text)}";
            }
            case "glow": return AssText(text);   // the halo style underneath carries the effect; the crisp line holds still
            case "typewriter": return Typewriter(text, durMs);
            case "highlight": return Highlight(text, durMs, st, tgt);
            default: return AssText(text);
        }
    }

    /// <summary>\alpha (not \k): hidden fill+border+shadow per chunk, revealed at its tick (plan §2.6).
    /// The chunks are cut from the raw text line by line, so \{, \} and a rescued {\an8} stay whole
    /// and every tag closes; the breaks between lines go out untagged as \N.</summary>
    static string Typewriter(string text, int durMs)
    {
        var (an, t) = SplitAn(Prep(text));
        var tail = Math.Min(400, durMs / 5);
        var reveal = Math.Max(50, durMs - tail);
        var pieces = new List<string?>();       // null = a line break, passed through untagged
        var lines = t.Split('\n');
        for (var n = 0; n < lines.Length; n++)
        {
            if (n > 0) pieces.Add(null);
            var runes = lines[n].EnumerateRunes().ToList();
            var visible = runes.Count(r => !IsSpaceRune(r));
            var step = visible > 80 ? (visible + 79) / 80 : 1;
            for (var i = 0; i < runes.Count; i += step)
                pieces.Add(string.Concat(runes.Skip(i).Take(step).Select(r => r.ToString())));
        }
        var total = Math.Max(1, pieces.Count(p => p is not null));
        var outText = new StringBuilder(); var seen = 0;
        foreach (var piece in pieces)
        {
            if (piece is null) { outText.Append("\\N"); continue; }
            var esc = AssText(piece);
            var i = seen++;
            if (i == 0) { outText.Append(esc); continue; }
            var tick = (long)Math.Round(i * (double)reveal / total);
            outText.Append("{\\alpha&HFF&\\t(").Append(tick).Append(',').Append(tick).Append(",\\alpha&H00&)}").Append(esc);
        }
        return an + outText;
    }

    /// <summary>Colour each word in from `hi` at its share of the cue and back to base at the end of its window.
    /// Words are cut from the raw text line by line (§2.6 step 1) and escaped per token; the 2–3-sign clusters
    /// are for the scripts without spaces, decided by the TARGET language — a stray emoji in a vi cue does not
    /// cluster-split its words (V review 26/12).</summary>
    static string Highlight(string text, int durMs, SubStyle st, string tgt)
    {
        var hi = AssColor(st.HighlightColor != "" ? st.HighlightColor : "#FFD23F");
        var baseCol = AssColor(st.Color != "" ? st.Color : "#FFFFFF");
        if (hi[4..] == baseCol[4..]) return AssText(text);      // same colour: nothing to animate
        var (an, t) = SplitAn(Prep(text));
        var tt = tgt ?? "";
        var cjk = (tt.Length >= 2 ? tt[..2] : tt).ToLowerInvariant() is "zh" or "ja" or "th";
        var flat = new List<(bool Br, string W)>();             // a break between lines, a raw word inside one
        var lines = t.Split('\n');
        for (var n = 0; n < lines.Length; n++)
        {
            if (n > 0) flat.Add((true, ""));
            List<string> words = [.. Regex.Matches(lines[n], @"\S+|\s+").Select(m => m.Value)];
            if (cjk && words.Any(wd => RuneLen(wd) > 4 && !IsSpace(wd))) words = SplitCjk(words);
            foreach (var wd in words) flat.Add((false, wd));
        }
        var weights = flat.Select(x => x.Br || IsSpace(x.W) ? 0 : Math.Max(1, x.W.EnumerateRunes().Count(IsAlnumRune))).ToList();
        var total = weights.Sum();
        if (total == 0) return AssText(text);
        var outText = new StringBuilder(); var cum = 0;
        for (var k = 0; k < flat.Count; k++)
        {
            if (flat[k].Br) { outText.Append("\\N"); continue; }
            var wd = flat[k].W; var wt = weights[k];
            if (wt == 0) { outText.Append(AssText(wd)); continue; }
            var esc = AssText(wd);
            var t0 = (long)Math.Round((double)cum / total * durMs);
            var t1 = cum + wt >= total ? durMs : (long)Math.Round((double)(cum + wt) / total * durMs);
            if (t0 == 0)
                outText.Append(t1 < durMs ? $"{{\\1c{hi}&\\t({t1},{t1},\\1c{baseCol}&)}}{esc}" : $"{{\\1c{hi}&}}{esc}");
            else if (t1 >= durMs)
                outText.Append($"{{\\1c{baseCol}&\\t({t0},{t0},\\1c{hi}&)}}{esc}");
            else
                outText.Append($"{{\\1c{baseCol}&\\t({t0},{t0},\\1c{hi}&)\\t({t1},{t1},\\1c{baseCol}&)}}{esc}");
            cum += wt;
        }
        return an + outText;
    }

    static bool IsSpace(string w) => w.Length > 0 && w.All(char.IsWhiteSpace);

    // no space lives above the BMP, so a rune outside it is never one (the Python ch.isspace() of build 2.6)
    static bool IsSpaceRune(Rune r) => r.Value <= 0xFFFF && char.IsWhiteSpace((char)r.Value);

    static int RuneLen(string w) => w.EnumerateRunes().Count();

    // Python's ch.isalnum() counts every letter and every number sign (the ² of "10 m²" included);
    // char.IsLetterOrDigit misses the No/Nl numbers, so the category is read per code point (V review M4-V4)
    static bool IsAlnumRune(Rune r) => char.GetUnicodeCategory(r.ToString(), 0) is
        UnicodeCategory.UppercaseLetter or UnicodeCategory.LowercaseLetter or UnicodeCategory.TitlecaseLetter
        or UnicodeCategory.ModifierLetter or UnicodeCategory.OtherLetter
        or UnicodeCategory.DecimalDigitNumber or UnicodeCategory.LetterNumber or UnicodeCategory.OtherNumber;

    static List<string> SplitCjk(List<string> words)
    {
        var outWords = new List<string>();
        foreach (var w in words)
        {
            if (IsSpace(w) || RuneLen(w) <= 4) { outWords.Add(w); continue; }
            var runes = w.EnumerateRunes().ToList();
            var size = runes.Count >= 9 ? 3 : 2;
            for (var i = 0; i < runes.Count; i += size) outWords.Add(string.Concat(runes.Skip(i).Take(size).Select(r => r.ToString())));
        }
        return outWords;
    }

    // ---- the Video-tab style as the server's prefs keep it (the JS migrateStyle/subFields of lib/videoJob.js) ----

    /// <summary>
    /// Overwrites the sub_* fields of `f` with the client style saved in prefs under "vt-style" (camelCase JSON),
    /// for a workflow whose burn runs with sub_share_style. A missing, unreadable or junk value leaves `f` as it is
    /// (the snapshot the page baked in) and answers false; the same normalisation as migrateStyle()/subFields().
    /// </summary>
    public static bool TryApplyClientStyle(JobsController.JobSettings f, string? json)
    {
        if (string.IsNullOrWhiteSpace(json)) return false;
        try
        {
            if (System.Text.Json.Nodes.JsonNode.Parse(json) is not System.Text.Json.Nodes.JsonObject o) return false;

            string S(string key) => o[key] is System.Text.Json.Nodes.JsonValue node && node.TryGetValue<string>(out var s) ? s : "";
            string OrDef(string key, string def) => o.ContainsKey(key) ? S(key) : def;   // a missing key takes the DEFAULT_STYLE value, an empty one stays empty — as migrateStyle() merges it
            bool B(string key) => o[key] is System.Text.Json.Nodes.JsonValue node && node.TryGetValue<bool>(out var b) && b;
            // a number or a string of one; a bool/null/array is "not there", exactly like the JS typeof check
            bool N(string key, out double value)
            {
                value = double.NaN;
                if (o[key] is not System.Text.Json.Nodes.JsonValue node) return false;
                if (node.TryGetValue<double>(out var d)) { value = d; return true; }
                if (node.TryGetValue<string>(out var st) && double.TryParse(st, NumberStyles.Float, Inv, out var p)) { value = p; return true; }
                return false;
            }
            double Num_(string key, double d) => N(key, out var v) && double.IsFinite(v) ? v : d;

            // align: a saved whole 1..9 wins; missing/''/0 lets the old pos decide; junk lands on 2 — branch for branch
            // what migrateStyle() in lib/videoJob.js does (a bool align counts as unset there, so it does here)
            double a = double.NaN; var hasAlign = false;
            if (o["align"] is System.Text.Json.Nodes.JsonValue av)
            {
                if (av.TryGetValue<double>(out var dn)) { hasAlign = true; a = dn; }
                else if (av.TryGetValue<string>(out var sn)) { hasAlign = sn != ""; if (hasAlign && !double.TryParse(sn, NumberStyles.Float, Inv, out a)) a = double.NaN; }   // junk is junk, never 0 (V review M4-V6: TryParse zeroes its out)
            }
            var pos = S("pos");
            int align;
            if (!hasAlign || a == 0) align = pos == "top" ? 8 : 2;
            else align = !double.IsNaN(a) && a == Math.Floor(a) && a is >= 1 and <= 9 ? (int)a : 2;
            int? margin = null;
            if (N("marginV", out var m) && double.IsFinite(m)) margin = (int)Math.Clamp(Math.Round(m), 0, 35);   // junk or "": auto (null), like subFields()
            var box = B("box");
            var opacity = Math.Clamp(Num_("opacity", 60), 0, 100);
            f.SubFont = S("font");
            f.SubSize = (int)Num_("size", 0);
            f.SubColor = S("color") == "#ffffff" ? "" : S("color");
            f.SubTop = align >= 7;
            f.SubAlign = align;
            f.SubMarginV = margin;
            f.SubBold = B("bold");
            f.SubItalic = B("italic");
            f.SubOutline = Math.Clamp(Num_("outline", 2), 0, 6);
            f.SubOutlineColor = OrDef("outlineColor", "#000000");
            f.SubShadow = Math.Clamp(Num_("shadow", 1), 0, 6);
            f.SubSpacing = Math.Clamp(Num_("spacing", 0), 0, 10);
            f.SubBg = box ? OrDef("boxColor", "#000000") : "";
            f.SubBgOpacity = opacity / 100;
            f.SubEffect = S("effect");
            f.SubHighlightColor = OrDef("hiColor", "#ffd23f");
            return true;
        }
        catch (Exception e) when (e is System.Text.Json.JsonException or InvalidOperationException or FormatException or OverflowException) { return false; }   // prefs are user data: junk leaves the snapshot standing
    }

    /// <summary>Hardlink beside (0 extra bytes on one disk), a copy when the volume says no (plan §3.2/§5.1).</summary>
    public static void LinkFonts(string fromDir, string toDir)
    {
        Directory.CreateDirectory(toDir);
        foreach (var file in Directory.EnumerateFiles(fromDir))
        {
            if (Path.GetExtension(file).ToLowerInvariant() is not (".ttf" or ".otf" or ".ttc")) continue;   // a .TTF dropped in by hand rides along too (Fonts.cs reads names case-free)
            var dest = Path.Combine(toDir, Path.GetFileName(file));
            if (File.Exists(dest)) continue;
            if (!CreateHardLink(dest, file, IntPtr.Zero)) File.Copy(file, dest);
        }
    }

    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    static extern bool CreateHardLink(string newFileName, string existingFileName, IntPtr securityAttributes);
}
