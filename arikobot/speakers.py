"""Who is speaking: cluster transcript segments by voice. Uses a local speaker-embedding model; falls back to pitch + spectral shape.

Overlapping speech and loud music still confuse it.
"""
import hashlib, urllib.request, wave
from pathlib import Path
import numpy as np

from . import core

SR, N, HOP = 16000, 512, 256


def _mel_bank(n=26):
    mel = lambda f: 2595 * np.log10(1 + f / 700)
    pts = 700 * (10 ** (np.linspace(mel(80), mel(7600), n + 2) / 2595) - 1)
    f = np.fft.rfftfreq(N, 1 / SR)
    return np.array([np.clip(np.minimum((f - a) / (b - a), (c - f) / (c - b)), 0, None) for a, b, c in zip(pts, pts[1:], pts[2:])])


BANK = _mel_bank()
DCT = np.cos(np.pi / len(BANK) * np.outer(np.arange(1, 13), np.arange(len(BANK)) + 0.5))  # MFCC 1..12 (c0 = loudness, dropped)


def features(y):
    """One clip (float mono 16 kHz) -> [log-pitch, 12 mean MFCCs]."""
    if len(y) < N:
        y = np.pad(y, (0, N - len(y)))
    fr = np.lib.stride_tricks.sliding_window_view(y, N)[::HOP]
    en = (fr ** 2).mean(1)
    fr = fr[en >= max(np.percentile(en, 60) * 0.5, 1e-7)] if (en > 1e-7).any() else fr
    spec = np.abs(np.fft.rfft(fr * np.hanning(N))) ** 2
    mfcc = (np.log(spec @ BANK.T + 1e-9) @ DCT.T).mean(0)
    ac = np.fft.irfft(np.abs(np.fft.rfft(fr, 2 * N)) ** 2)[:, :N]  # autocorrelation per frame
    lo, hi = SR // 400, SR // 60
    lag = ac[:, lo:hi].argmax(1) + lo
    voiced = ac[np.arange(len(fr)), lag] > 0.3 * ac[:, 0]
    f0 = np.median(SR / lag[voiced]) if voiced.any() else 150.0
    return np.concatenate([[np.log(f0)], mfcc])


def cluster(X, k, iters=50):
    """k-means with farthest-point start (deterministic). Labels are renumbered 1.. in order of first appearance."""
    X = np.asarray(X, float)
    k = min(k, len(X))
    Z = (X - X.mean(0)) / (X.std(0) + 1e-9)
    Z[:, 0] *= 3  # pitch separates voices better than any single MFCC
    centers = [Z[0]]
    while len(centers) < k:
        centers.append(Z[np.argmax(np.min([((Z - c) ** 2).sum(1) for c in centers], axis=0))])
    C = np.array(centers)
    for _ in range(iters):
        lab = ((Z[:, None] - C[None]) ** 2).sum(2).argmin(1)
        C2 = np.array([Z[lab == i].mean(0) if (lab == i).any() else C[i] for i in range(k)])
        if np.allclose(C, C2):
            break
        C = C2
    order = list(dict.fromkeys(lab.tolist()))
    return [order.index(x) + 1 for x in lab]


# ---------- neural speaker embeddings (WeSpeaker ResNet34, CC-BY-4.0), run locally with onnxruntime ----------
MODEL = Path("models/speaker/voxceleb_resnet34_LM.onnx")
URL = "https://huggingface.co/Wespeaker/wespeaker-voxceleb-resnet34-LM/resolve/f0c48c298fd835726c27956a5d617bad7115627e/voxceleb_resnet34_LM.onnx"
SHA256 = "7bb2f06e9df17cdf1ef14ee8a15ab08ed28e8d0ef5054ee135741560df2ec068"


def fetch_model():
    """Download once (pinned revision, checksum verified)."""
    if MODEL.exists():
        return MODEL
    MODEL.parent.mkdir(parents=True, exist_ok=True)
    with urllib.request.urlopen(URL, timeout=60) as r:
        data = r.read()
    if hashlib.sha256(data).hexdigest() != SHA256:
        raise ValueError("speaker model: wrong checksum")
    part = MODEL.with_suffix(".part")
    part.write_bytes(data)
    part.replace(MODEL)
    return MODEL


def fbank(y):
    """Kaldi-style 80-bin log mel filterbank (25 ms / 10 ms, hamming) with per-utterance mean removal, as the model was trained."""
    y = y * 32768
    if len(y) < 8000:  # under half a second: repeat, the network needs some context
        y = np.tile(y, 8000 // max(len(y), 1) + 1)[:8000]
    fr = np.lib.stride_tricks.sliding_window_view(y, 400)[::160].copy()
    fr -= fr.mean(1, keepdims=True)
    fr = np.concatenate([fr[:, :1] * 0.03, fr[:, 1:] - 0.97 * fr[:, :-1]], axis=1)  # pre-emphasis
    power = np.abs(np.fft.rfft(fr * np.hamming(400), 512)) ** 2
    mel = lambda f: 1127 * np.log1p(f / 700)
    pts = np.linspace(mel(20), mel(8000), 82)
    m = mel(np.fft.rfftfreq(512, 1 / SR))
    bank = np.array([np.clip(np.minimum((m - a) / (b - a), (c - m) / (c - b)), 0, None) for a, b, c in zip(pts, pts[1:], pts[2:])])
    feats = np.log(np.maximum(power @ bank.T, 1.19e-7))
    return (feats - feats.mean(0)).astype(np.float32)


def embed(clips):
    import onnxruntime as ort
    sess = ort.InferenceSession(str(fetch_model()), providers=["CPUExecutionProvider"])
    name = sess.get_inputs()[0].name
    return np.array([sess.run(None, {name: fbank(c)[None]})[0][0] for c in clips])


def cluster_embeddings(E, k):
    """Average-linkage on cosine similarity down to k groups, numbered in order of first appearance (rust/vtcore)."""
    return core.cluster(E, k)


def assign_speakers(wav16k, segs, k, progress=print):
    """segs [(start, end, text)] of a 16 kHz mono wav -> speaker number (1..k) per segment."""
    if not segs:  # no speech: nothing to tell apart (and nothing to cluster)
        return []
    with wave.open(str(wav16k)) as w:
        def clip(a, b):  # only the lines are read: a film's whole sound is gigabytes in memory
            a, b = min(int(a * SR), w.getnframes()), min(int(b * SR), w.getnframes())
            w.setpos(a)
            return np.frombuffer(w.readframes(max(b - a, 0)), np.int16).astype(np.float32) / 32768  # float64 would double it
        clips = [clip(a, b) for a, b, _ in segs]
    heard = [c for c in clips if len(c)]
    if not heard:
        return [1] * len(clips)
    labels, out = iter(_label(heard, k, progress)), []
    for c in clips:  # a line past the end of the sound has no voice to compare: it goes to the speaker before it
        out.append(next(labels) if len(c) else out[-1] if out else 1)
    return out


def _label(clips, k, progress):
    # shortcut: clustering is O(n^3), seconds at this size; longer videos fall back to the light method
    if len(clips) <= 3000:
        try:
            return cluster_embeddings(embed(clips), k)
        except Exception as e:  # a cut download (HTTPException) and a damaged model (onnxruntime's own errors) are none of the usual kinds
            progress(f"Không dùng được model nhận dạng giọng ({type(e).__name__}); dùng cách so âm đơn giản")
    return cluster([features(c) for c in clips], k)


if __name__ == "__main__":  # self-check: two synthetic voices (different pitch and timbre), alternating
    rng = np.random.default_rng(0)

    def tone(f0, harmonics):
        t = np.arange(SR) / SR
        return sum(a * np.sin(2 * np.pi * f0 * h * t) for h, a in enumerate(harmonics, 1)) * 0.2 + rng.normal(0, 0.003, SR)

    X = [features(tone(*v)) for v in [(110, [1, .8, .6, .5]), (230, [1, .3, .1, .05])] * 4]
    assert cluster(X, 2) == [1, 2] * 4, cluster(X, 2)
    assert cluster(X[:1], 3) == [1]
    print("ok")
