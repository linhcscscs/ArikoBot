"""Splits a staged app folder into modules and zips each into <=90 MB parts (GitHub rejects files over 100 MB),
plus release.json (version and a content hash per module) that the updater compares to know what changed.
A module whose hash is the same as in the release.json already in <out> keeps its parts: it is not packed again.
   make_payload.py <stage> <out> <version>
   app = server and our Python code, ui = web interface, runtime = Python and libraries,
   rust = Rust core (vtcore.dll + THIRD-PARTY-RUST.txt),
   desktop = own window (optional), gpu = NVIDIA libraries (optional), voice = voice changer (optional),
   capture = Windows Graphics Capture & screen recorder (optional), native = the Rust GPUI window (optional)"""
import hashlib, json, sys, zipfile
from pathlib import Path

PART = 90 * 1024 * 1024
MODULES = ("app", "ui", "runtime", "rust", "desktop", "gpu", "voice", "capture", "native")
OPTIONAL = ("desktop", "gpu", "voice", "capture", "native")  # every other module is one all installs need, including ones added later
SITE = "python-rt/Lib/site-packages/"


def module_of(rel):
    """rel: path inside the stage, with "/"; folders end with "/"."""
    if rel.startswith("wwwroot/"):
        return "ui"
    if rel in ("vtcore.dll", "THIRD-PARTY-RUST.txt"):
        return "rust"
    if rel == "voice.exe":
        return "voice"
    if rel == "capture.exe":
        return "capture"
    if rel == "ui-native.exe":
        return "native"
    if rel.startswith("desktop-app/"):
        return "desktop"
    if rel.startswith(SITE + "nvidia"):  # also nvidia_*.dist-info, or pip would think the libraries are there
        return "gpu"
    if rel.startswith(SITE + "arikobot"):
        return "app"
    return "runtime" if rel.startswith("python-rt/") else "app"


def build(stage, out, version, part=PART):
    stage, out = Path(stage), Path(out)
    out.mkdir(parents=True, exist_ok=True)
    before = out / "release.json"
    before = json.loads(before.read_text(encoding="utf-8"))["modules"] if before.exists() else {}
    files = {name: [] for name in MODULES}
    for p in sorted(stage.rglob("*")):
        rel = p.relative_to(stage).as_posix() + ("/" if p.is_dir() else "")
        files[module_of(rel)].append((rel, p))
    modules = {}
    for name, entries in files.items():
        if not any(p.is_file() for _, p in entries):
            continue
        digest, tmp = hashlib.sha256(), out / f"{name}.zip"
        for rel, p in entries:
            if p.is_file() and "__pycache__/" not in rel:  # written while building: not a change
                with p.open("rb") as f:
                    digest.update(f"{rel}\0{hashlib.file_digest(f, 'sha256').hexdigest()}\n".encode())
        old = before.get(name)
        if old and old["hash"] == digest.hexdigest() and all((out / f).exists() for f in old["files"]):
            modules[name] = old | {"optional": name in OPTIONAL}
            continue
        with zipfile.ZipFile(tmp, "w", zipfile.ZIP_DEFLATED, compresslevel=6) as z:
            for rel, p in entries:
                z.write(p, rel)
        parts = []
        with tmp.open("rb") as f:
            while chunk := f.read(part):
                parts.append(f"{name}.zip.{len(parts) + 1:03d}")
                (out / parts[-1]).write_bytes(chunk)
        modules[name] = {"hash": digest.hexdigest(), "size": tmp.stat().st_size, "files": parts, "optional": name in OPTIONAL}
        tmp.unlink()
    # parts that no module of this release names are left over from an earlier one
    named = {f for m in modules.values() for f in m["files"]}
    for old in [*out.glob("*.zip"), *out.glob("*.zip.*")]:
        if old.name not in named:
            old.unlink()
    (out / "release.json").write_text(json.dumps({"format": 1, "version": version, "modules": modules}, indent=1), encoding="utf-8")
    return modules


if __name__ == "__main__":
    for name, m in build(*sys.argv[1:4]).items():
        print(f"{name}: {len(m['files'])} parts, {m['size'] / 1e6:.0f} MB")
