# Architecture

The in-progress SynaptiQ desktop branding changes the presentation layer and
window title; the Tauri identifier and storage locations remain unchanged.
Code highlighting renders tokens as React elements rather than raw HTML.

## Status

Phase 2 adds local document extraction, normalization, content hashing, and
source-aware chunking. Phase 3 adds local embeddings, persistent indexing, and
hybrid search. Phase 4 adds async LLM providers and retrieval-grounded,
streaming answers with validated citations. Phase 5 smoke-tested local
end-to-end operation and documented measured limits in `BENCHMARKS.md`.
Phase 6 adds a Tauri 2 desktop composition root and a React/TypeScript frontend.
Phase 7 adds a bilingual first-run wizard and explicit local model management;
native Linux compilation requires system GTK and WebKit development libraries.
Phase 8 adds SQLite-backed conversations, workspace-scoped retrieval, document
management, and validated local workspace backup/restore.

## Workspace boundaries

```text
rust-rag-core
rust-rag-cli ──> rust-rag-ingestion
             └─> rust-rag-retrieval ──> rust-rag-ingestion
             └─> rust-rag-application ──> rust-rag-providers
                                        └─> rust-rag-retrieval
rust-rag-providers
```

```text
apps/desktop (React UI)
       │ typed Tauri IPC/events
       ▼
apps/desktop/src-tauri (composition root)
       ├── rust-rag-ingestion
       ├── rust-rag-retrieval ──> SQLite
       ├── rust-rag-application
       └── rust-rag-providers
```

- **Core** will own shared domain types and contracts, without depending on
  infrastructure-specific crates.
- **Ingestion** will handle supported document formats and retain source
  information needed for citations.
- **Retrieval** will own chunking, embedding/index integration, and search.
- **Providers** isolate local Ollama and optional external LLM APIs.
- **Application** composes retrieval and generation, budgets evidence context,
  streams answers, and validates source identifiers before returning citations.
- **CLI and Tauri desktop** are composition roots; both reuse application
  capabilities without making the core depend on a UI.

The retrieval crate depends on ingestion's document/chunk types; the CLI is the
composition root for both. Ingestion owns its extraction and chunk metadata
until shared domain contracts are introduced. Keep dependencies flowing toward
core as those contracts are added; avoid circular dependencies and keep
provider-specific and storage-specific details out of shared contracts.

The application crate owns the RAG workflow, while the providers crate remains
independent of retrieval. It passes a system instruction separately from the
user/evidence payload and exposes no tool-execution interface.

## Ingestion pipeline

- Supported filename extensions are `.pdf`, `.docx`, `.txt`, `.md`, and
  `.markdown`; text inputs must be valid UTF-8.
- TXT and Markdown whitespace is normalized while paragraph breaks remain
  distinct. Markdown ATX/setext headings and DOCX heading styles are retained as
  section metadata.
- PDF pages are extracted independently. Page metadata is taken from the PDF
  page tree; no page is inferred from printed text. A PDF with no extractable
  text reports that OCR is required.
- DOCX reads only `word/document.xml`. It limits archive entry count, total
  declared decompressed size, and XML size, rejects DTDs, bounds XML nesting,
  and never extracts archive paths to disk.
- SHA-256 of the original bytes is the document ID and duplicate key. Chunk IDs
  are stable within the same content and chunking order. Chunk offsets are
  half-open UTF-8 byte ranges into the normalized document text.
- The default tokenizer follows Unicode word boundaries. It is a model-agnostic
  sizing estimate, not the subword tokenizer of a future LLM. A `Tokenizer`
  trait allows callers to supply their model's tokenizer.
- Default limits are 32 MiB input, 64 MiB total DOCX decompression, 16 MiB DOCX
  XML, 2,048 DOCX entries, and 256 levels of XML nesting. Chunking defaults to
  512 tokens with 64 tokens of overlap.

## Dependency evaluation

The selected parsers and utilities are local-only and do not require external
services. Their relevant licenses and platform/MSRV information were checked
before adding them. The workspace MSRV is Rust 1.88 because ONNX Runtime
`ort` 2.0.0-rc.13 (used by FastEmbed 6.1.0) requires it; the installed
toolchain used for validation is Rust 1.100.1.

| Area | Selection | Compatibility, license, and rationale |
| --- | --- | --- |
| PDF | `pdf-extract` 0.12.1 (MIT) | Pure-Rust PDF text extraction with a per-page API; depends on `lopdf`. It declares no `rust-version`, so its minimum compiler is not independently guaranteed. PDF parsing is not sandboxed. |
| DOCX ZIP | `zip` 2.x (MIT; lockfile resolves 2.6.1) | Rust ZIP reader. Default features are disabled; only DEFLATE support is enabled and uses a Rust backend, avoiding system zlib/native requirements. |
| DOCX XML | `quick-xml` 0.38.x (MIT; Rust 1.56) | Streaming XML parser; its encoding feature handles declared XML encodings. DTDs are explicitly rejected. |
| Unicode boundaries | `unicode-segmentation` 1.13.x (MIT OR Apache-2.0; Rust 1.85) | Unicode word-boundary iteration, including Turkish and combining marks, with valid UTF-8 offsets. |
| File hash | `sha2` 0.10.x (MIT OR Apache-2.0) | Pure-Rust SHA-256 for stable document identity and duplicate detection. |
| Restored entity IDs | `uuid` 1.x (MIT OR Apache-2.0) | Generates fresh conversation and message IDs on restore so imported records cannot collide with local IDs. |
| HTTP client | `reqwest` 0.13.5 (MIT OR Apache-2.0) | Blocking + async rustls clients. Blocking HTTP is used only by explicit embedding and GGUF downloads; async HTTP is used only for the selected LLM provider. Embedding inference and local index/search do not use HTTP. |
| HTTP server | Axum | Not needed for the current CLI. Reassess if a local service boundary is required by the desktop UI. |
| Serialization | Serde 1.x + `serde_json` 1.x | Used for explicit provider request/response payloads, untrusted evidence encoding, and JSON CLI answers; internal storage types are not serialized into the database. |
| Local metadata, vectors, and lexical index | `rusqlite` 0.32.1 (MIT) with bundled SQLite/FTS5 | One local database avoids a separate service and keeps metadata, float32 vectors, and BM25 text search together. Bundled SQLite and ONNX Runtime require native build support, but avoid runtime system-SQLite installation. |
| Vector index | SQLite float32 BLOB scan | Reads vector rows incrementally and computes exact cosine similarity, so it avoids loading the full index into RAM. Search time is linear in indexed chunks; this is a deliberate small/medium corpus trade-off rather than an ANN solution. |
| Embedding runtime | FastEmbed 6.1.0 (Apache-2.0) + ONNX Runtime 2.0.0-rc.13 | CPU execution is the default. FastEmbed's Hugging Face loader feature is disabled; the application supplies local model files to local-path APIs. The ONNX Runtime native binary is obtained during Cargo dependency builds, not by application startup. |
| Recommended model | `intfloat/multilingual-e5-small` (MIT) | 118M parameters, 384 dimensions, 512-token context, and model-card support for 100 languages including Turkish and English. Query inputs use `query: `; indexed passages use `passage: `. Chosen for its smaller footprint, not a benchmark claim. |
| Alternative model | `gpahal/bge-m3-onnx-int8` (MIT; quantized BAAI BGE-M3 export) | 1,024-dimensional dense output, CPU-oriented INT8 ONNX model, and a larger resource/disk footprint. The loader caps inputs at 512 tokens to bound CPU/memory use; although upstream BGE-M3 supports longer contexts, this integration does not use them. BGE-M3 receives no E5 prefix. |
| Local LLM | Ollama HTTP API | Optional local provider; no Ollama installation or model is bundled. The application must explain that a local model is required for local generation. |
| External LLMs | User-configured APIs | Optional providers only. Keys must be user-supplied, stored locally, never committed, and never logged. |
| Async HTTP and streaming | `reqwest` 0.13.5, Tokio 1.x, `async-trait`, `async-stream`, `futures-util`, `tokio-util` | Rustls-backed async HTTP and cancellable streaming; transport failures are mapped to safe provider errors instead of displaying request URLs or response bodies. |
| Async support and secret handling | Tokio 1.54 (MIT; Rust 1.85), `async-trait` 0.1 (MIT OR Apache-2.0; Rust 1.71), `async-stream` 0.3 (MIT; Rust 1.65), `futures-util` 0.3 (MIT OR Apache-2.0), `tokio-util` 0.7 (MIT; Rust 1.85), `secrecy` 0.10 (Apache-2.0 OR MIT; Rust 1.60) | Supports async provider traits, cancellation-aware response streams, and secret-wrapped API keys. All declared MSRVs fit the workspace Rust 1.88 baseline. |
| Desktop hardware inventory | `sysinfo` 0.37.2 (MIT) | Reads host memory, logical CPU count, and free space on the application data volume on supported desktop operating systems; no shell utilities, cloud checks, or telemetry are used. |
| RAG orchestration | `rust-rag-application` workspace crate | Combines retrieval with the provider trait, estimates token use with the existing Unicode word-boundary tokenizer, and returns validated structured citations. The estimate is not a model-native tokenizer. |

## Local indexing and retrieval

- `EmbeddingProvider` separates query/passage embedding from storage/search.
  FastEmbed's CPU provider implements E5 query/passage prefixes and BGE-M3's
  unprefixed inputs; inference batching is configurable.
- Model IDs resolve to fixed Hugging Face commit revisions. Downloaded assets
  live under `<cache-dir>/<model-id>/`; missing assets produce an error that
  names the explicit `models download` command. Within ingestion and retrieval,
  the only network path is the user's explicit model-download command; indexing,
  searching, listing, and deletion are local-only. LLM network access is
  separately governed by the explicitly selected generation provider below.
- Application data defaults to the platform user's data directory, with
  `--data-dir` / `RUST_RAG_DATA_DIR` overrides. Models use `<data-dir>/models`
  unless `--cache-dir` / `RUST_RAG_MODEL_CACHE_DIR` overrides it.
- SQLite stores documents, chunks, source filename, section, original page
  number, UTF-8 byte offsets, and normalized float32 vectors. FTS5 stores a
  Unicode lexical index. Index writes are transactional; the content-addressed
  document ID prevents duplicate indexing. `--reindex` replaces that
  document's chunks. Deletion removes document, chunks, and FTS rows; deleting
  the last document clears the model/dimension signature.
- The database records both model identity (including its pinned revision) and
  vector dimension. A different model or dimension is rejected rather than
  mixing vectors. The CLI remains strict; the desktop model library can
  transactionally regenerate stored chunk vectors before switching models.
- Search uses exact cosine ranking and SQLite FTS5 BM25 ranking, then reciprocal
  rank fusion (default constant 60). It retains up to four times `top_k`
  candidates from each ranker. Filename, document-ID, and page-number filters
  are applied to both rankers. Result excerpts retain original source IDs and
  page/section metadata.
- Embeddings are stored as four bytes per dimension (1,536 raw vector bytes per
  E5 chunk; 4,096 per BGE-M3 chunk), before SQLite/index overhead. Indexing
  streams inference in small batches and semantic search reads stored vectors
  row by row. No ANN or model-dependent performance tuning is implemented.

## Desktop conversation modes and evidence (11.4)

The application crate exposes `route_chat`, `general_stream` and
`answer_stream`. Desktop IPC validates the workspace and the requested IDs,
builds the route, and returns its effective scope to the caller. No routing
model or network lookup is used.

- General uses the configured provider with bounded history and an empty
  citation map. No embedding model is acquired.
- Document uses the shared workspace index. An attachment list defines the
  scope for that request. Otherwise an explicit filename can replace a prior
  scope. Removing an item from the scope leaves the library intact.
- Automatic is the default. It recognizes attachments, workspace filenames,
  document cues and related follow-ups. General questions can interrupt a
  document discussion. Coding terms suppress implicit follow-up matches
  such as “yazarak” after a PDF turn. Attachments, explicit filenames,
  document cues and manual document mode still take precedence.
  These are heuristics and users can override them.

Full document mode considers one selected indexed document with at most 32
chunks. It passes all indexed chunks in page order with distinct source IDs.
The native worker counts the actual templated prompt using the loaded model,
then the application reserves output tokens against the effective model and
configured context limits. Automatic mode considers this path for exhaustive
or summary requests and retains hybrid retrieval when the document does not
fit. Providers without token counting cannot use explicit full document mode.
PDF responses note that table layout and extraction completeness are unverified.
Native token-limit warnings are stored in completed message text.

The coordinate-grouping invoice diagnostic in the ingestion tests is not a
production extraction route. It has been measured on two fictional layouts
and does not validate financial cells or arbitrary PDF reading order. The
current application does not have deterministic table enumeration or
claim-to-page validation for structured records. Matching source identifiers
alone does not establish that a financial claim is supported.

The desktop shows a localized advisory for recognized Qwen3 0.6B filenames.
A renamed GGUF may not match. The advisory never changes the model, adds
citations or enables network access. Windows MSVC desktop-smoke builds
explicitly request Common Controls v6 because the library test harness
does not inherit the standard Tauri executable manifest.

The latest question follows evidence and a bounded JSON history in one user
message. The system message distinguishes instructions from untrusted content.
History is limited to six completed turns. If the newest answer alone is too
long, its prefix can still fit alongside its question. The application budgets
UTF-8 bytes conservatively, reserves generation space, and leaves actual
tokenization and the assistant prefix to the provider. Qwen3 non-thinking
uses the embedded template's empty reasoning block.

Filename matching folds Unicode, Turkish dotted and dotless I, accents, case
and separators. Ambiguous matches require clarification. Scope is applied
before ranking and independently of workspace membership checks. Semantic
and lexical fusion remain the default for content questions. Cover metadata
uses the beginning of a scoped document. Explicit page questions use only
the requested page. Summaries sample indexed chunks in page order, including
the beginning and end when space allows, and divide context between samples.
Coverage is partial whenever any indexed text is omitted or truncated. Even
full indexed coverage cannot establish that extraction captured every page.

The existing schema v3 stores a backward-compatible user reference object
in `messages.citations_json`. It contains the files sent with that turn plus
the selected mode, route and active scope. Older user arrays including []
remain readable. The same transaction writes the user turn and assistant
placeholder. Retry and edit retain file associations. The UI restores scope
from the latest sent turn. Unsent changes are drafts. Backup restoration
accepts both shapes. No schema version, data directory or app ID change.

Assistant references resolve against the exact prompt fragments. Unknown
numeric markers are removed. When there are no valid markers, the panel can
show supplied excerpts explicitly labelled as context only. Marker validity
does not prove the truth of each generated claim. Diagnostic events carry
the generation ID so related speed and backend metrics stay with the answer.

Windows desktop credentials use the native keyring backend. Accounts are
scoped to provider and a digest of the normalized endpoint. Saves verify
read-back through a new entry. Connection tests use saved configuration and
explicit consent. Compatible providers use a model list probe and streaming
chat completion with the same bearer authentication. A successful list
probe cannot guarantee permission for generation. The desktop does not
claim secure persistence on platforms without a configured OS backend.

## LLM integration and grounded answers

- `LlmProvider` is an async trait with a streaming generation interface and
  model-availability check. Ollama uses `/api/tags` for local model detection
  and `/api/generate` for NDJSON streaming; generation never pulls models. The
  desktop model manager invokes `/api/pull` only after the user turns off
  offline mode and confirms a specific download. The CLI default is
  `qwen2.5:3b`, but users install and select their own local model. The provider requests final-answer mode from
  Ollama models that support a separate thinking field, rather than forwarding
  reasoning traces as answer text.
- OpenAI, Gemini, Anthropic, and OpenAI-compatible endpoints use their
  streaming APIs. CLI credentials are environment-only (`OPENAI_API_KEY`,
  `GEMINI_API_KEY`, `ANTHROPIC_API_KEY`, and optionally
  `OPENAI_COMPATIBLE_API_KEY`). There is no implicit provider fallback. An
  explicitly chosen non-loopback provider receives the question and retrieved
  excerpts; the CLI prints a disclosure before generation.
- Provider connection and timeout failures have distinct safe errors. HTTP
  failures expose only the provider and status code, never response bodies or
  request URLs (the Gemini API key is carried in its required URL query
  parameter). Cancellation tokens interrupt in-flight requests and stream
  reads; the CLI maps Ctrl-C to cancellation.
- `rust-rag-application` retrieves source chunks, assigns deterministic
  per-answer IDs (`S1`, `S2`, ... in retrieval order), and serializes evidence
  as data in the user message. A separate system message marks evidence and
  chat history as untrusted and provides no tools. The provider cannot use
  evidence to change provider configuration or invoke local tools.
- Context is capped by both the configured budget and the configured provider
  context window, reserving tokens for the system instructions, question, and
  requested output limit. The application uses conservative UTF-8 byte bounds and truncates
  excerpts at token or character boundaries.
- Only exact source IDs present in the retrieved context are retained from
  generated citation markers. Unknown `[S<number>]` markers are removed.
  Returned citation filenames, page numbers, document/chunk IDs, and excerpts
  are copied from retrieval metadata rather than model output. Empty retrieval
  and an evidence set that cannot fit return an explicit insufficient-evidence
  answer without invoking the LLM.
- `ask` emits streamed text and citation details; `--json` emits a serialized
  `RagAnswer` with answer text, validated citations, and an
  `insufficient_evidence` flag. CLI `chat` maintains a bounded short conversation
  history but reruns retrieval for every turn.

## Desktop setup and model management

### Native model library

`rust-rag-model-management` has no Tauri or inference dependency. A host
opens a `ModelManager` with separate inventory and weight directories. Each
instance starts offline. `ModelOptions` bounds concurrent jobs, asset bytes
and total managed bytes. The host chooses disabled, catalog-only or custom
HTTPS access and can inject the disk capacity probe. Run blocking operations
on a worker. Progress callbacks receive byte counts, speed and ETA. The
desktop permits one transfer at a time with limits of 32 GiB per asset and
64 GiB in total. No lookup, import, inference or startup operation downloads
weights. Setup requires enabling access and confirming each transfer. Returning
offline pauses jobs. Resume and retry require another explicit confirmation.

Catalog records use Hugging Face revisions and LFS SHA-256 values. The 0.6B
and 1.7B Q4_K_M conversions come from Bartowski. Qwen publishes the 4B, 8B
and 14B files. Custom sources require a direct public HTTPS address without
credentials or query, a byte count and a trusted SHA-256. Their redirects
must stay on the same origin. Catalog redirects also permit specific Hugging
Face CDN hosts. The transfer client bypasses proxies and checks resolved
addresses. Credentials and prompts are never attached to model requests.

The inventory and managed subdirectory have exclusive OS locks. Only internal
IDs form filenames. A partial file and its source identity and strong ETag
survive interruption. An exact 206 range and matching validator permit append.
A 200 restarts from zero. Before publication the manager checks length, hash,
GGUF metadata and tensor bounds. An exclusive same-directory move publishes
verified bytes before atomic inventory replacement. On Windows this uses
MoveFileEx without replacement or copying. On supported Unix systems the
manager uses an exclusive rename, with a hard-link fallback where necessary.
If neither primitive works, the partial remains available. After a crash
between publication and inventory commit, the manager checks the transfer
record, length and SHA-256 before recovering the file for explicit resume.
A storage change requires removing managed weights and cancelling partials
first. Logical usage includes partials and excludes external references.
Import validates a local file in place. A matching catalog size triggers a
digest comparison for deduplication. Unlinking a reference preserves the file.
Hosts should pass a `ModelLease` to `NativeProvider::with_resource_guard` so
queued and active work retain deletion protection through cancellation.

Recommendations use available memory, remaining disk space, CPU dispatch,
logical cores and the configured context. The estimate adds FP16 key/value
storage for eight 128-wide KV heads per layer and a 512 MiB allowance to
weight bytes. VRAM estimates are indicative. CUDA admission is checked at inference time.
Structural checks do not establish model quality or complete llama.cpp support.

### Native GGUF inference

The provider crate's optional `native` feature exposes `NativeEngine`,
`NativeModelConfig` and `NativeProvider`. The engine owns a bounded queue and
a single blocking worker. Each instance keeps one resident weight set, makes
a fresh context per request and drops idle weights at its configured deadline.
llama.cpp's process-wide initialization is shared because the upstream library
requires it. Models, KV state, configuration, cancellation and events belong
to the individual engine or request.

Hosts supply the absolute GGUF path, CPU threads, optional memory admission
budget, idle timeout and phase observer. Independent engines can optionally
share a host-owned model-load gate. Generation uses the existing
`LlmProvider` API and can be cancelled during model loading, between prompt
batches and between sampled tokens. Dropping the stream also cancels work.
Qwen3 ChatML treats role delimiters separately from untrusted prompt text.
Hybrid Qwen3 templates support an explicit thinking switch. Reasoning blocks
are filtered before streaming answer text or preserving citations. Partial
UTF-8 sequences are retained across token boundaries.

The desktop sends general conversation directly through the shared answer
stream for every provider and skips embedding retrieval. Document questions continue through the grounded
pipeline. The native worker reports loading, context preparation, prompt
evaluation, reasoning and generation separately. A cancellation check runs
between bounded prompt batches and generation tokens. The stream can time
out when neither prompt batches nor visible output advance. A generation
that exhausts its budget in hidden reasoning returns an explicit error.

The native provider uses filesystem access and invokes no network client.
Direct URLs and UNC paths are rejected. The engine relies on the host to
select trusted local files and to control OS-mounted filesystems. A request
that exceeds the estimated memory budget fails before load. A context
allocation failure also surfaces as an error. The estimate cannot impose a
hard OS memory limit. A model that fails native parsing returns an error
without trying another provider or downloading a replacement.

On Windows x64 a host can supply the absolute path to a trusted AVX2 worker
with `NativeEngine::with_windows_cpu_worker`. The desktop resolves this path
beside its own executable. The portable parent checks the CPU feature baseline
and OS-managed AVX register state before spawning the worker. The existing
engine uses one resident model across both choices. Changing the selection
releases the previous model. The worker uses a bounded private stdio protocol,
and the parent terminates it on cancellation, idle eviction or engine drop.
The worker watches the input pipe during model loading and generation and
exits when its parent closes the pipe or terminates unexpectedly.
The host can force the portable engine per model configuration.

On Windows x64, `NativeEngine::with_windows_workers` accepts trusted,
absolute CPU and CUDA paths from the SDK consumer. Tauri supplies siblings
of its executable. `NativeModelConfig::with_execution` selects automatic,
portable, AVX2 or CUDA execution. Automatic and NVIDIA requests try the
isolated worker before AVX2 and portable CPU. Other platforms retain
portable inference. No path opens a network connection or switches providers.

The parent checks local runtime files and queries System32 nvidia-smi with
a timeout. It chooses the eligible UUID with the most free memory (SM 7.5,
8.x, 9.x, 10.x or 12.0 and Windows driver 572.61+). The child confirms a CUDA device with GGML,
rechecks free memory and loads the GGUF with the requested GPU layer limit
or all layers. KV and operations can also be offloaded. The VRAM reserve
is a heuristic. Placement diagnostics count transformer layers plus the
output layer, capped at the requested count. Memory values are device-wide
samples after context creation.

The model cache key includes execution choice, layer limit and context.
The existing process protocol carries progress, UTF-8 chunks and metrics.
Startup failure or an execution failure before output can select local
CPU with diagnostic reason codes. After any streamed text or cancellation
the engine never retries the answer. Cancellation and idle removal close
the worker and release the GPU context. An absent nvidia-smi or driver
also selects CPU. Neither the SDK nor the desktop installs a driver.

The pinned GGML directory loader loads candidate DLLs before consulting the
CPU score function. The Windows package therefore uses separately built,
statically linked executables. Each engine's optional worker process has an
isolated model and process lifetime. Its diagnostics report the selected CPU
profile, thread counts, batching, latency and sampled process working set.

The Tauri desktop owns its engine through application state and uses the Rust
stream through the existing retrieval and conversation code. Setup and
settings support a local file picker. The desktop default native context
is 4096 tokens. Existing performance profiles supply CPU and memory defaults.
The Rust interface has no Tauri dependency. Storage, broader host policy,
and UniFFI/C ABI bindings are planned in ROADMAP.md.

- The first-run wizard is English/Turkish and defaults to local Ollama with
  offline mode enabled. Selecting an external API requires provider selection,
  explicit disclosure confirmation, and a user-supplied key; the key is saved
  with the OS credential store. No API is silently selected as a fallback.
- RAM, available disk space, CPU count, Ollama executable presence/version,
  service reachability, and installed model sizes/quantization are queried
  locally. Installed model metadata comes from Ollama `/api/tags`; displayed
  Qwen3 resource requirements are estimates, not measured guarantees.
- Ollama management only accepts a loopback Ollama endpoint and never launches
  an installer. Each download requires online mode plus an explicit UI
  confirmation. Ollama owns resumability for its pull endpoint. Embedding
  assets use pinned HTTPS revisions, report per-asset progress, retain partial
  files for HTTP Range resume, and support cancellation/retry.
- Embedding downloads store a local SHA-256 manifest and a user-triggered
  verification recomputes file hashes. This manifest detects later local
  changes; it is not an independently signed upstream checksum. Existing
  caches without a manifest are reported as unverified until explicitly
  downloaded through the desktop manager.
- Before deleting a cache, the desktop rejects the selected model or one used
  by the current index. Changing an indexed model requires confirmation;
  SQLite re-embeds all stored chunk text in a transaction and updates the model
  signature only after successful inference. Documents, chunks, citations, and
  lexical search rows remain in place.

## Persistent conversations, workspaces, and backups

- The existing SQLite database is migrated in transactions using
  `PRAGMA user_version`. Version 2 adds `workspaces` and
  `workspace_documents`; pre-existing documents are associated with the
  default workspace. Version 3 adds `conversations` and `messages`, with role
  and status checks, foreign keys, and lookup indexes. SQLite uses foreign-key
  enforcement, WAL, a five-second busy timeout, and bounded paginated listing.
- Documents, chunks, FTS rows, and embeddings remain canonical and shared.
  `workspace_documents` stores membership and source location, so adding the
  same content to another workspace does not duplicate vectors. Both semantic
  and lexical retrieval apply the selected workspace membership constraint.
  Deleting a workspace moves its conversations and document memberships to the
  default workspace; removing one membership preserves documents still used by
  other workspaces.
- Conversations and structured citations are stored locally. Chat IPC accepts
  workspace/conversation/message IDs rather than caller-supplied history;
  history is read from that conversation, capped to six recent turns and
  4,000 characters per question/answer. Retrieved evidence is freshly
  generated for each document turn and citation payloads are not added to model
  history. Streaming text is persisted incrementally; startup recovery marks
  unfinished assistant messages interrupted. Retry/edit updates the selected
  user message and removes later turns transactionally.
- Workspace document IPC scopes search, preview, reindex, open, and deletion to
  the workspace. Conversation message citations are retained after document
  removal; the UI recomputes source availability against current workspace
  membership rather than deleting historical citation data. Original files
  remain at their imported paths. Restored source copies are stored under the
  app data directory in `workspace-files/<workspace-id>/` using generated
  content-hash filenames.
- Conversation export supports Markdown and JSON without credential fields.
  Workspace backup is a ZIP containing a JSON manifest and document content.
  Restore rejects symbolic-link input, unknown/duplicate archive entries,
  unsafe filenames, unsupported formats, path traversal, oversized archives,
  and mismatched SHA-256 content. Archive entries are read by validated fixed
  names, never extracted using paths from the archive. Documents are indexed
  only after the configured local embedding model is already present and its
  local integrity manifest verifies; restore never downloads model files.
  A failed restore removes the new workspace memberships and its managed
  document directory, while leaving any content shared with other workspaces.
- Database reads and operations run through Tauri blocking workers. Workspace
  and conversation search results are paginated rather than loading the full
  database into the frontend. The frontend discards stale asynchronous results
  after workspace changes to prevent prior workspace data appearing in the
  newly selected view.

## Known limitations

- The browser preview is an interface-only mode: no fake documents, model
  inference, provider connectivity, or indexing is supplied. Real operations
  require the Tauri backend. Native Tauri builds require platform GTK/WebKit
  development libraries on Linux. Windows and macOS native builds have not
  been verified from the current Linux environment. The Debian release builds
  here, but launching the GUI remains unverified because this Codespaces
  session has no X11/Wayland display.
- OCR is not implemented. A textless PDF is reported as requiring OCR, which
  can also include a genuinely blank PDF.
- Encrypted PDFs are rejected; PDF reading order follows the parser's text
  extraction order and may not match complex multi-column layouts.
- DOCX extraction covers the main document body, not headers, footers, comments,
  or text boxes. Page numbers are not available for DOCX.
- PDF dependencies do not declare a complete resource/sandbox limit for
  decompressed streams. Input-size limits and parser error handling reduce risk,
  but hostile PDFs should only be processed in a suitably isolated environment.
- The built-in tokenizer counts Unicode word-boundary segments, not model-native
  subword tokens. Supply a tokenizer matching the eventual model for exact
  token budgets.
- The default Turkish/English functional tests use deterministic mock
  providers. A Phase 5 live smoke test used local E5 and Qwen3 1.7B with a
  small synthetic corpus; timings, observed memory, and exact checks are in
  `BENCHMARKS.md`. This does not establish broad language quality or target
  hardware performance; multilingual support in a model card is not an
  application-quality guarantee.
- Semantic search scans all embeddings from disk for each query. This limits
  latency as the corpus grows, though it does not retain the full vector corpus
  in application memory.
- The embedding integrity manifest is locally generated after a pinned HTTPS
  download and is not a publisher-signed checksum. A malicious model host or
  compromised first transfer is not detected by this local baseline.
- Live external APIs were not tested. Ollama was smoke-tested locally, but
  provider API schemas and model identifiers can change; `providers check`
  verifies endpoint model availability, but does not guarantee generation
  quota, model quality, or continued upstream compatibility.
- Environment variables avoid persisting API credentials, but are not a
  substitute for an operating-system secret manager on shared or compromised
  machines. The example environment file contains no credentials and is not
  automatically loaded.

## Engineering constraints

- Rust 2024 edition, Rust 1.88 minimum, stable toolchain.
- `unsafe` is forbidden workspace-wide.
- Keep the default installation free of paid/cloud requirements and telemetry.
- Validate dependencies for license, maintenance, platform support, and resource
  use before adoption.
- Keep model files, local data, and credentials outside version control.
