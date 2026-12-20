#!/usr/bin/env python3
"""Build the square source icon for `tauri icon` from the kahku app icon.

The brand kit ships a black rounded-square tile with the white folded-page
symbol. The 1024 px export is already square and full-bleed, so the platform
supplies its own mask and margin.
"""

from pathlib import Path

from PIL import Image

GUI = Path(__file__).resolve().parents[1]
MARK = GUI / "public" / "brand" / "kahku-app-icon-1024.png"
OUT = GUI / "src-tauri" / "icons" / "source.png"

CANVAS = 1024


def main() -> None:
    mark = Image.open(MARK).convert("RGBA")
    resized = mark.resize((CANVAS, CANVAS), Image.LANCZOS)
    OUT.parent.mkdir(parents=True, exist_ok=True)
    resized.save(OUT)
    print(f"wrote {OUT} ({resized.size[0]}x{resized.size[1]})")


if __name__ == "__main__":
    main()
