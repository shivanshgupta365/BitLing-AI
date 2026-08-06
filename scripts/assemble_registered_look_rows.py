#!/usr/bin/env python3
"""Assemble independently registered v2 look rows onto a standard atlas."""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image


ATLAS_WIDTH = 1536
STANDARD_HEIGHT = 1872
ROW_HEIGHT = 208
EXTENDED_HEIGHT = 2288


def load_rgba(path: str) -> Image.Image:
    with Image.open(Path(path).expanduser().resolve()) as opened:
        return opened.convert("RGBA")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--base-atlas", required=True)
    parser.add_argument("--row-9", required=True)
    parser.add_argument("--row-10", required=True)
    parser.add_argument("--neutral-cell", required=True)
    parser.add_argument("--output", required=True)
    args = parser.parse_args()

    base = load_rgba(args.base_atlas)
    row_9 = load_rgba(args.row_9)
    row_10 = load_rgba(args.row_10)
    neutral = load_rgba(args.neutral_cell)
    if base.width != ATLAS_WIDTH or base.height not in {STANDARD_HEIGHT, EXTENDED_HEIGHT}:
        raise SystemExit("base atlas must be 1536x1872 or 1536x2288")
    if row_9.size != (ATLAS_WIDTH, ROW_HEIGHT) or row_10.size != (ATLAS_WIDTH, ROW_HEIGHT):
        raise SystemExit("registered look rows must each be 1536x208")
    if neutral.size != (192, 208):
        raise SystemExit("neutral cell must be 192x208")

    atlas = Image.new("RGBA", (ATLAS_WIDTH, EXTENDED_HEIGHT), (0, 0, 0, 0))
    atlas.alpha_composite(base.crop((0, 0, ATLAS_WIDTH, STANDARD_HEIGHT)), (0, 0))
    atlas.alpha_composite(neutral, (6 * 192, 0))
    atlas.alpha_composite(row_9, (0, STANDARD_HEIGHT))
    atlas.alpha_composite(row_10, (0, STANDARD_HEIGHT + ROW_HEIGHT))

    pixels = bytearray(atlas.tobytes())
    for index in range(0, len(pixels), 4):
        if pixels[index + 3] == 0:
            pixels[index:index + 3] = b"\x00\x00\x00"
    atlas = Image.frombytes("RGBA", atlas.size, bytes(pixels))

    output = Path(args.output).expanduser().resolve()
    output.parent.mkdir(parents=True, exist_ok=True)
    atlas.save(output)
    print(output)


if __name__ == "__main__":
    main()
