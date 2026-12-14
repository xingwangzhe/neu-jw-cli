"""Launch the bundled NEU-JW native executable."""
import os
from pathlib import Path
import subprocess
import sys


def main():
    exe = Path(__file__).resolve().parent / "native" / (
        "neu-jw.exe" if os.name == "nt" else "neu-jw"
    )
    args = [str(exe), *sys.argv[1:]]
    if os.name != "nt":
        os.execv(str(exe), args)
    return subprocess.call(args)
