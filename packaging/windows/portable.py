#!/usr/bin/env python3
"""Packs the portable copy for Windows.

  usage: portable.py <brthrhd-reincarnated.exe> <folder with the Visual C++ files> <output.zip>
"""

import sys
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
# the launcher looks for this file, and keeps its data in "data" beside itself when it is there
MARK = """This file makes Brthrhd --Reincarnated-- portable: it keeps everything (instances, accounts, settings) in the "data"
folder next to it. Without this file it uses your Windows user folder.
"""


def main() -> None:
    program, runtime, out = map(Path, sys.argv[1:4])
    files = {
        "brthrhd-reincarnated.exe": program,
        "LICENSE.txt": ROOT / "LICENSE",
        "ATTRIBUTION.md": ROOT / "ATTRIBUTION.md",
    }
    files |= {dll.name: dll for dll in sorted(runtime.glob("*.dll"))}
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED, compresslevel=9) as z:
        # an update skips the first folder, whatever it is called
        for name, file in files.items():
            z.write(file, f"Brthrhd-Reincarnated/{name}")
        z.writestr("Brthrhd-Reincarnated/portable.txt", MARK)
    print(f"{out}: {out.stat().st_size >> 20} MB")


if __name__ == "__main__":
    main()
