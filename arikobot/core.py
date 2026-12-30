"""rust/vtcore: the parts written in Rust. The server says where the library is (VT_CORE); from a checkout it is the cargo build.
Loading raises OSError when it has not been built."""
import ctypes, functools, json, os
from pathlib import Path


@functools.cache
def lib():
    path = os.environ.get("VT_CORE") or str(Path(__file__).resolve().parents[1] / "rust/target/release/vtcore.dll")
    core = ctypes.CDLL(path)
    core.vt_chat.argtypes, core.vt_chat.restype = [ctypes.c_char_p], ctypes.c_void_p
    core.vt_free.argtypes, core.vt_free.restype = [ctypes.c_void_p], None
    core.vt_cluster.argtypes = [ctypes.POINTER(ctypes.c_double), ctypes.c_size_t, ctypes.c_size_t, ctypes.c_size_t, ctypes.POINTER(ctypes.c_int32)]
    core.vt_cluster.restype = ctypes.c_int32
    core.vt_is_ai_url.argtypes, core.vt_is_ai_url.restype = [ctypes.c_char_p], ctypes.c_int32
    core.vt_safe_name.argtypes, core.vt_safe_name.restype = [ctypes.c_char_p, ctypes.c_int32], ctypes.c_void_p
    core.vt_safe_filename.argtypes, core.vt_safe_filename.restype = [ctypes.c_char_p, ctypes.c_int32], ctypes.c_void_p
    core.vt_media_format.argtypes, core.vt_media_format.restype = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p], ctypes.c_char_p
    core.vt_image_format.argtypes, core.vt_image_format.restype = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_uint64], ctypes.c_char_p
    core.vt_is_image.argtypes, core.vt_is_image.restype = [ctypes.c_char_p, ctypes.c_size_t, ctypes.c_char_p, ctypes.c_uint64], ctypes.c_int32
    core.vt_srt_parse.argtypes, core.vt_srt_parse.restype = [ctypes.c_char_p], ctypes.c_void_p
    core.vt_srt_free.argtypes, core.vt_srt_free.restype = [ctypes.c_void_p], None
    return core


def is_ai_url(url):
    """True when an API key may be sent to `url` (https, or localhost / 127.0.0.1)."""
    if not url or "\x00" in url:
        return False
    return bool(lib().vt_is_ai_url(url.encode("utf-8")))


def safe_name(given, keep_dirs=False):
    """An uploaded or archived file name without anything special to a file system or command line."""
    reply = lib().vt_safe_name((given or "").replace("\x00", "_").encode("utf-8"), int(bool(keep_dirs)))
    try:
        return ctypes.string_at(reply).decode("utf-8")
    finally:
        lib().vt_free(reply)


def safe_filename(given, keep_dirs=False):
    """A file name keeping safe characters (brackets, dots, unicode), blocking only path parts, control chars and Windows-refused chars."""
    reply = lib().vt_safe_filename((given or "").replace("\x00", "_").encode("utf-8"), int(bool(keep_dirs)))
    try:
        return ctypes.string_at(reply).decode("utf-8")
    finally:
        lib().vt_free(reply)


def media_format(head, ext):
    """The ffmpeg demuxer name when `ext` and the first bytes `head` agree, else None."""
    if not head or not ext or "\x00" in ext:
        return None
    buf = bytes(head)
    out = lib().vt_media_format(buf, len(buf), ext.encode("utf-8"))
    return out.decode("ascii") if out else None


def image_format(head, max_pixels=0):
    """Picture format ('png', 'jpg', 'webp', 'bmp') when `head` is valid and fits max_pixels (0 = default), else None."""
    if not head:
        return None
    buf = bytes(head)
    out = lib().vt_image_format(buf, len(buf), int(max_pixels))
    return out.decode("ascii") if out else None


def is_image(head, ext, max_pixels=0):
    """True when `head` is a valid picture matching `ext` and fitting max_pixels (0 = default)."""
    if not head or not ext or "\x00" in ext:
        return False
    buf = bytes(head)
    return bool(lib().vt_is_image(buf, len(buf), ext.encode("utf-8"), int(max_pixels)))


def srt_parse(text):
    """Parse an SRT string into [[start, end, text], ...]. Empty or unparsable text returns [].
    One source of truth shared by Python (subtitles.py) and C# (Shorts.cs)."""
    if not text:
        return []
    reply = lib().vt_srt_parse(text.encode("utf-8"))
    try:
        out = json.loads(ctypes.string_at(reply))
    finally:
        lib().vt_srt_free(reply)
    return [(float(a), float(b), str(t)) for a, b, t in out]


def chat(**request):
    """{provider, url, model, key, prompt, maxTokens, proxy} -> {text, input, output}."""
    reply = lib().vt_chat(json.dumps(request).encode())
    try:
        out = json.loads(ctypes.string_at(reply))
    finally:
        lib().vt_free(reply)
    if "error" in out:
        raise ValueError(out["error"])
    return out


def cluster(vectors, k):
    """Average-linkage on cosine similarity; vectors is a 2-D array. Groups are numbered from 1 in order of first appearance."""
    import numpy as np
    data = np.ascontiguousarray(vectors, np.float64)
    out = (ctypes.c_int32 * len(data))()
    if lib().vt_cluster(data.ctypes.data_as(ctypes.POINTER(ctypes.c_double)), data.shape[0], data.shape[1], k, out):
        raise ValueError("clustering failed")
    return list(out)


# Arial has no CJK, Thai or Devanagari glyphs: text drawn in those languages came out as empty boxes
FONTS = {"zh": "msyh.ttc", "ja": "YuGothM.ttc", "ko": "malgun.ttf", "th": "LeelawUI.ttf", "hi": "Nirmala.ttc"}


RTL = {"ar", "fa", "he", "ur"}
SHAPED = RTL | {"hi", "th"}  # scripts that need joining / reordering / marks; only these were tried with RAQM (more need their own FONTS entry)


def text_engine(tgt):
    """RAQM (joined Arabic, Hindi conjuncts, Thai marks) when the target needs it and libraqm + FriBiDi are present, else the basic layout."""
    from PIL import ImageFont, features
    return ImageFont.Layout.RAQM if (tgt or "")[:2].lower() in SHAPED and features.check("raqm") else ImageFont.Layout.BASIC


def is_rtl(tgt):
    """Draw right to left and anchor at the right edge: only with RAQM, the basic layout cannot reorder."""
    from PIL import ImageFont
    return (tgt or "")[:2].lower() in RTL and text_engine(tgt) == ImageFont.Layout.RAQM


def font_for(tgt, fonts="C:/Windows/Fonts"):
    """The Windows font that can draw this target language; Arial when the language needs none or the font is absent."""
    import os
    name = FONTS.get((tgt or "")[:2].lower(), "arial.ttf")
    # Windows 10 has Nirmala.ttf where Windows 11 has Nirmala.ttc
    return next((p for p in (os.path.join(fonts, n) for n in (name, name[:-1] + "f")) if os.path.exists(p)), os.path.join(fonts, "arial.ttf"))
