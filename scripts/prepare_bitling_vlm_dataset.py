#!/usr/bin/env python3
"""Build a local-only multimodal SFT dataset for the Bitling Creator."""

from __future__ import annotations

import argparse
import hashlib
import json
import random
from collections import Counter
from pathlib import Path

from datasets import Dataset, Features, Image as DatasetImage, Value
from PIL import Image, ImageDraw

CELL_WIDTH = 192
CELL_HEIGHT = 208
STARTER_FRAME_COUNT = 20
SEED = 3407

SYSTEM_PROMPT = (
    "You are the Bitling Creator planner. Inspect the reference image and user request, then return exactly one compact JSON object matching CreatorPreview. "
    "Required top-level keys are draft, warnings, ready. Draft requires name, nickname, role, personality, palette, size, movement, speed, greeting, sound, "
    "reducedMotionBehavior, activityProfile, signatureKind, signatureLabel, sourceMode, and prompt. Allowed movement values: walk, hover, glide, hop. "
    "Allowed activityProfile values: playful-polite, highly-active, calm-productivity. Allowed signatureKind values: timer, status, prompt, launcher, animation, custom. "
    "Use 3-6 hex colors, 1-6 traits, size 0.72-1.25, and speed 120-620. Optional eyeAnchors use normalized coordinates. "
    "Never include sanitizedImage, credentials, shell commands, file paths, URLs, tool calls, or prose outside JSON."
)

STARTERS = {
    "atlas": {
        "name": "Atlas",
        "role": "Systems guardian",
        "traits": ["capable", "protective", "direct"],
        "palette": ["#e64b3f", "#172c45", "#67e8f9"],
        "movement": "walk",
        "speed": 360,
        "greeting": "Atlas online. What are we building?",
        "activity": "playful-polite",
        "signature_kind": "animation",
        "signature": "Transform",
    },
    "miso": {
        "name": "Miso",
        "role": "Focus companion",
        "traits": ["calm", "encouraging", "patient"],
        "palette": ["#e99a61", "#5b4033", "#f9e6c8"],
        "movement": "hop",
        "speed": 300,
        "greeting": "I saved you a quiet place to focus.",
        "activity": "calm-productivity",
        "signature_kind": "timer",
        "signature": "Start Focus",
    },
    "byte": {
        "name": "Byte",
        "role": "Finder fox",
        "traits": ["quick", "bright", "resourceful"],
        "palette": ["#b95834", "#243a55", "#67e8f9"],
        "movement": "walk",
        "speed": 430,
        "greeting": "Point me at the thing you lost.",
        "activity": "highly-active",
        "signature_kind": "launcher",
        "signature": "Find Something",
    },
    "orbit": {
        "name": "Orbit",
        "role": "Runtime drone",
        "traits": ["observant", "precise", "quiet"],
        "palette": ["#d8dce0", "#30343b", "#4e9cad"],
        "movement": "hover",
        "speed": 320,
        "greeting": "All systems visible. Nothing hidden.",
        "activity": "calm-productivity",
        "signature_kind": "status",
        "signature": "Runtime Status",
    },
    "ember": {
        "name": "Ember",
        "role": "Creative spark",
        "traits": ["warm", "creative", "bold"],
        "palette": ["#d94c3f", "#6e3a87", "#f3cc64"],
        "movement": "glide",
        "speed": 360,
        "greeting": "Let us make one small bright thing.",
        "activity": "playful-polite",
        "signature_kind": "prompt",
        "signature": "Spark an Idea",
    },
    "el-drago": {
        "name": "El Drago",
        "role": "Dragon Emperor bey",
        "traits": ["fierce", "focused", "resolute"],
        "palette": ["#d8dce0", "#102c55", "#e5263b"],
        "movement": "glide",
        "speed": 420,
        "greeting": "The Dragon Emperor is listening.",
        "activity": "highly-active",
        "signature_kind": "animation",
        "signature": "Summon Dragon Emperor",
    },
}

SYNTHETIC_TYPES = [
    ("robot", "walk", ["capable", "protective", "direct"], "System Pulse", "status"),
    ("cat", "hop", ["calm", "curious", "gentle"], "Cozy Focus", "timer"),
    ("fox", "walk", ["quick", "resourceful", "bright"], "Trail Finder", "launcher"),
    ("drone", "hover", ["observant", "precise", "quiet"], "Signal Scan", "status"),
    ("dragon", "glide", ["bold", "creative", "loyal"], "Ember Flight", "custom"),
    ("battle top", "glide", ["fierce", "focused", "resolute"], "Spirit Summon", "custom"),
    ("cloud spirit", "hover", ["soft", "patient", "dreamy"], "Rainy Reset", "prompt"),
    ("plant guardian", "hop", ["warm", "steady", "encouraging"], "Bloom Break", "timer"),
    ("jelly creature", "hop", ["playful", "adaptable", "friendly"], "Prism Bounce", "animation"),
    ("lantern", "hover", ["wise", "calm", "watchful"], "Guiding Light", "status"),
    ("knight", "walk", ["brave", "formal", "reliable"], "Shield Oath", "custom"),
    ("spacecraft", "glide", ["adventurous", "technical", "optimistic"], "Star Route", "launcher"),
    ("owl", "glide", ["wise", "gentle", "observant"], "Insight Glow", "custom"),
    ("golem", "walk", ["steady", "protective", "patient"], "Stone Chorus", "custom"),
    ("blob", "hop", ["playful", "adaptable", "kind"], "Color Splash", "custom"),
    ("submarine", "glide", ["curious", "technical", "calm"], "Deep Signal", "status"),
]

PALETTES = [
    ["#e64b3f", "#172c45", "#67e8f9"],
    ["#d8dce0", "#4b1b86", "#e52675"],
    ["#f2b84b", "#442a68", "#8be0cf"],
    ["#e99a61", "#5b4033", "#f9e6c8"],
    ["#6db7a8", "#183c55", "#f3cc64"],
    ["#a86cd6", "#25243c", "#f07e72"],
    ["#78a9e8", "#203258", "#d8f2f0"],
    ["#d45e4c", "#4b2b26", "#ffd166"],
    ["#16706c", "#f4cf62", "#302a46"],
    ["#f5eee2", "#53706c", "#d87652"],
    ["#303b73", "#70c1b3", "#ffcb77"],
    ["#6f2dbd", "#f7b801", "#2ec4b6"],
    ["#36558f", "#f2f3d9", "#bd4f6c"],
    ["#344e41", "#a3b18a", "#dad7cd"],
    ["#3d348b", "#f35b04", "#f7b32b"],
    ["#231942", "#9f86c0", "#e0b1cb"],
]

PREFIXES = ["Astra", "Nova", "Pico", "Lumi", "Koda", "Rune", "Vela", "Nori"]
SUFFIXES = ["Spark", "Scout", "Bloom", "Dash", "Echo", "Wing", "Bolt", "Glow", "Drift", "Pulse"]


def rgb(value: str) -> tuple[int, int, int]:
    value = value.lstrip("#")
    return tuple(int(value[index : index + 2], 16) for index in (0, 2, 4))


def messages(instruction: str, answer: dict) -> list[dict]:
    return [
        {
            "role": "user",
            "content": [
                {"type": "image", "text": ""},
                {"type": "text", "text": SYSTEM_PROMPT + "\nUser request: " + instruction},
            ],
        },
        {
            "role": "assistant",
            "content": [{"type": "text", "text": json.dumps(answer, separators=(",", ":"))}],
        },
    ]


def preview(
    *,
    name: str,
    role: str,
    traits: list[str],
    palette: list[str],
    movement: str,
    speed: int,
    greeting: str,
    activity: str,
    signature_kind: str,
    signature: str,
    prompt: str,
    size: float = 1.0,
    has_eyes: bool = True,
) -> dict:
    draft = {
        "name": name,
        "nickname": name.split()[0],
        "role": role,
        "personality": traits,
        "palette": palette,
        "size": size,
        "movement": movement,
        "speed": speed,
        "greeting": greeting,
        "sound": True,
        "reducedMotionBehavior": f"Show a brief static {signature.lower()} pose without spin, pulse, bounce, or flashing.",
        "activityProfile": activity,
        "signatureKind": signature_kind,
        "signatureLabel": signature,
        "sourceMode": "prompt-pictures",
        "prompt": prompt,
    }
    if has_eyes:
        draft["eyeAnchors"] = {
            "left": {"x": 0.43, "y": 0.45},
            "right": {"x": 0.57, "y": 0.45},
        }
    return {"draft": draft, "warnings": [], "ready": True}


def unique_frame_positions(atlas: Image.Image, count: int) -> list[tuple[int, int]]:
    preferred = [(0, 0), (0, 2), (1, 1), (1, 4), (3, 0), (4, 2), (6, 1), (8, 3)]
    positions = [
        (row, column)
        for row in range(atlas.height // CELL_HEIGHT)
        for column in range(atlas.width // CELL_WIDTH)
    ]
    selected = []
    frame_hashes = set()
    for row, column in preferred + positions:
        if row >= atlas.height // CELL_HEIGHT or column >= atlas.width // CELL_WIDTH:
            continue
        crop = atlas.crop(
            (
                column * CELL_WIDTH,
                row * CELL_HEIGHT,
                (column + 1) * CELL_WIDTH,
                (row + 1) * CELL_HEIGHT,
            )
        )
        if crop.getchannel("A").getbbox() is None:
            continue
        frame_hash = hashlib.sha256(crop.tobytes()).digest()
        if frame_hash in frame_hashes:
            continue
        frame_hashes.add(frame_hash)
        selected.append((row, column))
        if len(selected) == count:
            break
    return selected


def normalized_frame(atlas: Image.Image, row: int, column: int) -> Image.Image:
    crop = atlas.crop(
        (
            column * CELL_WIDTH,
            row * CELL_HEIGHT,
            (column + 1) * CELL_WIDTH,
            (row + 1) * CELL_HEIGHT,
        )
    )
    canvas = Image.new("RGBA", (224, 224), (246, 242, 233, 255))
    crop.thumbnail((184, 200), Image.Resampling.LANCZOS)
    canvas.alpha_composite(crop, ((224 - crop.width) // 2, 224 - crop.height - 8))
    return canvas.convert("RGB")


def starter_examples(root: Path) -> list[dict]:
    examples = []
    for bitling_id, spec in STARTERS.items():
        atlas_path = root / "src-tauri" / "resources" / "pets" / bitling_id / "spritesheet.webp"
        atlas = Image.open(atlas_path).convert("RGBA")
        frame_positions = unique_frame_positions(atlas, STARTER_FRAME_COUNT)
        if len(frame_positions) != STARTER_FRAME_COUNT:
            raise ValueError(f"Bundled atlas has fewer than {STARTER_FRAME_COUNT} unique visible frames: {atlas_path}")

        instruction = (
            f"Create a custom desktop companion inspired by this {spec['role'].lower()} reference. "
            f"Call it {spec['name']} and preserve its recognizable palette, personality, and signature behavior."
        )
        answer = preview(
            name=spec["name"],
            role=spec["role"],
            traits=spec["traits"],
            palette=spec["palette"],
            movement=spec["movement"],
            speed=spec["speed"],
            greeting=spec["greeting"],
            activity=spec["activity"],
            signature_kind=spec["signature_kind"],
            signature=spec["signature"],
            prompt=instruction,
            has_eyes=bitling_id not in {"el-drago"},
        )
        for row, column in frame_positions:
            examples.append({"image": normalized_frame(atlas, row, column), "messages": messages(instruction, answer), "kind": bitling_id, "origin": "bundled"})

        extra_name = "vehicle-atlas.webp" if bitling_id == "atlas" else "signature-atlas.webp" if bitling_id == "el-drago" else None
        if extra_name:
            special_atlas = Image.open(atlas_path.parent / extra_name).convert("RGBA")
            for row, column in unique_frame_positions(special_atlas, 8):
                special_instruction = (
                    f"Create {spec['name']} from this special-action reference and keep its normal companion identity. "
                    f"Its signature action is {spec['signature']}."
                )
                special_answer = preview(
                    name=spec["name"], role=spec["role"], traits=spec["traits"], palette=spec["palette"],
                    movement=spec["movement"], speed=spec["speed"], greeting=spec["greeting"], activity=spec["activity"],
                    signature_kind=spec["signature_kind"], signature=spec["signature"], prompt=special_instruction,
                    has_eyes=bitling_id != "el-drago",
                )
                examples.append({"image": normalized_frame(special_atlas, row, column), "messages": messages(special_instruction, special_answer), "kind": bitling_id, "origin": "bundled-special"})
    return examples


def synthetic_image(kind: str, palette: list[str], index: int) -> Image.Image:
    rnd = random.Random(SEED + index * 101)
    image = Image.new("RGB", (224, 224), (246, 242, 233))
    draw = ImageDraw.Draw(image)
    primary, secondary, accent = map(rgb, palette)
    draw.ellipse((45, 188, 179, 207), fill=(210, 205, 197))
    if kind == "battle top":
        draw.ellipse((35, 55, 189, 181), fill=secondary, outline=primary, width=13)
        draw.regular_polygon((112, 116, 69), 8, rotation=22, fill=primary)
        draw.ellipse((71, 74, 153, 156), fill=accent, outline=secondary, width=8)
        draw.regular_polygon((112, 115, 31), 6, fill=secondary)
    elif kind in {"drone", "spacecraft", "submarine"}:
        draw.ellipse((54, 75, 170, 160), fill=primary, outline=secondary, width=7)
        draw.polygon([(78, 89), (112, 34), (147, 90)], fill=secondary)
        draw.ellipse((91, 102, 133, 140), fill=accent)
        draw.line((55, 131, 24, 169), fill=secondary, width=10)
        draw.line((169, 131, 200, 169), fill=secondary, width=10)
    elif kind in {"cat", "fox", "dragon", "owl"}:
        draw.ellipse((58, 67, 166, 176), fill=primary, outline=secondary, width=6)
        draw.polygon([(66, 78), (80, 32), (103, 76)], fill=secondary)
        draw.polygon([(121, 76), (149, 33), (159, 82)], fill=secondary)
        if kind == "dragon":
            draw.polygon([(64, 102), (27, 66), (50, 139)], fill=accent)
            draw.polygon([(160, 102), (197, 66), (174, 139)], fill=accent)
        draw.ellipse((85, 101, 99, 116), fill=accent)
        draw.ellipse((125, 101, 139, 116), fill=accent)
    elif kind in {"cloud spirit", "jelly creature", "blob"}:
        draw.ellipse((48, 83, 123, 161), fill=primary, outline=secondary, width=5)
        draw.ellipse((84, 57, 159, 157), fill=primary, outline=secondary, width=5)
        draw.ellipse((121, 86, 184, 160), fill=primary, outline=secondary, width=5)
        draw.ellipse((91, 109, 104, 123), fill=accent)
        draw.ellipse((127, 109, 140, 123), fill=accent)
    elif kind == "plant guardian":
        draw.rounded_rectangle((81, 91, 145, 187), 20, fill=primary, outline=secondary, width=6)
        draw.ellipse((50, 43, 112, 112), fill=accent, outline=secondary, width=5)
        draw.ellipse((111, 34, 173, 105), fill=accent, outline=secondary, width=5)
        draw.ellipse((94, 111, 106, 124), fill=secondary)
        draw.ellipse((122, 111, 134, 124), fill=secondary)
    elif kind == "lantern":
        draw.rounded_rectangle((70, 63, 154, 175), 12, fill=secondary, outline=primary, width=7)
        draw.rounded_rectangle((86, 83, 138, 151), 9, fill=accent)
        draw.arc((84, 28, 140, 88), 190, 350, fill=secondary, width=8)
    elif kind == "knight":
        draw.polygon([(112, 31), (159, 62), (149, 153), (112, 191), (75, 153), (65, 62)], fill=primary, outline=secondary)
        draw.rectangle((82, 78, 142, 116), fill=secondary)
        draw.line((91, 92, 105, 92), fill=accent, width=6)
        draw.line((119, 92, 133, 92), fill=accent, width=6)
    else:
        draw.rounded_rectangle((72, 66, 152, 157), 16, fill=primary, outline=secondary, width=7)
        draw.rounded_rectangle((84, 33, 140, 86), 13, fill=secondary)
        draw.rectangle((58, 89, 74, 147), fill=secondary)
        draw.rectangle((150, 89, 166, 147), fill=secondary)
        draw.rectangle((84, 151, 104, 195), fill=secondary)
        draw.rectangle((120, 151, 140, 195), fill=secondary)
        draw.rectangle((95, 51, 105, 62), fill=accent)
        draw.rectangle((120, 51, 130, 62), fill=accent)
    for _ in range(5):
        x, y, radius = rnd.randint(20, 204), rnd.randint(25, 184), rnd.randint(2, 5)
        draw.ellipse((x - radius, y - radius, x + radius, y + radius), fill=accent)
    return image


def synthetic_examples(count: int = 160) -> list[dict]:
    examples = []
    for index in range(count):
        kind, movement, traits, signature, _signature_kind = SYNTHETIC_TYPES[index % len(SYNTHETIC_TYPES)]
        palette = PALETTES[(index * 3 + index // len(SYNTHETIC_TYPES)) % len(PALETTES)]
        name = PREFIXES[index % len(PREFIXES)] + " " + SUFFIXES[(index * 7) % len(SUFFIXES)]
        activity = "calm-productivity" if traits[0] in {"calm", "wise", "observant", "warm"} else ("highly-active" if movement in {"glide", "hop"} else "playful-polite")
        speed = {"walk": 330, "hop": 280, "hover": 245, "glide": 420}[movement] + (index % 5) * 12
        size = round(0.82 + (index % 8) * 0.045, 2)
        prompt = (
            f"Create {name}, a compact {kind} desktop companion inspired by the attached reference. "
            f"Keep its silhouette readable and preserve the reference colors. Set size to {size}x and speed to {speed}. "
            f"Its special move is {signature}."
        )
        answer = preview(
            name=name,
            role=kind.title() + " companion",
            traits=traits,
            palette=palette,
            movement=movement,
            speed=speed,
            greeting=f"{name.split()[0]} is ready. What should we make together?",
            activity=activity,
            signature_kind="custom",
            signature=signature,
            prompt=prompt,
            size=size,
            has_eyes=kind not in {"battle top", "lantern", "spacecraft"},
        )
        examples.append({"image": synthetic_image(kind, palette, index), "messages": messages(prompt, answer), "kind": kind, "origin": "synthetic"})
    return examples


def validate(dataset: Dataset) -> dict:
    required = {
        "name", "nickname", "role", "personality", "palette", "size", "movement", "speed",
        "greeting", "sound", "reducedMotionBehavior", "activityProfile", "signatureKind",
        "signatureLabel", "sourceMode", "prompt",
    }
    image_hashes = set()
    kinds = Counter()
    origins = Counter()
    for row in dataset:
        answer = json.loads(row["messages"][-1]["content"][0]["text"])
        if set(answer) != {"draft", "warnings", "ready"}:
            raise ValueError("Invalid CreatorPreview top-level schema")
        draft = answer["draft"]
        if not required.issubset(draft):
            raise ValueError("CreatorPreview draft is missing required fields")
        if draft["movement"] not in {"walk", "hover", "glide", "hop"}:
            raise ValueError("Invalid movement enum")
        if draft["activityProfile"] not in {"playful-polite", "highly-active", "calm-productivity"}:
            raise ValueError("Invalid activity profile enum")
        if draft["signatureKind"] not in {"timer", "status", "prompt", "launcher", "animation", "custom"}:
            raise ValueError("Invalid signature kind enum")
        if not (0.72 <= draft["size"] <= 1.25 and 120 <= draft["speed"] <= 620):
            raise ValueError("Numeric value outside Creator bounds")
        image_hashes.add(hashlib.sha256(row["image"].tobytes()).hexdigest())
        kinds[row["kind"]] += 1
        origins[row["origin"]] += 1
    if len(image_hashes) != len(dataset):
        raise ValueError("Duplicate images detected")
    return {
        "rows": len(dataset),
        "unique_images": len(image_hashes),
        "kinds": dict(sorted(kinds.items())),
        "origins": dict(sorted(origins.items())),
        "schema": "CreatorPreview v1",
        "seed": SEED,
    }


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--workspace", type=Path, default=Path(__file__).resolve().parents[1])
    parser.add_argument("--output", type=Path, default=Path("runs/bitling-creator-local/dataset"))
    args = parser.parse_args()

    examples = starter_examples(args.workspace) + synthetic_examples()
    random.Random(SEED).shuffle(examples)
    features = Features(
        {
            "image": DatasetImage(),
            "messages": [
                {
                    "role": Value("string"),
                    "content": [{"type": Value("string"), "text": Value("string")}],
                }
            ],
            "kind": Value("string"),
            "origin": Value("string"),
        }
    )
    dataset = Dataset.from_list(examples, features=features)
    report = validate(dataset)
    args.output.parent.mkdir(parents=True, exist_ok=True)
    dataset.save_to_disk(args.output)
    (args.output.parent / "dataset-report.json").write_text(json.dumps(report, indent=2) + "\n")
    print(json.dumps(report, indent=2))


if __name__ == "__main__":
    main()
