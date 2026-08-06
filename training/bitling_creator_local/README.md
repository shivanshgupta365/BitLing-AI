# Local Bitling Creator VLM training

This workflow trains a QLoRA adapter for `Qwen3-VL-2B-Instruct-4bit` entirely on Apple Silicon.

- Model files are downloaded from the public Rapid MLX mirror.
- Dataset preparation, training, evaluation, and Trackio metrics stay local.
- No Hugging Face account, Hub repository, or hosted job is used. Network access and telemetry are forcibly disabled inside the training and evaluation processes.
- The vision encoder stays frozen on 8 GB Macs; language-layer LoRA learns the Bitling `CreatorPreview` schema from image features plus prompts.
- The local dataset currently contains 128 unique image/prompt pairs. The SmolVLM tokenizer's measured sequence range is 506-557 tokens, so training uses a 576-token ceiling without truncating valid JSON endings.
- SmolVLM image splitting is disabled for these single-object 224 px references; this reduces the visual tensor from 17 crops to one 512 px crop without changing the prompt labels.

Outputs are written under `runs/bitling-creator-local/`.

The adapter plans Bitling metadata. A separate asset-generation pipeline is still required to render production sprite atlases from the plan.
