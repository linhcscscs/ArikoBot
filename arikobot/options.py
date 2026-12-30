"""The options of one localize() run, grouped so the pipeline reads one object instead of 50+ loose parameters."""
from __future__ import annotations

from collections.abc import Callable, Sequence
from dataclasses import dataclass
from pathlib import Path


@dataclass
class LocalizeOptions:
    """Every knob of localize() except the input video and the output folder (those stay positional).

    Defaults match the historic localize() signature so old callers keep the same behaviour."""

    tgt: str = "vi"
    src: str | None = None
    model: str = "small"
    sub: bool = True
    dub: bool = False
    ocr: bool = False
    voice: str | None = None
    font: str = "C:/Windows/Fonts/arial.ttf"
    keep_bg: bool = True
    progress: Callable[[str], object] = print
    tts: str = "sapi"
    voice_ref: str | None = None
    expressive: bool = True
    ocr_mode: str = "erase"
    accents: bool = True
    refine_cfg: dict | None = None
    sub_formats: Sequence[str] = ("srt",)
    bilingual: bool = False
    denoise: bool = False
    song: bool = False
    agents: Sequence[str] = ()
    speakers: int = 1
    speaker_voices: str = ""
    sub_bg: str = ""
    sub_bg_opacity: float = 0.6
    review: bool = False
    segments: str | Path | None = None
    sub_size: int = 0
    sub_color: str = ""
    sub_top: bool = False
    glossary: str = ""
    fit: bool = False
    clip: str = ""
    ocr_region: str = ""
    vertical: str = ""
    logo: str | Path | None = None
    logo_pos: str = "tr"
    logo_opacity: float = 1.0
    voice_fx: str | None = None
    ocr_engine: str = "auto"
    translate_engine: str = "local"
    asr_engine: str = "local"
    asr_model: str = ""
    sub_font: str = ""
    sub_align: int = 0
    sub_margin_v: float | None = None
    sub_bold: bool = False
    sub_italic: bool = False
    sub_outline: float | None = None
    sub_outline_color: str = ""
    sub_shadow: float | None = None
    sub_spacing: float = 0.0
    sub_effect: str = ""
    sub_highlight_color: str = ""
    sub_fonts_dir: str = ""
