"""Media plumbing shared by the pipeline: the bundled ffmpeg, PyAV probing, encoding, temp job folders and progress."""
from __future__ import annotations

import functools
import os
import shutil
import subprocess
import sys
import tempfile
from collections.abc import Callable, Sequence
from pathlib import Path

import imageio_ffmpeg  # bundled ffmpeg binary: nothing to install system-wide

from .untrusted import NotMedia, kind, opened

FFMPEG = imageio_ffmpeg.get_ffmpeg_exe()


def run(*cmd: object, cwd: str | Path | None = None) -> None:
    r = subprocess.run([str(c) for c in cmd], cwd=cwd, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
    if r.returncode:  # the program's last words say why (no sound track, disk full...); the command line does not
        why = r.stderr.decode("utf-8", "replace").strip().splitlines()[-1:] or [f"exit code {r.returncode}"]
        raise RuntimeError(f"{Path(str(cmd[0])).stem}: {why[0]}")


def _runs(pid: int) -> bool:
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


def work_dir() -> tempfile.TemporaryDirectory:
    """The temp folder of one job, named after this process. Cancelling kills a job before it can remove its own (hours of
    wav for a film): the folders of jobs that no longer run are removed now."""
    for d in Path(tempfile.gettempdir()).glob("vt-job-*-*"):
        pid = d.name.split("-")[2]
        if pid.isdigit() and int(pid) != os.getpid() and not _runs(int(pid)):
            shutil.rmtree(d, ignore_errors=True)
    return tempfile.TemporaryDirectory(prefix=f"vt-job-{os.getpid()}-")


@functools.cache
def video_codec() -> tuple[str, ...]:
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


def encode(before: Sequence[object], after: Sequence[object], cwd: str | Path | None = None) -> None:
    """ffmpeg with video_codec() between its arguments; again on the CPU when the card refuses this video (NVENC: under 146x50, over 4096 px)."""
    from .cli import video_codec  # resolved through cli: tests patch this seam on the cli namespace (re-exported here)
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


def av_open(path: str | Path):
    """PyAV on a media file as the kind its first bytes say and nothing else, like opened() for ffmpeg: left to guess, it takes
    a manifest under a video's name for a list of files and opens what it names.
    container_options, never options: PyAV 16 copies `options` once per stream it sees before it looks for the streams and frees one
    per stream after, and a kind whose streams only show then (.flv) has none before and two after: an access violation, no exception."""
    import av
    fmt = kind(path)
    if not fmt:
        raise NotMedia()
    return av.open(str(path), format=fmt, container_options={"protocol_whitelist": "file"})


def mp4_holds(path: str | Path, streams: str) -> bool:
    """Whether every "video" / "audio" stream of the file can be copied into an .mp4."""
    with av_open(path) as c:
        return all(s.codec_context and s.codec_context.codec.canonical_name in MP4_HOLDS for s in getattr(c.streams, streams))


def has_picture(path: str | Path) -> bool:
    """Whether the file is a video: the cover picture in a sound file is not one."""
    import av
    with av_open(path) as c:
        return any(not s.disposition & av.stream.Disposition.attached_pic for s in c.streams.video)


def has_sound(path: str | Path) -> bool:
    import av
    with av_open(path) as c:
        return bool(c.streams.audio)


class NoSound(ValueError):
    code = "VIDEO_HAS_NO_SOUND"

    def __init__(self) -> None:
        super().__init__("Video không có tiếng: không có lời để làm phụ đề hay lồng tiếng (vẫn dịch được chữ trên hình khi chọn ngôn ngữ gốc)")


def sound_args(path: str | Path) -> list[str]:
    """ffmpeg arguments for the sound of a video whose picture is encoded again: copied when an .mp4 can hold it."""
    return ["-c:a", "copy" if mp4_holds(path, "audio") else "aac"]


def duration(path: str | Path) -> float:
    import av  # ships with faster-whisper
    with av_open(path) as c:
        if c.duration is not None:
            return c.duration / 1_000_000
        return float(max((((p.pts or 0) + (p.duration or 0)) * p.time_base for p in c.demux() if p.time_base), default=0))


def ticker(progress: Callable[[str], object]) -> Callable[[float, float], None]:
    """tick(done, total) -> "progress: NN" lines for the current step, only when the number changes."""
    last = [-1]

    def tick(done: float, total: float) -> None:
        n = min(int(done * 100 / total), 100) if total > 0 else 0
        if n != last[0]:
            last[0] = n
            progress(f"progress: {n}")
    return tick


# 9:16 for Shorts / Reels / TikTok, applied before subtitles are burnt so they fit the narrow frame
VERTICAL = {
    "crop": "crop='min(iw,ih*9/16)':'min(ih,iw*16/9)',scale=1080:1920,setsar=1",  # fill the screen, sides cut off
    "blur": "split[a][b];[a]scale=1080:1920:force_original_aspect_ratio=increase,crop=1080:1920,boxblur=20:2[bg];"  # whole picture on a blurred copy
            "[b]scale=1080:1920:force_original_aspect_ratio=decrease:force_divisible_by=2[fg];[bg][fg]overlay=(W-w)/2:(H-h)/2,setsar=1",
}


LOGO_AT = {"tl": "{m}:{m}", "tr": "W-w-{m}:{m}", "bl": "{m}:H-h-{m}", "br": "W-w-{m}:H-h-{m}"}


def video_size(path: str | Path, vertical: str = "") -> tuple[int, int]:
    """The real frame the burn-in lands on: after any vertical reframe, and swapped for phone rotation metadata.
    A reader that cannot answer (a song file) keeps the old 1280x720 canvas."""
    from .cli import av_open  # resolved through cli: tests patch this seam on the cli namespace (re-exported here)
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


def logo_graph(filters: Sequence[str], width: int, pos: str, opacity: float) -> str:
    """filter_complex that runs `filters` on the video (input 0) and lays the logo (input 1) over a corner, 15% of the width."""
    w, at = max(int(width * 0.15), 16), LOGO_AT[pos].format(m=max(int(width * 0.03), 4))
    return (f"[0:v]{','.join(filters) or 'null'}[base];[1:v]scale={w}:-1,format=rgba,colorchannelmixer=aa={max(0.0, min(opacity, 1.0)):.2f}[wm];"
            f"[base][wm]overlay={at}")


def peaks(video: str | Path, per_second: int = 20) -> list[float]:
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


def parse_clip(text: str) -> tuple[float, float]:
    """"from-to" (seconds or mm:ss), either side may be empty -> (start, end)."""
    from .voicetrain import parse_ranges
    a, _, b = text.partition("-")
    (start, end), = parse_ranges(f"{a.strip() or 0}-{b.strip() or 999999}")
    if end <= start:
        raise ValueError("đoạn cắt không hợp lệ: điểm cuối phải sau điểm đầu")
    return start, end
