"""Subtitle text and files: SRT / VTT / ASS / TXT, the cue-text guards, the review file, glossary fixes and the burn-in export."""
from __future__ import annotations

import json
import os
import re
import shutil
import unicodedata
from collections.abc import Sequence
from pathlib import Path

from .media import EVEN, FFMPEG, VERTICAL, av_open, encode, has_picture, logo_graph, run, sound_args, video_size
from .sub_ass import SubStyle, build_ass
from .untrusted import opened


def strip_accents(text: str) -> str:
    """Vietnamese (and other) text without diacritics: 'Xin chào' -> 'Xin chao'."""
    t = unicodedata.normalize("NFD", text.replace("đ", "d").replace("Đ", "D"))
    return unicodedata.normalize("NFC", "".join(ch for ch in t if unicodedata.category(ch) != "Mn"))


def ts(t: float) -> str:
    h, r = divmod(int(t * 1000), 3600000)
    m, r = divmod(r, 60000)
    return f"{h:02}:{m:02}:{r // 1000:02},{r % 1000:03}"


def srt_segs(text: str) -> list[tuple[float, float, str]]:
    """Parse .srt back into (start, end, text) — delegates to rust/vtcore (core.srt_parse), the single source of truth."""
    from . import core
    return core.srt_parse(text or "")


def cue_text(text: str) -> str:
    """One subtitle's text as srt / vtt / ass can carry it, from any engine: line breaks stay but never a blank line (it ends
    a cue, and what follows could be a forged cue with its own times); other control characters (\\r, tab...) become spaces;
    "-->" becomes "→": in a text line, srt and vtt readers take it for the timing line of a new cue."""
    lines = ("".join(" " if unicodedata.category(c) == "Cc" else c for c in x).strip() for x in re.split(r"\r\n|[\n\u2028\u2029]", text))
    return "\n".join(x for x in lines if x).replace("-->", "→")


def vtt_text(text: str) -> str:
    """A cue's text as a WebVTT line shows it: "<" opens a tag that hides the text up to the next ">", "&" an entity; <b> <i> <u> stay."""
    return re.sub(r"<(?!/?[biu]>)", "&lt;", text.replace("&", "&amp;"))


def _vtt_ts(sec: float) -> str:
    return ts(sec).replace(",", ".")


def _ass_ts(sec: float) -> str:
    cs = int(round(sec * 100))
    return f"{cs // 360000}:{cs // 6000 % 60:02}:{cs // 100 % 60:02}.{cs % 100:02}"


def _plain_backslash(text: str) -> str:
    """"C:\\New" as ASS shows it: \\N, \\n and \\h are commands and eat a letter, so an invisible word joiner separates them."""
    return re.sub(r"\\(?=[Nnh{}])", "\\\\\u2060", text)


def ass_text(text: str) -> str:
    """A cue's text as an ASS Dialogue line shows it: "}" could close a tag and a stray "\\" could join with the next
    line's "\\N", so the escaping in sub_ass.ass_text covers braces both ways, backslash pairs and line breaks."""
    from .sub_ass import ass_text as _esc
    return _esc(text)


def burn_text(srt: str) -> str:
    """An .srt for ffmpeg's SRT reader, then libass. A line may come from an AI or an engine, so only {\\an8} (at the top, typed
    by the user) and <i> <b> <u> keep working; every other "{" and "<" is shown as text: {\\fs5000}, {\\p1}, <font size="5000">.
    A word joiner after them stops ffmpeg from turning them into tags; "\\{" is how libass shows a brace."""
    return re.sub(r"<(?!/?[biu]>)", "<\u2060", re.sub(r"\{(?!\\an[1-9]\})", "\\{\u2060", _plain_backslash(srt)))


def write_srt(segs: Sequence[tuple[float, float, str]], path: Path) -> None:
    path.write_text("".join(f"{i}\n{ts(a)} --> {ts(b)}\n{cue_text(t)}\n\n" for i, (a, b, t) in enumerate(segs, 1)),
                    encoding="utf-8")


def write_subs(segs: Sequence[tuple[float, float, str]], orig: Sequence[tuple[float, float, str]], outdir: Path, stem: str, tgt: str,
               formats: Sequence[str] = ("srt",), bilingual: bool = False,
               accents: bool = True, style: SubStyle | None = None, frames: tuple[int, int] | None = None) -> dict[str, Path]:
    """Export subtitles: srt / vtt / ass / txt. bilingual adds the original line under the translation (files named .bi.).
    The .ass files carry the full chosen style now (font, anchor, box, effects) on the video's real frame."""
    fix = (lambda t: t) if accents else strip_accents
    rows = [(a, b, cue_text(fix(t) + (f"\n{o}" if bilingual else ""))) for (a, b, t), (_, _, o) in zip(segs, orig)]
    tag = ".bi" if bilingual else ""
    out = {}
    for fmt in formats:
        path = outdir / f"{stem}.{tgt}{tag}.{fmt}"
        if fmt == "srt":
            body = "".join(f"{i}\n{ts(a)} --> {ts(b)}\n{t}\n\n" for i, (a, b, t) in enumerate(rows, 1))
        elif fmt == "vtt":
            body = "WEBVTT\n\n" + "".join(f"{_vtt_ts(a)} --> {_vtt_ts(b)}\n{vtt_text(t)}\n\n" for a, b, t in rows)
        elif fmt == "ass":
            w, h = frames or (1280, 720)
            body = build_ass(rows, w, h, tgt=tgt, style=style or SubStyle())
        elif fmt == "txt":
            body = "\n".join(t for _, _, t in rows) + "\n"
        else:
            continue
        path.write_text(body, encoding="utf-8")
        out[f"bi_{fmt}" if bilingual else fmt] = path
    return out


def load_segments(path: str | Path) -> tuple[str, list, list]:
    """Edited review file -> (source language, original segments, translated segments). Lines with empty text are dropped."""
    data = json.loads(Path(path).read_text(encoding="utf-8-sig"))
    orig, segs = [], []
    for s in data["segments"]:
        a, b, text = float(s["start"]), float(s["end"]), str(s["text"]).strip()
        if not text:
            continue
        if not 0 <= a < b:
            raise ValueError(f"mốc thời gian không hợp lệ: {a} -> {b}")
        orig.append((a, b, str(s.get("source", ""))))
        segs.append((a, b, text))
    if not segs:
        raise ValueError("không còn dòng phụ đề nào")
    return data["src"], orig, segs


def apply_glossary(text: str, pairs: Sequence[tuple[str, str]]) -> str:
    """pairs [(found_in_translation, preferred)]: whole-word, case-insensitive replacement in a translated line."""
    for a, b in pairs:
        text = re.sub(rf"(?<!\w){re.escape(a)}(?!\w)", lambda _: b, text, flags=re.IGNORECASE)
    return text


def parse_glossary(text: str) -> list[tuple[str, str]]:
    """One "from => to" per line; "#" comments and lines without "=>" are ignored."""
    out = []
    for line in (text or "").splitlines():
        a, sep, b = line.partition("=>")
        if sep and a.strip() and not line.lstrip().startswith("#"):
            out.append((a.strip(), b.strip()))
    return out


def export_video(cur, final, tmp: Path, srt=None, vertical: str = "", sub_bg: str = "", sub_bg_opacity: float = 0.6,
                 sub_size: int = 0, sub_color: str = "", sub_top: bool = False, logo=None, logo_pos: str = "tr",
                 logo_opacity: float = 1.0, style: SubStyle | None = None, segs=None, fonts_dir=None, tgt: str = "") -> None:
    """Writes the finished video: optional 9:16 frame, burnt-in subtitles and logo. With none of these it is a copy.

    Subtitles burn from a real burn.ass (sub_ass.build_ass): the old path piped an .srt through force_style, which
    could not carry font/align/effects and hid the box whenever an outline was wanted too. `segs` are the caller's
    cue lines; without them an old caller's `srt` is parsed back. style=None keeps the legacy field mapping."""
    filters = [VERTICAL[vertical]] if vertical else []
    st = style or SubStyle(size=sub_size, color=sub_color, bg=sub_bg, bg_opacity=sub_bg_opacity, top=sub_top)
    burn = [(a, b, cue_text(t)) for a, b, t in (segs if segs is not None else (srt_segs(Path(srt).read_text(encoding="utf-8")) if srt else []))
            if cue_text(t or "").strip()]
    # no line was recognised (music, a tone, silence): libass cannot open an empty file ("Invalid data found"), and there is nothing to burn
    if burn and has_picture(cur):
        # The filter syntax cannot carry every path (an apostrophe in "Rachel's" ends its quoting), so ffmpeg
        # runs inside tmp and reads a copy with a plain name; every other path must then be absolute.
        w, h = video_size(cur, vertical)
        (tmp / "burn.ass").write_text(build_ass(burn, w, h, tgt=tgt, style=st), encoding="utf-8")
        arg = "ass=burn.ass"
        if fonts_dir and any(f.suffix.lower() in (".ttf", ".otf", ".ttc") for f in Path(fonts_dir).glob("*")):
            here = tmp / "fonts"; here.mkdir(exist_ok=True)
            for f in Path(fonts_dir).iterdir():
                if f.suffix.lower() in (".ttf", ".otf", ".ttc"):
                    d = here / f.name
                    try:
                        os.link(f, d)
                    except OSError:
                        shutil.copy2(f, d)
            arg += ":fontsdir=fonts"
        filters.append(arg)
    src, out = os.path.abspath(cur), os.path.abspath(final)
    if filters or logo or Path(src).suffix.lower() != Path(out).suffix.lower():  # another container is written, not copied under its name
        filters.append(EVEN)
    if filters and not has_picture(src):  # a song: nothing to draw on, and its cover cannot be encoded as a video
        run(FFMPEG, "-y", *opened(src), "-vn", *sound_args(src), out)
    elif logo:
        import av
        with av_open(src) as probe:
            width = 1080 if vertical else probe.streams.video[0].width
        encode([*opened(src), "-i", os.path.abspath(logo), "-filter_complex", logo_graph(filters, width, logo_pos, logo_opacity)],
               [*sound_args(src), out], cwd=tmp)
    elif filters:
        encode([*opened(src), "-vf", ",".join(filters)], [*sound_args(src), out], cwd=tmp)
    else:
        shutil.copy(src, out)
