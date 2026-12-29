"""Read a multi-role script aloud: "Role: line" per turn, each role with its own voice. Output: one .wav + a timeline .srt."""
import re, shutil, subprocess, tempfile, wave
from pathlib import Path

ROLE = re.compile(r"^\s*(?:\[([^\]\n]{1,30})\]|([^\s:：\[(][^:：\n(]{0,29}?)\s*(?:\(([^)\n]{1,20})\))?\s*[:：](?!\/\/)(?<!\d[:：](?=\d)))\s*(.*)$")  # "http://" and "10:30" are not a role
TAG = re.compile(r"^\s*\(([^)\n]{1,20})\)\s*(.*)$")

# emotion -> (speed x, pitch in semitones, gain in dB). Applied to the finished clip, so it works with every engine.
EMO = {}
for names, v in {
    "vui,happy,joy,hào hứng,phấn khích": (1.08, 1.5, 1), "buồn,sad": (0.88, -1.5, -2), "giận,angry,tức": (1.1, 0.5, 4),
    "thì thầm,whisper,nhỏ": (0.92, 0, -9), "sợ,fear,hoảng": (1.12, 2.5, -1), "ngạc nhiên,surprise,bất ngờ": (1.0, 3, 1),
    "bình thản,calm,nhẹ nhàng": (0.95, -0.5, -1), "hét,shout,quát": (1.05, 1, 6), "mệt,tired,chán": (0.85, -1, -3), "nghiêm,serious,lạnh": (0.95, -1, 0),
}.items():
    for n in names.split(","):
        EMO[n] = v
RATE = 22050


class EmptyScript(ValueError):
    code = "SCRIPT_IS_EMPTY"

    def __init__(self):
        super().__init__("Kịch bản trống")


def parse_script(text):
    """-> [(role, line, emotion)]. Emotion from "Role (vui): line" or "(vui) line", "" if none. "# ..." comments and blank lines are skipped; a line without a role continues the previous speaker.
    Roles are matched case-insensitively later; the first line without any role belongs to "" (default voice)."""
    turns, role, emo = [], "", ""
    for raw in text.splitlines():
        raw = raw.strip()
        if not raw or raw.startswith("#"):
            continue
        m, e = ROLE.match(raw), ""
        if m and m.group(4).strip():
            role, line, e = (m.group(1) or m.group(2)).strip(), m.group(4).strip(), (m.group(3) or "").strip()
        else:
            line = raw
        t = TAG.match(line)  # "(giận) text": emotion tag at the start of the line
        if t and t.group(2).strip():
            e, line = t.group(1).strip(), t.group(2).strip()
        turns.append((role, line, e.lower()))
    return turns


def parse_roles(spec):
    """"An=piper:vi_VN-x,Binh=xtts:me,Dan=sapi" -> {"an": ("piper","vi_VN-x"), ...}"""
    out = {}
    for part in filter(None, (spec or "").split(",")):
        name, _, v = part.partition("=")
        kind, _, voice = v.strip().partition(":")
        if kind not in ("sapi", "piper", "xtts", "vieneu", "vieneu-rust", "clone"):
            raise ValueError(f"engine không hợp lệ cho vai {name!r}: {kind!r}")
        out[name.strip().lower()] = (kind, voice or None)
    return out


class RoleVoices:
    """Engine per role (created once, reused); unknown roles use the default engine."""

    def __init__(self, roles, default, lang, expressive=True):
        from .tts import make_engine
        self.make, self.roles, self.default, self.lang, self.ex, self.cache = make_engine, roles, default, lang, expressive, {}

    def engine(self, role):
        kind, voice = self.roles.get(role.lower(), self.default)
        if (kind, voice) not in self.cache:
            self.cache[(kind, voice)] = self.make(kind, voice, None, self.lang, self.ex)
        return self.cache[(kind, voice)]


def apply_emotion(wav, emo, strength, ffmpeg):
    """Speed / pitch / loudness of one clip by emotion preset (strength scales the effect: 0 = none, 1 = preset, 2 = double). Returns the path to use."""
    if emo not in EMO or strength <= 0:
        return wav
    sp, st, db = EMO[emo]
    sp, st, db = 1 + (sp - 1) * strength, st * strength, db * strength
    f = 2 ** (st / 12)  # pitch by resampling, then tempo corrects the speed change it caused
    tempo = max(0.5, min(2.0, sp / f))
    out = wav.with_suffix(".emo.wav")
    flt = f"asetrate={int(RATE * f)},aresample={RATE},atempo={tempo:.4f},volume={db:.1f}dB,alimiter=limit=0.95"
    subprocess.run([ffmpeg, "-y", "-i", str(wav), "-af", flt, "-ar", str(RATE), "-ac", "1", "-sample_fmt", "s16", str(out)], check=True, capture_output=True)
    return out


def read_script(text, outdir, stem, roles, default, lang, ffmpeg, gap=0.4, expressive=True, progress=print, emotions=True, strength=1.0):
    from .cli import cue_text, ts as _ts
    turns = parse_script(text)
    if not turns:
        raise EmptyScript()  # only notes ("# ...") pass the server's blank check
    voices = RoleVoices(parse_roles(roles) if isinstance(roles, str) else roles, default, lang, expressive)
    outdir = Path(outdir); outdir.mkdir(parents=True, exist_ok=True)
    wav, srt, t = outdir / f"{stem}.wav", outdir / f"{stem}.srt", 0.0
    cues = []
    with tempfile.TemporaryDirectory() as td:
        whole = Path(td) / "whole.wav"  # the output is replaced only once every line was read
        with wave.open(str(whole), "wb") as w:
            w.setnchannels(1); w.setsampwidth(2); w.setframerate(RATE)
            for i, (role, line, emo) in enumerate(turns, 1):
                progress(f"Đọc {i}/{len(turns)}" + (f" — {role}" if role else "") + (f" ({emo})" if emo and emotions else ""))
                raw, norm = Path(td) / f"{i}.raw.wav", Path(td) / f"{i}.wav"
                voices.engine(role).say(line, raw)
                subprocess.run([ffmpeg, "-y", "-i", str(raw), "-ar", str(RATE), "-ac", "1", "-sample_fmt", "s16", str(norm)], check=True, capture_output=True)  # engines differ in rate/format
                if emotions:
                    norm = apply_emotion(norm, emo, strength, ffmpeg)
                with wave.open(str(norm)) as r:
                    frames = r.readframes(r.getnframes())
                dur = len(frames) / 2 / RATE
                w.writeframes(frames); w.writeframes(b"\0\0" * int(RATE * gap))
                cues.append((t, t + dur, f"{role}: {line}" if role else line)); t += dur + gap
        shutil.move(whole, wav)
    srt.write_text("".join(f"{i}\n{_ts(a)} --> {_ts(b)}\n{cue_text(x)}\n\n" for i, (a, b, x) in enumerate(cues, 1)), encoding="utf-8")
    return {"wav": wav, "srt": srt, "turns": len(turns), "roles": sorted({r for r, _, _ in turns if r}), "unknown_emotions": sorted({e for _, _, e in turns if e and e not in EMO}), "seconds": round(t, 1)}


if __name__ == "__main__":  # self-check (the parser's is in tests/test_core.py)
    assert parse_roles("An=piper:v1,B=sapi") == {"an": ("piper", "v1"), "b": ("sapi", None)}
    print("ok")
