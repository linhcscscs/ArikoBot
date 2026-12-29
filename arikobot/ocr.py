"""Reading the text in pictures: one reader per source language, the engine picked by its script (docs/ke-hoach-2.0.md D1,
numbers from .scratch/2.0/t1/REPORT.md).

RapidOCR (base, onnxruntime) reads Latin, Chinese, Japanese and English with the PP-OCRv6 small models inside its wheel,
and Korean, Cyrillic, Greek and Persian with a small PP-OCRv5 pack per script, downloaded once into models/rapidocr
(VT_OCR_MODELS overrides) from a pinned URL and checked against a pinned SHA-256. EasyOCR (part "ocr", torch) still reads
Vietnamese, Hindi, Thai and Arabic: RapidOCR loses Vietnamese tone marks and reads Devanagari and Thai far worse.
Hebrew has no local reader. Every reader answers like EasyOCR's readtext: [(box points, text, confidence)].
Engine "ai" (never picked by "auto"): the wheel's detector finds the boxes here, a vision model of the AI account reads the
crops (ai_engines.VisionReader); its confidence is not measured. It reads any script the model knows, Hebrew too (untested).
"""
import hashlib, http.client, os, tempfile, urllib.request
from pathlib import Path

from .parts import MissingPart, need

TIMEOUT = 60  # seconds without a byte before a download gives up
_PP5 = "https://www.modelscope.cn/models/RapidAI/RapidOCR/resolve/v3.10.0/onnx/PP-OCRv5"
# file -> (pinned URL, SHA-256); the hashes match RapidOCR 3.10.1's default_models.yaml (.scratch/2.0/t1/models.json)
PACKS = {
    "ch_PP-OCRv5_det_mobile.onnx": (f"{_PP5}/det/ch_PP-OCRv5_det_mobile.onnx", "4d97c44a20d30a81aad087d6a396b08f786c4635742afc391f6621f5c6ae78ae"),
    "korean_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/korean_PP-OCRv5_rec_mobile.onnx", "cd6e2ea50f6943ca7271eb8c56a877a5a90720b7047fe9c41a2e541a25773c9b"),
    "cyrillic_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/cyrillic_PP-OCRv5_rec_mobile.onnx", "90f761b4bfcce0c8c561c0cb5c887b0971d3ec01c32164bdf7374a35b0982711"),
    "el_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/el_PP-OCRv5_rec_mobile.onnx", "b4368bccd557123c702b7549fee6cd1e94b581337d1c9b65310f109131542b7f"),
    "arabic_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/arabic_PP-OCRv5_rec_mobile.onnx", "c1192e632d0baa9146ae5b756a0e635e3dc63c1733737ebfd1629e87144e9295"),
    # only when the user picks RapidOCR for Hindi or Thai: EasyOCR reads both far better
    "devanagari_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/devanagari_PP-OCRv5_rec_mobile.onnx", "d6f0a906580e3fa6b324a318718f1f31f268b6ea8ef985f91c2012a37f52c91e"),
    "th_PP-OCRv5_rec_mobile.onnx": (f"{_PP5}/rec/th_PP-OCRv5_rec_mobile.onnx", "de541dd83161c241ff426f7ecfd602a0ba77d686cf3ab9a6c255ea82fd08006e"),
}
DET5 = "ch_PP-OCRv5_det_mobile.onnx"
# RapidOCR per source language: (detector pack or None = the wheel's PP-OCRv6 small, recognizer script or None = wheel's)
LATIN = ("en", "fr", "de", "es", "pt", "it", "nl", "sv", "da", "no", "fi", "pl", "cs", "hu", "ro", "tr", "id", "ms")
RAPID = {**{lang: (None, None) for lang in (*LATIN, "zh", "zh-tw", "ja", "vi")},
         "ko": (DET5, "korean"), "ru": (DET5, "cyrillic"), "uk": (DET5, "cyrillic"), "el": (None, "el"), "fa": (DET5, "arabic"),
         "ar": (DET5, "arabic"), "hi": (DET5, "devanagari"), "th": (DET5, "th")}
# what "auto" reads with: EasyOCR where it wins clearly (CER vi 0.017 vs 0.196, hi 0.007 vs 0.676, th 0.045 vs 0.295,
# ar 0.025 vs 0.124); RapidOCR everywhere else; he: no engine (both lack the script)
AUTO = {**{lang: "rapidocr" for lang in RAPID}, "vi": "easyocr", "hi": "easyocr", "th": "easyocr", "ar": "easyocr"}
EASY = {"zh": "ch_sim", "zh-tw": "ch_tra", "fi": "en"}  # no Finnish model; the Latin one reads it
EASY_LANGS = set(RAPID) - {"el"}  # the sources EasyOCR 1.7.2 has a model for (he and el: none)
ENGINES = ("auto", "easyocr", "rapidocr")
# keep a line above this confidence. RapidOCR scores near 1.0 even when wrong, so its own default (0.5, the trial's)
# filters little; EasyOCR keeps each call site's old value
RAPID_MIN = 0.5


class CannotRead(ValueError):
    code = "OCR_CANNOT_READ_LANGUAGE"

    def __init__(self, src):
        super().__init__(f"chưa đọc được chữ trên hình bằng ngôn ngữ {src}: hãy chọn lại ngôn ngữ nguồn hoặc tắt dịch chữ trên hình")


class PackDownloadFailed(OSError):
    code = "OCR_PACK_DOWNLOAD_FAILED"

    def __init__(self, name):
        super().__init__(f"Không tải được gói đọc chữ {name}: kiểm tra mạng rồi chạy lại")


class CorruptPack(ValueError):
    code = "FILE_IS_CORRUPT_OR_MODIFIED"

    def __init__(self, name):
        super().__init__(f"file bị hỏng hoặc bị sửa: {name}")


def models_dir():
    return Path(os.environ.get("VT_OCR_MODELS") or Path("models") / "rapidocr").resolve()


def _sha256(path):
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


_checked = set()  # files hashed in this process: a reader per language is built more than once (screen)


def fetch(name, root=None):
    """Path of a pinned pack file; downloaded first when missing. Nothing unchecked is ever left under its own name."""
    url, sha = PACKS[name]
    root = Path(root or models_dir())
    path = root / name
    if path in _checked and path.is_file():
        return path
    if path.is_file():
        if _sha256(path) == sha:
            _checked.add(path)
            return path
        path.unlink()  # changed or cut on disk: fetch it again
    root.mkdir(parents=True, exist_ok=True)
    fd, part = tempfile.mkstemp(prefix=f".{name}-", suffix=".part", dir=root)
    try:
        h = hashlib.sha256()
        try:
            with os.fdopen(fd, "wb") as f, urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "VideoTranslator"}), timeout=TIMEOUT) as r:
                while block := r.read(1 << 20):
                    h.update(block)
                    f.write(block)
        except (OSError, http.client.HTTPException) as e:  # no network, refused, timed out, cut
            raise PackDownloadFailed(name) from e
        if h.hexdigest() != sha:  # a short file fails here too
            raise CorruptPack(name)
        os.replace(part, path)
    finally:
        Path(part).unlink(missing_ok=True)
    _checked.add(path)
    return path


def ocr_codes(src):
    """EasyOCR language list for a source language; a sentence the user can act on when it has no model."""
    all_lang_list = need("ocr", "easyocr.config").all_lang_list
    code = EASY.get(src, src)
    if code not in all_lang_list:
        raise CannotRead(src)
    return [code] if code == "en" else [code, "en"]


class _Easy:
    engine = "easyocr"

    def __init__(self, src, easy_min):
        codes = ocr_codes(src)  # a language it cannot read is said before torch loads
        self.reader = need("ocr", "easyocr").Reader(codes, verbose=False)
        self.min_conf = easy_min

    def readtext(self, img):
        return self.reader.readtext(img)


class _Rapid:
    """RapidOCR told where every model file is, so it never downloads anything itself."""
    engine = "rapidocr"
    min_conf = RAPID_MIN

    def __init__(self, src, root=None):
        import rapidocr  # base install (requirements.txt) with pyclipper, shapely, python-bidi: never part "ocr", which is EasyOCR
        from rapidocr import LangRec, ModelType, OCRVersion
        det, script = RAPID[src]
        wheel = Path(rapidocr.__file__).parent / "models"
        p = {"Global.log_level": "error", "Global.text_score": RAPID_MIN, "Global.model_root_dir": str(models_dir() if root is None else root),
             "Det.model_path": str(wheel / "PP-OCRv6_det_small.onnx"), "Cls.model_path": str(wheel / "ch_ppocr_mobile_v2.0_cls_mobile.onnx"),
             "Rec.model_path": str(wheel / "PP-OCRv6_rec_small.onnx")}
        if script == "arabic":
            import bidi.algorithm  # noqa: F401  RapidOCR turns its right-to-left output into reading order with python-bidi
        if det:
            p.update({"Det.model_path": str(fetch(det, root)), "Det.ocr_version": OCRVersion.PPOCRV5, "Det.model_type": ModelType.MOBILE})
        if script:
            p.update({"Rec.model_path": str(fetch(f"{script}_PP-OCRv5_rec_mobile.onnx", root)), "Rec.ocr_version": OCRVersion.PPOCRV5,
                      "Rec.lang_type": LangRec(script), "Rec.model_type": ModelType.MOBILE})
        self.ocr = rapidocr.RapidOCR(params=p)
        # the Arabic pack writes Arabic kaf/yeh; Persian text (and its translation pack) uses keheh/farsi yeh
        self.letters = str.maketrans("كيى", "کیی") if src == "fa" else None

    def readtext(self, img):
        out = adapt(self.ocr(img))
        return [(box, text.translate(self.letters), conf) for box, text, conf in out] if self.letters else out


def adapt(out):
    """RapidOCR output -> EasyOCR's [(4 [x, y] points, text, confidence)], so _groups/_read_order and the rest stay as they are."""
    if out.boxes is None or out.txts is None:
        return []
    return [([[float(x), float(y)] for x, y in box], str(text), float(score)) for box, text, score in zip(out.boxes, out.txts, out.scores)]


def route(src, engine="auto"):
    """The engine to try first for a source language, and the one to fall back to (None: no fallback)."""
    if engine == "easyocr":
        return "easyocr", None
    if engine == "rapidocr":
        if src not in RAPID:
            raise CannotRead(src)
        return "rapidocr", None
    first = AUTO.get(src)
    if first is None:
        raise CannotRead(src)
    return first, ("easyocr" if first == "rapidocr" and src in EASY_LANGS else None)


def detector(root=None):
    """img -> [4 [x, y] points]: RapidOCR's detector alone (the wheel's PP-OCRv6 small, any script, nothing downloaded)."""
    engine = _Rapid("en", root).ocr

    def detect(img):
        out = engine(img, use_det=True, use_cls=False, use_rec=False)
        return [] if out.boxes is None else [[[float(x), float(y)] for x, y in box] for box in out.boxes]
    return detect


def reader(src, engine="auto", easy_min=0.3, root=None, ai=None):
    """A reader for src; engine "auto" picks by script, "easyocr" / "rapidocr" / "ai" is the user's choice and always wins.
    auto falls back to EasyOCR when RapidOCR or its pack cannot be had and EasyOCR is installed and reads the language.
    "ai" needs `ai`, the AI account {provider, model, url}; it never falls back to a local reader."""
    if engine == "ai":
        from .ai_engines import AiNeedsProvider, VisionReader
        if not ai:
            raise AiNeedsProvider()  # before the detector loads
        return VisionReader(src, ai, detector(root))
    first, fallback = route(src, "auto" if engine not in ENGINES else engine)
    if first == "easyocr":
        return _Easy(src, easy_min)
    try:
        return _Rapid(src, root)
    except (ImportError, MissingPart, OSError, ValueError) as e:
        if fallback is None:
            raise
        try:
            return _Easy(src, easy_min)
        except MissingPart:
            raise MissingPart("ocr") from e  # neither reader can be had: the part that brings one
