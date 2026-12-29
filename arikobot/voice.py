"""Live voice translation: a process that keeps the models loaded and answers one utterance per line.

stdin:  {"audio": <base64 16 kHz mono int16>, "src": "" | "en", "tgt": "vi", "model": "base", "refine": null | {...}}
        an empty "audio" only loads the models.
stdout: {"source": ..., "text": ..., "src": <language heard>}  or  {"error": ...}
"""
import base64, sys


class Voice:
    def __init__(self):
        self.models, self.translators = {}, {}

    def model(self, name):
        if name not in self.models:
            from .cli import add_gpu_libs
            add_gpu_libs()
            import ctranslate2
            from faster_whisper import WhisperModel
            gpu = ctranslate2.get_cuda_device_count() > 0
            try:
                self.models[name] = WhisperModel(name, device="cuda" if gpu else "cpu", compute_type="float16" if gpu else "int8")
            except Exception:
                if not gpu:
                    raise
                self.models[name] = WhisperModel(name, device="cpu", compute_type="int8")
        return self.models[name]

    def translator(self, src, tgt):
        if (src, tgt) not in self.translators:
            from .cli import make_translator
            self.translators[src, tgt] = make_translator(src, tgt)
        return self.translators[src, tgt]

    def handle(self, request):
        import numpy as np
        model, src, tgt = self.model(request["model"]), request["src"] or None, request["tgt"]
        if not request["audio"]:
            if src and src != tgt:
                self.translator(src, tgt)
            return {"source": "", "text": "", "src": src or ""}
        sound = np.frombuffer(base64.b64decode(request["audio"]), np.int16).astype(np.float32) / 32768
        # one short utterance at a time: no carry-over from the last one, which is where made-up repeats come from
        def hear(model):
            segments, info = model.transcribe(sound, language=src, vad_filter=True, beam_size=1, condition_on_previous_text=False)
            return " ".join(s.text.strip() for s in segments).strip(), info  # decoding happens in the loop

        try:
            heard, info = hear(model)
        except Exception as e:  # a bad request (unknown language code) is not a broken GPU: keep the GPU model
            if model.model.device != "cuda" or isinstance(e, ValueError):
                raise
            from faster_whisper import WhisperModel
            model = self.models[request["model"]] = WhisperModel(request["model"], device="cpu", compute_type="int8")
            heard, info = hear(model)
        language = src or info.language
        if not heard or language == tgt:
            return {"source": heard, "text": heard, "src": language}
        text = self.translator(language, tgt)(heard)
        refine_cfg = request.get("refine")  # the key arrives on stdin, never on a command line
        if refine_cfg:
            from .refine import refine
            text = refine([(heard, text)], language, tgt, refine_cfg, lambda *a: print(*a, file=sys.stderr))[0]
        return {"source": heard, "text": text, "src": language}


def main():
    from .parts import answer_lines
    answer_lines(Voice().handle)


if __name__ == "__main__":
    main()
