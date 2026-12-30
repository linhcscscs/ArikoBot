"""Dubbing: the synthesized voice track, background separation (Demucs), the voice changer and line shortening for the slot."""
from __future__ import annotations

import os
import subprocess
import sys
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

from .media import EVEN, FFMPEG, duration, encode, has_picture, mp4_holds, run, ticker
from .untrusted import opened

CPS = 15  # characters a voice reads comfortably per second


def fit_lines(segs: Sequence[tuple[float, float, str]], cfg: dict, progress: Callable[[str], object] = print) -> list[tuple[float, float, str]]:
    """Ask the external LLM to shorten lines that cannot be spoken in their time slot. Keeps a line when the answer is not shorter."""
    from .refine import agent_pass
    long = [i for i, (a, b, x) in enumerate(segs) if len(x) > CPS * (b - a)]
    if not long:
        return list(segs)
    budget = [f"{max(int(CPS * (segs[i][1] - segs[i][0])), 8)}|{segs[i][2]}" for i in long]
    short = agent_pass(budget, 'Each line is "N|text". Shorten text to at most N characters, same language and meaning, natural speech. '
                               'Answer with the shortened text only, without the number.', cfg, progress)
    out = list(segs)
    for i, new in zip(long, short):
        new = new.split("|", 1)[1] if new.split("|", 1)[0].isdigit() else new
        if new.strip() and len(new) < len(segs[i][2]):
            out[i] = (segs[i][0], segs[i][1], new.strip())
    return out


def demucs_split(media, tmp: Path, ffmpeg: str = FFMPEG) -> Path:
    """Demucs two-stem split of any audio/video; returns the folder holding vocals.wav and no_vocals.wav."""
    # resolved through cli: tests patch run/need/opened on the cli namespace (re-exported here)
    from .cli import need, opened, run
    need("separate", "demucs")
    src = tmp / "full.wav"
    run(ffmpeg, "-y", *opened(media), "-vn", "-ac", "2", "-ar", "44100", src)
    run(sys.executable, "-m", "demucs.separate", "--two-stems=vocals", "-n", "htdemucs", "-o", tmp / "sep", src)
    return tmp / "sep" / "htdemucs" / src.stem


def separate_background(video, tmp: Path) -> Path:
    """The no-vocals track (music + ambience) as a wav path."""
    return demucs_split(video, tmp) / "no_vocals.wav"


def change_voice(path: Path, how: str) -> Path:
    """Passes one spoken line through the voice changer (rust/voice); `how` is its JSON."""
    changed = path.with_name(path.stem + "_fx.wav")
    if not os.environ.get("VT_VOICE"):
        raise ValueError("--voice-fx cần bộ đổi giọng: đặt biến VT_VOICE trỏ tới voice.exe")
    subprocess.run([os.environ["VT_VOICE"], "convert", str(path), str(changed), how], check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    return changed


def dub_audio(video: str | Path, segs: Sequence[tuple[float, float, str]], tmp: Path, out: str | Path, eng: Any,
              bg: str | Path | None = None, labels: Sequence[int] | None = None, engine_for: Callable[[int], Any] | None = None,
              progress: Callable[[str], object] | None = None, voice_fx: str | None = None) -> None:
    """labels/engine_for: speaker number per segment and speaker -> engine (role dubbing); otherwise `eng` reads everything."""
    from .tts import merge_sentences
    spoken = [i for i, s in enumerate(segs) if s[2].strip()]  # a glossary rule may leave a line empty: some voices fail on it
    segs, labels = [segs[i] for i in spoken], labels and [labels[i] for i in spoken]
    all_segs = segs
    if labels:  # merge sentences only inside one speaker's consecutive run
        from itertools import groupby
        segs, engines = [], []
        for spk, run_ in groupby(zip(labels, all_segs), key=lambda x: x[0]):
            merged = merge_sentences([s for _, s in run_])
            segs += merged; engines += [engine_for(spk)] * len(merged)
    else:
        segs = merge_sentences(segs)  # read whole sentences: better prosody than per-fragment
        engines = [eng] * len(segs)
    inputs, filters = [], []
    tick = ticker(progress) if progress else None
    for i, (a, b, text) in enumerate(segs):
        raw = tmp / f"tts{i}.wav"
        engines[i].say(text, raw)
        if voice_fx:
            raw = change_voice(raw, voice_fx)
        # speed up (never slow below 0.5x) to fit the original slot; chained atempo covers >2x
        r = min(max(duration(raw) / max(b - a, 0.2), 0.5), 4.0)
        tempo = f"atempo={r ** 0.5:.3f},atempo={r ** 0.5:.3f}" if r > 2 else f"atempo={r:.3f}"
        inputs.append(raw)
        filters.append((tempo, int(a * 1000)))
        if tick:
            tick(i + 1, len(segs))
    # in groups: one command for hundreds of lines is longer than Windows allows
    parts, delays = [], []
    for start in range(0, len(inputs), 60):
        group = inputs[start:start + 60]
        base = min(d for _, d in filters[start:start + 60])  # or every group file would begin with hours of silence
        delays.append(base)
        chains = [f"[{i}:a]{tempo},adelay={d - base}:all=1[a{i}]" for i, (tempo, d) in enumerate(filters[start:start + 60])]
        chains.append("".join(f"[a{i}]" for i in range(len(group))) + f"amix=inputs={len(group)}:normalize=0:duration=longest[m]")
        parts.append(tmp / f"mix{len(parts)}.wav")
        run(FFMPEG, "-y", *[x for f in group for x in ("-i", f)], "-filter_complex", ";".join(chains), "-map", "[m]", "-c:a", "pcm_f32le", parts[-1])
    if bg:  # separated music/ambience, kept under the new voice
        parts.append(bg)
    n = len(parts)
    picture = has_picture(video)
    # apad: without music the speech ends early, and -shortest would cut the video there. Only with a picture:
    # without one nothing would end the padded sound
    pad = ",apad" if picture else ""
    shift = [f"[{i + 1}:a]adelay={d}:all=1[p{i}]" for i, d in enumerate(delays)]
    pads = "".join(f"[p{i}]" if i < len(delays) else f"[{i + 1}:a]" for i in range(n))  # the music is not moved
    mix = ";".join([*shift, f"{pads}amix=inputs={n}:normalize=0:duration=longest{pad}[m]"]) if n else f"anullsrc,atrim=end={duration(video)}[m]"
    before = [*opened(video), *[x for f in parts for x in ("-i", f)], "-filter_complex", mix, "-map", "0:V?", "-map", "[m]"]
    after = ["-c:a", "aac", *(["-shortest"] if picture else []), out]
    if mp4_holds(video, "video"):
        run(FFMPEG, "-y", *before, "-c:v", "copy", *after)
    else:
        encode(before, ["-vf", EVEN, *after])
