using System.Runtime.InteropServices;

// The app's "Aries Neko" identity for the installer: one palette, a light and a dark variant picked from Windows
// (the web's frontend/src/styles.css tokens and ui-native/src/theme.rs use the same values). The installer does not
// carry all six web themes; it follows the system and stays readable in High Contrast.
sealed class AriesTheme
{
    public bool Dark;
    public readonly Color HeaderBg, HeaderText, HeaderSub, Cue, Bg, Panel, Panel2, Field, Line, Line2, Text, Mute, Accent, PrimaryText, Ok, Err, Warn;
    public readonly (string From, string To) Primary = ("#FF8A1F", "#FFD23F");   // the app's .go button: warm flame, ink on top
    public readonly (string From, string Mid, string To) Fire = ("#FF2E62", "#FF8A1F", "#FFD23F");

    static Color Hex(string h) => ColorTranslator.FromHtml(h);

    public AriesTheme(bool dark)
    {
        Dark = dark;
        HeaderBg = Hex(dark ? "#0B0F1E" : "#14213D");       // --rail: deep night on both, the web keeps its brand band
        HeaderText = Hex(dark ? "#E9EDF7" : "#FFFFFF");
        HeaderSub = Hex(dark ? "#A3AFCC" : "#C3CCE0");      // --rail-text
        Cue = Hex("#FFD23F");                                // --cue: the thin yellow underline
        Bg = Hex(dark ? "#0F1428" : "#EEF1F6");              // --bg
        Panel = Hex(dark ? "#1A2244" : "#FFFFFF");           // --panel: the cards
        Panel2 = Hex(dark ? "#232D55" : "#E9EDF4");          // --panel2: secondary buttons
        Field = Hex(dark ? "#121A36" : "#FFFFFF");
        Line = Hex(dark ? "#36426E" : "#CFD6E2");            // --line
        Line2 = Hex(dark ? "#7483B5" : "#7D889E");           // input borders: >=3:1 on both grounds
        Text = Hex(dark ? "#E9EDF7" : "#14213D");
        Mute = Hex(dark ? "#A3AFCC" : "#56617A");            // --mute
        Accent = Hex(dark ? "#6FBBED" : "#2456C9");          // --accent
        PrimaryText = Hex("#14213D");                        // ink on flame: over 7:1
        Ok = Hex(dark ? "#4FD69C" : "#0F7A4D");
        Err = Hex(dark ? "#FF8A8A" : "#C02B2B");
        Warn = Hex(dark ? "#FFD97A" : "#7A5200");
    }

    /// <summary>Dark when Windows apps do (the registry value says it; no key = light). High Contrast never takes custom colours.</summary>
    public static bool FollowsDark()
    {
        if (SystemInformation.HighContrast) return false; // caller then keeps SystemColors; this only picks between our two palettes
        try
        {
            using var k = Microsoft.Win32.Registry.CurrentUser.OpenSubKey(@"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
            return k?.GetValue("AppsUseLightTheme") is int v && v == 0;
        }
        catch (Exception) { return false; }
    }

    /// <summary>Paints the Windows title bar of a form the same deep night as our header band. Silently no-ops where DWM cannot.</summary>
    public static void PaintTitleBar(IntPtr hwnd, bool dark, Color? caption = null, Color? text = null)
    {
        try
        {
            // the header band is night in both themes, so the caption buttons follow the caption's real brightness,
            // not the page's: light mode used to get dark glyphs and pale buttons on the dark navy (review P1-2)
            int on = dark || caption is Color cc && cc.GetBrightness() < 0.5f ? 1 : 0;
            // 20 is DWMWA_USE_IMMERSIVE_DARK_MODE from Win10 2004, 19 before it
            if (DwmSetWindowAttribute(hwnd, 20, ref on, 4) != 0) DwmSetWindowAttribute(hwnd, 19, ref on, 4);
            if (caption is Color c)
            {
                int rgb = c.R | c.G << 8 | c.B << 16;
                DwmSetWindowAttribute(hwnd, 35, ref rgb, 4); // DWMWA_CAPTION_COLOR: Windows 11 only, harmless elsewhere
                Color tc = text ?? Color.White;              // COLORREF is BGR: hand it through the same order as the caption
                int txt = tc.R | tc.G << 8 | tc.B << 16;
                DwmSetWindowAttribute(hwnd, 36, ref txt, 4); // DWMWA_TEXT_COLOR
            }
        }
        catch (Exception) { /* an old Windows without the attributes: the header band is the design, not the title bar */ }
    }
    [DllImport("dwmapi.dll")] static extern int DwmSetWindowAttribute(IntPtr hwnd, int attr, ref int value, int size);
}
