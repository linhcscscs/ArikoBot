"""Writes the versions the app was built and tested with; the library check treats anything older as needing a download.
   make_lock.py [out]   (run with the .venv that is being shipped)"""
import re, sys
from importlib.metadata import version
from pathlib import Path

root = Path(__file__).resolve().parent.parent
lines = (root / "requirements.txt").read_text(encoding="utf-8").splitlines()
names = [re.split(r"[\[<>=!~; ]", s)[0] for line in lines if (s := line.split("#")[0].strip())]
out = Path(sys.argv[1]) if len(sys.argv) > 1 else root / "requirements.lock"
# the NVIDIA libraries are an optional module, not part of the check
out.write_text("".join(f"{n}=={version(n)}\n" for n in names if not n.startswith("nvidia-")), encoding="utf-8")
