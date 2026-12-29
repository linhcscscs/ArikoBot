"""Local video translator: ASR (faster-whisper) -> MT (Argos packs on CTranslate2, offline) -> SRT / TTS dub / OCR text overlay."""
import argparse, functools, json, os, re, shutil, subprocess, sys, tempfile, unicodedata
from pathlib import Path

try:  # use the OS certificate store (corporate proxies / antivirus HTTPS inspection) for requests/urllib3 downloads; verification stays ON
    import truststore
    truststore.inject_into_ssl()
except ImportError:
    pass
import imageio_ffmpeg  # bundled ffmpeg binary: nothing to install system-wide

from .parts import MissingPart, need
from .refine import DEFAULTS as PROVIDERS
from .sub_ass import EFFECTS as SUB_EFFECTS, SubStyle, build_ass
from .untrusted import NotMedia, kind, opened

FFMPEG = imageio_ffmpeg.get_ffmpeg_exe()


def strip_accents(text):
    """Vietnamese (and other) text without diacritics: 'Xin chào' -> 'Xin chao'."""
    t = unicodedata.normalize("NFD", text.replace("đ", "d").replace("Đ", "D"))
    return unicodedata.normalize("NFC", "".join(ch for ch in t if unicodedata.category(ch) != "Mn"))


def run(*cmd, cwd=None):
    r = subprocess.run([str(c) for c in cmd], cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if r.returncode:  # the program's last words say why (no sound track, disk full...); the command line does not
        why = r.stderr.decode("utf-8", "replace").strip().splitlines()[-1:] or [f"exit code {r.returncode}"]
        raise RuntimeError(f"{Path(str(cmd[0])).stem}: {why[0]}")


def _runs(pid):
    """Whether process `pid` is still running."""
    if sys.platform != "win32":
        try:
            os.kill(pid, 0)
        except ProcessLookupError:
            return False
        except PermissionError:
            pass
        return True
    import ctypes
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.OpenProcess.restype, k.GetExitCodeProcess.argtypes, k.CloseHandle.argtypes = ctypes.c_void_p, (ctypes.c_void_p, ctypes.c_void_p), (ctypes.c_void_p,)
    h = k.OpenProcess(0x1000, False, pid)  # PROCESS_QUERY_LIMITED_INFORMATION
    if not h:
        return ctypes.get_last_error() == 5  # access denied: it runs, as another user
    code = ctypes.c_ulong()
    k.GetExitCodeProcess(h, ctypes.byref(code))
    k.CloseHandle(h)
    return code.value == 259  # STILL_ACTIVE


def work_dir():
    """The temp folder of one job, named after this process. Cancelling kills a job before it can remove its own (hours of
    wav for a film): the folders of jobs that no longer run are removed now."""
    for d in Path(tempfile.gettempdir()).glob("vt-job-*-*"):
        pid = d.name.split("-")[2]
        if pid.isdigit() and int(pid) != os.getpid() and not _runs(int(pid)):
            shutil.rmtree(d, ignore_errors=True)
    return tempfile.TemporaryDirectory(prefix=f"vt-job-{os.getpid()}-")


@functools.cache
def video_codec():
    """ffmpeg arguments: AMD (AMF) or NVIDIA (NVENC) encoding when the card can do it, else the CPU."""
    if os.environ.get("VT_GPU") != "0":
        for args in (["-c:v", "h264_amf", "-quality", "quality", "-rc", "cqp", "-qp_i", "18", "-qp_p", "18"],
                     ["-c:v", "h264_nvenc", "-preset", "p5", "-cq", "19"]):
            try:  # listed encoders do not all work on this machine: try one frame
                run(FFMPEG, "-f", "lavfi", "-i", "color=s=256x256:d=0.1", *args, "-f", "null", "-")
                return tuple(args)
            except RuntimeError:
                pass
    return ("-c:v", "libx264")


EVEN = "crop=trunc(iw/2)*2:trunc(ih/2)*2"  # x264 refuses the odd sides a .webm may have (one row or column is lost)


def encode(before, after, cwd=None):
    """ffmpeg with video_codec() between its arguments; again on the CPU when the card refuses this video (NVENC: under 146x50, over 4096 px)."""
    codec = video_codec()
    try:
        run(FFMPEG, "-y", *before, *codec, *after, cwd=cwd)
    except RuntimeError:
        if "libx264" in codec:
            raise
        run(FFMPEG, "-y", *before, "-c:v", "libx264", *after, cwd=cwd)


# what an .mp4 holds as it is; the rest (wmv and flv pictures, VP8, Windows Media sound...) makes ffmpeg fail when copied
MP4_HOLDS = {"h264", "hevc", "av1", "vp9", "mpeg4", "mpeg1video", "mpeg2video", "mjpeg", "png", "ffv1",
             "aac", "mp3", "mp2", "ac3", "eac3", "dts", "opus", "vorbis", "flac", "alac", "pcm_s16le", "pcm_s24le"}


def av_open(path):
    """PyAV on a media file as the kind its first bytes say and nothing else, like opened() for ffmpeg: left to guess, it takes
    a manifest under a video's name for a list of files and opens what it names.
    container_options, never options: PyAV 16 copies `options` once per stream it sees before it looks for the streams and frees one
    per stream after, and a kind whose streams only show then (.flv) has none before and two after: an access violation, no exception."""
    import av
    fmt = kind(path)
    if not fmt:
        raise NotMedia()
    return av.open(str(path), format=fmt, container_options={"protocol_whitelist": "file"})


def mp4_holds(path, streams):
    """Whether every "video" / "audio" stream of the file can be copied into an .mp4."""
    with av_open(path) as c:
        return all(s.codec_context and s.codec_context.codec.canonical_name in MP4_HOLDS for s in getattr(c.streams, streams))


def has_picture(path):
    """Whether the file is a video: the cover picture in a sound file is not one."""
    import av
    with av_open(path) as c:
        return any(not s.disposition & av.stream.Disposition.attached_pic for s in c.streams.video)


def has_sound(path):
    import av
    with av_open(path) as c:
        return bool(c.streams.audio)


class NoSound(ValueError):
    code = "VIDEO_HAS_NO_SOUND"

    def __init__(self):
        super().__init__("Video không có tiếng: không có lời để làm phụ đề hay lồng tiếng (vẫn dịch được chữ trên hình khi chọn ngôn ngữ gốc)")


# said with a finished job ("note: " + this, JobRunner.Exec): music, a tone or silence is not a failure, and an empty result needs its reason
NOTHING_SPOKEN = "Không nhận ra lời nói nào trong file (nhạc, tiếng động hoặc im lặng): không có dòng phụ đề nào"
# said when the VAD-free retry of whisper() filled in a song: Silero drops singing, the second pass knows no lyrics are speech-only
SONG_RESCUED = "Bài này là hát/nhạc lớn: lần 1 bộ lọc giọng nói bỏ trống, đã nhận dạng lại cả audio không dùng bộ lọc"


def sound_args(path):
    """ffmpeg arguments for the sound of a video whose picture is encoded again: copied when an .mp4 can hold it."""
    return ["-c:a", "copy" if mp4_holds(path, "audio") else "aac"]


def duration(path):
    import av  # ships with faster-whisper
    with av_open(path) as c:
        if c.duration is not None:
            return c.duration / 1_000_000
        return float(max((((p.pts or 0) + (p.duration or 0)) * p.time_base for p in c.demux() if p.time_base), default=0))


def ts(t):
    h, r = divmod(int(t * 1000), 3600000)
    m, r = divmod(r, 60000)
    return f"{h:02}:{m:02}:{r // 1000:02},{r % 1000:03}"


def ticker(progress):
    """tick(done, total) -> "progress: NN" lines for the current step, only when the number changes."""
    last = [-1]

    def tick(done, total):
        n = min(int(done * 100 / total), 100) if total > 0 else 0
        if n != last[0]:
            last[0] = n
            progress(f"progress: {n}")
    return tick


def make_translator(src, tgt):
    """text -> text, offline. Default: the Argos packs read directly (translate_direct: CTranslate2 + SentencePiece, no torch).
    VT_MT=argos uses the argostranslate library instead when it is installed (an updated 1.x install); same packs folder."""
    if os.environ.get("VT_MT", "").lower() == "argos":
        try:
            return _argos_translator(src, tgt)
        except ImportError:
            pass  # 2.0 runtimes no longer ship argostranslate
    from .translate_direct import make_translator as direct
    return direct(src, tgt)


def _argos_translator(src, tgt):
    import argostranslate.package as pkg, argostranslate.translate as tr
    def ready():  # a usable path src -> tgt (direct or pivoting through English), not merely both languages being installed
        s = next((l for l in tr.get_installed_languages() if l.code == src), None)
        d = next((l for l in tr.get_installed_languages() if l.code == tgt), None)
        return bool(s and d and s.get_translation(d))
    if not ready():
        pkg.update_package_index()
        for a, b in ((src, tgt), (src, "en"), ("en", tgt)):  # pivot through English if no direct pair
            if ready():
                break
            for p in pkg.get_available_packages():
                if p.from_code == a and p.to_code == b:
                    pkg.install_from_path(p.download())
        if not ready():
            raise ValueError(f"chưa có gói dịch offline cho {src} -> {tgt}")

    def translate(text):
        # Stanza (Argos' sentence splitter for ja/zh/...) ships legacy checkpoints that torch>=2.6 refuses with weights_only=True.
        # Those files come from Argos' own package index; relax the check only while Argos runs, then restore it.
        import torch
        orig = torch.load
        torch.load = lambda *a, **k: orig(*a, **{**k, "weights_only": False})
        try:
            return tr.translate(text, src, tgt)
        finally:
            torch.load = orig
    return translate


def add_gpu_libs():
    """Make the CUDA libraries of NVIDIA's pip packages (cublas64_12.dll, cudnn*.dll) findable. Returns the folders added."""
    import sysconfig
    dirs = [d for d in Path(sysconfig.get_paths()["purelib"]).glob("nvidia/*/bin") if d.is_dir()]
    if dirs and sys.platform == "win32":
        import ctypes
        os.environ["PATH"] = os.pathsep.join([*map(str, dirs), os.environ["PATH"]])  # for libraries loaded by name at run time
        for d in dirs:
            os.add_dll_directory(str(d))
        # load ours by full path now: Windows then reuses them instead of any copy installed on the machine
        ours = (f for d in dirs for f in d.glob("*.dll") if not f.name.startswith("nvblas"))  # nvblas is unused and noisy
        for dll in sorted(ours, key=lambda f: f.name != "cublasLt64_12.dll"):
            try:
                ctypes.WinDLL(str(dll))
            except OSError:
                pass  # no usable GPU: whisper() falls back to the CPU
    return dirs


def _has_audio_energy(wav, min_rms=1e-3):
    """Whether the sound is loud enough for a pass without VAD to mean anything (anullsrc-level quiet is noise)."""
    import av
    total = seen = 0
    try:
        with av_open(wav) as c:
            for frame in c.decode(audio=0):
                a = frame.to_ndarray()
                scale = 1.0 if a.dtype.kind == "f" else float(1 << (8 * a.dtype.itemsize - 1))
                a = a.astype("float32") / scale
                total += float((a * a).sum())
                seen += a.size
                if seen >= 16000 * 600:  # ten minutes of samples decide it for the whole file
                    break
    except Exception:
        return True  # unreadable: never skip the rescue pass over a decoding problem
    return bool(seen) and (total / seen) ** 0.5 >= min_rms


def _filter_no_vad(segs):
    """Without VAD the decoder also invents lines over music. Measured on a Nightcore track (probe): real lyrics have
    compression_ratio 1.18-1.47; the invented credit scrolls are long low-entropy blocks (cr ~0.9), quiet noise leaves
    letterless scraps ("."). Keep only what can be a sung line."""
    out = []
    for s in segs:
        text = (s.text or "").strip()
        if not any(unicodedata.category(c).startswith("L") for c in text):
            continue  # no letter in any script: a mark or a hum, not a line
        cr = getattr(s, "compression_ratio", 1.0)
        if cr < 0.5 or ((s.end - s.start) >= 24 and cr < 1.0):
            continue  # a low-entropy block, or a long one staying low-entropy: the invented credits
        out.append(s)
    return out


def whisper(wav, model, language, progress=None, vad=True, retry_no_vad=True):
    """faster-whisper on an NVIDIA GPU when there is one, else (or if the CUDA libraries are missing) on the CPU.
    vad=False is --song: Silero VAD only knows speech and drops singing audio whole. A song nobody marked still
    shows as empty when VAD eats it: for long enough audio with real sound, ask the same model once more without
    the filter and drop the invented lines (the no_speech contract stays: short tones and quiet keep nothing)."""
    add_gpu_libs()
    import ctranslate2
    from faster_whisper import WhisperModel

    def consume(segs, info):  # segments are lazy: decoding happens here
        out, tick = [], ticker(progress) if progress else None
        for s in segs:
            out.append(s)
            if tick:
                tick(s.end, info.duration)
        return out, info

    def rescue(wh, segs, info):
        if not (vad and retry_no_vad) or segs or (info.duration or 0) < 15 or not _has_audio_energy(wav):
            return segs, info
        if progress:
            progress("Đang nhận dạng lại toàn bộ audio (bỏ bộ lọc giọng nói)")
        segs, info = consume(*wh.transcribe(str(wav), language=language, vad_filter=False, condition_on_previous_text=False))
        segs = _filter_no_vad(segs)
        if segs and progress:
            progress("note: " + SONG_RESCUED)
        return segs, info
    wh = None
    if ctranslate2.get_cuda_device_count():
        try:
            wh = WhisperModel(model, device="cuda", compute_type="float16")
            return rescue(wh, *consume(*wh.transcribe(str(wav), language=language, vad_filter=vad)))  # inside the try: a broken CUDA setup only fails while decoding
        except Exception as e:  # whatever is wrong with the GPU setup, the CPU still does the job
            print(f"GPU không dùng được ({e}); chạy trên CPU", flush=True)
            wh = None  # the model itself may be the broken part: never rescue on it
    if wh is None:
        wh = WhisperModel(model, device="cpu", compute_type="int8")
    return rescue(wh, *consume(*wh.transcribe(str(wav), language=language, vad_filter=vad)))


def transcribe(video, tmp, model, src, denoise=False, progress=None, api=None, api_model="", song=False):
    """api: the AI account {provider, model, url}: the audio is sent to its /audio/transcriptions instead of Whisper here."""
    if not has_sound(video):
        raise NoSound()
    wav = tmp / "audio.wav"
    if denoise:  # cleaner audio -> fewer misheard words (same filter chain as voice training)
        from .voicetrain import clean_audio
        wav = clean_audio(video, tmp, FFMPEG, True)
    else:
        run(FFMPEG, "-y", *opened(video), "-vn", "-ac", "1", "-ar", "16000", wav)
    if api:
        from . import ai_engines
        mp3 = tmp / "audio.mp3"
        run(FFMPEG, "-y", "-i", wav, "-ac", "1", "-b:a", "32k", mp3)  # small upload: about 100 minutes under the 25 MB limit
        return ai_engines.transcribe(mp3, src, api, api_model)
    segs, info = whisper(wav, model, src, progress, vad=not song)
    segs = [(s.start, s.end, s.text.strip()) for s in segs]
    return segs, info.language


def _ass_color(rgb, alpha=0):
    return f"&H{alpha:02X}{rgb[5:7]}{rgb[3:5]}{rgb[1:3]}"  # ASS order is AABBGGRR, AA = transparency


def video_size(path, vertical=""):
    """The real frame the burn-in lands on: after any vertical reframe, and swapped for phone rotation metadata.
    A reader that cannot answer (a song file) keeps the old 1280x720 canvas."""
    if vertical in VERTICAL:
        return 1080, 1920
    try:
        import av
        with av_open(path) as c:
            st = next((s for s in c.streams.video if not s.disposition & av.stream.Disposition.attached_pic), None)
            if not st or not st.width or not st.height:
                return 1280, 720
            w, h = st.width, st.height
            rot = abs(int(getattr(st, "rotation", 0) or 0)) % 360
            if rot in (90, 270):
                w, h = h, w
            return w, h
    except Exception:
        return 1280, 720


def srt_segs(text):
    """Parse .srt back into (start, end, text) — for old callers of export_video that only carry an srt file."""
    out = []
    for block in re.split(r"\n\s*\n", text or ""):
        lines = block.strip().splitlines()
        at = next((i for i, l in enumerate(lines) if "-->" in l), None)
        if at is None or at + 1 > len(lines):
            continue
        try:
            head = lines[at].split("-->")
            out.append((_srt_ts(head[0]), _srt_ts(head[1]), "\n".join(lines[at + 1:])))
        except (ValueError, IndexError):
            continue
    return out


def _srt_ts(x):
    h, m, rest = x.strip().replace(",", ".").split(":")
    s, ms = rest.split(".")
    return int(h) * 3600 + int(m) * 60 + int(s) + int(ms[:3].ljust(3, "0")) / 1000


# 9:16 for Shorts / Reels / TikTok, applied before subtitles are burnt so they fit the narrow frame
VERTICAL = {
    "crop": "crop='min(iw,ih*9/16)':'min(ih,iw*16/9)',scale=1080:1920,setsar=1",  # fill the screen, sides cut off
    "blur": "split[a][b];[a]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=20:2[bg];"  # whole picture on a blurred copy
            "[b]scale=1080:1920:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1",
}


LOGO_AT = {"tl": "{m}:{m}", "tr": "W-w-{m}:{m}", "bl": "{m}:H-h-{m}", "br": "W-w-{m}:H-h-{m}"}


def logo_graph(filters, width, pos, opacity):
    """filter_complex that runs `filters` on the video (input 0) and lays the logo (input 1) over a corner, 15% of the width."""
    w, at = max(int(width * 0.15), 16), LOGO_AT[pos].format(m=max(int(width * 0.03), 4))
    return (f"[0:v]{','.join(filters) or 'null'}[base];[1:v]scale={w}:-1,format=rgba,colorchannelmixer=aa={max(0.0, min(opacity, 1.0)):.2f}[wm];"
            f"[base][wm]overlay={at}")


def export_video(cur, final, tmp, srt=None, vertical="", sub_bg="", sub_bg_opacity=0.6, sub_size=0, sub_color="", sub_top=False,
                 logo=None, logo_pos="tr", logo_opacity=1.0, style=None, segs=None, fonts_dir=None, tgt=""):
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


def apply_glossary(text, pairs):
    """pairs [(found_in_translation, preferred)]: whole-word, case-insensitive replacement in a translated line."""
    for a, b in pairs:
        text = re.sub(rf"(?<!\w){re.escape(a)}(?!\w)", lambda _: b, text, flags=re.IGNORECASE)
    return text


def parse_glossary(text):
    """One "from => to" per line; "#" comments and lines without "=>" are ignored."""
    out = []
    for line in (text or "").splitlines():
        a, sep, b = line.partition("=>")
        if sep and a.strip() and not line.lstrip().startswith("#"):
            out.append((a.strip(), b.strip()))
    return out


CPS = 15  # characters a voice reads comfortably per second


def fit_lines(segs, cfg, progress=print):
    """Ask the external LLM to shorten lines that cannot be spoken in their time slot. Keeps a line when the answer is not shorter."""
    from .refine import agent_pass
    long = [i for i, (a, b, x) in enumerate(segs) if len(x) > CPS * (b - a)]
    if not long:
        return segs
    budget = [f"{max(int(CPS * (segs[i][1] - segs[i][0])), 8)}|{segs[i][2]}" for i in long]
    short = agent_pass(budget, 'Each line is "N|text". Shorten text to at most N characters, same language and meaning, natural speech. '
                               'Answer with the shortened text only, without the number.', cfg, progress)
    out = list(segs)
    for i, new in zip(long, short):
        new = new.split("|", 1)[1] if new.split("|", 1)[0].isdigit() else new
        if new.strip() and len(new) < len(segs[i][2]):
            out[i] = (segs[i][0], segs[i][1], new.strip())
    return out


def peaks(video, per_second=20):
    """Loudness envelope (0..1) for the waveform of the review screen."""
    import numpy as np
    n, out = 8000 // per_second, []
    with subprocess.Popen([FFMPEG, "-v", "error", *opened(video), "-vn", "-ac", "1", "-ar", "8000", "-f", "s16le", "-"],
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as p:
        while raw := p.stdout.read(n * 2 * 1000):  # 50 seconds at a time: a film is hours of samples
            y = np.frombuffer(raw, np.int16)
            y = np.pad(y, (0, -len(y) % n)).reshape(-1, n)
            y = np.maximum(y.max(axis=1), -y.min(axis=1).astype(np.int32)) / 32768
            out += [round(float(v), 2) for v in y]
    if p.returncode:
        raise subprocess.CalledProcessError(p.returncode, p.args)
    return out


def parse_clip(text):
    """"from-to" (seconds or mm:ss), either side may be empty -> (start, end)."""
    from .voicetrain import parse_ranges
    a, _, b = text.partition("-")
    (start, end), = parse_ranges(f"{a.strip() or 0}-{b.strip() or 999999}")
    if end <= start:
        raise ValueError("đoạn cắt không hợp lệ: điểm cuối phải sau điểm đầu")
    return start, end


def load_segments(path):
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


def cue_text(text):
    """One subtitle's text as srt / vtt / ass can carry it, from any engine: line breaks stay but never a blank line (it ends
    a cue, and what follows could be a forged cue with its own times); other control characters (\\r, tab...) become spaces;
    "-->" becomes "→": in a text line, srt and vtt readers take it for the timing line of a new cue."""
    lines = ("".join(" " if unicodedata.category(c) == "Cc" else c for c in x).strip() for x in re.split(r"\r\n|[\n\u2028\u2029]", text))
    return "\n".join(x for x in lines if x).replace("-->", "→")


def write_srt(segs, path):
    path.write_text("".join(f"{i}\n{ts(a)} --> {ts(b)}\n{cue_text(t)}\n\n" for i, (a, b, t) in enumerate(segs, 1)),
                    encoding="utf-8")


def vtt_text(text):
    """A cue's text as a WebVTT line shows it: "<" opens a tag that hides the text up to the next ">", "&" an entity; <b> <i> <u> stay."""
    return re.sub(r"<(?!/?[biu]>)", "&lt;", text.replace("&", "&amp;"))


def _vtt_ts(sec):
    return ts(sec).replace(",", ".")


def _ass_ts(sec):
    cs = int(round(sec * 100))
    return f"{cs // 360000}:{cs // 6000 % 60:02}:{cs // 100 % 60:02}.{cs % 100:02}"


def _plain_backslash(text):
    """"C:\\New" as ASS shows it: \\N, \\n and \\h are commands and eat a letter, so an invisible word joiner separates them."""
    return re.sub(r"\\(?=[Nnh{}])", "\\\\\u2060", text)


def ass_text(text):
    """A cue's text as an ASS Dialogue line shows it: "}" could close a tag and a stray "\\" could join with the next
    line's "\\N", so the escaping in sub_ass.ass_text covers braces both ways, backslash pairs and line breaks."""
    from .sub_ass import ass_text as _esc
    return _esc(text)


def burn_text(srt):
    """An .srt for ffmpeg's SRT reader, then libass. A line may come from an AI or an engine, so only {\\an8} (at the top, typed
    by the user) and <i> <b> <u> keep working; every other "{" and "<" is shown as text: {\\fs5000}, {\\p1}, <font size="5000">.
    A word joiner after them stops ffmpeg from turning them into tags; "\\{" is how libass shows a brace."""
    return re.sub(r"<(?!/?[biu]>)", "<\u2060", re.sub(r"\{(?!\\an[1-9]\})", "\\{\u2060", _plain_backslash(srt)))


def write_subs(segs, orig, outdir, stem, tgt, formats=("srt",), bilingual=False, accents=True, style=None, frames=None):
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


def demucs_split(media, tmp, ffmpeg=FFMPEG):
    """Demucs two-stem split of any audio/video; returns the folder holding vocals.wav and no_vocals.wav."""
    need("separate", "demucs")
    src = tmp / "full.wav"
    run(ffmpeg, "-y", *opened(media), "-vn", "-ac", "2", "-ar", "44100", src)
    run(sys.executable, "-m", "demucs.separate", "--two-stems=vocals", "-n", "htdemucs", "-o", tmp / "sep", src)
    return tmp / "sep" / "htdemucs" / src.stem


def separate_background(video, tmp):
    """The no-vocals track (music + ambience) as a wav path."""
    return demucs_split(video, tmp) / "no_vocals.wav"


def change_voice(path, how):
    """Passes one spoken line through the voice changer (rust/voice); `how` is its JSON."""
    changed = path.with_name(path.stem + "_fx.wav")
    if not os.environ.get("VT_VOICE"):
        raise ValueError("--voice-fx cần bộ đổi giọng: đặt biến VT_VOICE trỏ tới voice.exe")
    subprocess.run([os.environ["VT_VOICE"], "convert", str(path), str(changed), how], check=True, creationflags=subprocess.CREATE_NO_WINDOW)
    return changed


def dub_audio(video, segs, tmp, out, eng, bg=None, labels=None, engine_for=None, progress=None, voice_fx=None):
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
    labels = "".join(f"[p{i}]" if i < len(delays) else f"[{i + 1}:a]" for i in range(n))  # the music is not moved
    mix = ";".join([*shift, f"{labels}amix=inputs={n}:normalize=0:duration=longest{pad}[m]"]) if n else f"anullsrc,atrim=end={duration(video)}[m]"
    before = [*opened(video), *[x for f in parts for x in ("-i", f)], "-filter_complex", mix, "-map", "0:V?", "-map", "[m]"]
    after = ["-c:a", "aac", *(["-shortest"] if picture else []), out]
    if mp4_holds(video, "video"):
        run(FFMPEG, "-y", *before, "-c:v", "copy", *after)
    else:
        encode(before, ["-vf", EVEN, *after])


class VideoWriteFailed(RuntimeError):
    code = "OCR_VIDEO_WRITE_FAILED"

    def __init__(self):
        super().__init__("Không ghi được video khi dịch chữ trên hình: kiểm tra video nguồn và chỗ trống trên ổ đĩa")


def parse_region(text, w, h):
    """"x,y,w,h" as fractions of the frame -> pixel box (x0, y0, x1, y1); "" = whole frame."""
    if not text:
        return 0, 0, w, h
    x, y, bw, bh = (max(0.0, min(float(v), 1.0)) for v in text.split(","))
    box = int(x * w), int(y * h), int(min(x + bw, 1) * w), int(min(y + bh, 1) * h)
    if box[2] - box[0] < 8 or box[3] - box[1] < 8:
        raise ValueError("vùng chữ quá nhỏ")
    return box


def ocr_replace(video, translate, tmp, out, src, font, step=0.5, mode="erase", region="", progress=None, tgt="vi", ocr_engine="auto", ai=None, reader=None):
    """mode "erase": inpaint the old text away, then draw the translation; "box": paint a background-colored box over the old text and write the translation on it.
    ocr_engine "ai" reads with `ai`, the AI account: every re-detection (twice a second) sends its crops out, see ai_engines."""
    import cv2, numpy as np
    from PIL import Image, ImageDraw, ImageFont
    from . import core, ocr
    reader = reader or ocr.reader(src, ocr_engine, easy_min=0.4, ai=ai)
    if not kind(video):  # OpenCV cannot be told what a file is: one that is no media we know is not given to it
        raise VideoWriteFailed()
    cap = cv2.VideoCapture(str(video))
    fps = cap.get(cv2.CAP_PROP_FPS)
    if not fps >= 1:  # none, or an average ruined by a jump in the time stamps: the writer cannot open at 0.0001
        fps = 25
    w, h = int(cap.get(3)), int(cap.get(4))
    silent = tmp / "ocr_silent.mp4"
    x0, y0, x1, y1 = parse_region(region, w, h)
    vw = cv2.VideoWriter(str(silent), cv2.VideoWriter_fourcc(*"mp4v"), fps, (w, h))
    if not vw.isOpened():  # an unreadable video (0 x 0) or a full disk: say so instead of writing nothing
        cap.release()
        raise VideoWriteFailed()
    cache, boxes, n = {}, [], 0
    total, tick = cap.get(cv2.CAP_PROP_FRAME_COUNT), ticker(progress) if progress else None
    engine, rtl = core.text_engine(tgt), core.is_rtl(tgt)
    kw, anchor = ({"direction": "rtl"}, "ra") if rtl else ({}, "la")  # right to left grows from the box's right edge
    font_at = functools.cache(lambda size: ImageFont.truetype(font, size, layout_engine=engine))  # not from disk again for every box of every frame
    # the writer is constant-rate: a frame fills the slots up to the next frame's time, so a variable-rate
    # recording (phones, screen captures) stays in step with its sound instead of drifting
    held, written, slot, t0, t_prev = None, 0, 0, 0.0, -1.0
    import av
    with av_open(video) as c:  # the sound says how long the picture may really be
        sound = max((float(s.duration * s.time_base) for s in c.streams.audio if s.duration), default=0.0) * fps
    try:
        while True:
            ok, frame = cap.read()
            if not ok:
                break
            t = cap.get(cv2.CAP_PROP_POS_MSEC) / 1000
            if n == 0:
                t0 = t
            slot = round((t - t0) * fps) if t > t_prev else slot + 1  # no usable time stamps: one slot per frame
            t_prev = t
            # shortcut: a jump over 10 s that also runs past the sound counts as a cut (a broken stream would fill the disk);
            # a still picture that long drifts only in a video without sound, where nothing can go out of step
            if slot - written > fps * 10 and slot > sound:
                t0 += (slot - written - fps * 10) / fps
                slot = written + int(fps * 10)
            while held is not None and written < slot:
                vw.write(held)
                written += 1
            if n % max(int(fps * step), 1) == 0:  # re-detect twice a second, reuse boxes in between
                boxes = []
                for pts, text, conf in reader.readtext(frame[y0:y1, x0:x1]):
                    if conf > reader.min_conf and text.strip():
                        if text not in cache:
                            cache[text] = translate(text)
                        boxes.append((np.array(pts, dtype=np.int32) + np.array([x0, y0], dtype=np.int32), cache[text]))
            if boxes and mode == "box":
                img = Image.fromarray(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB))
                d = ImageDraw.Draw(img)
                for pts, text in boxes:
                    x, y, bw, bh = cv2.boundingRect(pts)
                    ring = np.concatenate([frame[max(y - 2, 0):y + bh + 2, max(x - 3, 0):x + 1].reshape(-1, 3),
                                           frame[max(y - 2, 0):y + bh + 2, x + bw - 1:x + bw + 3].reshape(-1, 3)])
                    b, g, r = (np.median(ring, axis=0) if len(ring) else frame[y:y + bh, x:x + bw].mean((0, 1))).astype(int)
                    d.rectangle([x - 2, y - 2, x + bw + 2, y + bh + 2], fill=(int(r), int(g), int(b)))
                    size = max(bh - 2, 10)
                    while size > 8 and d.textlength(text, font=font_at(size), **kw) > bw + 4:
                        size -= 1  # shrink so the translation stays within the original text's width
                    lum = 0.299 * r + 0.587 * g + 0.114 * b
                    d.text((x + (bw if rtl else 0), y), text, font=font_at(size), fill="black" if lum > 140 else "white", anchor=anchor, **kw)
                frame = cv2.cvtColor(np.array(img), cv2.COLOR_RGB2BGR)
            elif boxes:
                mask = np.zeros(frame.shape[:2], np.uint8)
                for pts, _ in boxes:
                    cv2.fillPoly(mask, [pts], 255)
                frame = cv2.inpaint(frame, cv2.dilate(mask, np.ones((5, 5), np.uint8)), 3, cv2.INPAINT_TELEA)
                img = Image.fromarray(cv2.cvtColor(frame, cv2.COLOR_BGR2RGB))
                d = ImageDraw.Draw(img)
                for pts, text in boxes:
                    x, y, bw, bh = cv2.boundingRect(pts)
                    d.text((x + (bw if rtl else 0), y), text, font=font_at(max(bh - 2, 10)), fill="white",
                           stroke_width=2, stroke_fill="black", anchor=anchor, **kw)
                frame = cv2.cvtColor(np.array(img), cv2.COLOR_RGB2BGR)
            held = frame
            n += 1
            if tick:
                tick(n, total)
        if held is not None:
            vw.write(held)
    finally:  # Windows cannot delete a --clip copy (or the temp folder) that is still open, and that error would hide the real one
        cap.release()
        vw.release()
    encode(["-i", silent, *opened(video), "-map", "0:v", "-map", "1:a?", "-vf", EVEN], [*sound_args(video), out])


def ai_ocr_translator(src, tgt, cfg, terms=()):
    """text -> its AI translation, asked once per text of the run: OCR noise ("Hello  world", " Hello world") counts as one."""
    from .ai_engines import translate_lines

    @functools.cache
    def one(text):
        return translate_lines([text], src, tgt, cfg, terms)[0]
    return lambda text: one(" ".join(text.split()))


def localize(video, outdir="out", tgt="vi", src=None, model="small", sub=True, dub=False, ocr=False,
             voice=None, font="C:/Windows/Fonts/arial.ttf", keep_bg=True, progress=print, tts="sapi", voice_ref=None, expressive=True, ocr_mode="erase", accents=True, refine_cfg=None,
             sub_formats=("srt",), bilingual=False, denoise=False, song=False, agents=(), speakers=1, speaker_voices="", sub_bg="", sub_bg_opacity=0.6, review=False, segments=None, sub_size=0, sub_color="", sub_top=False, glossary="", fit=False, clip="", ocr_region="", vertical="", logo=None, logo_pos="tr", logo_opacity=1.0, voice_fx=None, ocr_engine="auto",
             translate_engine="local", asr_engine="local", asr_model="",
             sub_font="", sub_align=0, sub_margin_v=None, sub_bold=False, sub_italic=False, sub_outline=None, sub_outline_color="",
             sub_shadow=None, sub_spacing=0.0, sub_effect="", sub_highlight_color="", sub_fonts_dir=""):
    """Run the pipeline; returns {'video': path, 'srt': path} (srt only when sub, dub and ocr are all off).
    translate_engine "ai" / asr_engine "api" / ocr_engine "ai" / tts "api" use the AI account refine_cfg instead of the local
    models (ai_engines); none falls back to local. With translate_engine "ai" the refine polish is skipped: it would repeat it."""
    ai_tr = translate_engine == "ai"
    style = SubStyle(font=sub_font, size=sub_size, color=sub_color, align=sub_align, top=sub_top, margin_v=sub_margin_v,
                     bold=sub_bold, italic=sub_italic, outline=sub_outline, outline_color=sub_outline_color,
                     shadow=sub_shadow, spacing=sub_spacing, bg=sub_bg, bg_opacity=sub_bg_opacity,
                     effect=sub_effect if sub_effect in SUB_EFFECTS else "", highlight_color=sub_highlight_color)
    fonts_dir = sub_fonts_dir or ""
    # only the steps that will run: rendering an edited .segments.json neither recognises nor translates the subtitles again
    if (ai_tr and (not segments or ocr)) or (asr_engine == "api" and not segments) or (ocr and ocr_engine == "ai") or (dub and tts == "api"):
        from . import ai_engines
        if not refine_cfg:
            raise ai_engines.AiNeedsProvider()
        if asr_engine == "api" and not segments:  # said before anything is cut or recognised
            ai_engines.audio_provider(refine_cfg)
            if not src:
                raise ai_engines.AiSttNeedsSource()
            seconds = duration(video)
            if clip:
                start, end = parse_clip(clip)
                seconds = min(end, seconds) - start
            if seconds > ai_engines.MAX_SECONDS:
                raise ai_engines.AiAudioTooLong()
        if dub and tts == "api":  # the voice name, the provider and the language are checked now, not after transcribing (no request)
            ai_engines.Speech(voice, refine_cfg, lang=tgt)
    reading = None  # the on-screen text reader: built as soon as the source language is known, so a missing part is said early
    if ocr and not review and src:
        from . import ocr as ocr_mod
        reading = ocr_mod.reader(src, ocr_engine, easy_min=0.4, ai=refine_cfg)
    video, outdir = Path(video).resolve(), Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    stem = video.stem
    with work_dir() as t:
        tmp, cur = Path(t), video
        offset = 0.0
        if clip:  # work on a part of the video only; re-encoded so the cut is exact
            offset, end = parse_clip(clip)
            if offset >= duration(video):
                raise ValueError("điểm bắt đầu nằm sau khi video kết thúc")
            progress("Cắt đoạn video")
            stem += ".trich"
            cur = tmp / f"{stem}.mp4"
            run(FFMPEG, "-y", "-ss", offset, *opened(video), "-t", end - offset,
                *(["-vf", EVEN, "-c:v", "libx264", "-preset", "veryfast", "-crf", "18"] if has_picture(video) else ["-vn"]), "-c:a", "aac", cur)
            video = cur
        if segments:  # second half of "review first": the text was already recognised, translated and edited
            src, orig, segs = load_segments(segments)
            translate = make_translator(src, tgt) if ocr and not ai_tr else None
        else:
            progress("Nhận dạng giọng nói bằng AI" if asr_engine == "api" else "Nhận dạng giọng nói")
            try:
                segs, src = transcribe(video, tmp, model, src, denoise, progress, refine_cfg if asr_engine == "api" else None, asr_model, song=song)
            except NoSound:
                if not (ocr and src) or sub or dub or review:  # a review of no lines could not be rendered
                    raise
                segs = []  # a screen recording: no speech, only the text on the picture
            else:
                if not segs:
                    progress("note: " + NOTHING_SPOKEN)
            translate = None
            if not ai_tr:
                progress("Chuẩn bị bản dịch")
                translate = make_translator(src, tgt)
        if ocr and not review and reading is None:
            from . import ocr as ocr_mod
            reading = ocr_mod.reader(src, ocr_engine, easy_min=0.4, ai=refine_cfg)
        if ai_tr:
            from .ai_engines import translate_lines
            terms = parse_glossary(glossary)
            if ocr:  # on-screen text, one text per request
                translate = ai_ocr_translator(src, tgt, refine_cfg, terms)
        if ocr and not review:
            progress("Dịch chữ trên video")
            nxt = tmp / "ocr.mp4"
            ocr_tr = translate if accents else (lambda x: strip_accents(translate(x)))
            ocr_replace(cur, ocr_tr, tmp, nxt, src, font, mode=ocr_mode, region=ocr_region, progress=progress, tgt=tgt, ocr_engine=ocr_engine, ai=refine_cfg, reader=reading)
            cur = nxt
        if not segments:
            if ai_tr:  # whole subtitle in numbered batches with context; the glossary goes into the prompt and is applied below too
                progress("Dịch bằng AI")
                rough = translate_lines([x for _, _, x in segs], src, tgt, refine_cfg, terms)
            else:
                rough, tick = [], ticker(progress)
                for n, (_, _, x) in enumerate(segs, 1):
                    rough.append(translate(x))
                    tick(n, len(segs))
            if refine_cfg and not ai_tr:  # polish the rough MT with an external LLM, using source lines + neighbors as context
                from .refine import refine
                progress("Cải thiện câu chữ bằng AI")
                rough = refine([(x, r) for (_, _, x), r in zip(segs, rough)], src, tgt, refine_cfg, progress)
            if agents and refine_cfg:  # workflow agent steps: each one's output is the next one's input
                from .refine import agent_pass
                for n, ag in enumerate(agents, 1):
                    progress(f"Agent AI {n}/{len(agents)}")
                    rough = agent_pass(rough, ag, refine_cfg, progress)
            if terms := parse_glossary(glossary):
                rough = [apply_glossary(r, terms) for r in rough]
            orig, segs = segs, [(s, e, r) for (s, e, _), r in zip(segs, rough)]  # accented text: what the dub voice reads
            if fit and dub and refine_cfg:
                progress("Rút gọn câu quá dài")
                segs = fit_lines(segs, refine_cfg, progress)
        if review:  # stop here: the caller edits the lines, then runs again with segments=
            out = outdir / f"{stem}.{tgt}.segments.json"
            out.write_text(json.dumps({"src": src, "tgt": tgt, "offset": offset, "peaks": peaks(video), "segments": [{"start": s, "end": e, "source": o, "text": x}
                           for (s, e, x), (_, _, o) in zip(segs, orig)]}, ensure_ascii=False, indent=1), encoding="utf-8")
            return {"segments": out}
        srt = outdir / f"{stem}.{tgt}.srt"  # always written: the plain-text twin of the burn-in
        burn_rows = segs if accents else [(s, e, strip_accents(x)) for s, e, x in segs]
        write_srt(burn_rows, srt)
        soft = [f for f in sub_formats if f != "srt" or bilingual]
        extra = write_subs(segs, orig, outdir, stem, tgt, soft, bilingual, accents, style=style,
                           frames=video_size(cur, vertical) if "ass" in soft else None)
        if not (sub or dub or ocr or vertical or logo):  # text-only: translated subtitle file, no video re-encode
            return {"srt": srt, **extra}
        if dub:
            bg = None
            if keep_bg:
                progress("Tách giọng gốc khỏi nhạc nền")
                try:
                    bg = separate_background(video, tmp)
                except MissingPart as e:  # unattended jobs (watch folder, workflow) skip the up-front check: dub without the music
                    progress(str(e))
            progress("Lồng tiếng")
            nxt = tmp / "dub.mp4"
            from .tts import make_engine
            if speakers > 1:  # read by role: tell speakers apart, one voice each
                from .script import parse_roles
                from .speakers import assign_speakers
                progress("Phân biệt người nói")
                wav16 = tmp / "speakers.wav"
                run(FFMPEG, "-y", *opened(video), "-vn", "-ac", "1", "-ar", "16000", wav16)
                labels = assign_speakers(wav16, orig, speakers, progress)
                voices, cache = parse_roles(speaker_voices), {}

                def engine_for(n):
                    spec = voices.get(str(n), (tts, voice))
                    if spec not in cache:
                        cache[spec] = make_engine(*spec, voice_ref if spec == (tts, voice) else None, tgt, expressive, ai=refine_cfg)
                    return cache[spec]
                dub_audio(cur, segs, tmp, nxt, None, bg, labels, engine_for, progress, voice_fx)
            else:
                dub_audio(cur, segs, tmp, nxt, make_engine(tts, voice, voice_ref, tgt, expressive, ai=refine_cfg), bg, progress=progress, voice_fx=voice_fx)
            cur = nxt
        final = outdir / f"{stem}.{tgt}.mp4"
        progress("Xuất video")
        export_video(cur, final, tmp, srt if sub else None, vertical, sub_bg, sub_bg_opacity, sub_size, sub_color, sub_top,
                     logo, logo_pos, logo_opacity, style=style if sub else None, segs=burn_rows if sub else None,
                     fonts_dir=fonts_dir or None, tgt=tgt)
    return {"video": final, "srt": srt, **extra}


def refine_of(a):
    """The AI account from the command line, with the key _main took from REFINE_API_KEY, or None."""
    return {"provider": a.refine, "model": a.refine_model, "url": a.refine_url, "key": getattr(a, "key", "")} if a.refine else None


def ai_usage():
    """The tokens the AI engines used, as the job's last step line (only when they were used)."""
    from . import ai_engines
    if ai_engines.USAGE.requests:
        print(ai_engines.USAGE.line(), flush=True)


def main():
    try:
        _main()
    except MissingPart as e:
        sys.exit(str(e))  # the sentence alone is the last line the server reads, so the page can translate it
    except Exception as e:  # every coded error (AiLineMissing, CannotRead, OldBpePackage...) the same way; the rest keeps its traceback
        if not isinstance(getattr(e, "code", None), str):
            raise
        sys.exit(str(e))


def _main():
    for stream in filter(None, (sys.stdout, sys.stderr)):  # a Windows console is cp1252: Vietnamese text would crash
        stream.reconfigure(encoding="utf-8")
    p = argparse.ArgumentParser(prog="arikobot", description=__doc__)
    p.add_argument("video")
    p.add_argument("--src", default=None, help="source language code (default: auto-detect)")
    p.add_argument("--tgt", default="vi", help="target language code")
    p.add_argument("--model", default="small", help="whisper model: tiny/base/small/medium/large-v3/turbo")
    p.add_argument("--text", action="store_true", help="only translate text to .srt (no video output)")
    p.add_argument("--sub", action="store_true", help="burn (insert) translated subtitles onto the video")
    p.add_argument("--dub", action="store_true", help="synthesized target-language voice")
    p.add_argument("--ocr", action="store_true", help="translate on-screen text")
    p.add_argument("--no-bg", action="store_true", help="dub only: drop music/ambience too")
    p.add_argument("--voice", default=None, help="sapi voice id, or piper voice (.onnx path / name, auto-download)")
    p.add_argument("--tts", default="sapi", choices=["sapi", "piper", "xtts", "vieneu", "vieneu-rust", "clone", "api"], help="dubbing engine (clone: vieneu for Vietnamese once installed, else xtts; vieneu-rust: the same voices on the optional Rust exe, part vieneu-rust, no Python; api: the --refine account's /audio/speech, --voice = its voice name)")
    p.add_argument("--ocr-mode", default="erase", choices=["erase", "box"], help="ocr: erase old text (inpaint) or cover it with a colored box")
    p.add_argument("--no-accent", action="store_true", help="subtitle/on-screen text without diacritics (dub voice unaffected)")
    p.add_argument("--refine", default=None, choices=sorted(PROVIDERS), help="polish the translation with an external LLM API (key in env REFINE_API_KEY)")
    p.add_argument("--refine-model", default=None)
    p.add_argument("--refine-url", default=None, help="base URL (openai-compatible, e.g. http://localhost:11434/v1 for Ollama)")
    p.add_argument("--translate-engine", default="local", choices=["local", "ai"], help="ai: translate with the --refine account's language model in numbered batches (no refine pass then)")
    p.add_argument("--asr-engine", default="local", choices=["local", "api"], help="api: speech to text by the --refine account's /audio/transcriptions (openai, groq; needs --src; audio leaves the machine)")
    p.add_argument("--asr-model", default="", help="asr-engine api: model name (default whisper-1 / whisper-large-v3-turbo)")
    p.add_argument("--voice-train", metavar="NAME", default=None, help="make a voice profile NAME from the source (denoised, cut, transcribed)")
    p.add_argument("--ranges", default="", help="voice-train: only use these time ranges of the source, e.g. 00:10-01:30,03:00-04:10")
    p.add_argument("--denoise", action="store_true", help="translate: filter noise/hum from the audio before speech recognition")
    p.add_argument("--song", action="store_true", help="translate: the audio is mostly singing, skip the speech filter in recognition")
    p.add_argument("--agents", default="", help="JSON array of instructions: external-LLM steps run after translation, in order (needs --refine for the provider)")
    p.add_argument("--speakers", type=int, default=1, help="dub: number of different speakers in the video (2-6 = read by role, voices from --roles \"1=piper:x,2=sapi\")")
    p.add_argument("--sub-bg", default="", help="burn-in: draw a box behind subtitles, color as #RRGGBB")
    p.add_argument("--sub-bg-opacity", type=float, default=0.6, help="burn-in box opacity 0..1")
    p.add_argument("--ocr-region", default="", help="ocr: only inside this box, \"x,y,w,h\" as fractions of the frame")
    p.add_argument("--vertical", default="", choices=["", "blur", "crop"], help="export 1080x1920: whole picture on a blurred background, or centre crop")
    p.add_argument("--logo", default=None, help="image laid over a corner of the video (watermark)")
    p.add_argument("--logo-pos", default="tr", choices=list(LOGO_AT), help="logo corner: top/bottom + left/right")
    p.add_argument("--logo-opacity", type=float, default=1.0)
    p.add_argument("--say", default=None, help="speak this one line with --tts/--voice into <outdir>/say.wav (input is ignored)")
    p.add_argument("--clip", default="", help="only work on this part, \"from-to\" in seconds or mm:ss (e.g. 0-30, 1:00-)")
    p.add_argument("--review", action="store_true", help="stop after translating and write an editable .segments.json")
    p.add_argument("--segments", default=None, help="render from an edited .segments.json instead of recognising/translating again")
    p.add_argument("--sub-size", type=int, default=0, help="burn-in font size (0 = default)")
    p.add_argument("--sub-color", default="", help="burn-in text color #RRGGBB")
    p.add_argument("--sub-top", action="store_true", help="burn-in at the top of the picture")
    p.add_argument("--sub-font", default="", help="burn-in font family name (\"\" = chosen by target language)")
    p.add_argument("--sub-align", type=int, default=0, help="burn-in anchor, ASS numpad 1-9 (0 = fall back to --sub-top)")
    p.add_argument("--sub-margin-v", type=float, default=None, help="burn-in vertical margin, %% of frame height (default auto)")
    p.add_argument("--sub-bold", action="store_true", help="burn-in: bold text")
    p.add_argument("--sub-italic", action="store_true", help="burn-in: italic text")
    p.add_argument("--sub-outline", type=float, default=None, help="burn-in outline width 0-6 (default 2, 0 with a legacy box)")
    p.add_argument("--sub-outline-color", default="", help="burn-in outline color #RRGGBB (default black)")
    p.add_argument("--sub-shadow", type=float, default=None, help="burn-in shadow depth 0-6 (default 1, 0 with a legacy box)")
    p.add_argument("--sub-spacing", type=float, default=0.0, help="burn-in letter spacing 0-10")
    p.add_argument("--sub-effect", default="", choices=list(SUB_EFFECTS), help="burn-in entrance/word effect")
    p.add_argument("--sub-highlight-color", default="", help="highlight effect: word color #RRGGBB (default gold)")
    p.add_argument("--sub-fonts-dir", default="", help="internal: folder of imported fonts handed to libass (the app sets it; never a user path)")
    p.add_argument("--glossary", default="", help="translation fixes, one \"from => to\" per line")
    p.add_argument("--prefetch", action="store_true", help="download the models for --src/--tgt/--model now, so later runs work offline (input is ignored)")
    p.add_argument("--voice-fx", default=None, help="dub: JSON for the voice changer applied to every spoken line")
    p.add_argument("--fit", action="store_true", help="dub: shorten lines too long for their slot with the external LLM (needs --refine)")
    p.add_argument("--no-denoise", action="store_true", help="voice-train: skip noise reduction")
    p.add_argument("--isolate", action="store_true", help="voice-train: also separate the voice from music/background (Demucs, slow)")
    p.add_argument("--comic", action="store_true", help="translate comic/manga pages (image, folder, .zip/.cbz) instead of a video")
    p.add_argument("--kind", default="comic", choices=["comic", "photo", "document"], help="images: comic pages, ordinary pictures, or documents / screenshots")
    p.add_argument("--edits", default=None, help="comic: edited JSON from a previous run; re-renders the pages with it")
    p.add_argument("--ocr-engine", default="auto", choices=["auto", "easyocr", "rapidocr", "manga-ocr", "ai"], help="text in pictures and video: reader (auto picks by source language, ocr.py; manga-ocr: Japanese comics; ai: a vision model of the --refine account reads the boxes found here)")
    p.add_argument("--clean", default="auto", choices=["auto", "cv2", "lama"], help="comic: how the old text is erased")
    p.add_argument("--formats", default="srt", help="subtitle export formats, comma separated: srt,vtt,ass,txt")
    p.add_argument("--bilingual", action="store_true", help="subtitle export: original line under the translation (files named .bi.)")
    p.add_argument("--flat", action="store_true", help="dub: disable intonation (monotone reading)")
    p.add_argument("--script", action="store_true", help="the input is a multi-role script (\"Role: line\"): read it aloud, one voice per role")
    p.add_argument("--roles", default="", help="script: role voices, e.g. \"An=piper:vi_VN-vais1000-medium,Binh=xtts:myvoice,Dan=sapi\"")
    p.add_argument("--no-emotion", action="store_true", help="script: ignore emotion tags like \"An (giận): ...\"")
    p.add_argument("--emotion-strength", type=float, default=1.0, help="script: how strongly emotion tags change speed/pitch/volume (0-2, default 1)")
    p.add_argument("--gap", type=float, default=0.4, help="script: pause between turns (seconds)")
    p.add_argument("--voice-ref", default=None, help="xtts: reference wav to clone")
    p.add_argument("--font", default=None, help="font file for drawn text (default: one that has the target language's letters)")
    p.add_argument("-o", "--outdir", default="out")
    a = p.parse_args()
    a.key = os.environ.pop("REFINE_API_KEY", "")  # only the AI calls get it (refine_of): ffmpeg, demucs and the voice tools do not inherit it
    from . import core
    a.font = a.font or core.font_for(a.tgt)
    if a.prefetch:
        from faster_whisper import WhisperModel
        src = a.src or "en"
        print(f"Tải model nhận dạng giọng nói ({a.model})", flush=True)
        WhisperModel(a.model, device="cpu", compute_type="int8")
        print(f"Tải gói dịch {src} -> {a.tgt}", flush=True)
        make_translator(src, a.tgt)("ok")  # translating once also loads the model, so a broken pack shows here
        print("Tải model phân biệt người nói", flush=True)
        from .speakers import fetch_model
        fetch_model()
        print("Tải model đọc chữ (OCR)", flush=True)
        from . import ocr
        try:
            ocr.reader(src, a.ocr_engine)  # RapidOCR: its script pack; EasyOCR: its models
        except (ValueError, OSError, MissingPart) as e:  # the rest of the language still works without on-picture text
            print(e, flush=True)
        print("done: -\nsubtitles: -")
        return
    if a.say is not None:  # preview one dubbed line
        from .tts import make_engine
        out = Path(a.outdir)
        out.mkdir(parents=True, exist_ok=True)
        make_engine(a.tts, a.voice, a.voice_ref, a.tgt, not a.flat, ai=refine_of(a)).say(a.say, out / "say.wav")
        print(f"done: {out / 'say.wav'}")
        return
    if a.script:  # multi-role reading: no video, no translation
        from .script import read_script
        src = Path(a.video)
        r = read_script(src.read_text(encoding="utf-8-sig"), a.outdir, src.stem, a.roles, (a.tts, a.voice), a.tgt, FFMPEG, a.gap, not a.flat, progress=print, emotions=not a.no_emotion, strength=max(0.0, min(a.emotion_strength, 2.0)))
        print(f"done: {r['wav']}\nsubtitles: {r['srt']}\n{r['turns']} lượt, {len(r['roles'])} vai, {r['seconds']} s")
        return
    if a.voice_train:  # build a voice profile from a recording or from the speaker in a video
        from .voicetrain import train_voice
        pr = train_voice(a.voice_train, a.video, FFMPEG, a.src, a.ranges, not a.no_denoise, a.isolate, a.model, progress=print)
        print(f"done: voices/{a.voice_train}\nsubtitles: -\n{pr['clips']} clips, {pr['minutes']} min")
        return
    if a.comic and a.edits:  # re-render pages from an edited JSON (no OCR / translation)
        from .comic import apply_edits
        r = apply_edits(a.video, a.edits, a.outdir, a.font, a.clean, not a.no_accent, strip=strip_accents)
        print(f"done: {r['cbz']}\nsubtitles: -")
        return
    if a.comic:
        from .comic import translate_comic
        sl = a.src or "ja"
        rc, terms = refine_of(a), parse_glossary(a.glossary)
        many = None
        if a.translate_engine == "ai":  # every text of the volume in numbered batches; no local pack is loaded
            from .ai_engines import AiNeedsProvider, translate_lines
            if not rc:
                raise AiNeedsProvider()
            many = lambda texts: [apply_glossary(t, terms) for t in translate_lines(texts, sl, a.tgt, rc, terms)]  # noqa: E731
            translate = None
        else:
            base = make_translator(sl, a.tgt)
            translate = lambda x: apply_glossary(base(x), terms)  # noqa: E731
        r = translate_comic(a.video, a.outdir, a.tgt, sl, translate, a.font, a.ocr_engine, a.clean, rc,
                            not a.no_accent, strip=strip_accents, kind=a.kind, translate_lines=many)
        ai_usage()
        print(f"done: {r['cbz']}\nsubtitles: -")
        return
    r = localize(a.video, a.outdir, a.tgt, a.src, a.model, a.sub or not (a.dub or a.ocr or a.text), a.dub, a.ocr,
                 a.voice, a.font, not a.no_bg, tts=a.tts, voice_ref=a.voice_ref, expressive=not a.flat, ocr_mode=a.ocr_mode, accents=not a.no_accent,
                 refine_cfg=refine_of(a), translate_engine=a.translate_engine, asr_engine=a.asr_engine, asr_model=a.asr_model,
                 sub_formats=[f for f in a.formats.split(",") if f in ("srt", "vtt", "ass", "txt")] or ["srt"], bilingual=a.bilingual, denoise=a.denoise, song=a.song, sub_size=a.sub_size, sub_color=a.sub_color, sub_top=a.sub_top, glossary=a.glossary, fit=a.fit, review=a.review, segments=a.segments, sub_bg=a.sub_bg, sub_bg_opacity=a.sub_bg_opacity, clip=a.clip, ocr_region=a.ocr_region, vertical=a.vertical, logo=a.logo, logo_pos=a.logo_pos, logo_opacity=a.logo_opacity, voice_fx=a.voice_fx, ocr_engine=a.ocr_engine, speakers=max(1, min(a.speakers, 6)), speaker_voices=a.roles, agents=[str(x) for x in json.loads(a.agents)] if a.agents else (),
                 sub_font=a.sub_font, sub_align=a.sub_align, sub_margin_v=a.sub_margin_v, sub_bold=a.sub_bold, sub_italic=a.sub_italic,
                 sub_outline=a.sub_outline, sub_outline_color=a.sub_outline_color, sub_shadow=a.sub_shadow, sub_spacing=a.sub_spacing,
                 sub_effect=a.sub_effect, sub_highlight_color=a.sub_highlight_color, sub_fonts_dir=a.sub_fonts_dir)
    ai_usage()
    print(f"done: {r.get('video', '-')}\nsubtitles: {r.get('srt', '-')}")


if __name__ == "__main__":
    main()
