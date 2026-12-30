"""Translating the text in images. Kinds: comic (manga pages, speech bubbles), photo (signs, posters, packaging: the
text keeps its colour), document (scans and screenshots: paragraphs, left aligned). Steps: detect text -> OCR -> translate (+ optional LLM polish) -> clean the old text -> typeset.

Optional quality boosters (parts manga and lama, see parts.py): manga-ocr reads Japanese manga text far better than
a general OCR; LaMa inpainting removes text without smearing the art. Both fall back to the general reader (ocr.py) / OpenCV automatically.
"""
import json
import re
import shutil
import unicodedata
import zipfile
from pathlib import Path

from . import core, ocr as reading
from .ocr import EASY, ocr_codes  # noqa: F401  (EasyOCR's language list; kept here for older callers)
from .parts import need

IMG = {".png", ".jpg", ".jpeg", ".webp", ".bmp"}
CJK = ("ja", "zh", "ko")
CLOSING = "、。，．,.！？!?：；:;…」』）】》〉)]”’ー々"  # never the first character of a line
# how far apart two lines may be, in line heights, and still be translated as one piece
GAPS = {"comic": 0.7, "photo": 0.5, "document": 0.35}
# a .zip/.cbz is unpacked to disk: far above any real comic, low enough that one archive cannot fill the disk
MAX_PAGES, MAX_UNPACKED = 5000, 4 << 30


def text_colour(crop):
    """The colour of the writing in a BGR crop: what differs most from its border. "#rrggbb"."""
    import numpy as np
    border = np.concatenate([crop[0], crop[-1], crop[:, 0], crop[:, -1]])
    far = np.abs(crop.astype(int) - np.median(border, axis=0)).sum(axis=2)
    b, g, r = np.median(crop[far >= far.max() * 0.6], axis=0).astype(int)
    return f"#{r:02x}{g:02x}{b:02x}"


def _read_image(path):
    """Validate the picture header and size in rust/vtcore before decoding pixels into memory. By content, not by
    name (a PNG called .jpg is common), over the whole file (a camera's JPEG has its size far behind the metadata),
    and with room for large scans: these are the user's own files, visitors' uploads are held to less by the server."""
    import cv2
    import numpy as np
    p = Path(path)
    raw = p.read_bytes()
    if not core.image_format(raw, 200_000_000):
        raise ValueError(f"Không đọc được ảnh: {p.name}")
    img = cv2.imdecode(np.frombuffer(raw, np.uint8), cv2.IMREAD_COLOR)
    if img is None:
        raise ValueError(f"Không đọc được ảnh: {p.name}")
    return img


def _is_page(path):
    p = Path(path)
    return p.suffix.lower() in IMG and not p.name.startswith("._")  # "._001.jpg": what a Mac writes beside 001.jpg, not a picture


def collect(src, work):
    """A folder, an image, or a .zip/.cbz -> sorted list of page images."""
    src = Path(src)
    if src.is_file() and src.suffix.lower() in (".zip", ".cbz"):
        d = Path(work) / "pages"
        shutil.rmtree(d, ignore_errors=True)  # pages left by a run that failed would be read again beside the new ones
        d.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(src) as z:
            found = [m for m in z.namelist() if _is_page(m)]
            twice = len({Path(m).name.lower() for m in found}) < len(found)  # ch1/001.jpg beside ch2/001.jpg
            if len(found) > MAX_PAGES or sum(z.getinfo(m).file_size for m in found) > MAX_UNPACKED:
                raise ValueError("File giải nén ra quá lớn")
            for m in found:  # flatten and sanitize names in rust/vtcore: also blocks zip-slip
                name = core.safe_filename(m, keep_dirs=twice)
                while (d / name).exists():
                    name = "_" + name
                if z.getinfo(m).file_size > 1 << 30:  # read() holds a whole page in memory, and stops at this declared size
                    raise ValueError(f"Không đọc được ảnh: {name}")
                (d / name).write_bytes(z.read(m))
        src = d
    files = [src] if src.is_file() else sorted(p for p in src.iterdir() if _is_page(p))
    return sorted(files, key=lambda p: [int(t) if t.isdigit() else t for t in re.split(r"(\d+)", p.name)])


def _groups(boxes, gap=0.7):
    """Merge nearby OCR line boxes into speech-bubble-sized regions. boxes: [(x0,y0,x1,y1,text,poly)]."""
    n, parent = len(boxes), list(range(len(boxes)))

    def find(i):
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for i in range(n):
        for j in range(i + 1, n):
            a, b = boxes[i], boxes[j]
            h = max(min(a[2] - a[0], a[3] - a[1]), min(b[2] - b[0], b[3] - b[1]))  # thickness of a text line / column
            if a[0] - gap * h < b[2] and b[0] - gap * h < a[2] and a[1] - gap * h < b[3] and b[1] - gap * h < a[3]:
                parent[find(i)] = find(j)
    out = {}
    for i in range(n):
        out.setdefault(find(i), []).append(boxes[i])
    return list(out.values())


def _columns(g, src):
    """Whether these boxes are columns, read from the right: most of them are tall. The shape of the whole block says nothing."""
    tall = [b for b in g if b[3] - b[1] > 1.3 * (b[2] - b[0])]
    return src in ("ja", "zh") and len(tall) * 2 > len(g)


def _read_order(g, vertical):
    # vertical manga: columns right->left, top->bottom inside a column; horizontal: top->bottom, left->right
    across = 0 if vertical else 1  # the axis the lines follow each other on
    mid, thick = lambda b: (b[across] + b[across + 2]) / 2, lambda b: b[across + 2] - b[across]
    lines = []
    for b in sorted(g, key=mid, reverse=vertical):  # one line: middles less than half a line apart, whatever the text size
        if lines and abs(mid(b) - mid(lines[-1][0])) < max(thick(b), thick(lines[-1][0])) / 2:
            lines[-1].append(b)
        else:
            lines.append([b])
    return [b for line in lines for b in sorted(line, key=lambda b: b[1 - across])]


def _tokens(text, cjk):
    """(separator, piece): CJK breaks anywhere but inside a Latin word or number and before closing punctuation, Thai (no spaces) between character clusters, the rest at spaces."""
    out = []
    if cjk:
        latin = lambda ch: ch < "\u1100" and ch != " "  # below the first CJK block
        for c in " ".join(text.split()):  # a line break inside a piece cannot be measured
            if out and (c in CLOSING or latin(c) and latin(out[-1][1][0]) and (latin(out[-1][1][-1]) or out[-1][1][-1] == "’")):
                out[-1] = ("", out[-1][1] + c)
            else:
                out.append(("", c))
        return out
    for w in text.split():
        if not any("\u0e00" <= c <= "\u0e7f" for c in w):
            out.append((" ", w))
            continue
        # shortcut: a break is allowed before every cluster, not at dictionary words; a mark (Mn), ๆ or a following vowel (า ะ ำ ๅ) stays with its base and a leading vowel with the consonant after it
        thai = lambda ch: "\u0e00" <= ch <= "\u0e7f"
        for i, c in enumerate(w):
            if i and thai(c) and thai(w[i - 1]) and unicodedata.category(c) != "Mn" and c not in "ๆาะำๅ" and w[i - 1] not in "เแโใไ":
                out.append(("", c))
            elif i:
                out[-1] = (out[-1][0], out[-1][1] + c)
            else:
                out.append((" ", c))
    return out


def _fit(draw, text, box_w, box_h, font_path, cjk, engine=None, rtl=False):
    from PIL import ImageFont
    kw = {"direction": "rtl"} if rtl else {}
    def wrap(font):
        lines, cur = [], ""
        for sep, t in _tokens(text, cjk):
            trial = cur + sep + t if cur else t
            if draw.textlength(trial, font=font, **kw) <= box_w or not cur:
                cur = trial
            else:
                lines.append(cur)
                cur = t
        return lines + ([cur] if cur else [])
    for size in range(min(int(box_h), 48), 7, -1):
        font = ImageFont.truetype(font_path, size, layout_engine=engine)
        lines = wrap(font)
        lh = size * 1.15
        if len(lines) * lh <= box_h and all(draw.textlength(l, font=font, **kw) <= box_w + 1 for l in lines):
            return font, lines, lh
    font = ImageFont.truetype(font_path, 8, layout_engine=engine)
    return font, wrap(font), 9.2


def translate_comic(src, outdir, tgt="vi", src_lang="ja", translate=None, font="C:/Windows/Fonts/arial.ttf", ocr="auto",
                    clean="auto", refine_cfg=None, accents=True, progress=print, strip=None, kind="comic", translate_lines=None):
    """Translate every page; returns {'cbz': path, 'pages': [paths]}. translate_lines (all texts -> all translations, the AI
    engine) replaces `translate` and the polish, which would only repeat it. OCR engine "ai" reads with refine_cfg's account."""
    import cv2
    import numpy as np
    from PIL import Image, ImageDraw
    # the boxes (and the text, unless manga-ocr reads it) come from the reader picked for the source language (ocr.py);
    # first, so a missing part or pack is said before any page is unpacked
    reader = reading.reader(src_lang, ocr, easy_min=0.25, ai=refine_cfg)
    outdir = Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    work = outdir / "_work"
    try:  # the unpacked pages go also when a step fails (a network error of the AI translation)
        pages = collect(src, work)
        if not pages:
            raise ValueError("Không tìm thấy ảnh")

        mocr = None
        if kind == "comic" and ocr in ("auto", "manga-ocr") and src_lang == "ja":
            try:
                mocr = need("manga", "manga_ocr").MangaOcr()
            except Exception:  # "auto" keeps the general reader's text instead
                if ocr == "manga-ocr":
                    raise
        # pass 1: detect + OCR every page
        detected = []  # per page: ((height, width), [(bbox, text, polys, colour)]); the pixels are not kept, a volume is gigabytes
        for n, p in enumerate(pages, 1):
            progress(f"Nhận dạng chữ {n}/{len(pages)}")
            img = _read_image(p)
            raw = []
            for pts, text, conf in reader.readtext(img):
                if conf > reader.min_conf and text.strip():
                    a = np.array(pts, dtype=np.int32)
                    x, y, w, h = cv2.boundingRect(a)
                    raw.append((max(x, 0), max(y, 0), x + w, y + h, text, a))
            regions = []
            for g in _groups(raw, GAPS[kind]):
                x0, y0 = min(b[0] for b in g), min(b[1] for b in g)
                x1, y1 = max(b[2] for b in g), max(b[3] for b in g)
                if mocr:
                    crop = Image.fromarray(cv2.cvtColor(img[y0:y1, x0:x1], cv2.COLOR_BGR2RGB))
                    text = mocr(crop)
                else:
                    text = ("" if src_lang in CJK else " ").join(b[4] for b in _read_order(g, _columns(g, src_lang)))
                if text.strip():
                    regions.append(((x0, y0, x1, y1), text.strip(), [b[5] for b in g], text_colour(img[y0:y1, x0:x1]) if kind != "comic" else None))
            detected.append((img.shape[:2], regions))

        # pass 2: translate the whole chapter at once (context for the LLM polish), then polish
        flat = [r[1] for _, regs in detected for r in regs]
        progress("Dịch")
        rough = translate_lines(flat) if translate_lines else [translate(t) for t in flat]
        if refine_cfg and flat and not translate_lines:
            from .refine import refine
            progress("Cải thiện câu chữ bằng AI")
            rough = refine(list(zip(flat, rough)), src_lang, tgt, refine_cfg, progress)
        if not accents and strip:
            rough = [strip(t) for t in rough]
        it = iter(rough)
        # JSON of everything detected + translated: edit `text` / `bbox` / `erase`, add or delete regions, then re-render with apply_edits()
        data = {"version": 1, "kind": kind, "src": src_lang, "tgt": tgt, "pages": []}
        for ((height, width), regs), p in zip(detected, pages):
            rr = []
            for k, ((x0, y0, x1, y1), source, polys, colour) in enumerate(regs, 1):
                rough_text = next(it)  # empty translation -> leave that region's original text untouched
                rr.append({"id": k, "bbox": [int(x0), int(y0), int(x1), int(y1)], "source": source, "text": rough_text,
                           "erase": bool(str(rough_text).strip()), "polys": [a.tolist() for a in polys]})
                if kind != "comic":
                    rr[-1]["color"] = colour
            data["pages"].append({"file": p.name, "width": int(width), "height": int(height), "regions": rr})
        stem = Path(src).stem
        jpath = outdir / f"{stem}.{tgt}.json"
        jpath.write_text(json.dumps(data, ensure_ascii=False, indent=1), encoding="utf-8")
        res = render_pages(pages, data, outdir, stem, font, clean, progress)
        return {**res, "json": jpath}
    finally:
        shutil.rmtree(work, ignore_errors=True)


def apply_edits(src, edits_json, outdir, font="C:/Windows/Fonts/arial.ttf", clean="auto", accents=True, progress=print, strip=None):
    """Re-render the pages from an edited JSON (no OCR / translation): trang dịch -> xuất json -> sửa -> import lại."""
    outdir = Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    work = outdir / "_work"
    pages = collect(src, work)
    data = json.loads(Path(edits_json).read_text(encoding="utf-8"))
    if not accents and strip:
        for pg in data.get("pages", []):
            for r in pg.get("regions", []):
                r["text"] = strip(r.get("text", ""))
    res = render_pages(pages, data, outdir, Path(src).stem, font, clean, progress)
    shutil.rmtree(work, ignore_errors=True)
    return res


def render_pages(pages, data, outdir, stem, font, clean, progress):
    """Erase the old text of each region (erase != false) and typeset region['text'] inside region['bbox']."""
    import cv2
    import numpy as np
    from PIL import Image, ImageDraw
    tgt = data.get("tgt", "vi")
    if not re.fullmatch("[a-z]{2,3}", str(tgt)):  # from an edited JSON anyone may have prepared, and part of the output paths
        raise ValueError("Mã ngôn ngữ không hợp lệ")
    by_name = {pg["file"]: pg for pg in data.get("pages", [])}
    lama = None
    if clean in ("auto", "lama"):
        try:
            lama = need("lama", "simple_lama_inpainting").SimpleLama()
        except Exception:  # "auto" erases with OpenCV instead; a missing part is named, anything else (model download) fails as before
            if clean == "lama":
                raise
    outs, cjk_t = [], tgt in CJK
    engine, rtl = core.text_engine(tgt), core.is_rtl(tgt)
    for n, p in enumerate(pages, 1):
        progress(f"Xoá chữ và chèn bản dịch {n}/{len(pages)}")
        img = _read_image(p)
        regs = [r for r in by_name.get(p.name, {}).get("regions", []) if str(r.get("text", "")).strip() or r.get("erase", True)]
        mask = np.zeros(img.shape[:2], np.uint8)
        for r in regs:
            if not r.get("erase", True):
                continue
            if r.get("polys"):
                for a in r["polys"]:
                    cv2.fillPoly(mask, [np.array(a, dtype=np.int32)], 255)
            else:  # a region added by hand: erase its box
                x0, y0, x1, y1 = map(int, r["bbox"])  # typed by hand: may be decimals
                cv2.rectangle(mask, (x0, y0), (x1, y1), 255, -1)
        rgb = Image.fromarray(cv2.cvtColor(img, cv2.COLOR_BGR2RGB))
        if mask.any():
            mask = cv2.dilate(mask, np.ones((7, 7), np.uint8), iterations=1)
            if lama:
                rgb = Image.fromarray(np.array(lama(rgb, Image.fromarray(mask))))
            else:
                rgb = Image.fromarray(cv2.cvtColor(cv2.inpaint(img, mask, 4, cv2.INPAINT_TELEA), cv2.COLOR_BGR2RGB))
        d = ImageDraw.Draw(rgb)
        for r in regs:
            text = str(r.get("text", "")).strip()
            if not text:
                continue
            x0, y0, x1, y1 = map(int, r["bbox"])
            padx, pady = max(int((x1 - x0) * 0.06), 2), max(int((y1 - y0) * 0.06), 2)
            bw, bh = (x1 - x0) - 2 * padx, (y1 - y0) - 2 * pady
            f, lines, lh = _fit(d, text, max(bw, 10), max(bh, 10), font, cjk_t, engine, rtl)
            lum = np.asarray(rgb.crop((x0, y0, x1, y1)).convert("L")).mean()
            fill, stroke = ((20, 20, 20), (255, 255, 255)) if lum > 110 else ((245, 245, 245), (0, 0, 0))
            document = data.get("kind") == "document"
            colour = str(r.get("color", ""))
            if re.fullmatch("#[0-9a-fA-F]{6}", colour):  # the original writing's colour, outlined with its opposite
                fill = tuple(int(colour[i:i + 2], 16) for i in (1, 3, 5))
                stroke = (0, 0, 0) if sum(fill) > 382 else (255, 255, 255)
            y = y0 + pady + (bh - len(lines) * lh) / 2
            kw = {"direction": "rtl"} if rtl else {}
            for line in lines:
                if rtl and document:  # left aligned becomes right aligned
                    x, anchor = x0 + padx + bw, "ra"
                else:
                    x, anchor = x0 + padx + (0 if document else (bw - d.textlength(line, font=f, **kw)) / 2), "la"
                d.text((x, y), line, font=f, fill=fill, stroke_width=0 if document else 2, stroke_fill=stroke, anchor=anchor, **kw)
                y += lh
        dest = outdir / f"{p.stem}.{tgt}.png"
        if dest in outs:  # 001.jpg beside 001.png
            dest = outdir / f"{p.name}.{tgt}.png"
        rgb.save(dest)
        outs.append(dest)
    cbz = outdir / f"{stem}.{tgt}.cbz"
    with zipfile.ZipFile(cbz, "w", zipfile.ZIP_STORED) as z:
        for o in outs:
            z.write(o, o.name)
    return {"cbz": cbz, "pages": outs}
