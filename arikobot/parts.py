"""Parts downloaded on demand (ArikoBot.Web/Modules.cs): importing a missing one says which, never a bare ImportError."""
import importlib, json, sys

# the same names as Modules.cs, so the page translates the sentence
NAMES = {"ocr": "Đọc chữ trong ảnh (EasyOCR)", "manga": "Đọc chữ truyện tranh Nhật (manga-ocr)", "separate": "Tách giọng khỏi nhạc nền (Demucs)",
         "vieneu": "Nhân bản giọng tiếng Việt (VieNeu-TTS)", "lama": "Xoá chữ trong ảnh đẹp hơn (LaMa)"}


class MissingPart(RuntimeError):
    def __init__(self, part):
        super().__init__(f"Thiếu phần “{NAMES[part]}”: tải ở Hệ thống → Máy & dữ liệu → Thành phần rồi chạy lại.")
        self.part = part


def need(part, module):
    """The module, imported now (callers keep imports lazy by calling this where they used to import)."""
    try:
        return importlib.import_module(module)
    except ImportError as e:  # also a part left half-installed: downloading it again repairs it
        raise MissingPart(part) from e


def answer_lines(handle):
    """One JSON request per stdin line -> one JSON answer per stdout line; a failed request answers {"error"} and the process goes on.
    A missing part and every coded error (CannotRead...) are the sentence alone, so the page translates it."""
    out, sys.stdout = sys.stdout, sys.stderr  # libraries print: only answers may go to the real stdout
    for line in sys.stdin:
        try:
            answer = handle(json.loads(line))
        except Exception as e:
            answer = {"error": str(e) if isinstance(e, MissingPart) or isinstance(getattr(e, "code", None), str) else f"{type(e).__name__}: {e}"}
        print(json.dumps(answer, ensure_ascii=False), file=out, flush=True)
