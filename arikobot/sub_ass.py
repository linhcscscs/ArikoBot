"""burn.ass writer: the subtitle style of the Video tab, as real ASS v4.00+ instead of force_style on an .srt.

One module, no imports from the pipeline, easy to unit test (docs/design/agy-subs-ass-plan.md §2). The C# side
(ArikoBot.Web/SubAss.cs) mirrors this byte-for-byte for Shorts, and the parity test compares the two.
Sizes are kept honest across the PlayResY change: the old path let libass scale FontSize 16 against its internal
288-line canvas; here the canvas is the real frame, so every default is converted back to the same visual height.
"""
from __future__ import annotations

import math
import re
import unicodedata
from dataclasses import dataclass

# families that carry the marks of each target script when the user did not pick a font (same table as core.py)
AUTO_FONT = {"zh": "Microsoft YaHei", "ja": "Yu Gothic", "ko": "Malgun Gothic", "th": "Leelawadee UI", "hi": "Nirmala UI"}

EFFECTS = ("", "fade", "pop", "slide", "glow", "typewriter", "highlight")


@dataclass
class SubStyle:
    """Flat mirror of the sub_* fields the app and the CLI exchange. Empty/None means "the automatic choice"."""
    font: str = ""
    size: int = 0                    # the old 8..72 scale (0 = auto), converted to frame pixels here
    color: str = ""                  # "#RRGGBB", "" = white
    align: int = 0                   # ASS numpad 1..9; 0 = fall back to `top`
    top: bool = False                # the pre-2.1 flag: True acts like align 8
    margin_v: float | None = None    # percent of frame height, None = auto (5.5 wide / 16 tall)
    bold: bool = False
    italic: bool = False
    outline: float | None = None     # on the old 0..6 scale; None = auto (2, or 0 when a box is drawn by the legacy path)
    outline_color: str = ""          # "" = black
    shadow: float | None = None
    spacing: float = 0.0             # 0..10
    bg: str = ""                     # "#RRGGBB", "" = no box
    bg_opacity: float = 0.6          # 0..1, how visible the text-free box is
    effect: str = ""                 # one of EFFECTS
    highlight_color: str = ""        # "" = the Aries Neko cue gold #FFD23F


def resolve_font(style: SubStyle, tgt: str) -> str:
    name = (style.font or "").strip()
    if name and re.fullmatch(r"[\w .\-]{1,80}", name, re.UNICODE):
        return name
    return AUTO_FONT.get((tgt or "")[:2].lower(), "Arial")


def resolve_align(style: SubStyle) -> int:
    return style.align if 1 <= style.align <= 9 else (8 if style.top else 2)


def ass_color(rgb: str, alpha: int = 0) -> str:
    """ASS colors are &HAABBGGRR, AA being transparency (00 opaque, FF invisible)."""
    rgb = (rgb or "").strip()
    if not re.fullmatch(r"#[0-9a-fA-F]{6}", rgb):
        rgb = "#FFFFFF"
    return f"&H{alpha & 0xFF:02X}{rgb[5:7]}{rgb[3:5]}{rgb[1:3]}"


def ass_text(text: str) -> str:
    """Escape everything ASS would read as markup, before any effect tag is added around it (plan §2.5)."""
    t = unicodedata.normalize("NFC", text or "")
    t = re.sub(r"\r\n|[\r\u2028\u2029]", "\n", t)
    t = re.sub(r"\\(?=[Nnh{}\n]|$)", "\\\\\u2060", t)   # a lone \ before a tag letter, or at line end before our \N
    t = t.replace("{", "\\{").replace("}", "\\}")
    t = re.sub(r"\\\{(\\an[1-9])\\\}", lambda m: "{" + m.group(1) + "}", t)   # the one tag a user may type: {\an8} lifts that cue (kept from burn.srt)
    return t.replace("\n", "\\N")


def _ts(seconds: float) -> str:
    cs = max(0, round(seconds * 100))
    h, rem = divmod(cs, 360000)
    m, rem = divmod(rem, 6000)
    s, cs = divmod(rem, 100)
    return f"{h}:{m:02d}:{s:02d}.{cs:02d}"


def _num(value: float) -> str:
    """ASS takes a dot decimal; trim trailing zeros so the file stays close to hand-written."""
    s = f"{value:.2f}".rstrip("0").rstrip(".")
    return s if s else "0"


def build_ass(segs, width: int, height: int, tgt: str = "", style: SubStyle | None = None) -> str:
    """The whole .ass document for `segs` = [(start, end, text)]. Callers pass lines already cued and accent-stripped."""
    st = style or SubStyle()
    w, h = (int(width), int(height))
    if w <= 0 or h <= 0:
        w, h = 1280, 720

    size_288 = st.size if st.size > 0 else (9 if h > w else 16)     # what the old force_style path measured
    fontsize = max(12, round(size_288 * h / 288))
    scale = min(w, h) / 540.0
    outline_val = st.outline if st.outline is not None else (0.0 if st.bg else 2.0)
    shadow_val = st.shadow if st.shadow is not None else (0.0 if st.bg else 1.0)
    outline_px = round(max(0.0, min(outline_val, 6.0)) * scale, 2)
    shadow_px = round(max(0.0, min(shadow_val, 6.0)) * scale, 2)
    spacing_px = round(max(0.0, min(st.spacing, 10.0)) * scale, 2)
    align = resolve_align(st)
    margin_l = margin_r = max(16, round(w * 0.04))
    mv_pct = st.margin_v if st.margin_v is not None else (16.0 if h > w else 5.5)
    margin_v = max(0, round(h * max(0.0, min(float(mv_pct), 35.0)) / 100.0))

    font = resolve_font(st, tgt)
    text_ass = ass_color(st.color or "#FFFFFF")
    outline_ass = ass_color(st.outline_color or "#000000")
    alpha = round((1 - max(0.0, min(float(st.bg_opacity), 1.0))) * 255)
    box_ass = ass_color(st.bg, alpha) if st.bg else ""
    box_pad = max(4, round(fontsize * 0.18)) if st.bg else 0

    # which styles this document needs: Default always; Box only when a background rides under stroked text (case 3);
    # Halo only for the glow effect (plan §2.4 and §2.6)
    glow = st.effect == "glow"
    glow_c = ass_color(st.color or "#FFFFFF")
    glow_b = round(outline_px + 3.5 * scale, 2)
    glow_blur = round(6.0 * scale, 1)
    head = ("[Script Info]\n"
            "ScriptType: v4.00+\n"
            f"PlayResX: {w}\nPlayResY: {h}\n"
            "WrapStyle: 0\nScaledBorderAndShadow: yes\n\n"
            "[V4+ Styles]\n"
            "Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, "
            "Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding\n")

    def style_line(name, primary, secondary, outline, back, border, out, sh, bold=None, italic=None):
        bold = st.bold if bold is None else bold
        italic = st.italic if italic is None else italic
        return (f"Style: {name},{font},{fontsize},{primary},{secondary},{outline},{back},"
                f"{-1 if bold else 0},{-1 if italic else 0},0,0,100,100,{_num(spacing_px)},0,{border},"
                f"{_num(out)},{_num(sh)},{align},{margin_l},{margin_r},{margin_v},1\n")

    styles = ""
    has_box = bool(st.bg) and (outline_px > 0 or shadow_px > 0)
    if st.bg and not has_box:   # case 2: the box IS the border, nothing to layer
        styles += style_line("Default", text_ass, text_ass, box_ass, box_ass, 3, box_pad, 0)
    else:
        if has_box:             # case 3 layer 0: the box, its own text invisible
            styles += style_line("Box", "&HFF000000", "&HFF000000", box_ass, box_ass, 3, box_pad, 0)
        styles += style_line("Default", text_ass, text_ass, outline_ass, "&H80000000", 1, outline_px, shadow_px)
    if glow:                    # the halo sits under the crisp text (plan §2.6 glow)
        styles += style_line("Halo", text_ass, text_ass, outline_ass, "&H80000000", 1, outline_px, 0)
    body = ["[Events]",
            "Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text"]

    def dialogue(layer, a, b, style_name, text, margins=(0, 0, 0)):
        body.append(f"Dialogue: {layer},{_ts(a)},{_ts(b)},{style_name},,{margins[0]},{margins[1]},{margins[2]},,{text}")

    for raw_a, raw_b, raw_text in segs:
        try:
            a, b = max(0.0, float(raw_a)), float(raw_b)
        except (TypeError, ValueError):
            continue
        b = max(a + 0.05, b)
        text = (raw_text or "").strip()
        if not text:
            continue
        dur_ms = max(50, round((b - a) * 1000))
        box_text = _effect(st.effect, text, dur_ms, w, h, align, margin_l, margin_r, margin_v, st, tgt)
        if has_box:   # the plate keeps the whole sentence settled; only the text layer animates (plan trap #11) —
            # fade, pop and slide move the whole cue, so the plate rides the same tag (§2.6); the rest hold it still
            box_tag = box_text if st.effect in ("fade", "pop", "slide") else _box_static(st.effect, dur_ms, text)
            dialogue(0, a, b, "Box", box_tag)
        base = 1 if has_box else 0
        if glow:
            halo = f"{{\\1a&HFF&\\3c{glow_c}&\\3a&H55&\\bord{_num(glow_b)}\\blur{_num(glow_blur)}\\shad0}}" + _effect(st.effect, text, dur_ms, w, h, align, margin_l, margin_r, margin_v, st, tgt)
            dialogue(base, a, b, "Halo", halo)
            base += 1
        dialogue(base, a, b, "Default", box_text)
    return head + styles + "\n" + "\n".join(body) + "\n"


def _box_static(effect: str, dur_ms: int, text: str) -> str:
    """Under an animated text layer the plate either fades in (short cues look solid) or simply holds."""
    return f"{{\\fad(100,100)}}{ass_text(text)}" if effect == "typewriter" else ass_text(text)


def _prep(text: str) -> str:
    """The NFC + newline fold ass_text() does, applied to the WHOLE cue before an effect splits it (§2.6)."""
    t = unicodedata.normalize("NFC", text or "")
    return re.sub(r"\r\n|[\r\u2028\u2029]", "\n", t)


AN_PREFIX = re.compile(r"\{\\an[1-9]\}")


def _split_an(t: str):
    """The one tag a user may type leads the cue (the burn.srt convention): an effect that cuts the text into
    pieces hands it to both layers whole, or the plate and the text would sit at different anchors (§2.5)."""
    m = AN_PREFIX.match(t)
    return (m.group(0), t[m.end():]) if m else ("", t)


def _effect(effect: str, text: str, dur_ms: int, w: int, h: int, align: int, ml: int, mr: int, mv: int, st: SubStyle, tgt: str = "") -> str:
    """`text` is the RAW cue text: every piece is ass_text()-escaped on its way out, so a tag never lands
    inside an escape and an escape never lands inside a tag (trap #5, V review 26/12)."""
    if effect == "fade":
        t = min(200, dur_ms // 3)
        return f"{{\\fad({t},{t})}}{ass_text(text)}"
    if effect == "pop":
        t = min(130, dur_ms // 2)
        return f"{{\\fscx82\\fscy82\\t(0,{t},0.6,\\fscx100\\fscy100)}}{ass_text(text)}"
    if effect == "slide":
        col, row = (align - 1) % 3, (align - 1) // 3
        x2 = (ml, w // 2, w - mr)[col]
        y2 = (h - mv, h // 2, mv)[row]
        dy = round(h * 0.035)
        y1 = max(0, y2 - dy) if row == 2 else y2 + dy
        t = min(180, dur_ms // 2)
        return f"{{\\move({x2},{y1},{x2},{y2},0,{t})\\fad({t},120)}}{ass_text(text)}"
    if effect == "glow":
        return ass_text(text)       # the halo style underneath carries the effect; the crisp line holds still
    if effect == "typewriter":
        return _typewriter(text, dur_ms)
    if effect == "highlight":
        return _highlight(text, dur_ms, st, tgt)
    return ass_text(text)


def _typewriter(text: str, dur_ms: int) -> str:
    """\\alpha (not \\k): hidden fill+border+shadow per chunk, revealed at its tick (plan §2.6).
    The chunks are cut from the raw text line by line, so `\\{`, `\\}` and a rescued `{\\an8}` stay whole
    and every tag closes; the breaks between lines go out untagged as \\N."""
    an, t = _split_an(_prep(text))
    tail = min(400, dur_ms // 5)
    reveal = max(50, dur_ms - tail)
    pieces = []
    for n, line in enumerate(t.split("\n")):
        if n:
            pieces.append(None)   # a line break, passed through untagged
        chars = list(line)
        visible = sum(1 for ch in chars if not ch.isspace())
        step = max(1, math.ceil(visible / 80)) if visible > 80 else 1
        for group in _group(chars, step):
            pieces.append(group)
    total = max(1, sum(1 for p in pieces if p is not None))
    out, seen = [], 0
    for piece in pieces:
        if piece is None:
            out.append("\\N")
            continue
        esc = ass_text(piece)
        i = seen
        seen += 1
        if i == 0:
            out.append(esc)
            continue
        tick = round(i * reveal / total)
        out.append("{\\alpha&HFF&\\t(" + f"{tick},{tick},\\alpha&H00&)" + "}" + esc)
    return an + "".join(out)


def _group(chars, step):
    for i in range(0, len(chars), step):
        yield "".join(chars[i:i + step])


CJK = ("zh", "ja", "th")


def _highlight(text: str, dur_ms: int, st: SubStyle, tgt: str = "") -> str:
    """Colour each word in from `hi` at its share of the cue and back to base at the end of its window.
    Words are cut from the raw text line by line (§2.6 step 1) and escaped per token; the 2–3-sign clusters
    are for the scripts without spaces, decided by the TARGET language — a stray emoji in a vi cue does not
    cluster-split its words (V review 26/12)."""
    hi = ass_color(st.highlight_color or "#FFD23F")
    base = ass_color(st.color or "#FFFFFF")
    if hi[4:] == base[4:]:          # same colour: nothing to animate
        return ass_text(text)
    an, t = _split_an(_prep(text))
    cjk = (tgt or "")[:2].lower() in CJK
    flat = []                       # ("br", None) between lines, ("tok", raw word) inside one
    for n, line in enumerate(t.split("\n")):
        if n:
            flat.append(("br", None))
        words = re.findall(r"\S+|\s+", line)
        if cjk and any(len(w) > 4 and not w.isspace() for w in words):
            words = _split_cjk(words)
        flat.extend(("tok", w) for w in words)
    weights = [max(1, sum(1 for ch in w if ch.isalnum())) if kind == "tok" and not w.isspace() else 0 for kind, w in flat]
    total = sum(weights)
    if total == 0:
        return ass_text(text)
    out, cum = [], 0
    for (kind, w), wt in zip(flat, weights):
        if kind == "br":
            out.append("\\N")
            continue
        if wt == 0:
            out.append(ass_text(w))
            continue
        esc = ass_text(w)
        t0 = round(cum / total * dur_ms)
        t1 = dur_ms if cum + wt >= total else round((cum + wt) / total * dur_ms)
        if t0 == 0:
            out.append(f"{{\\1c{hi}&\\t({t1},{t1},\\1c{base}&)}}{esc}" if t1 < dur_ms else f"{{\\1c{hi}&}}{esc}")
        elif t1 >= dur_ms:
            out.append(f"{{\\1c{base}&\\t({t0},{t0},\\1c{hi}&)}}{esc}")
        else:
            out.append(f"{{\\1c{base}&\\t({t0},{t0},\\1c{hi}&)\\t({t1},{t1},\\1c{base}&)}}{esc}")
        cum += wt
    return an + "".join(out)


def _split_cjk(words):
    out = []
    for w in words:
        if w.isspace() or len(w) <= 4:
            out.append(w)
            continue
        n = len(w)
        size = 3 if n >= 9 else 2
        for i in range(0, n, size):
            out.append(w[i:i + size])
    return out
