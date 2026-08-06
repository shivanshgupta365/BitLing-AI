#!/usr/bin/env python3
"""Create a validated Bitling CreatorPreview from one local image and prompt."""

from __future__ import annotations

import argparse
import contextlib
import importlib
import json
import os
import re
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
os.environ["TRANSFORMERS_OFFLINE"] = "1"
os.environ["DO_NOT_TRACK"] = "1"
os.environ.pop("HF_TOKEN", None)

import mlx.core as mx
from mlx_vlm import generate, load
from mlx_vlm.prompt_utils import apply_chat_template
from mlx_vlm.trainer.utils import apply_lora_layers
from PIL import Image

from prepare_bitling_vlm_dataset import SYSTEM_PROMPT

REQUIRED_DRAFT_FIELDS = {
    "name",
    "nickname",
    "role",
    "personality",
    "palette",
    "size",
    "movement",
    "speed",
    "greeting",
    "sound",
    "reducedMotionBehavior",
    "activityProfile",
    "signatureKind",
    "signatureLabel",
    "sourceMode",
    "prompt",
}


def adapter_directory(path: Path) -> Path:
    directory = path if path.is_dir() else path.parent
    weights = directory / "adapters.safetensors"
    config = directory / "adapter_config.json"
    if not weights.is_file() or not config.is_file():
        raise FileNotFoundError(
            f"Adapter directory must contain adapters.safetensors and adapter_config.json: {directory}"
        )
    return directory


def extract_preview(text: str) -> dict:
    decoder = json.JSONDecoder()
    for index, character in enumerate(text):
        if character != "{":
            continue
        try:
            value, _ = decoder.raw_decode(text[index:])
        except json.JSONDecodeError:
            continue
        if not isinstance(value, dict) or set(value) != {"draft", "warnings", "ready"}:
            continue
        draft = value.get("draft")
        if not isinstance(draft, dict) or not REQUIRED_DRAFT_FIELDS.issubset(draft):
            continue
        return value
    raise ValueError("The local creator did not return a valid CreatorPreview JSON object")


def _palette_from_image(path: Path, limit: int = 4) -> list[str]:
    """Extract subject colors locally so palette quality is not gated on VLM decoding."""
    with Image.open(path) as source:
        image = source.convert("RGBA")
        image.thumbnail((256, 256), Image.Resampling.LANCZOS)
        width, height = image.size
        buckets: dict[tuple[int, int, int], list[float]] = {}
        for y in range(height):
            for x in range(width):
                red, green, blue, alpha = image.getpixel((x, y))
                if alpha < 96 or (red > 248 and green > 248 and blue > 248):
                    continue
                key = (red >> 4, green >> 4, blue >> 4)
                bucket = buckets.setdefault(key, [0, 0, 0, 0, 0])
                bucket[0] += 1
                bucket[1] += red
                bucket[2] += green
                bucket[3] += blue
                if x < width * .07 or x > width * .93 or y < height * .07 or y > height * .93:
                    bucket[4] += 1
    ranked: list[tuple[float, tuple[float, float, float]]] = []
    for count, red, green, blue, edge_count in buckets.values():
        color = (red / count, green / count, blue / count)
        saturation = max(color) - min(color)
        edge_weight = .18 if edge_count / count > .72 else 1
        ranked.append((count * (1 + saturation / 180) * edge_weight, color))
    ranked.sort(reverse=True)
    selected: list[tuple[float, float, float]] = []
    for _, color in ranked:
        if all(sum((left - right) ** 2 for left, right in zip(color, other)) ** .5 >= 46 for other in selected):
            selected.append(color)
        if len(selected) == limit:
            break
    return ["#" + "".join(f"{round(channel):02x}" for channel in color) for color in selected]


def apply_local_constraints(preview: dict, image: Path, prompt: str) -> dict:
    """Honor measurable pixels and explicit user controls after generative planning."""
    draft = preview["draft"]
    palette = _palette_from_image(image)
    if len(palette) >= 3:
        draft["palette"] = palette
    size_match = re.search(r"\b(?:size|scale)\s*(?:is|to|at|:|=)?\s*(\d+(?:\.\d+)?)\s*(x|%)?", prompt, re.I)
    if size_match:
        value = float(size_match.group(1))
        if size_match.group(2) == "%" or value > 10:
            value /= 100
        draft["size"] = min(1.25, max(.72, value))
    speed_match = re.search(r"\b(?:movement\s+)?speed\s*(?:is|to|at|:|=)?\s*(\d{2,3})\b", prompt, re.I)
    if speed_match:
        draft["speed"] = min(620, max(120, int(speed_match.group(1))))
    special_match = re.search(r"\b(?:signature(?:\s+action)?|special(?:\s+(?:move|action))?)\s*(?:is|called|named|:|=)\s*[\"“]?([^.!?\n\"”]{2,48})", prompt, re.I)
    if special_match:
        draft["signatureKind"] = "custom"
        draft["signatureLabel"] = special_match.group(1).strip()
    draft["prompt"] = prompt
    return preview


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--adapter", type=Path, required=True)
    parser.add_argument("--image", type=Path, required=True)
    parser.add_argument("--prompt", required=True)
    parser.add_argument("--output", type=Path)
    parser.add_argument("--max-tokens", type=int, default=640)
    parser.add_argument("--device", choices=("gpu", "cpu"), default="gpu")
    args = parser.parse_args()

    if args.device == "cpu":
        mx.set_default_device(mx.cpu)
        dispatch = importlib.import_module("mlx_vlm.generate.dispatch")
        autoregressive = importlib.import_module("mlx_vlm.generate.ar")
        common = importlib.import_module("mlx_vlm.generate.common")
        cpu_stream = mx.new_thread_local_stream(mx.cpu)
        dispatch.generation_stream = cpu_stream
        autoregressive.generation_stream = cpu_stream
        common.generation_stream = cpu_stream
        dispatch.wired_limit = lambda *_args, **_kwargs: contextlib.nullcontext()

    for path in (args.model, args.adapter, args.image):
        if not path.exists():
            raise FileNotFoundError(path)

    model, processor = load(str(args.model), processor_config={"trust_remote_code": False})
    if hasattr(processor, "image_processor") and hasattr(processor.image_processor, "do_image_splitting"):
        processor.image_processor.do_image_splitting = False
    model = apply_lora_layers(model, str(adapter_directory(args.adapter)))
    config = model.config.__dict__ if hasattr(model.config, "__dict__") else dict(model.config)
    conversation = [
        {
            "role": "user",
            "content": [
                {"type": "image", "text": ""},
                {"type": "text", "text": SYSTEM_PROMPT + "\nUser request: " + args.prompt},
            ],
        }
    ]
    rendered_prompt = apply_chat_template(
        processor,
        config,
        conversation,
        add_generation_prompt=True,
        num_images=1,
    )
    result = generate(
        model,
        processor,
        rendered_prompt,
        image=[str(args.image)],
        max_tokens=args.max_tokens,
        temperature=0.0,
        verbose=False,
    )
    preview = apply_local_constraints(extract_preview(result.text.strip()), args.image, args.prompt)
    serialized = json.dumps(preview, indent=2) + "\n"
    if args.output:
        args.output.parent.mkdir(parents=True, exist_ok=True)
        args.output.write_text(serialized)
    print(serialized, end="")


if __name__ == "__main__":
    main()
