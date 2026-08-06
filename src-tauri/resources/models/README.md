# Bundled local brain

This directory ships `qwen2.5-coder-1.5b-instruct-q4_k_m.gguf`, the Qwen2.5-Coder 1.5B Instruct model in GGUF Q4_K_M quantization.

- Source: https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF
- Pinned revision: `f86cb2c1fa58255f8052cc32aeede1b7482d4361`
- File URL: https://huggingface.co/Qwen/Qwen2.5-Coder-1.5B-Instruct-GGUF/resolve/f86cb2c1fa58255f8052cc32aeede1b7482d4361/qwen2.5-coder-1.5b-instruct-q4_k_m.gguf
- Expected size: 1,117,320,768 bytes
- SHA-256: `cc324af070c2ecbfd324a30884d2f951a7ff756aba85cb811a6ec436933bb046`
- Quantization: Q4_K_M
- License: Apache-2.0; bundled as `LICENSE.QWEN.txt`
- Runtime: official llama.cpp b9960 macOS arm64 release with Metal acceleration, packaged as a closed same-directory runtime under `src-tauri/bin`

The native startup check rejects missing or incorrectly sized resources before a local request is sent. Release QA also verifies the SHA-256 above before packaging.
