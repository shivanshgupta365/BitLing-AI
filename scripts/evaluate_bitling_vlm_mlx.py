#!/usr/bin/env python3
"""Run held-out CreatorPreview JSON checks against a local MLX VLM adapter."""

from __future__ import annotations

import argparse
import contextlib
import importlib
import json
import math
import os
import re
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
os.environ["TRANSFORMERS_OFFLINE"] = "1"
os.environ["DO_NOT_TRACK"] = "1"
os.environ.setdefault("TRACKIO_DIR", str(Path.cwd() / "runs" / "bitling-creator-local" / "trackio"))
os.environ.pop("HF_TOKEN", None)

import trackio
import mlx.core as mx
from datasets import load_from_disk
from mlx_vlm import generate, load
from mlx_vlm.prompt_utils import apply_chat_template
from mlx_vlm.trainer.utils import apply_lora_layers

REQUIRED = {
    "name", "nickname", "role", "personality", "palette", "size", "movement", "speed",
    "greeting", "sound", "reducedMotionBehavior", "activityProfile", "signatureKind",
    "signatureLabel", "sourceMode", "prompt",
}
MATCH_FIELDS = (
    "name",
    "nickname",
    "role",
    "personality",
    "palette",
    "size",
    "movement",
    "speed",
    "greeting",
    "activityProfile",
    "signatureKind",
    "signatureLabel",
    "prompt",
)


def _rgb(value: str) -> tuple[int, int, int] | None:
    if not isinstance(value, str) or not re.fullmatch(r"#[0-9a-fA-F]{6}", value):
        return None
    return tuple(int(value[index:index + 2], 16) for index in (1, 3, 5))


def palette_coverage(predicted: list[str], expected: list[str], tolerance: float = 70) -> float:
    predicted_rgb = [color for value in predicted if (color := _rgb(value))]
    expected_rgb = [color for value in expected if (color := _rgb(value))]
    if not expected_rgb:
        return 1.0
    return sum(
        any(math.dist(reference, candidate) <= tolerance for candidate in predicted_rgb)
        for reference in expected_rgb
    ) / len(expected_rgb)


def explicit_prompt_constraints(draft: dict, prompt: str) -> dict:
    """Mirror app-side controls so system reliability is measured separately from raw VLM recall."""
    constrained = dict(draft)
    size_match = re.search(r"\b(?:size|scale)\s*(?:is|to|at|:|=)?\s*(\d+(?:\.\d+)?)\s*(x|%)?", prompt, re.I)
    if size_match:
        size = float(size_match.group(1))
        if size_match.group(2) == "%" or size > 10:
            size /= 100
        constrained["size"] = min(1.25, max(.72, size))
    speed_match = re.search(r"\b(?:movement\s+)?speed\s*(?:is|to|at|:|=)?\s*(\d{2,3})\b", prompt, re.I)
    if speed_match:
        constrained["speed"] = min(620, max(120, int(speed_match.group(1))))
    special_match = re.search(r"\b(?:signature(?:\s+action)?|special(?:\s+(?:move|action))?)\s*(?:is|called|named|:|=)\s*[\"“]?([^.!?\n\"”]{2,48})", prompt, re.I)
    if special_match:
        constrained["signatureKind"] = "custom"
        constrained["signatureLabel"] = special_match.group(1).strip()
    return constrained


def adapter_directory(path: Path) -> Path:
    directory = path if path.is_dir() else path.parent
    weights = directory / "adapters.safetensors"
    config = directory / "adapter_config.json"
    if not weights.is_file() or not config.is_file():
        raise FileNotFoundError(
            f"Adapter directory must contain adapters.safetensors and adapter_config.json: {directory}"
        )
    return directory


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--dataset", type=Path, required=True)
    parser.add_argument("--adapter", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--samples", type=int, default=4)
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

    raw = load_from_disk(args.dataset).train_test_split(test_size=0.125, seed=3407)["test"]
    model, processor = load(str(args.model), processor_config={"trust_remote_code": False})
    if hasattr(processor, "image_processor") and hasattr(processor.image_processor, "do_image_splitting"):
        processor.image_processor.do_image_splitting = False
    model = apply_lora_layers(model, str(adapter_directory(args.adapter)))
    config = model.config.__dict__ if hasattr(model.config, "__dict__") else dict(model.config)
    trackio.init(project="bitling-creator-vlm-local", name="heldout-json-eval", auto_log_gpu=False)

    checks = []
    for row in list(raw)[: args.samples]:
        expected = json.loads(row["messages"][-1]["content"][0]["text"])
        conversation = [row["messages"][0]]
        prompt = apply_chat_template(
            processor,
            config,
            conversation,
            add_generation_prompt=True,
            num_images=1,
        )
        result = generate(
            model,
            processor,
            prompt,
            image=[row["image"]],
            max_tokens=640,
            temperature=0.0,
            verbose=False,
        )
        text = result.text.strip()
        valid, error, field_matches, constrained_matches = False, None, {}, {}
        palette_score = 0.0
        numeric_errors = {}
        try:
            value = json.loads(text)
            valid = set(value) == {"draft", "warnings", "ready"} and REQUIRED.issubset(value.get("draft", {}))
            if valid:
                field_matches = {
                    field: value["draft"].get(field) == expected["draft"].get(field)
                    for field in MATCH_FIELDS
                }
                constrained = explicit_prompt_constraints(value["draft"], expected["draft"]["prompt"])
                constrained_matches = {
                    field: constrained.get(field) == expected["draft"].get(field)
                    for field in ("size", "speed", "signatureKind", "signatureLabel")
                }
                palette_score = palette_coverage(value["draft"].get("palette", []), expected["draft"].get("palette", []))
                numeric_errors = {
                    field: abs(float(value["draft"].get(field, 0)) - float(expected["draft"].get(field, 0)))
                    for field in ("size", "speed")
                }
        except Exception as exc:
            error = str(exc)
        checks.append(
            {
                "kind": row["kind"],
                "valid": valid,
                "error": error,
                "field_matches": field_matches,
                "constrained_matches": constrained_matches,
                "palette_coverage": palette_score,
                "numeric_errors": numeric_errors,
                "output": text,
            }
        )

    valid_rate = sum(check["valid"] for check in checks) / len(checks)
    field_match_rates = {
        field: sum(check["field_matches"].get(field, False) for check in checks) / len(checks)
        for field in MATCH_FIELDS
    }
    constrained_match_rates = {
        field: sum(check["constrained_matches"].get(field, False) for check in checks) / len(checks)
        for field in ("size", "speed", "signatureKind", "signatureLabel")
    }
    mean_absolute_errors = {
        field: sum(check["numeric_errors"].get(field, 0) for check in checks) / len(checks)
        for field in ("size", "speed")
    }
    report = {
        "samples": len(checks),
        "json_valid_rate": valid_rate,
        "exact_required_field_rate": sum(field_match_rates.values()) / len(field_match_rates),
        "field_match_rates": field_match_rates,
        "constrained_field_match_rates": constrained_match_rates,
        "mean_absolute_errors": mean_absolute_errors,
        "palette_tolerant_coverage": sum(check["palette_coverage"] for check in checks) / len(checks),
        "unique_outputs": len({check["output"] for check in checks}),
        "checks": checks,
    }
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(report, indent=2) + "\n")
    trackio.log(
        {
            "heldout_json_valid_rate": valid_rate,
            "heldout_exact_required_field_rate": report["exact_required_field_rate"],
            "heldout_unique_outputs": report["unique_outputs"],
            "heldout_samples": len(checks),
        }
    )
    trackio.finish()
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
