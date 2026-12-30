"""Local video translator: ASR (faster-whisper) -> MT (Argos packs on CTranslate2, offline) -> SRT / TTS dub / OCR text overlay."""
from __future__ import annotations

import argparse
import json
import os
import sys
import unicodedata
from pathlib import Path

try:  # use the OS certificate store (corporate proxies / antivirus HTTPS inspection) for requests/urllib3 downloads; verification stays ON
    import truststore
    truststore.inject_into_ssl()
except ImportError:
    pass

from .dub import CPS as CPS, change_voice as change_voice, demucs_split as demucs_split, dub_audio, fit_lines, separate_background
from .media import (
    EVEN,
    FFMPEG,
    LOGO_AT,
    MP4_HOLDS as MP4_HOLDS,
    VERTICAL as VERTICAL,
    NoSound,
    av_open,
    duration,
    encode as encode,
    has_picture,
    has_sound,
    logo_graph as logo_graph,
    mp4_holds as mp4_holds,
    parse_clip,
    peaks,
    run,
    sound_args as sound_args,
    ticker,
    video_codec as video_codec,
    video_size,
    work_dir,
)
from .options import LocalizeOptions
from .parts import MissingPart, need as need
from .refine import DEFAULTS as PROVIDERS
from .sub_ass import EFFECTS as SUB_EFFECTS, SubStyle
from .subtitles import (
    apply_glossary,
    ass_text as ass_text,
    burn_text as burn_text,
    cue_text as cue_text,
    export_video,
    load_segments,
    parse_glossary,
    srt_segs as srt_segs,
    strip_accents,
    ts as ts,
    vtt_text as vtt_text,
    write_srt,
    write_subs,
)
from .untrusted import NotMedia as NotMedia, kind as kind, opened
from .video_ocr import VideoWriteFailed as VideoWriteFailed, ai_ocr_translator, ocr_replace, parse_region as parse_region

# said with a finished job ("note: " + this, JobRunner.Exec): music, a tone or silence is not a failure, and an empty result needs its reason
NOTHING_SPOKEN = "Không nhận ra lời nói nào trong file (nhạc, tiếng động hoặc im lặng): không có dòng phụ đề nào"
# said when the VAD-free retry of whisper() filled in a song: Silero drops singing, the second pass knows no lyrics are speech-only
SONG_RESCUED = "Bài này là hát/nhạc lớn: lần 1 bộ lọc giọng nói bỏ trống, đã nhận dạng lại cả audio không dùng bộ lọc"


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
    import argostranslate.package as pkg
    import argostranslate.translate as tr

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


def localize(video, outdir="out", tgt="vi", src=None, model="small", sub=True, dub=False, ocr=False,
             voice=None, font="C:/Windows/Fonts/arial.ttf", keep_bg=True, progress=print, tts="sapi", voice_ref=None, expressive=True, ocr_mode="erase", accents=True, refine_cfg=None,
             sub_formats=("srt",), bilingual=False, denoise=False, song=False, agents=(), speakers=1, speaker_voices="", sub_bg="", sub_bg_opacity=0.6, review=False, segments=None, sub_size=0, sub_color="", sub_top=False, glossary="", fit=False, clip="", ocr_region="", vertical="", logo=None, logo_pos="tr", logo_opacity=1.0, voice_fx=None, ocr_engine="auto",
             translate_engine="local", asr_engine="local", asr_model="",
             sub_font="", sub_align=0, sub_margin_v=None, sub_bold=False, sub_italic=False, sub_outline=None, sub_outline_color="",
             sub_shadow=None, sub_spacing=0.0, sub_effect="", sub_highlight_color="", sub_fonts_dir=""):
    """Run the pipeline; returns {'video': path, 'srt': path} (srt only when sub, dub and ocr are all off).
    translate_engine "ai" / asr_engine "api" / ocr_engine "ai" / tts "api" use the AI account refine_cfg instead of the local
    models (ai_engines); none falls back to local. With translate_engine "ai" the refine polish is skipped: it would repeat it.

    Kept with its historic loose signature for old callers; the options are grouped into LocalizeOptions for the run."""
    opts = LocalizeOptions(tgt=tgt, src=src, model=model, sub=sub, dub=dub, ocr=ocr, voice=voice, font=font,
                           keep_bg=keep_bg, progress=progress, tts=tts, voice_ref=voice_ref, expressive=expressive,
                           ocr_mode=ocr_mode, accents=accents, refine_cfg=refine_cfg, sub_formats=sub_formats,
                           bilingual=bilingual, denoise=denoise, song=song, agents=agents, speakers=speakers,
                           speaker_voices=speaker_voices, sub_bg=sub_bg, sub_bg_opacity=sub_bg_opacity, review=review,
                           segments=segments, sub_size=sub_size, sub_color=sub_color, sub_top=sub_top, glossary=glossary,
                           fit=fit, clip=clip, ocr_region=ocr_region, vertical=vertical, logo=logo, logo_pos=logo_pos,
                           logo_opacity=logo_opacity, voice_fx=voice_fx, ocr_engine=ocr_engine,
                           translate_engine=translate_engine, asr_engine=asr_engine, asr_model=asr_model,
                           sub_font=sub_font, sub_align=sub_align, sub_margin_v=sub_margin_v, sub_bold=sub_bold,
                           sub_italic=sub_italic, sub_outline=sub_outline, sub_outline_color=sub_outline_color,
                           sub_shadow=sub_shadow, sub_spacing=sub_spacing, sub_effect=sub_effect,
                           sub_highlight_color=sub_highlight_color, sub_fonts_dir=sub_fonts_dir)
    return _localize(video, outdir, opts)


def _localize(video: str | Path, outdir: str | Path, opts: LocalizeOptions) -> dict[str, Path]:
    """The pipeline itself, reading one LocalizeOptions. Seams (transcribe, make_translator, dub_audio...) resolve through
    this module's globals so callers and tests can replace them on arikobot.cli."""
    ai_tr = opts.translate_engine == "ai"
    style = SubStyle(font=opts.sub_font, size=opts.sub_size, color=opts.sub_color, align=opts.sub_align, top=opts.sub_top, margin_v=opts.sub_margin_v,
                     bold=opts.sub_bold, italic=opts.sub_italic, outline=opts.sub_outline, outline_color=opts.sub_outline_color,
                     shadow=opts.sub_shadow, spacing=opts.sub_spacing, bg=opts.sub_bg, bg_opacity=opts.sub_bg_opacity,
                     effect=opts.sub_effect if opts.sub_effect in SUB_EFFECTS else "", highlight_color=opts.sub_highlight_color)
    fonts_dir = opts.sub_fonts_dir or ""
    src = opts.src
    # only the steps that will run: rendering an edited .segments.json neither recognises nor translates the subtitles again
    if (ai_tr and (not opts.segments or opts.ocr)) or (opts.asr_engine == "api" and not opts.segments) or (opts.ocr and opts.ocr_engine == "ai") or (opts.dub and opts.tts == "api"):
        from . import ai_engines
        if not opts.refine_cfg:
            raise ai_engines.AiNeedsProvider()
        if opts.asr_engine == "api" and not opts.segments:  # said before anything is cut or recognised
            ai_engines.audio_provider(opts.refine_cfg)
            if not src:
                raise ai_engines.AiSttNeedsSource()
            seconds = duration(video)
            if opts.clip:
                start, end = parse_clip(opts.clip)
                seconds = min(end, seconds) - start
            if seconds > ai_engines.MAX_SECONDS:
                raise ai_engines.AiAudioTooLong()
        if opts.dub and opts.tts == "api":  # the voice name, the provider and the language are checked now, not after transcribing (no request)
            ai_engines.Speech(opts.voice, opts.refine_cfg, lang=opts.tgt)
    reading = None  # the on-screen text reader: built as soon as the source language is known, so a missing part is said early
    if opts.ocr and not opts.review and src:
        from . import ocr as ocr_mod
        reading = ocr_mod.reader(src, opts.ocr_engine, easy_min=0.4, ai=opts.refine_cfg)
    video, outdir = Path(video).resolve(), Path(outdir)
    outdir.mkdir(parents=True, exist_ok=True)
    stem = video.stem
    with work_dir() as t:
        tmp, cur = Path(t), video
        offset = 0.0
        if opts.clip:  # work on a part of the video only; re-encoded so the cut is exact
            offset, end = parse_clip(opts.clip)
            if offset >= duration(video):
                raise ValueError("điểm bắt đầu nằm sau khi video kết thúc")
            opts.progress("Cắt đoạn video")
            stem += ".trich"
            cur = tmp / f"{stem}.mp4"
            run(FFMPEG, "-y", "-ss", offset, *opened(video), "-t", end - offset,
                *(["-vf", EVEN, "-c:v", "libx264", "-preset", "veryfast", "-crf", "18"] if has_picture(video) else ["-vn"]), "-c:a", "aac", cur)
            video = cur
        if opts.segments:  # second half of "review first": the text was already recognised, translated and edited
            src, orig, segs = load_segments(opts.segments)
            translate = make_translator(src, opts.tgt) if opts.ocr and not ai_tr else None
        else:
            opts.progress("Nhận dạng giọng nói bằng AI" if opts.asr_engine == "api" else "Nhận dạng giọng nói")
            try:
                segs, src = transcribe(video, tmp, opts.model, src, opts.denoise, opts.progress, opts.refine_cfg if opts.asr_engine == "api" else None, opts.asr_model, song=opts.song)
            except NoSound:
                if not (opts.ocr and src) or opts.sub or opts.dub or opts.review:  # a review of no lines could not be rendered
                    raise
                segs = []  # a screen recording: no speech, only the text on the picture
            else:
                if not segs:
                    opts.progress("note: " + NOTHING_SPOKEN)
            translate = None
            if not ai_tr:
                opts.progress("Chuẩn bị bản dịch")
                translate = make_translator(src, opts.tgt)
        if opts.ocr and not opts.review and reading is None:
            from . import ocr as ocr_mod
            reading = ocr_mod.reader(src, opts.ocr_engine, easy_min=0.4, ai=opts.refine_cfg)
        if ai_tr:
            from .ai_engines import translate_lines
            terms = parse_glossary(opts.glossary)
            if opts.ocr:  # on-screen text, one text per request
                translate = ai_ocr_translator(src, opts.tgt, opts.refine_cfg, terms)
        if opts.ocr and not opts.review:
            opts.progress("Dịch chữ trên video")
            nxt = tmp / "ocr.mp4"
            ocr_tr = translate if opts.accents else (lambda x: strip_accents(translate(x)))
            ocr_replace(cur, ocr_tr, tmp, nxt, src, opts.font, mode=opts.ocr_mode, region=opts.ocr_region, progress=opts.progress, tgt=opts.tgt, ocr_engine=opts.ocr_engine, ai=opts.refine_cfg, reader=reading)
            cur = nxt
        if not opts.segments:
            if ai_tr:  # whole subtitle in numbered batches with context; the glossary goes into the prompt and is applied below too
                opts.progress("Dịch bằng AI")
                rough = translate_lines([x for _, _, x in segs], src, opts.tgt, opts.refine_cfg, terms)
            else:
                rough, tick = [], ticker(opts.progress)
                for n, (_, _, x) in enumerate(segs, 1):
                    rough.append(translate(x))
                    tick(n, len(segs))
            if opts.refine_cfg and not ai_tr:  # polish the rough MT with an external LLM, using source lines + neighbors as context
                from .refine import refine
                opts.progress("Cải thiện câu chữ bằng AI")
                rough = refine([(x, r) for (_, _, x), r in zip(segs, rough)], src, opts.tgt, opts.refine_cfg, opts.progress)
            if opts.agents and opts.refine_cfg:  # workflow agent steps: each one's output is the next one's input
                from .refine import agent_pass
                for n, ag in enumerate(opts.agents, 1):
                    opts.progress(f"Agent AI {n}/{len(opts.agents)}")
                    rough = agent_pass(rough, ag, opts.refine_cfg, opts.progress)
            if terms := parse_glossary(opts.glossary):
                rough = [apply_glossary(r, terms) for r in rough]
            orig, segs = segs, [(s, e, r) for (s, e, _), r in zip(segs, rough)]  # accented text: what the dub voice reads
            if opts.fit and opts.dub and opts.refine_cfg:
                opts.progress("Rút gọn câu quá dài")
                segs = fit_lines(segs, opts.refine_cfg, opts.progress)
        if opts.review:  # stop here: the caller edits the lines, then runs again with segments=
            out = outdir / f"{stem}.{opts.tgt}.segments.json"
            out.write_text(json.dumps({"src": src, "tgt": opts.tgt, "offset": offset, "peaks": peaks(video), "segments": [{"start": s, "end": e, "source": o, "text": x}
                           for (s, e, x), (_, _, o) in zip(segs, orig)]}, ensure_ascii=False, indent=1), encoding="utf-8")
            return {"segments": out}
        srt = outdir / f"{stem}.{opts.tgt}.srt"  # always written: the plain-text twin of the burn-in
        burn_rows = segs if opts.accents else [(s, e, strip_accents(x)) for s, e, x in segs]
        write_srt(burn_rows, srt)
        soft = [f for f in opts.sub_formats if f != "srt" or opts.bilingual]
        extra = write_subs(segs, orig, outdir, stem, opts.tgt, soft, opts.bilingual, opts.accents, style=style,
                           frames=video_size(cur, opts.vertical) if "ass" in soft else None)
        if not (opts.sub or opts.dub or opts.ocr or opts.vertical or opts.logo):  # text-only: translated subtitle file, no video re-encode
            return {"srt": srt, **extra}
        if opts.dub:
            bg = None
            if opts.keep_bg:
                opts.progress("Tách giọng gốc khỏi nhạc nền")
                try:
                    bg = separate_background(video, tmp)
                except MissingPart as e:  # unattended jobs (watch folder, workflow) skip the up-front check: dub without the music
                    opts.progress(str(e))
            opts.progress("Lồng tiếng")
            nxt = tmp / "dub.mp4"
            from .tts import make_engine
            if opts.speakers > 1:  # read by role: tell speakers apart, one voice each
                from .script import parse_roles
                from .speakers import assign_speakers
                opts.progress("Phân biệt người nói")
                wav16 = tmp / "speakers.wav"
                run(FFMPEG, "-y", *opened(video), "-vn", "-ac", "1", "-ar", "16000", wav16)
                labels = assign_speakers(wav16, orig, opts.speakers, opts.progress)
                voices, cache = parse_roles(opts.speaker_voices), {}

                def engine_for(n):
                    spec = voices.get(str(n), (opts.tts, opts.voice))
                    if spec not in cache:
                        cache[spec] = make_engine(*spec, opts.voice_ref if spec == (opts.tts, opts.voice) else None, opts.tgt, opts.expressive, ai=opts.refine_cfg)
                    return cache[spec]
                dub_audio(cur, segs, tmp, nxt, None, bg, labels, engine_for, opts.progress, opts.voice_fx)
            else:
                dub_audio(cur, segs, tmp, nxt, make_engine(opts.tts, opts.voice, opts.voice_ref, opts.tgt, opts.expressive, ai=opts.refine_cfg), bg, progress=opts.progress, voice_fx=opts.voice_fx)
            cur = nxt
        final = outdir / f"{stem}.{opts.tgt}.mp4"
        opts.progress("Xuất video")
        export_video(cur, final, tmp, srt if opts.sub else None, opts.vertical, opts.sub_bg, opts.sub_bg_opacity, opts.sub_size, opts.sub_color, opts.sub_top,
                     opts.logo, opts.logo_pos, opts.logo_opacity, style=style if opts.sub else None, segs=burn_rows if opts.sub else None,
                     fonts_dir=fonts_dir or None, tgt=opts.tgt)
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