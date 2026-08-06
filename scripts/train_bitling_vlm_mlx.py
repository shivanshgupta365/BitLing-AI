#!/usr/bin/env python3
"""Run local-only QLoRA training for the Bitling Creator on Apple Silicon."""

from __future__ import annotations

import argparse
import json
import os
import time
import traceback
from datetime import datetime, timezone
from pathlib import Path

os.environ["HF_HUB_OFFLINE"] = "1"
os.environ["HF_HUB_DISABLE_TELEMETRY"] = "1"
os.environ["TRANSFORMERS_OFFLINE"] = "1"
os.environ["DO_NOT_TRACK"] = "1"
os.environ.setdefault("TRACKIO_DIR", str(Path.cwd() / "runs" / "bitling-creator-local" / "trackio"))
os.environ.pop("HF_TOKEN", None)

import mlx.core as mx
import mlx.nn as nn
import mlx.optimizers as optim
import numpy as np
import trackio
from datasets import load_from_disk
from mlx_vlm import load
from mlx_vlm.lora import setup_model_for_training
from mlx_vlm.trainer.datasets import VisionDataset
from mlx_vlm.trainer.sft_trainer import (
    TrainingArgs,
    evaluate,
    train,
    vision_language_loss_fn,
)
from mlx_vlm.trainer.utils import freeze_model, print_trainable_parameters

SEED = 3407


def _model_type(model) -> str | None:
    model_type = getattr(model, "model_type", None)
    if model_type is not None:
        return model_type

    config = getattr(model, "config", None)
    if isinstance(config, dict):
        return config.get("model_type")
    return getattr(config, "model_type", None)


def bitling_vision_language_loss_fn(
    model,
    batch,
    train_on_completions: bool = False,
    assistant_id: int = 77091,
):
    """Use SmolVLM's cache-safe call signature while preserving MLX-VLM masking."""
    if _model_type(model) != "smolvlm":
        return vision_language_loss_fn(
            model,
            batch,
            train_on_completions=train_on_completions,
            assistant_id=assistant_id,
        )

    pixel_values = batch["pixel_values"]
    input_ids = batch["input_ids"]
    attention_mask = batch["attention_mask"]
    batch_size, seq_length = input_ids.shape

    model_input_ids = input_ids[:, :-1]
    model_attention_mask = attention_mask[:, :-1]
    lengths = mx.sum(model_attention_mask, axis=1)
    labels = input_ids[:, 1:]
    kwargs = {
        key: value
        for key, value in batch.items()
        if key
        not in ("input_ids", "pixel_values", "attention_mask", "completion_mask")
    }

    # SmolVLM's third positional parameter is `cache`, not `attention_mask`.
    # Its language backbone builds the causal mask internally when cache is absent.
    outputs = model(model_input_ids, pixel_values, **kwargs)
    logits = outputs.logits.astype(mx.float32)
    if logits.shape[1] < labels.shape[1]:
        logits = mx.pad(
            logits,
            ((0, 0), (0, labels.shape[1] - logits.shape[1]), (0, 0)),
            mode="constant",
            constant_values=-100,
        )
    elif logits.shape[1] > labels.shape[1]:
        logits = logits[:, -labels.shape[1] :, :]

    seq_len = model_input_ids.shape[1]
    lengths = mx.minimum(lengths, seq_len)
    loss_mask = mx.arange(seq_len)[None, :] < lengths[:, None]

    if train_on_completions:
        if "completion_mask" in batch:
            loss_mask = loss_mask * batch["completion_mask"][:, 1:]
        else:
            completion_mask = mx.ones_like(attention_mask)
            response_indexes = np.full((batch_size,), -1, dtype=np.int32)
            input_ids_np = np.array(input_ids)
            for row_index, row in enumerate(input_ids_np):
                positions = np.where(row == assistant_id)[0]
                if positions.size > 0:
                    response_indexes[row_index] = positions[0]
            range_matrix = mx.repeat(
                mx.expand_dims(mx.arange(seq_length), 0), batch_size, axis=0
            )
            assistant_mask = range_matrix <= mx.array(response_indexes).reshape(-1, 1)
            completion_mask = mx.where(
                assistant_mask,
                mx.zeros_like(completion_mask),
                completion_mask,
            )
            loss_mask = loss_mask * completion_mask[:, 1:]

    cross_entropy = nn.losses.cross_entropy(logits, labels)
    return (cross_entropy * loss_mask).sum() / mx.maximum(loss_mask.sum(), 1)


def write_json(path: Path, value: dict) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n")


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--model", type=Path, required=True)
    parser.add_argument("--dataset", type=Path, required=True)
    parser.add_argument("--output", type=Path, required=True)
    parser.add_argument("--resume-adapter", type=Path)
    parser.add_argument("--iters", type=int, default=40)
    parser.add_argument("--rank", type=int, default=4)
    parser.add_argument("--learning-rate", type=float, default=1e-4)
    parser.add_argument("--max-seq-length", type=int, default=640)
    parser.add_argument("--gradient-accumulation", type=int, default=2)
    parser.add_argument("--run-name", default="qwen3-vl-2b-bitling-local-v1")
    parser.add_argument("--device", choices=("gpu", "cpu"), default="gpu")
    parser.add_argument("--image-size", type=int, default=128)
    args = parser.parse_args()

    if args.device == "cpu":
        mx.set_default_device(mx.cpu)

    if not args.model.joinpath("model.safetensors").is_file():
        raise FileNotFoundError(f"Local MLX model is incomplete: {args.model}")
    if not args.dataset.is_dir():
        raise FileNotFoundError(f"Local dataset is missing: {args.dataset}")
    if args.resume_adapter and not args.resume_adapter.joinpath("adapters.safetensors").is_file():
        raise FileNotFoundError(f"Resume adapter is incomplete: {args.resume_adapter}")

    args.output.mkdir(parents=True, exist_ok=True)
    status_path = args.output / "training-status.json"
    started = time.time()
    status = {
        "state": "running",
        "started_at": datetime.now(timezone.utc).isoformat(),
        "model": str(args.model),
        "dataset": str(args.dataset),
        "iters": args.iters,
        "rank": args.rank,
        "learning_rate": args.learning_rate,
        "max_seq_length": args.max_seq_length,
        "gradient_accumulation": args.gradient_accumulation,
        "device": args.device,
        "image_size": args.image_size,
        "resume_adapter": str(args.resume_adapter) if args.resume_adapter else None,
        "offline": True,
    }
    write_json(status_path, status)

    run = trackio.init(
        project="bitling-creator-vlm-local",
        name=args.run_name,
        config={
            "model": args.model.name,
            "iters": args.iters,
            "rank": args.rank,
            "learning_rate": args.learning_rate,
            "max_seq_length": args.max_seq_length,
            "gradient_accumulation": args.gradient_accumulation,
            "device": args.device,
            "image_size": args.image_size,
            "resume_adapter": str(args.resume_adapter) if args.resume_adapter else None,
            "network": "disabled",
        },
        auto_log_gpu=False,
    )
    del run

    try:
        raw = load_from_disk(args.dataset)
        split = raw.train_test_split(test_size=0.125, seed=SEED)

        print("Loading local model:", args.model)
        model, processor = load(str(args.model), processor_config={"trust_remote_code": False})
        if hasattr(processor, "image_processor") and hasattr(processor.image_processor, "do_image_splitting"):
            processor.image_processor.do_image_splitting = False
        config = model.config.__dict__ if hasattr(model.config, "__dict__") else dict(model.config)
        train_dataset = VisionDataset(
            split["train"],
            config,
            processor,
            image_resize_shape=(args.image_size, args.image_size),
            train_on_completions=True,
        )
        valid_dataset = VisionDataset(
            split["test"],
            config,
            processor,
            image_resize_shape=(args.image_size, args.image_size),
            train_on_completions=True,
        )

        setup_args = argparse.Namespace(
            full_finetune=False,
            train_vision=False,
            lora_rank=args.rank,
            lora_alpha=args.rank * 2,
            lora_dropout=0.0,
        )
        if args.resume_adapter:
            freeze_model(model)
        model = setup_model_for_training(
            model,
            setup_args,
            adapter_path=str(args.resume_adapter) if args.resume_adapter else None,
        )
        print_trainable_parameters(model)
        optimizer = optim.Adam(learning_rate=args.learning_rate)

        pre_loss = evaluate(
            model,
            valid_dataset,
            batch_size=1,
            num_batches=1,
            max_seq_length=args.max_seq_length,
            loss_fn=bitling_vision_language_loss_fn,
            train_on_completions=True,
        )
        trackio.log({"validation_loss": pre_loss, "peak_memory_gb": mx.get_peak_memory() / 1e9})
        print(f"Pre-training validation loss: {pre_loss:.6f}")

        adapter_file = args.output / "adapters.safetensors"
        training_args = TrainingArgs(
            batch_size=1,
            iters=args.iters,
            val_batches=1,
            steps_per_report=1,
            steps_per_eval=max(args.iters, 2),
            steps_per_save=max(1, args.iters),
            max_seq_length=args.max_seq_length,
            adapter_file=str(adapter_file),
            grad_checkpoint=True,
            learning_rate=args.learning_rate,
            grad_clip=1.0,
            warmup_steps=min(2, max(0, args.iters // 10)),
            min_learning_rate=1e-6,
            full_finetune=False,
            gradient_accumulation_steps=args.gradient_accumulation,
        )
        train(
            model=model,
            optimizer=optimizer,
            train_dataset=train_dataset,
            val_dataset=None,
            args=training_args,
            loss_fn=bitling_vision_language_loss_fn,
            train_on_completions=True,
        )

        post_loss = evaluate(
            model,
            valid_dataset,
            batch_size=1,
            num_batches=2,
            max_seq_length=args.max_seq_length,
            loss_fn=bitling_vision_language_loss_fn,
            train_on_completions=True,
        )
        elapsed = time.time() - started
        peak_memory = mx.get_peak_memory() / 1e9
        trackio.log(
            {
                "validation_loss": post_loss,
                "validation_loss_delta": post_loss - pre_loss,
                "peak_memory_gb": peak_memory,
                "training_seconds": elapsed,
            }
        )
        status.update(
            {
                "state": "complete",
                "completed_at": datetime.now(timezone.utc).isoformat(),
                "training_seconds": elapsed,
                "pre_validation_loss": pre_loss,
                "post_validation_loss": post_loss,
                "validation_loss_delta": post_loss - pre_loss,
                "peak_memory_gb": peak_memory,
                "adapter": str(adapter_file),
                "adapter_bytes": adapter_file.stat().st_size,
                "train_rows": len(split["train"]),
                "validation_rows": len(split["test"]),
            }
        )
        write_json(status_path, status)
        print(json.dumps(status, indent=2))
    except Exception as error:
        status.update(
            {
                "state": "failed",
                "failed_at": datetime.now(timezone.utc).isoformat(),
                "error": str(error),
                "traceback": traceback.format_exc(),
                "peak_memory_gb": mx.get_peak_memory() / 1e9,
            }
        )
        write_json(status_path, status)
        trackio.alert(
            "Local training failed",
            str(error),
            level=trackio.alerts.AlertLevel.ERROR,
        )
        raise
    finally:
        trackio.finish()


if __name__ == "__main__":
    main()
