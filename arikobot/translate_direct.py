"""Offline translation with Argos Translate language packs, read directly: CTranslate2 + SentencePiece, no argostranslate/stanza/torch.

Packs live where argostranslate keeps them, so packs downloaded by 1.x keep working: ARGOS_PACKAGES_DIR, else
$XDG_DATA_HOME/argos-translate/packages, else ~/.local/share/argos-translate/packages (BackupFiles.cs reads the same).
Decoding mirrors argostranslate 1.11 (beam 4, length_penalty 0.2, replace_unknowns, paragraphs split on "\\n");
only the sentence splitter differs (.scratch/2.0/t2/REPORT.md: same output on 78/80 test sentences).
"""
import json, os, re, shutil, tempfile, urllib.request, zipfile
from pathlib import Path

INDEX = os.environ.get("ARGOS_PACKAGE_INDEX", "https://raw.githubusercontent.com/argosopentech/argospm-index/main/").rstrip("/") + "/index.json"
TIMEOUT = 60  # seconds without a byte before a download gives up

# End of sentence, as stanza does it: 。 always; .!?！？… only before whitespace ("危ない！後ろに" stays one sentence:
# the old ja model drops a lone "危ない！"). Closing quotes/brackets stay with the sentence.
# shortcut: "Mr. Smith" / "e.g. x" split too (stanza would not); add an abbreviation list if English sources matter.
_END = re.compile(r'(?:。+|[.!?！？…]+(?=[」』）)\]"\'”’]*\s))[」』）)\]"\'”’]*\s*')


# Past ~200 pieces the models repeat a clause and drop the rest of the text (en-vi: 408 words in, 57 out).
MAX_PIECES = 150


class OldBpePackage(ValueError):
    """A pack tokenized with BPE (bpe.model + sacremoses) instead of SentencePiece: argostranslate only."""
    code = "TRANSLATION_PACKAGE_OLD_BPE"

    def __init__(self, name):
        super().__init__(f"Gói dịch {name} dùng kiểu tách từ BPE cũ, bản này chưa đọc được")


def packages_dir():
    data = os.environ.get("XDG_DATA_HOME") or str(Path.home() / ".local" / "share")
    return Path(os.environ.get("ARGOS_PACKAGES_DIR") or Path(data) / "argos-translate" / "packages")


def split_sentences(text):
    out, start = [], 0
    for m in _END.finditer(text):
        out.append(text[start:m.end()].strip())
        start = m.end()
    out.append(text[start:].strip())
    return [s for s in out if s] or [text]


def _short(pieces):
    """One tokenized sentence cut into runs the model can translate whole: after a comma if possible, else before a word."""
    out = []
    while len(pieces) > MAX_PIECES:
        half = range(MAX_PIECES, MAX_PIECES // 2, -1)
        cut = next((i for i in half if pieces[i - 1][-1:] in ",;:，、；："), None) or next((i for i in half if pieces[i].startswith("▁")), MAX_PIECES)
        out.append(pieces[:cut])
        pieces = pieces[cut:]
    return out + [pieces]


def _version(v):
    return tuple(int(x) if x.isdigit() else 0 for x in re.split(r"[._-]", str(v or "0")))


class Package:
    """One installed pack; the model loads on the first translation."""

    def __init__(self, path):
        self.path = Path(path)
        meta = json.loads((self.path / "metadata.json").read_text(encoding="utf-8"))
        if not isinstance(meta, dict):
            raise ValueError(f"file bị hỏng hoặc bị sửa: {self.path / 'metadata.json'}")
        self.from_code, self.to_code = meta["from_code"], meta["to_code"]
        self.type, self.version = meta.get("type", "translate"), _version(meta.get("package_version"))
        self.target_prefix = meta.get("target_prefix", "")
        self._sp = self._tr = None

    def check(self):
        if not (self.path / "sentencepiece.model").is_file():
            if (self.path / "bpe.model").is_file():
                raise OldBpePackage(self.path.name)
            raise ValueError(f"file bị hỏng hoặc bị sửa: {self.path / 'sentencepiece.model'}")
        return self

    def _load(self):
        if self._tr is None:
            import ctranslate2, sentencepiece
            self.check()
            self._sp = sentencepiece.SentencePieceProcessor(model_file=str(self.path / "sentencepiece.model"))
            self._tr = ctranslate2.Translator(str(self.path / "model"), device=os.environ.get("ARGOS_DEVICE_TYPE", "cpu"),
                                              inter_threads=1, intra_threads=0, compute_type="auto")

    def _paragraph(self, text):
        if not text.strip():
            return text  # an empty subtitle line stays empty (Argos ran the model on it)
        tokens = [run for s in split_sentences(text) for run in _short(self._sp.encode(s, out_type=str))]
        prefix = [[self.target_prefix]] * len(tokens) if self.target_prefix else None
        res = self._tr.translate_batch(tokens, target_prefix=prefix, replace_unknowns=True, max_batch_size=32,
                                       batch_type="tokens", beam_size=4, num_hypotheses=1, length_penalty=0.2)
        value = self._sp.decode_pieces([t for r in res for t in r.hypotheses[0]]).replace("▁", " ").replace("_", " ")
        if self.target_prefix and value.startswith(self.target_prefix):
            value = value[len(self.target_prefix):]
        return value[1:] if value.startswith(" ") else value

    def translate(self, text):
        self._load()
        text = text.encode("utf-8", "replace").decode("utf-8")  # a lone surrogate (badly decoded input) makes sentencepiece fail
        return "\n".join(self._paragraph(p) for p in text.split("\n"))


def installed(root=None):
    """(from, to) -> the newest installed translate pack of that pair."""
    found = {}
    root = Path(root or packages_dir())
    for d in root.iterdir() if root.is_dir() else []:
        if d.name.startswith(".") or not (d / "metadata.json").is_file():
            continue
        try:
            p = Package(d)
        except (OSError, ValueError, KeyError):
            continue  # a broken folder is not a pack
        if p.type == "translate" and ((p.from_code, p.to_code) not in found or p.version > found[(p.from_code, p.to_code)].version):
            found[(p.from_code, p.to_code)] = p
    return found


def route(packs, src, tgt):
    """The packs that take src to tgt: the direct pair, else through English; None when one is missing."""
    direct = packs.get((src, tgt))
    if direct and (direct.path / "sentencepiece.model").is_file():
        return [direct]
    a, b = packs.get((src, "en")), packs.get(("en", tgt))
    # an old BPE pack of the direct pair must not hide the way through English; alone, it stays and gives its own error
    return [a, b] if a and b and src != "en" != tgt else [direct] if direct else None


def available():
    """The public Argos index: a list of {from_code, to_code, package_version, links, code, ...}."""
    req = urllib.request.Request(INDEX, headers={"User-Agent": "VideoTranslator"})
    with urllib.request.urlopen(req, timeout=TIMEOUT) as r:
        return [m for m in json.loads(r.read().decode("utf-8")) if m.get("type", "translate") == "translate"]


def download(meta, folder):
    """The .argosmodel zip of one index entry, written into folder; a failed or short download leaves no file behind."""
    name = re.sub(r"[^A-Za-z0-9_.-]", "_", meta.get("code") or f"{meta['from_code']}_{meta['to_code']}")
    last = None
    for url in meta.get("links") or []:
        if not url.lower().startswith(("https://", "http://")):
            continue
        fd, part = tempfile.mkstemp(prefix=f".{name}-", suffix=".part", dir=folder)
        try:
            with os.fdopen(fd, "wb") as f, urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "VideoTranslator"}), timeout=TIMEOUT) as r:
                shutil.copyfileobj(r, f, 1 << 20)
                size = r.headers.get("Content-Length")
            if size and os.path.getsize(part) != int(size):
                raise OSError(f"file bị hỏng hoặc bị sửa: {url}")
            return Path(part)
        except Exception as e:
            Path(part).unlink(missing_ok=True)
            last = e
    raise last or ValueError(f"chưa có gói dịch offline cho {meta['from_code']} -> {meta['to_code']}")


def install(zip_path, root=None):
    """Unzips a .argosmodel into the packs folder after checking it; returns the installed pack."""
    root = Path(root or packages_dir())
    if not zipfile.is_zipfile(zip_path):
        raise ValueError(f"file bị hỏng hoặc bị sửa: {Path(zip_path).name}")
    tmp = Path(tempfile.mkdtemp(prefix=".install-", dir=root))
    try:
        with zipfile.ZipFile(zip_path) as z:
            base = tmp.resolve()
            for n in z.namelist():  # no absolute path, drive or ".." may land outside the folder
                if n.startswith(("/", "\\")) or ":" in n or not (base / n).resolve().is_relative_to(base):
                    raise ValueError(f"file bị hỏng hoặc bị sửa: {n}")
            z.extractall(tmp)
        tops = [d for d in tmp.iterdir() if d.is_dir() and (d / "metadata.json").is_file()]
        if len(tops) != 1 or not (tops[0] / "model").is_dir():
            raise ValueError(f"file bị hỏng hoặc bị sửa: {Path(zip_path).name}")
        pack = Package(tops[0]).check()
        dest = root / tops[0].name
        # two jobs (two processes) may fetch the same missing pack at once: a whole copy as new as this one is the other's, maybe
        # already loaded by it, and stays; only a damaged or older copy is replaced (argostranslate overwrote it too)
        if (have := _whole(dest)) and have.version >= pack.version:
            return have
        if dest.exists():
            shutil.rmtree(dest, ignore_errors=True)  # what cannot go makes the rename below fail
        try:
            tops[0].rename(dest)  # atomic: the other process sees no pack or a whole one
        except OSError:
            if have := _whole(dest):  # the other process renamed its copy in first
                return have
            raise
        return Package(dest)
    finally:
        shutil.rmtree(tmp, ignore_errors=True)


def _whole(path):
    """The pack in this folder when it is complete, else None."""
    try:
        return Package(path).check() if (path / "model").is_dir() else None
    except (OSError, ValueError, KeyError):
        return None


def make_translator(src, tgt, root=None):
    """text -> text for src -> tgt; downloads the missing packs (direct pair, else through English) first."""
    if src == tgt:
        return lambda text: text  # nothing to translate (argostranslate did the same); a round trip through English would reword it
    root = Path(root or packages_dir())
    packs = installed(root)
    old = None

    def usable(p):  # an old BPE pack (1.x) cannot be read without argostranslate: fetch the new pack or the way through English
        return p is not None and (p.path / "sentencepiece.model").is_file()
    if not (found := route(packs, src, tgt)) or not usable(found[0]):
        root.mkdir(parents=True, exist_ok=True)
        index = available()
        for a, b in ((src, tgt), (src, "en"), ("en", tgt)):  # pivot through English if no direct pair
            if (found := route(packs, src, tgt)) and usable(found[0]):
                break
            for meta in index:
                if meta.get("from_code") == a and meta.get("to_code") == b and not usable(packs.get((a, b))):
                    z = download(meta, root)
                    try:
                        p = install(z, root)
                    except OldBpePackage as e:
                        old = e  # the direct pair is an old pack: go on to the pair through English
                        continue
                    finally:
                        z.unlink(missing_ok=True)
                    packs[(p.from_code, p.to_code)] = p
        if not route(packs, src, tgt):
            raise old or ValueError(f"chưa có gói dịch offline cho {src} -> {tgt}")
    chain = [p.check() for p in route(packs, src, tgt)]

    def translate(text):
        for p in chain:
            text = p.translate(text)
        return text
    return translate
