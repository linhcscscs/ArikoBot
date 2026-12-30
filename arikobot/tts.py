"""TTS engines for dubbing + context-aware sentence grouping.

Engines: sapi (Windows voices, default), piper (any imported .onnx voice model), xtts / vieneu (voice cloning from a reference wav; vieneu speaks Vietnamese),
clone (the default of the two for the target language), vieneu-rust (vieneu on the optional Rust exe, part "vieneu-rust": vieneu_rust.py;
kind "vieneu" + engine="rust" picks the same engine).
"""
import math
import os
import re
import sys
import wave
from pathlib import Path

from .parts import need

VOICES = Path("models/voices")  # imported / downloaded voice models live here (gitignored)
PROFILES = Path("voices")  # trained voice profiles (reference.wav + dataset), see voicetrain.py
# also Devanagari ॥, Urdu ۔, Armenian ։, Ethiopic ። ፧, Burmese ။, Khmer ។ ៕, Thai ๚ ๛ (modern Thai ends with a space only)
END = tuple(".!?…。！？؟।॥۔։።፧။។៕๚๛")
CLOSE = "\"'”’»」』）)]】"  # what may still follow the end of a sentence
# Greek asks with ";" (U+037E, which NFC turns into a plain ";"): a question only right after a Greek letter
_GREEK_Q = re.compile(r"(?:\u037e|(?<=[\u0370-\u03ff\u1f00-\u1fff]);)$")
_CJK = re.compile(r"[\u2e80-\u30ff\u3400-\u9fff\uf900-\ufaff\uff00-\uffef]")  # Chinese and Japanese: no space between words (Korean has them)


def merge_sentences(segs, max_gap=0.8, max_len=14.0):
    """Join ASR fragments into whole sentences so TTS reads them with natural prosody (context), not chopped mid-phrase."""
    out = []
    for a, b, t in segs:
        prev = out[-1][2].rstrip().rstrip(CLOSE) if out else ""
        if out and not (prev.endswith(END) or _GREEK_Q.search(prev)) and a - out[-1][1] <= max_gap and b - out[-1][0] <= max_len:
            pa, _, pt = out[-1]
            pt, t = pt.rstrip(), t.lstrip()
            out[-1] = (pa, max(b, out[-1][1]), pt + ("" if _CJK.match(pt[-1:]) and _CJK.match(t) else " ") + t)  # a line inside the one before it does not shorten it
        else:
            out.append((a, b, t))
    return out


def prosody(text):
    """Intonation hints from punctuation: lively '!', gentle '?', slow trailing '...'. Keys are engine-neutral multipliers."""
    t = text.rstrip().rstrip(CLOSE)
    if t.endswith("!") or t.endswith("！"):
        return dict(length=0.92, noise=0.85, noise_w=0.95, volume=1.15, pause=0.2)
    if t.endswith(("?", "？", "؟", "፧")) or _GREEK_Q.search(t):
        return dict(length=1.0, noise=0.8, noise_w=1.0, volume=1.0, pause=0.3)
    if t.endswith("...") or t.endswith("…"):
        return dict(length=1.18, noise=0.6, noise_w=0.7, volume=0.9, pause=0.45)
    return dict(length=1.0, noise=None, noise_w=None, volume=1.0, pause=0.25)


def split_sentences(text):
    # a dot inside "3.5" or "a.vn" ends nothing; closing quotes stay with their sentence; a line break does not hide the text before it
    return [x for x in re.findall(r""".+?(?:(?:\.{3}|(?:[!?…。！？؟।॥۔։።፧။។៕๚๛\u037e]|\.(?!\w)|(?<=[\u0370-\u03ff\u1f00-\u1fff]);)+)(?:[”’»」』）)\]】]|["'](?!\w))*|$)""", text.strip(), re.S) if x.strip()]


def resolve_voice(name):
    """A path, or a name inside models/voices; also auto-downloads a Piper voice name like vi_VN-vais1000-medium."""
    p = Path(name)
    if not p.suffix:
        p = VOICES / f"{name}.onnx"
    if not p.exists():
        from piper_tts.download_voices import download_voice
        VOICES.mkdir(parents=True, exist_ok=True)
        download_voice(Path(name).stem, VOICES)
        p = VOICES / f"{Path(name).stem}.onnx"
    return p


class Sapi:
    """Windows voices via SAPI COM directly: pyttsx3 hangs on the second save_to_file of the same process."""

    def __init__(self, voice=None, expressive=True, **_):
        import comtypes.client
        self.make, self.ex = comtypes.client.CreateObject, expressive
        self.v = self.make("SAPI.SpVoice")
        if voice:  # voice = token id (as pyttsx3 reported it) or a part of the voice's name
            tokens = self.v.GetVoices()
            for i in range(tokens.Count):
                tk = tokens.Item(i)
                if voice.lower() == tk.Id.lower() or voice.lower() in tk.GetDescription().lower():
                    self.v.Voice = tk
                    break

    def say(self, text, path):
        rate, volume = 0, 100
        if self.ex:  # SAPI exposes only rate/volume: set from the text's overall intonation
            pr = prosody(text)
            rate = round(math.log(1 / pr["length"]) / math.log(3) * 10)  # SAPI rate -10..10 = 1/3x..3x speed
            volume = round(min(pr["volume"] / 1.15 + 0.13, 1.0) * 100)
        stream = self.make("SAPI.SpFileStream")
        stream.Open(str(Path(path).resolve()), 3)  # 3 = SSFMCreateForWrite
        try:
            self.v.AudioOutputStream = stream
            self.v.Rate, self.v.Volume = rate, volume
            self.v.Speak(text, 16)  # 16 = SVSFIsNotXML: transcript text is never parsed as markup
        finally:
            stream.Close()


class Piper:
    def __init__(self, voice, expressive=True, **_):
        from piper_tts import PiperVoice
        self.v, self.ex = PiperVoice.load(resolve_voice(voice)), expressive

    def say(self, text, path):
        from piper_tts.config import SynthesisConfig
        parts = split_sentences(text) if self.ex else [text]
        with wave.open(str(path), "wb") as w:
            for i, part in enumerate(parts):  # each sentence gets its own intonation + a pause after it
                pr = prosody(part) if self.ex else {}
                cfg = SynthesisConfig(length_scale=pr.get("length"), noise_scale=pr.get("noise"),
                                      noise_w_scale=pr.get("noise_w"), volume=pr.get("volume", 1.0))
                self.v.synthesize_wav(part, w, syn_config=cfg, set_wav_format=(i == 0))
                if self.ex and i < len(parts) - 1:
                    w.writeframes(b"\0\0" * int(self.v.config.sample_rate * pr["pause"]))


class Xtts:
    """Coqui XTTS-v2: clones the voice in `ref` (6-30 s wav). No Vietnamese support — use piper for vi."""
    LANGS = {"zh": "zh-cn"}

    def __init__(self, ref, lang="en", expressive=True, **_):
        from TTS.api import TTS
        if not ref:
            raise ValueError("xtts needs a reference voice (--voice-ref)")
        self.ref, self.lang, self.ex = str(ref), self.LANGS.get(lang, lang), expressive
        self.tts = TTS("tts_models/multilingual/multi-dataset/xtts_v2")

    def say(self, text, path):
        kw = {}
        if self.ex:  # more variation for '!' / '?', slower for '...'
            pr = prosody(text)
            kw = dict(speed=1 / pr["length"], temperature=0.65 + 0.3 * (pr["noise"] or 0.667) - 0.2)
        self.tts.tts_to_file(text=text, speaker_wav=self.ref, language=self.lang, file_path=str(path), **kw)


class VieneuVietnameseOnly(ValueError):
    code = "VIENEU_VIETNAMESE_ONLY"

    def __init__(self):
        super().__init__("VieNeu chỉ đọc tiếng Việt: hãy chọn bộ máy đọc khác cho ngôn ngữ này")


class Vieneu:
    """VieNeu-TTS v3 Turbo (Apache-2.0, ONNX, no torch): clones the voice in `ref`, reads Vietnamese. Output is 48 kHz mono 16-bit."""

    def __init__(self, ref, lang="vi", expressive=True, **_):
        if (lang or "vi").split("-")[0].lower() != "vi":  # its G2P is Vietnamese: other text comes out as Vietnamese sounds
            raise VieneuVietnameseOnly()
        if not ref:
            raise ValueError("vieneu needs a reference voice (--voice-ref)")
        home = Path("models/vieneu").resolve()  # weights live in the app's models folder
        os.environ["HF_HOME"] = str(home)  # always: the server points HF_HOME at models/huggingface for the others, and removing vieneu sweeps this folder
        hub = sys.modules.get("huggingface_hub.constants")  # Whisper ran first in a video job: the cache folder was already read from the environment
        if hub:
            hub.HF_HOME, hub.HF_HUB_CACHE = str(home), str(home / "hub")
        self.ref, self.tts = str(ref), need("vieneu", "vieneu").Vieneu("v3turbo")

    def say(self, text, path):
        import numpy as np
        a = np.clip(np.asarray(self.tts.infer(text, ref_audio=self.ref), dtype=np.float32).reshape(-1), -1, 1)
        with wave.open(str(path), "wb") as w:
            w.setnchannels(1), w.setsampwidth(2), w.setframerate(int(self.tts.sample_rate))
            w.writeframes((a * 32767).astype("<i2").tobytes())


def default_clone_engine(lang, vieneu_installed):
    """The cloning engine used when the user did not pick one: VieNeu for Vietnamese once it is on the machine, otherwise XTTS."""
    return "vieneu" if lang == "vi" and vieneu_installed else "xtts"


def make_engine(kind="sapi", voice=None, ref=None, lang="vi", expressive=True, ai=None, engine=None):
    if kind == "api":  # the AI account's /audio/speech (ai_engines.Speech); `ai` = {provider, model, url}, the text leaves the machine
        from .ai_engines import Speech
        return Speech(voice, ai, lang=lang)
    if kind == "piper":
        return Piper(voice, expressive)
    if kind == "vieneu-rust":  # the engine by name: vieneu on the Rust exe (part "vieneu-rust"), no Python
        kind, engine = "vieneu", "rust"
    if kind == "clone":
        import importlib.util
        try:
            have = importlib.util.find_spec("vieneu") is not None
        except ImportError:
            have = False
        kind = default_clone_engine(lang, have)  # "clone" is the automatic default: engine only counts on an explicit kind
    if kind in ("xtts", "vieneu"):
        if not ref and voice and (PROFILES / voice / "reference.wav").exists():
            ref = PROFILES / voice / "reference.wav"  # a trained voice profile (voicetrain.py)
        if kind == "vieneu" and str(engine or "").lower() == "rust":  # only when explicitly chosen: the ONNX engine below stays the default (plan 2.1 F2)
            from .vieneu_rust import VieneuRust
            return VieneuRust(ref, lang, expressive, voice=None if ref else voice)
        return (Vieneu if kind == "vieneu" else Xtts)(ref, lang, expressive)
    return Sapi(voice, expressive)
