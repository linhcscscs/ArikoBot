"""Voice profiles: turn a recording (your own voice) or a video (the speaker in it) into a clean, transcribed dataset + a reference sample.

   source -> [Demucs vocal isolation] -> noise reduction -> loudness normalisation -> Whisper transcription -> clips
   voices/<name>/wavs/0001.wav ...   22.05 kHz mono clips (LJSpeech layout, what Piper / XTTS fine-tuning expect)
   voices/<name>/metadata.csv        0001|transcript
   voices/<name>/reference.wav       ~25 s of the cleanest speech: use it with `--tts xtts` or the kNN-VC clone engine
   voices/<name>/profile.json        stats + settings

Limit: one speaker per source. For a multi-speaker video give the speaker's time ranges (`ranges`), there is no diarization.
"""
import csv, json, re, shutil, wave
from pathlib import Path

import numpy as np

VOICES = Path("voices")
SR = 22050
NAME_RE = re.compile(r"^[\w][\w.\-]{0,40}$")


class BadRanges(ValueError):
    code = "INVALID_TIME_RANGE_E_G_00"

    def __init__(self):
        super().__init__("Khoảng thời gian không hợp lệ (vd 00:10-01:30,03:00-04:10)")


class NoClearSpeech(RuntimeError):
    code = "NO_CLEAR_SPEECH_SEGMENT_FOUND_TRY"

    def __init__(self):
        super().__init__("Không tìm được đoạn nói rõ ràng. Thử nguồn dài/sạch hơn, hoặc kiểm tra khoảng thời gian.")


def parse_ranges(text):
    """'00:10-01:30, 3:00-4:10' or '10-90' (seconds) -> [(10.0, 90.0), ...]"""
    def sec(t):
        parts = [float(p) for p in t.strip().split(":")]
        if len(parts) > 3:
            raise ValueError(t)
        return sum(p * 60 ** i for i, p in enumerate(reversed(parts)))
    out = []
    for piece in filter(str.strip, (text or "").replace(";", ",").split(",")):  # "10-90, ": the space after the last comma is no range
        try:
            a, b = piece.split("-")
            a, b = sec(a), sec(b)
        except ValueError:  # "10-", "1:2:3:4": the server's check lets digits, ":" and "-" in any order through
            raise BadRanges() from None
        if not 0 <= a < b:  # "90-10" would keep no line, and say so only after the whole cleaning and transcribing
            raise BadRanges()
        out.append((a, b))
    return out


def _read_wav(path):
    with wave.open(str(path), "rb") as w:
        assert w.getsampwidth() == 2 and w.getnchannels() == 1
        return np.frombuffer(w.readframes(w.getnframes()), np.int16).astype(np.float32) / 32768.0, w.getframerate()


def _write_wav(path, y, sr=SR):
    with wave.open(str(path), "wb") as w:
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(sr)
        w.writeframes((np.clip(y, -1, 1) * 32767).astype(np.int16).tobytes())


CHUNK, PAD = 600000, 30000  # the pieces noisereduce cuts the sound into itself (its defaults)


def _denoise(src, dest):
    """noisereduce, adaptive (copes with hiss, hum, fans, room noise), one of its own pieces at a time: the same result
    without a film's whole sound in memory."""
    import noisereduce as nr
    with wave.open(str(src), "rb") as r, wave.open(str(dest), "wb") as w:
        sr, n = r.getframerate(), r.getnframes()
        w.setnchannels(1); w.setsampwidth(2); w.setframerate(sr)
        size = CHUNK if n > CHUNK else n  # shorter: one piece of its own length
        for start in range(0, n, max(size, 1)):
            a = start - PAD  # with PAD around it, zeros past either end, as noisereduce reads its pieces
            piece = np.zeros(size + 2 * PAD)
            r.setpos(max(a, 0))
            got = np.frombuffer(r.readframes(min(a + len(piece), n) - max(a, 0)), np.int16).astype(np.float32) / 32768.0
            piece[max(a, 0) - a:max(a, 0) - a + len(got)] = got
            y = nr.reduce_noise(y=piece, sr=sr, stationary=False, prop_decrease=0.9, chunk_size=None, padding=0)
            w.writeframes((np.clip(y[PAD:PAD + min(size, n - start)].astype(np.float32), -1, 1) * 32767).astype(np.int16).tobytes())


def clean_audio(src, tmp, ffmpeg, denoise=True, isolate=False, progress=print):
    """Any audio/video -> cleaned mono 22.05 kHz wav. isolate=True also strips music/background with Demucs (slow, for videos)."""
    from .cli import demucs_split, run
    from .untrusted import opened
    raw = tmp / "raw.wav"
    if isolate:
        progress("Tách giọng khỏi nhạc nền")
        run(ffmpeg, "-y", "-i", demucs_split(src, tmp, ffmpeg) / "vocals.wav", "-ac", "1", "-ar", SR, "-sample_fmt", "s16", raw)
    else:
        run(ffmpeg, "-y", *opened(src), "-vn", "-ac", "1", "-ar", SR, "-sample_fmt", "s16", raw)
    if not denoise:
        return raw
    progress("Lọc tiếng ồn")
    den = tmp / "denoised.wav"
    _denoise(raw, den)
    out = tmp / "clean.wav"  # remove rumble + 50/60 Hz mains hum (and 2nd harmonics), then even out the loudness so every clip trains at a similar level
    run(ffmpeg, "-y", "-i", den, "-af", "highpass=f=80,highpass=f=80,bandreject=f=50:t=q:w=30,bandreject=f=60:t=q:w=30,bandreject=f=100:t=q:w=30,bandreject=f=120:t=q:w=30,loudnorm=I=-20:TP=-2:LRA=11", "-ar", SR, "-ac", 1, "-sample_fmt", "s16", out)
    return out


def _merge(segs, lo=1.5, hi=15.0, gap=0.5):
    """Whisper segments -> training-sized utterances (1.5-15 s): merge short neighbours, drop what stays too short."""
    out = []
    for s in segs:
        if out and (out[-1]["end"] - out[-1]["start"] < lo or s["start"] - out[-1]["end"] < 0.15) \
                and s["start"] - out[-1]["end"] <= gap and s["end"] - out[-1]["start"] <= hi:
            o = out[-1]
            o["end"], o["text"] = s["end"], f'{o["text"]} {s["text"]}'
            o["logprob"] = min(o["logprob"], s["logprob"])
        else:
            out.append(dict(s))
    return [o for o in out if lo <= o["end"] - o["start"] <= hi]


def train_voice(name, source, ffmpeg, lang=None, ranges="", denoise=True, isolate=False, model="small", root=None, progress=print):
    if not NAME_RE.fullmatch(name):  # match() lets a trailing line break through
        raise ValueError("Tên giọng chỉ gồm chữ, số, '_', '-', '.' (tối đa 41 ký tự)")
    rng = parse_ranges(ranges)  # a typo fails here, not after minutes of cleaning and transcribing
    root = Path(root) if root else VOICES
    outdir = root / name
    if outdir.exists():
        raise FileExistsError(f"Giọng '{name}' đã tồn tại: chọn tên khác hoặc xoá thư mục {outdir}")
    final, outdir = outdir, root / f".{name}.part"  # made aside and renamed when whole: a cancelled job (killed) leaves no half profile under the name
    shutil.rmtree(outdir, ignore_errors=True)  # what such a job left
    from .cli import work_dir
    tmp_ctx = work_dir()
    tmp = Path(tmp_ctx.name)
    try:
        wav = clean_audio(source, tmp, ffmpeg, denoise, isolate, progress)
        y, sr = _read_wav(wav)
        progress("Nhận dạng lời để cắt đoạn")
        from .cli import whisper
        gen, info = whisper(wav, model, lang)
        segs = [{"start": s.start, "end": s.end, "text": s.text.strip(), "logprob": s.avg_logprob}
                for s in gen if s.text.strip() and s.no_speech_prob < 0.5 and s.avg_logprob > -1.0
                and (not rng or any(a <= s.start and s.end <= b for a, b in rng))]
        clips = _merge(segs)
        if not clips:
            raise NoClearSpeech()  # a silent recording, or ranges around no speech
        progress("Ghi bộ dữ liệu")
        (outdir / "wavs").mkdir(parents=True)
        rows = []
        for i, c in enumerate(clips, 1):
            _write_wav(outdir / "wavs" / f"{i:04d}.wav", y[int(c["start"] * sr):int(c["end"] * sr)])
            rows.append((f"{i:04d}", c["text"]))
        with (outdir / "metadata.csv").open("w", encoding="utf-8", newline="") as f:
            csv.writer(f, delimiter="|", quoting=csv.QUOTE_NONE, quotechar=None, escapechar="\\").writerows(rows)  # quotechar: or every " gets a backslash
        best, total, parts = sorted(range(len(clips)), key=lambda i: -clips[i]["logprob"]), 0.0, []
        for i in best:  # reference sample: cleanest clips first, ~25 s
            if total >= 25:
                break
            parts += [y[int(clips[i]["start"] * sr):int(clips[i]["end"] * sr)], np.zeros(int(0.3 * sr), np.float32)]
            total += clips[i]["end"] - clips[i]["start"]
        _write_wav(outdir / "reference.wav", np.concatenate(parts))
        minutes = sum(c["end"] - c["start"] for c in clips) / 60
        prof = {"name": name, "language": info.language, "clips": len(clips), "minutes": round(minutes, 2), "denoise": denoise,
                "isolate_vocals": isolate, "sample_rate": SR, "reference_seconds": round(total, 1),
                "note": "Cần ~30+ phút sạch để fine-tune Piper/XTTS; reference.wav dùng ngay cho nhân bản giọng."}
        (outdir / "profile.json").write_text(json.dumps(prof, ensure_ascii=False, indent=1), encoding="utf-8")
        outdir.rename(final)
        return prof
    except BaseException:
        shutil.rmtree(outdir, ignore_errors=True)  # no half-made profile left behind
        raise
    finally:
        tmp_ctx.cleanup()


def list_voices(root=None):
    root = Path(root) if root else VOICES
    out = []
    for p in sorted(root.glob("*/profile.json")) if root.exists() else []:
        try:
            out.append(json.loads(p.read_text(encoding="utf-8")))
        except Exception:
            pass
    return out
