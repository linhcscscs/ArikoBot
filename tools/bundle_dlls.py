"""Make a staged app folder carry its own DLLs: everything imported by its binaries that is not part of Windows itself.

    python tools/bundle_dlls.py <stage> [--check]
Visual C++ runtime files are copied next to python-rt/python.exe (app-local deployment). Anything else that is missing fails the build.
"""
import os, re, shutil, struct, sys
from pathlib import Path

SYSTEM32 = Path(os.environ.get("WINDIR", r"C:\Windows")) / "System32"
RUNTIME = re.compile(r"^(msvcp|vcruntime|vcomp|concrt|vccorlib|vcamp|mfc|mfcm)\d+.*\.dll$")  # redistributable, not part of Windows
DRIVER = {"nvcuda.dll", "nvml.dll"}  # installed with the graphics driver; only ever loaded when there is an NVIDIA card


def imports(path):
    """Names in the import table of a PE file (.exe / .dll / .pyd), lower case."""
    data = Path(path).read_bytes()
    try:
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[:2] != b"MZ" or data[pe:pe + 4] != b"PE\0\0":
            return []
        sections, opt_size = struct.unpack_from("<H", data, pe + 6)[0], struct.unpack_from("<H", data, pe + 20)[0]
        opt = pe + 24
        directories = opt + (112 if struct.unpack_from("<H", data, opt)[0] == 0x20B else 96)  # PE32+ / PE32
        table = struct.unpack_from("<I", data, directories + 8)[0]  # entry 1 = import table
        if not table:
            return []
        spans = [struct.unpack_from("<IIII", data, opt + opt_size + 40 * i + 8) for i in range(sections)]

        def offset(rva):
            for vsize, va, rsize, raw in spans:
                if va <= rva < va + max(vsize, rsize):
                    return raw + rva - va
            raise ValueError(rva)

        names, at = [], offset(table)
        while name := struct.unpack_from("<I", data, at + 12)[0]:
            start = offset(name)
            names.append(data[start:data.index(b"\0", start)].decode("ascii", "replace").lower())
            at += 20
        return names
    except (struct.error, ValueError):
        return []  # not a binary we can read (a resource-only or damaged file)


def outside(stage):
    """{dll name: a file that needs it} for every import the folder does not carry itself and Windows does not provide."""
    binaries = [p for p in Path(stage).rglob("*") if p.suffix.lower() in (".dll", ".pyd", ".exe")]
    carried = {p.name.lower() for p in binaries}
    need = {}
    for p in binaries:
        for name in imports(p):
            if name in carried or name.startswith(("api-ms-", "ext-ms-")) or name in DRIVER:
                continue
            if RUNTIME.match(name) or not (SYSTEM32 / name).exists():
                need.setdefault(name, p.relative_to(stage))
    return need


def main(stage, check=False):
    need = outside(stage)
    for name in [n for n in need if not check and RUNTIME.match(n) and (SYSTEM32 / n).exists()]:
        shutil.copy2(SYSTEM32 / name, Path(stage) / "python-rt" / name)
        print(f"bundled {name} (needed by {need.pop(name)})")
    for name, user in sorted(need.items()):
        print(f"MISSING {name} (needed by {user})")
    return 1 if need else 0


if __name__ == "__main__":
    sys.exit(main(sys.argv[1], "--check" in sys.argv))
