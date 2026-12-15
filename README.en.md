# SynaptiQ

A Rust-based, local-first AI assistant for conversations, code and documents.

[Türkçe](README.md) · [Architecture](ARCHITECTURE.md) · [Testing](TESTING.md) · [Build and release](RELEASE.md)

SynaptiQ runs GGUF language models locally without requiring Ollama or a separate server. The Windows desktop application supports portable CPU, AVX2 and NVIDIA CUDA inference, streaming and cancellation. You can explicitly download a model or import an existing GGUF file; model weights are not bundled.

Use general chat for conversation and code, or index documents and ask questions using hybrid retrieval and source citations. Full Context can include a suitable selected document after tokenizer-based budget checks. Conversation history, attachments and workspaces are stored locally. Offline inference is supported after model setup; downloads and remote APIs, including OpenAI-compatible providers, are optional. Windows provider credentials use Credential Manager.

Complex PDF tables, transcripts and invoices can be incomplete or contain incorrect field associations. Verify important answers against their cited sources: Full Context does not guarantee exhaustive extraction or financial accuracy. See [TESTING.md](TESTING.md).

## Architecture

```mermaid
flowchart LR
  UI[React and Tauri desktop] --> APP[Rust application]
  APP --> DOC[Document processing]
  DOC --> RAG[Local embeddings and hybrid retrieval]
  APP --> RAG
  APP --> LLM[Inference providers]
  LLM --> CPU[Portable and AVX2 CPU]
  LLM --> GPU[Isolated CUDA worker]
  LLM --> API[Optional remote API]
  APP --> DATA[Local workspaces and conversations]
```

The Rust core is independent of Tauri. A stable Rust SDK and future Kotlin/Swift, Dart and C# integrations for local AI in mobile and embedded applications are planned; see [ROADMAP.md](ROADMAP.md).

## Installation and usage

Windows x64 is the primary target. Download the verified [SynaptiQ v0.1.0 Windows x64 ZIP installer](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/download/v0.1.0/SynaptiQ-v0.1.0-Windows-x64.zip) (519 MiB), or view the [release notes](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/tag/v0.1.0) and [SHA-256 checksums](https://github.com/AhmetKanyilmaz/SynaptiQ/releases/download/v0.1.0/SHA256SUMS.txt). An NVIDIA driver is required for CUDA; users do not need the CUDA Toolkit. CPU-only operation requires no GPU. The tested laptop had 16 GB RAM and a GTX 1650 with 4 GB VRAM; model, context and available memory determine actual requirements.

After installation, select or explicitly download a GGUF model and an embedding model for document search. Add files, wait for indexing, and use document or automatic chat mode. Click citations to inspect available evidence. General chat does not require document retrieval. Initial downloads need network access; local inference can run offline afterwards.

## Measured performance

On Intel i5-10300H, 16 GB RAM and GTX 1650 4 GB with Qwen3-4B-Q4_K_M, recorded warm provider medians were:

| Backend | Generation | First visible text |
| --- | ---: | ---: |
| Portable CPU | 0.66 tokens/s | 71.10 s |
| AVX2 CPU | 6.56 tokens/s | 2.95 s |
| CUDA, 37/37 layers | 41.95 tokens/s | 0.47 s |

These results depend on hardware and workload and are not a controlled comparison with other products. See [TESTING.md](TESTING.md) for methodology, variation, memory and cancellation measurements.

## Building from source

Developers need Rust 2024, Cargo, Node.js/npm, CMake, C++ and libclang. Windows builds need compatible MSVC; the CUDA worker uses the pinned CUDA 12.8 toolchain described in [RELEASE.md](RELEASE.md). CUDA SDKs are not required for CPU-only builds. End users do not need these development tools.

```powershell
cargo check --workspace --locked
cargo test --workspace --locked
cd apps/desktop
npm ci
npm run typecheck
npm test
npm run tauri -- dev
```

Native runtime staging, installer builds and audits require the additional steps in [RELEASE.md](RELEASE.md).

## Licenses

The project is [Apache-2.0](LICENSE). Native inference notices are in [native-inference.txt](apps/desktop/src-tauri/licenses/native-inference.txt); NVIDIA runtime notices accompany the CUDA package. Model licenses are separate and must be reviewed before use or redistribution.
