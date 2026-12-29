"""Live screen translation: a process that keeps the models loaded and answers one frame per line.

stdin:  {"image": <base64 jpg/png>, "src": "en", "tgt": "vi", "refine": null | {"provider", "model", "url", "key"}}
stdout: {"regions": [{"bbox": [x0, y0, x1, y1], "source": ..., "text": ...}]}  or  {"error": ...}
"""
import base64, sys

from . import ocr
from .comic import CJK, _columns, _groups, _read_order
from .parts import answer_lines


class UnreadableImage(ValueError):
    code = "THE_IMAGE_CANNOT_BE_READ"

    def __init__(self):
        super().__init__("Ảnh không đọc được")


class Screen:
    def __init__(self):
        self.readers, self.translators, self.seen = {}, {}, {}

    def reader(self, src):
        if src not in self.readers:
            self.readers[src] = ocr.reader(src, easy_min=0.3)
        return self.readers[src]

    def translator(self, src, tgt):
        if (src, tgt) not in self.translators:
            from .cli import make_translator
            self.translators[src, tgt] = make_translator(src, tgt)
        return self.translators[src, tgt]

    def read(self, img, src):
        """[(bbox, text)] of the writing in a BGR image, lines that belong together joined."""
        reader = self.reader(src)
        raw = [(int(min(p[0] for p in pts)), int(min(p[1] for p in pts)), int(max(p[0] for p in pts)), int(max(p[1] for p in pts)), text, None)
               for pts, text, conf in reader.readtext(img) if conf > reader.min_conf and text.strip()]
        out = []
        for g in _groups(raw, 0.4):
            box = (min(b[0] for b in g), min(b[1] for b in g), max(b[2] for b in g), max(b[3] for b in g))
            out.append((box, ("" if src in CJK else " ").join(b[4] for b in _read_order(g, _columns(g, src))).strip()))
        return sorted(out, key=lambda r: (r[0][1], r[0][0]))

    def translate(self, texts, src, tgt, refine_cfg):
        """The screen mostly stays the same between frames: only new sentences are translated."""
        if len(self.seen) > 2000:  # before looking up: what this frame needs is then translated again
            self.seen.clear()
        provider = (refine_cfg or {}).get("provider")
        keys = [(src, tgt, provider, t) for t in texts]
        fresh = {}
        new = list(dict.fromkeys(t for k, t in zip(keys, texts) if k not in self.seen))
        if new:
            translate = self.translator(src, tgt)
            done = [translate(t) for t in new]
            failed = []
            if refine_cfg:
                from .refine import refine
                done = refine(list(zip(new, done)), src, tgt, refine_cfg, lambda *a: (failed.append(a), print(*a, file=sys.stderr)))
            fresh = {(src, tgt, provider, t): d for t, d in zip(new, done)}
            if not failed:  # rough text left by a failed AI call is shown once, and tried again
                self.seen.update(fresh)
        return [fresh.get(k) or self.seen.get(k, t) for k, t in zip(keys, texts)]

    def handle(self, request):
        if not request["image"]:  # warm-up: load what the first frame would have to wait for
            self.reader(request["src"])
            self.translator(request["src"], request["tgt"])
            return {"regions": []}
        import cv2, numpy as np
        img = cv2.imdecode(np.frombuffer(base64.b64decode(request["image"]), np.uint8), cv2.IMREAD_COLOR)
        if img is None:
            raise UnreadableImage()
        refine_cfg = request.get("refine")  # the key arrives on stdin, never on a command line
        found = self.read(img, request["src"])
        texts = self.translate([t for _, t in found], request["src"], request["tgt"], refine_cfg)
        return {"regions": [{"bbox": list(box), "source": source, "text": text} for (box, source), text in zip(found, texts)]}


def main():
    answer_lines(Screen().handle)


if __name__ == "__main__":
    main()
