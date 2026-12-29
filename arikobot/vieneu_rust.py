"""VieNeu-TTS-Rust v0.2.7 — the optional Rust voice engine (part "vieneu-rust", plan 2.1 F2).

One self-contained exe in models/vieneu-rust reads Vietnamese to a WAV with a built-in voice or a cloned
reference sample; once its models are on disk it needs no network (--auto-download only fetches what is
missing, on first use). The Python ONNX engine (tts.Vieneu) stays the default and is untouched: nothing here
runs unless the job chose it (CLI --tts vieneu-rust, or make_engine(kind, ..., engine="rust")). Errors carry
.code so cli.main and the job runner report them like the pipeline's other coded errors (parts.py).
"""
import hashlib, os, re, subprocess, tempfile
from pathlib import Path

DEFAULT_VOICE = "hai_dang"  # a built-in voice of the exe; with `sample` a cloned one reads instead
MIN_WAV = 44  # a WAV header with no frames behind it: nothing anyone could dub with


class VieneuRustNotInstalled(RuntimeError):
    """The part "vieneu-rust" is not on this machine: same shape as parts.MissingPart (code + one sentence)."""

    code = "VIENEU_RUST_NOT_INSTALLED"

    def __init__(self):
        super().__init__("Chưa cài phần Voice Rust (VieNeu-TTS-Rust): tải ở Hệ thống → Máy & dữ liệu → Thành phần rồi chạy lại.")


class VieneuRustFailed(RuntimeError):
    """The exe ran and did not deliver audio; the message holds its own last words, shortened of the machine's paths."""

    code = "VIENEU_RUST_FAILED"


class VieneuRustTimedOut(VieneuRustFailed):
    code = "VIENEU_RUST_TIMED_OUT"  # its own sentence, like every error the UI must translate


class VieneuRustEmptyWav(VieneuRustFailed):
    code = "VIENEU_RUST_EMPTY_WAV"


def default_exe():
    """Where the part puts the exe, relative to the project root as the pipeline's own model paths are (tts.py
    reads models/ the same way). VT_VIENEU_RUST_EXE points elsewhere: tests, or an exe built from source."""
    env = os.environ.get("VT_VIENEU_RUST_EXE")
    if env:
        return Path(env)
    return Path("models") / "vieneu-rust" / ("vieneu.exe" if os.name == "nt" else "vieneu")


def voice_id(sample):
    """The id a reference sample is enrolled under in the exe's voice library: a hash of the recording itself,
    so the same sample is cloned once and every line after that is a plain speak (no re-encoding)."""
    digest = hashlib.sha1()
    with open(sample, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            digest.update(block)
    return "vt-" + digest.hexdigest()[:16]


def _tail(text):
    """The exe's own last words for the job log: shortened to their end, with the machine's paths reduced to
    file names — a full path says nothing about the voice and everything about the user."""
    text = text or ""
    try:
        text = text.replace(str(Path.home()), "~").replace(tempfile.gettempdir(), "~")
    except RuntimeError:  # no home in this environment: nothing of the user's to hide in it either
        pass
    text = re.sub(r"[A-Za-z]:[\\/][^\s\"'<>|]+", lambda m: Path(m.group(0).rstrip("\\/")).name or "~", text)
    text = re.sub(r"/(?:home|Users|tmp|var)/[^\s\"'<>|]+", lambda m: Path(m.group(0).rstrip("/")).name or "~", text)
    return " ".join(text.split())[-300:]


def _discard(out):
    """A failed run leaves no file under the result's name, or the caller might dub with half an audio."""
    try:
        out.unlink(missing_ok=True)
    except OSError:
        pass


def speak(text, out, sample=None, voice=DEFAULT_VOICE, exe=None, home=None, model=None, speed=None,
          seed=None, threads=None, timeout=1800):
    """Read `text` into the WAV file `out` with the Rust engine; returns the path.

    `sample` is a short reference wav to clone (enrolled once under voice_id, reused after); without it the
    built-in `voice` reads. `home` defaults to the exe's own folder: the models the exe downloads and the
    voices it clones stay there and survive updates (the installer never deletes in that folder).
    model/speed/seed/threads go through to the exe's own options; the first use of a model downloads it
    (--auto-download, ~343 MB for "base").
    """
    exe = Path(exe) if exe else default_exe()
    if not exe.is_file():
        raise VieneuRustNotInstalled()
    out = Path(out)
    home = Path(home) if home else exe.parent
    vid = voice_id(sample) if sample else None
    if vid is not None and not (home / "voices" / f"{vid}.json").is_file():
        args = [str(exe), "clone", "--ref", str(sample), "--id", vid, "--name", vid]  # first use of this recording: make a library voice of it
    else:
        args = [str(exe), "speak", "-v", vid or str(voice)]
    args += ["--home", str(home), "--auto-download"]
    if model:
        args += ["--model", str(model)]
    if speed is not None:
        args += ["--speed", str(speed)]
    if seed is not None:
        args += ["--seed", str(int(seed))]
    if threads is not None:
        args += ["--threads", str(int(threads))]
    args += ["-t", text, "-o", str(out)]
    try:
        run = subprocess.run(args, capture_output=True, text=True, encoding="utf-8", errors="replace",
                             timeout=timeout, env={**os.environ, "VIENEU_HOME": str(home)})
    except subprocess.TimeoutExpired:
        _discard(out)
        raise VieneuRustTimedOut("Engine giọng Rust chạy quá lâu và đã bị dừng.") from None
    if run.returncode != 0:
        _discard(out)
        raise VieneuRustFailed("Engine giọng Rust báo lỗi: " + (_tail(run.stderr) or _tail(run.stdout) or f"exit {run.returncode}")) from None
    if not out.is_file() or out.stat().st_size <= MIN_WAV:
        _discard(out)
        raise VieneuRustEmptyWav("Engine giọng Rust không tạo ra âm thanh (file WAV rỗng).")
    return str(out)


class VieneuRust:
    """The engine object of tts.make_engine for the Rust exe, shaped like tts.Vieneu: say(text, path) writes
    the WAV the pipeline dubs with. Vietnamese only, as the ONNX engine; `ref` clones, the built-in `voice`
    reads without one. Expressive prosody is the exe's own default (--prosody auto), so `expressive` is
    accepted but needs no flag."""

    def __init__(self, ref=None, lang="vi", expressive=True, voice=None, exe=None, home=None, **_):
        from .tts import VieneuVietnameseOnly  # inside __init__: tts.make_engine imports this class lazily

        if (lang or "vi").split("-")[0].lower() != "vi":  # its G2P is Vietnamese, as the ONNX engine's
            raise VieneuVietnameseOnly()
        self.ref = str(ref) if ref else None
        self.voice = voice or DEFAULT_VOICE
        self.exe = exe
        self.home = home

    def say(self, text, path):
        return speak(text, path, sample=self.ref, voice=self.voice, exe=self.exe, home=self.home)
