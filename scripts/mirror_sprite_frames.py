#!/usr/bin/env python3
"""Mirror an approved animation row frame-by-frame without changing order."""

from __future__ import annotations

import argparse
from pathlib import Path

from PIL import Image, ImageOps


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source-dir", required=True)
    parser.add_argument("--output-dir", required=True)
    args = parser.parse_args()

    source_dir = Path(args.source_dir).expanduser().resolve()
    output_dir = Path(args.output_dir).expanduser().resolve()
    output_dir.mkdir(parents=True, exist_ok=True)

    frames = sorted(source_dir.glob("*.png"))
    if not frames:
        raise SystemExit(f"no PNG frames found in {source_dir}")

    for source in frames:
        with Image.open(source) as opened:
            mirrored = ImageOps.mirror(opened.convert("RGBA"))
        pixels = bytearray(mirrored.tobytes())
        for index in range(0, len(pixels), 4):
            if pixels[index + 3] == 0:
                pixels[index:index + 3] = b"\x00\x00\x00"
        Image.frombytes("RGBA", mirrored.size, bytes(pixels)).save(output_dir / source.name)

    print(f"mirrored {len(frames)} frames into {output_dir}")


if __name__ == "__main__":
    main()
