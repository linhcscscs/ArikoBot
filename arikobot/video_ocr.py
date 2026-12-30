"""On-screen text in a video: read the boxes (OCR), translate them once each, erase or box the old text and draw the new."""
from __future__ import annotations

import functools
from collections.abc import Callable, Sequence
from pathlib import Path
from typing import Any

from .media import EVEN, av_open, encode, sound_args, ticker
from .untrusted import kind, opened


class VideoWriteFailed(RuntimeError):
    code = "OCR_VIDEO_WRITE_FAILED"

    def __init__(self) -> None:
        super().__init__("Không ghi được video khi dịch chữ trên hình: kiểm tra video nguồn và chỗ trống trên ổ đĩa")


def parse_region(text: str, w: int, h: int) -> tuple[int, int, int, int]:
    """"x,y,w,h" as fractions of the frame -> pixel box (x0, y0, x1, y1); "" = whole frame."""
    if not text:
        return 0, 0, w, h
    x, y, bw, bh = (max(0.0, min(float(v), 1.0)) for v in text.split(","))
    box = int(x * w), int(y * h), int(min(x + bw, 1) * w), int(min(y + bh, 1) * h)
    if box[2] - box[0] < 8 or box[3] - box[1] < 8:
        raise ValueError("vùng chữ quá nhỏ")
    return box


def ocr_replace(video: str | Path, translate: Callable[[str], str], tmp: Path, out: str | Path, src: str, font: str, step: float = 0.5,
                mode: str = "erase", region: str = "", progress: Callable[[str], object] | None = None, tgt: str = "vi", ocr_engine: str = "auto",
                ai: dict | None = None, reader: Any = None) -> None:
    """mode "erase": inpaint the old text away, then draw the translation; "box": paint a background-colored box over the old text and write the translation on it.
    ocr_engine "ai" reads with `ai`, the AI account: every re-detection (twice a second) sends its crops out, see ai_engines."""
    import cv2
    import numpy as np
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


def ai_ocr_translator(src: str, tgt: str, cfg, terms: Sequence[tuple[str, str]] = ()) -> Callable[[str], str]:
    """text -> its AI translation, asked once per text of the run: OCR noise ("Hello  world", " Hello world") counts as one."""
    from .ai_engines import translate_lines

    @functools.cache
    def one(text: str) -> str:
        return translate_lines([text], src, tgt, cfg, terms)[0]
    return lambda text: one(" ".join(text.split()))
