#!/usr/bin/env python3
"""Writes latest.json and changelog.json for a release, next to its packages. Every launcher reads them to find out
about newer versions.

  usage: make_feed.py <version> <folder with the packages>

The notes are the version's section in CHANGELOG.md.
"""

import datetime
import hashlib
import json
import re
import sys
from pathlib import Path

WEB = "https://github.com/KealXD/smth-idk"
PACKAGES = {
    "windows-installer": "Brthrhd-Reincarnated-Windows-Setup.exe",
    "windows-portable": "Brthrhd-Reincarnated-Windows-Portable.zip",
    "linux-flatpak": "Brthrhd-Reincarnated.flatpak",
    "linux-appimage": "Brthrhd-Reincarnated.AppImage",
}


def changelog(text: str) -> list[dict[str, str]]:
    parts = re.split(r"^## +v?(\d[^\s]*).*$", text, flags=re.MULTILINE)
    return [{"version": v, "body": body.strip()} for v, body in zip(parts[1::2], parts[2::2])]


def notes(body: str) -> list[str]:
    plain = (re.sub(r"[*`]", "", line[2:]).strip() for line in body.splitlines() if line.startswith("- "))
    return [line for line in plain if line]


def main() -> None:
    version, folder = sys.argv[1], Path(sys.argv[2])
    entries = changelog((Path(__file__).resolve().parents[1] / "CHANGELOG.md").read_text(encoding="utf-8"))
    body = next((e["body"] for e in entries if e["version"] == version), "")
    if not notes(body):
        sys.exit(f"CHANGELOG.md says nothing about {version}")
    downloads = {}
    for key, name in PACKAGES.items():
        file = folder / name
        if not file.is_file():
            sys.exit(f"{name} is missing")
        downloads[key] = {
            "url": f"{WEB}/releases/download/v{version}/{name}",
            "sha256": hashlib.sha256(file.read_bytes()).hexdigest(),
        }
    feed = {
        "version": version,
        "date": datetime.datetime.now(datetime.UTC).date().isoformat(),
        "notes": notes(body),
        "page": f"{WEB}/releases/tag/v{version}",
        "downloads": downloads,
    }
    (folder / "latest.json").write_text(json.dumps(feed, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
    (folder / "changelog.json").write_text(json.dumps(entries, ensure_ascii=False) + "\n", encoding="utf-8")
    (folder / "notes.md").write_text(body + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
