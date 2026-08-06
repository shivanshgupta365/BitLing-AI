#!/usr/bin/env python3
"""Build the Bitling icon family without resynthesizing the central mark."""

from pathlib import Path

from PIL import Image


ROOT = Path(__file__).resolve().parents[1]
SOURCE = ROOT / "assets" / "bitling-ai-icon-source-512.png"
CANONICAL = ROOT / "src-tauri" / "icons" / "icon.png"
TILE_SIZE = 450
CANVAS_SIZE = 512


def resized(source: Image.Image, size: int) -> Image.Image:
    return source.resize((size, size), Image.Resampling.LANCZOS)


def main() -> None:
    source = Image.open(SOURCE).convert("RGBA")
    if source.size != (CANVAS_SIZE, CANVAS_SIZE):
        raise SystemExit("The preserved Bitling icon source must be exactly 512x512")

    canonical = source.copy()
    alpha = Image.new("L", canonical.size, 0)
    inset = (CANVAS_SIZE - TILE_SIZE) // 2
    alpha.paste(255, (inset, inset, inset + TILE_SIZE, inset + TILE_SIZE))
    canonical.putalpha(alpha)
    canonical.save(CANONICAL, optimize=True)

    public = ROOT / "public"
    for name, size in {
        "app-icon.png": 512,
        "apple-touch-icon.png": 180,
        "favicon.png": 64,
        "favicon-32.png": 32,
        "favicon-16.png": 16,
    }.items():
        resized(canonical, size).save(public / name, optimize=True)

    if canonical.getchannel("A").getbbox() != (inset, inset, inset + TILE_SIZE, inset + TILE_SIZE):
        raise SystemExit("Canonical icon alpha bounds are incorrect")
    source_pixels = source.load()
    canonical_pixels = canonical.load()
    for y in range(inset, inset + TILE_SIZE):
        for x in range(inset, inset + TILE_SIZE):
            if source_pixels[x, y] != canonical_pixels[x, y]:
                raise SystemExit(f"Central icon pixels changed at {x},{y}")

    print(f"Built 512x512 canonical icon with {TILE_SIZE}x{TILE_SIZE} opaque tile")


if __name__ == "__main__":
    main()
