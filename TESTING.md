# Testing

The default test suite is local and deterministic. It uses mock providers and
does not require downloaded models, Ollama, API credentials, or network access.

## Workspace checks

Run these commands from the repository root:

```sh
cargo fmt --all -- --check
cargo check --workspace --all-targets
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --workspace --release
git diff --check
```

`cargo fmt --all` can be used instead of the format check to apply formatting.
The Phase 7 baseline passed 72 Rust tests (the separate E5 model-dependent
test was ignored), 9 frontend tests, workspace checks, Clippy, frontend
production build, and native Tauri Debian packaging. Phase 8 validation for
this implementation passed `cargo fmt --all -- --check`,
`cargo check --workspace --all-targets`,
`cargo clippy --workspace --all-targets -- -D warnings`, and
`cargo test --workspace` (76 passed, one E5 model-dependent test ignored).
Frontend typecheck, lint, all 12 tests, production build, and the native Linux
Debian package build also passed. The production JS chunk is 502.46 kB and
triggers Vite's 500 kB advisory. Full workspace commands that
compile the Tauri crate need the Linux system packages below; before installing
them, use:

```sh
cargo check --workspace --exclude rust-rag-desktop --all-targets
cargo clippy --workspace --exclude rust-rag-desktop --all-targets -- -D warnings
cargo test --workspace --exclude rust-rag-desktop
cargo build --workspace --exclude rust-rag-desktop --release
```

## Desktop application

Install Node.js and npm, then run the frontend checks from the repository root:

```sh
npm --prefix apps/desktop ci
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run lint
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

To preview the interface in a browser/Codespaces without a native webview:

```sh
cd apps/desktop
npm ci
npm run dev:preview
```

Vite listens on `0.0.0.0:1420` for preview. `.devcontainer/devcontainer.json`
marks the forwarded port private. The preview banner is intentional; its typed
bridge refuses inference, indexing, provider checks, and secret storage, rather
than silently returning mock results.

To run the real desktop backend, use `npm run tauri dev` in `apps/desktop`.
To produce a native Linux Debian package from the repository root, run:

```sh
npm --prefix apps/desktop run tauri -- build --bundles deb
```

Linux native builds require GTK 3 and WebKit2GTK development headers. On
Debian/Ubuntu, install:

```sh
sudo apt install build-essential curl file libayatana-appindicator3-dev \
  libgtk-3-dev librsvg2-dev libssl-dev libwebkit2gtk-4.1-dev libxdo-dev \
  patchelf wget
```

The Tauri Rust dependency chain requires both GTK 3 (`gdk-3.0`) and WebKit2GTK
(`webkit2gtk-4.1`). The current Codespaces environment initially lacked those
development packages; after installing them, desktop compilation, workspace
checks, Clippy, and tests passed. Windows and macOS native builds remain
unverified from this Linux host. This Codespaces session has no X11 or Wayland
display, so the bundled GUI was built and inspected but not launched
interactively. The verified Debian package is
`target/release/bundle/deb/rust-rag_0.1.0_amd64.deb`; keep the npm Tauri API and
plugin packages aligned with the corresponding Rust crate minor versions so
the Tauri CLI version check passes.

## Phase 7 model setup and management

The deterministic suite verifies the bilingual setup flow, explicit download
confirmation, loopback-only Ollama management, model-name validation, Ollama
metadata parsing, resumable HTTP Range transfers against a local test server,
SHA-256 manifest corruption detection, and re-embedding with a mock provider:

```sh
cargo test -p rust-rag-retrieval
cargo test -p rust-rag-desktop --lib
npm --prefix apps/desktop test
```

No model weights are needed for these checks. The desktop wizard reads host
memory/CPU/disk and local Ollama status; the model library renders model size,
parameter count, and quantization from the local Ollama tags response. Qwen3
1.7B, 4B, and 8B memory figures are approximate recommendations, not guaranteed
runtime requirements.

To try a real model download manually, finish setup, turn off offline mode in
Settings, open Models, and confirm the download. Ollama pulls are sent only to
a loopback Ollama service; Ollama itself contacts its model registry. Embedding
downloads use pinned HTTPS model assets, show per-file progress, preserve
partial files for Range resume where supported, and can be cancelled/retried.
The SHA-256 manifest is calculated from the downloaded local files and detects
subsequent changes; it is not a signed upstream checksum. Automated validation
does not download real model weights or contact model registries.

## Phase 8 persistence and workspace tests

The desktop unit tests create a temporary SQLite database and ZIP fixture,
then verify a document and conversation restore with a deterministic mock
embedding provider. They also verify cancelled-message status, timestamp and
structured-citation preservation, content hashes, and rejection of an unsafe
archive entry. These tests do not load or download model weights. Retrieval
tests cover transactional migrations, legacy-document association, workspace
isolation in semantic and lexical search, content sharing, message persistence,
editing/truncation, and case-insensitive document format filters.

Run the focused checks from the repository root:

```sh
cargo test -p rust-rag-retrieval --test retrieval
cargo test -p rust-rag-desktop --lib
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run lint
npm --prefix apps/desktop test
npm --prefix apps/desktop run build
```

In the desktop UI, the active workspace scopes chat and document operations.
The sidebar loads conversation summaries in pages of 50; workspace backup
contains indexed source files plus chat history, and restoring documents
requires the already-downloaded embedding model to pass its local integrity
manifest check. Conversation-only backups do not require an embedding model.
Exports contain citations but no API credentials.

## Local E5 smoke test

Download embeddings explicitly; normal indexing and searching do not download
models:

```sh
RUST_RAG_MODEL_CACHE_DIR="$HOME/.local/share/rust-rag/models" \
  cargo run -p rust-rag-cli -- models download multilingual-e5-small
RUST_RAG_MODEL_CACHE_DIR="$HOME/.local/share/rust-rag/models" \
  cargo test -p rust-rag-retrieval --test model_dependent -- --ignored
```

The ignored test checks Turkish and English retrieval with the real local E5
model. Point `RUST_RAG_MODEL_CACHE_DIR` at the cache used by the download
command.

## Live local Ollama smoke test

Install/start Ollama separately and pull a model no larger than the available
test budget. For example:

```sh
ollama pull qwen3:1.7b
OLLAMA_BASE_URL=http://127.0.0.1:11434 \
OLLAMA_MODEL=qwen3:1.7b \
RUST_RAG_MODEL_CACHE_DIR="$HOME/.local/share/rust-rag/models" \
  cargo run -p rust-rag-cli -- --data-dir ./test-data \
    index ./path/to/document.pdf

OLLAMA_BASE_URL=http://127.0.0.1:11434 \
OLLAMA_MODEL=qwen3:1.7b \
RUST_RAG_MODEL_CACHE_DIR="$HOME/.local/share/rust-rag/models" \
  cargo run -p rust-rag-cli -- --data-dir ./test-data \
    ask "What does the document say?" --provider ollama \
    --model qwen3:1.7b --json
```

Check `citations` in the JSON answer against the indexed source filename,
original PDF page (when available), and excerpt. The Ollama provider requests
final-answer mode for Ollama models that support separate thinking output; it
does not expose model thinking traces as answer text.

Use a separate, empty `--data-dir` to verify the insufficient-evidence result.
The answer should set `insufficient_evidence` to `true` and return no
citations. Deterministic tests additionally verify that this path does not call
the LLM.

## Offline verification

Download models and build the CLI before disabling networking. On Linux systems
that permit unprivileged network namespaces, run Ollama and rust-rag inside a
network namespace with loopback only:

```sh
unshare -Urn bash -c '
  set -eu
  ip link set lo up
  ! curl -fsS --connect-timeout 2 --max-time 3 https://example.com
  model_cache="$HOME/.local/share/rust-rag/models"
  ollama_models="$HOME/.ollama/models"
  export HOME=/tmp/rust-rag-ollama-offline-home
  mkdir -p "$HOME"
  export OLLAMA_HOST=127.0.0.1:11434
  export OLLAMA_MODELS="$ollama_models"
  export OLLAMA_NO_CLOUD=1
  ollama serve >/tmp/rust-rag-ollama.log 2>&1 &
  server_pid=$!
  trap "kill $server_pid; wait $server_pid || true" EXIT
  until curl -fsS http://127.0.0.1:11434/api/version; do sleep 1; done
  OLLAMA_BASE_URL=http://127.0.0.1:11434 \
  OLLAMA_MODEL=qwen3:1.7b \
  RUST_RAG_MODEL_CACHE_DIR="$model_cache" \
    target/debug/rust-rag --data-dir ./test-data \
      ask "What does the document say?" --provider ollama \
      --model qwen3:1.7b --json
'
```

This proves the local loopback flow can run without an external route after
setup; it does not test the explicitly invoked model-download commands. The
Linux namespace and `ip`/`curl` utilities are environment prerequisites. If
network namespaces are unavailable, use an equivalent host firewall rule and
verify that only loopback is permitted during the test.

## Phase 5 live smoke coverage

The Phase 5 smoke run indexed synthetic Turkish, English, PDF, and
prompt-injection examples; exercised provider availability, search, JSON RAG
answers, insufficient evidence, persistence, and deletion; and repeated the
end-to-end flow with external networking disabled. Measured timings, memory,
model sizes, exact answer checks, and limitations are recorded in
[BENCHMARKS.md](BENCHMARKS.md). These small fixtures are functional smoke tests,
not a broad quality or performance benchmark.

## Phase 9.3 performance settings coverage

Frontend checks, run from the repository root:

```sh
npm --prefix apps/desktop run typecheck
npm --prefix apps/desktop run lint
npm --prefix apps/desktop test
```

Typecheck and lint passed, and the full Vitest suite passed 18 tests across 7
files. New coverage:

- `PerformancePanel.test.tsx` verifies that unreadable memory, VRAM, and GPU
  values render as "Unknown", that low disk space raises a warning, that named
  profiles and validated custom overrides reach the apply callback, that
  out-of-range custom values are rejected without applying, that an idle
  embedding model can be released, and that Turkish labels and messages render.
- `bridge.test.ts` verifies the `apply_performance_profile` and
  `release_embedding_runtime` IPC payloads.

Rust checks for the desktop crate used a separate offline target directory on
the roomy `/tmp` volume because the root filesystem had about 1.2 GB free and no
cached `deps`:

```sh
cargo fmt --all -- --check
CARGO_TARGET_DIR=/tmp/rr-target CARGO_NET_OFFLINE=true cargo check -p rust-rag-desktop --tests
CARGO_TARGET_DIR=/tmp/rr-target CARGO_NET_OFFLINE=true cargo clippy -p rust-rag-desktop --all-targets -- -D warnings
CARGO_TARGET_DIR=/tmp/rr-target CARGO_NET_OFFLINE=true cargo test -p rust-rag-desktop --lib
```

`cargo fmt`, `cargo check`, and Clippy with `-D warnings` passed. The first
desktop unit-test link attempt in the clean target could not find the ONNX
Runtime library that `fastembed` resolves from `~/.cache/ort.pyke.io`; rerunning
with `ORT_LIB_LOCATION` pointing at the cached `libonnxruntime.a` linked
successfully. `cargo test -p rust-rag-desktop --lib` then passed 27 tests
(0 failed, 0 ignored), including the new settings persistence, invalid-override
rejection, and startup batch-size restoration tests. Release builds, model
downloads, benchmarks, commits, and pushes were not run.

## Phase 10.2 Windows installer runtime packaging

GitHub Actions run `48855416907` at `bb67ef4` produced an NSIS installer and
failed its runtime audit. The log confirms the static `onnxruntime.lib`
archive and four dynamic VC++ v14 imports in `rust-rag-desktop.exe`:
`MSVCP140.dll`, `MSVCP140_1.dll`, `VCRUNTIME140.dll`, and
`VCRUNTIME140_1.dll`. Commit `1ccd238` added app-local DLL staging and the
Windows resource overlay. The follow-up corrects the Visual Studio path lookup
and verifies the actual installer payload.

| Windows validation | Result |
| --- | --- |
| Run `bash .github/scripts/stage-msvc-runtime.sh` against local Visual Studio | Copied nine official AMD64 DLLs. Discovery worked through `vswhere` with a path containing spaces and through a versioned `VCToolsRedistDir`. |
| Audit uncompressed and solid-LZMA test NSIS installers with a small `/MD` x64 executable and the real redistributables | Both passed. 7-Zip extracted the payload and Visual Studio `dumpbin` supplied real PE imports through a local adapter for the workflow's `objdump` output. |
| Audit test installers with a missing, nested or modified DLL, embedded model weights, or an unreadable archive | Each failed. |
| `actionlint`, Bash syntax and `git diff --check` | Passed. |

Run **Build installers** with `platforms: windows` on the commit containing
the fix. In a clean Windows 10/11 x64 VM, run the resulting single
`-setup.exe` as a standard user without a separately installed VC++
Redistributable. Confirm the four DLLs are beside `rust-rag-desktop.exe`,
the app opens, and the first-run screen renders. Check WebView2 bootstrap on
a clean image without WebView2, with internet available. The installer should
open without any model weights installed. Record the Actions run and VM
results here before publishing.

## Phase 11.1 native GGUF inference

Run the model-free provider tests and the existing RAG suite:

```sh
cargo test -p rust-rag-providers --features native --locked
cargo test -p rust-rag-application --lib --locked
```

The native tests use mock workers for cache reuse, engine isolation, idle
eviction, cancellation, and streaming. They also check split Turkish UTF-8
and reasoning delimiters, local-path validation and the memory admission
limit. A malformed GGUF fixture exercises the native loader itself. The
existing Ollama and remote provider tests use an in-process loopback server.

On Windows, Rust 1.100.1, VS 2019 Build Tools and libclang 18.1.1 passed the
desktop debug type check, Clippy with warnings denied, nine provider unit
tests, and all ten HTTP regressions. The closed-connection regression uses
a mock socket close because a refused connection on Windows can outlast its
HTTP timeout. Desktop TypeScript, ESLint and nine targeted Vitest tests
passed. The separate RAG test executable failed to link with the local
VS 2019 C++ libraries because the prebuilt ONNX Runtime references newer MSVC
STL symbols. Recheck it with current Build Tools or the Linux CI job.

A solid-LZMA NSIS fixture containing the native-linked test executable and
the official staged MSVC files passed the payload audit. Removing the
native notices from the fixture failed the audit. The fixture used actual
PE import data from Visual Studio `dumpbin` in place of the runner's
`objdump` output.

An optional real-model Rust test uses a GGUF already owned by the tester:

```powershell
$env:RUST_RAG_TEST_GGUF = 'C:\models\qwen3.gguf'
cargo test -p rust-rag-providers --features native --locked local_gguf_smoke -- --ignored --nocapture
cargo test -p rust-rag-providers --features native --locked local_gguf_thinking_budget -- --ignored --nocapture
```

The standalone smoke checks streamed Turkish output, a two-token limit on
the resident model, and cancellation after an output chunk. The hybrid
Qwen3 test exhausts a small reasoning budget and checks that the stream
reports an error without exposing reasoning text.

Desktop debug builds emit `native-diagnostics` records with retrieval and
context preparation time, model load and context creation time, prompt
evaluation time and token count, first sampled and first visible token time,
generation duration and rate, token counts, CPU threads, and stop reason.
These records omit model paths, documents, prompts and response text.

For desktop acceptance, select an existing Qwen3 GGUF in setup or settings.
Keep offline mode on, index a local document using the installed embedding
model, and ask a Turkish question. Check the loading and generation
indicators, citation links, streamed text, cancellation, repeat-query reuse,
and subsequent idle release. Test both thinking modes with a hybrid Qwen3
model. Validate the normal CI installers on clean machines with the existing
ONNX Runtime, MSVC and WebView2 checks. The real GGUF and full installer checks
were outside the local model-free run.

### Phase 11.1.1 CPU benchmark

Use the same existing Qwen3 GGUF for all runs, with the machine plugged in
and no other benchmarks running. The provider example sends a fixed Turkish
prompt in non-thinking mode, with a 4,096-token context, greedy sampling and
12 output tokens. Its last argument enables a second, warm-model run that
cancels 100 ms after prompt evaluation starts. It reports the time to stream
cancellation and the time until the worker observes it. Sample the process's
Windows `PeakWorkingSet64` while it runs to record resident memory.

```powershell
$model = 'C:\models\Qwen3-4B-Q4_K_M.gguf'
cargo run -p rust-rag-providers --features native --example native_cpu_bench --locked --offline -- $model 4 4 32 32 cancel
cargo run -p rust-rag-providers --features native --example native_cpu_bench --release --locked --offline -- $model 4 4 32 32 cancel
```

The four numeric arguments set generation threads, prompt threads, logical
batch size and microbatch size. A larger logical batch can delay worker
cancellation because the provider checks it between decode calls.

For a host-specialized comparison, first establish x64 AVX2, FMA, F16C,
BMI2 and SSE4.2 support with OS-aware CPU feature detection. In a separate
shell, set `GGML_AVX`, `GGML_AVX2`, `GGML_FMA`, `GGML_F16C`, `GGML_BMI2`
and `GGML_SSE42` to `ON` before repeating the release command. Use a fresh
`CARGO_TARGET_DIR` for each CPU variant because the pinned binding reuses
the CMake configuration in an existing target directory. Confirm
`GGML_AVX2:BOOL=ON` in `CMakeCache.txt` and `/arch:AVX2` in the generated
`ggml-cpu.vcxproj`. The default static distribution continues
to use the portable configuration in `.cargo/config.toml`. Only run the
specialized executable on matching hardware.

Build `crates/providers/examples/upstream_cpu_bench.cpp` from an x64 Visual
Studio developer prompt with `cl /O2 /MD /EHsc /std:c++17 /utf-8`. Add
the pinned `llama-cpp-sys-2` source tree's `llama.cpp/include` and
`llama.cpp/ggml/include` as `/I` arguments and link the same Cargo CMake
output's `llama.lib`, `ggml.lib`, `ggml-cpu.lib` and `ggml-base.lib`, plus
the Windows SDK's `Psapi.lib` and `Advapi32.lib`. The CMake libraries are under `out/build/src/Release` and
`out/build/ggml/src/Release` in the dependency's Cargo build directory.
Run the executable with the same arguments as the provider benchmark.
This direct llama.cpp comparison uses the same Qwen3 ChatML segments and
reports time to first sampled token. The provider also measures first
visible text after stream decoding.

The Windows comparison uses `llama-cpp-2` and `llama-cpp-sys-2` 0.1.161.
The debug Rust build selects CMake `RelWithDebInfo` (`/O2 /Ob1 /DNDEBUG`)
for the native C/C++ code. The Rust release build selects CMake `Release`
(`/O2 /Ob2 /DNDEBUG`). The CMake `Debug` profile contains `/Od`, but was
unused in both runs. The portable GGML configuration has CPU repacking
enabled, OpenMP disabled, and no AVX2. The model loader uses the native
automatic memory-mapping policy. Each generation creates its own context
and KV cache, while a second request in the same engine reuses the model.

The reference machine was an i5-10300H with four physical cores, eight
logical CPUs and 16 GiB of RAM. OS-aware feature detection reported AVX,
AVX2, FMA, F16C, BMI2 and SSE4.2. With four generation threads, four prompt
threads and 32-token logical and physical batches, the runs used a 94-token
prompt and generated 12 tokens.

| CPU build | Prompt tokens/s | Generation tokens/s | First text | Model load | Peak working set | Prompt cancellation, worker |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Rust debug, portable | 0.71 | 0.67 | 133.19 s | 0.50 s | 2.95 GiB | 41.67 s |
| Rust release, portable | 0.69 | 0.56 | 136.61 s | 0.48 s | 2.91 GiB | 48.96 s |
| Rust release, AVX2 (two runs) | 15.96–25.70 | 7.34–7.86 | 6.52–9.50 s | 2.72–3.15 s | 4.22–4.60 GiB | 1.05–1.07 s |
| Direct llama.cpp, AVX2 (two runs) | 23.48–25.99 | 5.33–6.25 | 6.61–7.51 s (first sample) | 2.88–3.38 s | 4.60 GiB | 1.01–1.59 s |
| Rust release, AVX2 with CPU repacking off | 19.10 | 6.28 | 5.67 s | 0.64 s | 2.95 GiB | 1.86 s |

The stream returned cancellation within the timer's 1 ms resolution in
all timed provider runs. The native worker finished its active logical
batch before releasing the request. The direct benchmark retains the
context and clears its KV cache before the cancellation run. The provider
retains the model and creates a fresh context for the second request.

Additional AVX2 runs with the same model and request measured these
thread and batch settings. Larger batches gave the worker fewer cancellation
points. On this machine, four threads and a 32-token batch gave the best
balance between throughput and worker cancellation among these trials.

| Generation / prompt threads | Batch / microbatch | Prompt tokens/s | Generation tokens/s | First text | Prompt cancellation, worker |
| --- | --- | ---: | ---: | ---: | ---: |
| 2 / 2 | 32 / 32 | 14.14 | 4.77 | 9.92 s | — |
| 8 / 8 | 32 / 32 | 7.03 | 0.39 | 16.51 s | — |
| 4 / 8 | 32 / 32 | 8.43 | 6.36 | 14.41 s | — |
| 4 / 4 | 64 / 64 | 27.03 | 6.78 | 6.71 s | 2.15 s |
| 4 / 4 | 128 / 32 | 25.22 | 7.28 | 6.84 s | 3.64 s |
| 4 / 4 | 128 / 128 | 25.89 | 6.56 | 6.98 s | 4.35 s |

The last release variant uses `GGML_CPU_REPACK=OFF` in a separate CMake
configuration while retaining AVX2, FMA and F16C. In this run the peak
working set and model-load time were close to the portable build's, with
lower steady generation throughput than either repacked AVX2 run. Peak
memory includes mapped pages resident in the process. Repacking and
filesystem cache state affect comparisons of loading and resident memory.

Windows reported 2,496 MHz as the nominal frequency and 142% of nominal
processor performance in one sample. Available RAM was 1.55–1.80 GiB in
two samples with 39–256 page inputs per second. These are system-wide
samples. The temperature sensor was inaccessible, so the run cannot
quantify thermal throttling.

The Windows provider suite passed 10 unit tests and 10 HTTP regressions.
The two opt-in GGUF tests were skipped by that suite. The benchmark runs
above used the existing real GGUF and checked visible output, the output
token limit in the diagnostics, and cancellation. All four application
RAG tests passed when linked with MSVC 14.44. No desktop release was built
for this benchmark.

### Phase 11.1.2 adaptive Windows CPU runtime

Stage the worker with `.github/scripts/stage-native-cpu.ps1` in a dedicated
Cargo target. Run `native_cpu_bench` from a separately built portable target.
Set `RUST_RAG_BENCH_WORKER` to the absolute staged worker path and set
`RUST_RAG_BENCH_EXPECT_BACKEND` to `avx2` on compatible hardware. Repeat with
`RUST_RAG_BENCH_PORTABLE=1` and expected backend `portable` to test the manual
override. Remove the override and point to a missing local file to exercise
automatic fallback. `RUST_RAG_BENCH_SMOKE=1` uses a short greeting for the
fallback check. The optional `cancel` argument runs a second request and
tests both stream cancellation and worker cleanup.

Desktop defaults use up to half the physical cores (maximum four) for
Economy, up to four physical cores for Balanced and up to eight physical
cores for Performance. An explicit thread count overrides these defaults
within the detected logical CPU limit. The optimized worker uses the lower
memory configuration for each profile. Performance uses 64-token prompt
batches on the optimized path, while the portable path retains its 32-token
cancellation interval. Diagnostic working-set figures are per-process
maxima sampled every 100 ms. An optimized run reports the child process.

On the i5-10300H with the existing 2,497,280,256-byte Qwen3-4B Q4_K_M file,
each profile generated 12 separate chunks from the same 94-token prompt.

| Profile | Threads | Logical / physical batch | Prompt tokens/s | Generation tokens/s | First visible text | Model load | Sampled peak working set | Worker cancel |
| --- | ---: | --- | ---: | ---: | ---: | ---: | ---: | ---: |
| Manual portable | 4 | 32 / 32 | 0.76 | 0.68 | 125.25 s | 0.66 s | 2.95 GiB | 40.31 s |
| Economy AVX2 | 2 | 32 / 32 | 12.05 | 4.79 | 8.75 s | 0.80 s | 2.95 GiB | 254 ms |
| Balanced AVX2 | 4 | 32 / 32 | 12.13 | 5.17 | 8.64 s | 0.77 s | 2.95 GiB | 257 ms |
| Performance AVX2 | 4 | 64 / 64 | 19.05 | 6.00 | 5.93 s | 0.87 s | 2.95 GiB | 236 ms |

All four streams returned cancellation in under 1 ms. The timed cancellation
starts during prompt evaluation. A missing-worker run automatically selected
the portable backend, streamed four greeting chunks, and produced visible
text after 42.25 s with a 31-token prompt. Unit tests simulate each required
CPU or OS feature bit missing in turn.

The provider suite passed 12 unit tests and 10 HTTP tests, with two opt-in
GGUF tests ignored. The explicit real-model runs above cover the selected
packaging architecture. The four application and citation tests, desktop
debug type check, TypeScript checks, and both SettingsPanel tests passed.

A solid-LZMA NSIS fixture used an existing debug desktop PE, the staged
AVX2 worker, the official app-local MSVC files and the native notices. The
full payload passed the runtime audit using `dumpbin` PE import data. A
second smoke test ran actual Qwen3 inference with the worker extracted from
that fixture. The audit rejected both a missing worker and a different PE
under the worker's name. The fixture verifies payload checks and the worker
beside its packaged runtimes. Release bundling and clean-machine installation
remain Windows CI verification steps.

The final Windows worker build streamed four chunks for a real GGUF greeting.
Closing its input pipe during prompt evaluation stopped the process in 359 ms.
Closing the pipe 100 ms after requesting model load also stopped the process
within the timer's first millisecond. Both processes exited without a forced
kill, and the worker process check was clear after both runs.

### Preliminary LM Studio measurements

These preliminary competitor measurements came from the same physical laptop
and the same `Qwen3-4B-Q4_K_M.gguf` model. The laptop had an Intel Core
i5-10300H, 16 GB RAM and a GTX 1650 with 4 GB VRAM. The NVIDIA driver was
572.61 and reported CUDA compatibility 12.8. Output lengths differ from the
rust-rag measurements. Prompt, cache state and generation settings were not
matched across products, so these observations cannot establish a like-for-like
speedup.

| LM Studio run | Generation tokens/s | Output tokens | First token | Run settings and observations |
| --- | ---: | ---: | ---: | --- |
| CPU | 5.04 | 200 | 1.21 s | GPU offload 0, context 4,096, 4 CPU threads, thinking disabled |
| GPU | 43.20 | 199 | 0.10 s | 3,086 MiB total observed VRAM, 93% GPU utilization, 68 °C, 49/50 W |

### Real-device follow-up

The original standalone smoke completed in 46.62 s with the existing
Qwen3-4B-Q4_K_M GGUF. A subsequent timed run showed that a 33-token
prompt took 39.89 s to evaluate on the portable CPU backend. This
isolated the delay from the worker queue, React and UTF-8 buffering.

A debug desktop build was tested through its real local WebView in an
isolated offline profile. It reused the existing GGUF and multilingual-e5-small
files. The test imported a synthetic one-page PDF and checked the answer
and its persisted source metadata.

| Measurement | Native greeting | PDF question |
| --- | ---: | ---: |
| Retrieval and context preparation | Skipped | 22 ms |
| Model loading | 711 ms | Reused |
| Prompt tokens | 15 | 309 |
| Prompt evaluation | 26.91 s | 422.79 s |
| First visible text in WebView | 28.04 s | 438.31 s |
| Generated tokens | 25 | 24 |
| Generation speed | 0.57 tokens/s | 0.60 tokens/s |
| Total WebView turn | 71.86 s | 478.28 s |

Both streams emitted multiple visible updates. The PDF answer returned
`KIVILCIM-73` and cited `[S1]` on page 1 of the fixture. A cancelled
turn reached the UI and persistence in 1.31 s from submission. Native
work stopped at its next prompt batch boundary. The PDF run used four
inference threads on an eight-logical-core host and peaked at 3.74 GiB
of application working set. A separate WebView check confirmed that the
native provider is labeled local even with the application offline toggle
turned off. The final standalone run stopped at exactly two output tokens
when requested. In thinking mode, the same model generated 12 hidden
tokens, exposed zero visible tokens, and returned the no-answer error at
the limit. No models were downloaded. These results
validate the debug desktop pipeline. CPU prompt evaluation is still slow,
and the installer has not been rebuilt for this follow-up.

## Phase 11.2 ? Native GGUF management

Run `cargo test --locked --offline -p rust-rag-model-management` for the
weight-free suite. Local HTTP fixtures exercise progress, interrupted writes,
a mismatched ETag, a wrong Content-Range, a full 200 restart and pause.
Only the private test transport accepts plaintext loopback. Staged tiny files
exercise publication, cancellation, checksum failure, invalid GGUF contents,
duplicate jobs, disk and byte limits, offline refusal, lease protection,
relocation detection, reference removal and recommendation limits.

For an existing Qwen3-4B Q4_K_M on Windows, set `RUST_RAG_TEST_GGUF` to its
absolute path. The following instructions assume the audited worker is already
staged. They do not fetch weights or start an Ollama service.

```powershell
cargo test --locked --offline -p rust-rag-model-management -- --include-ignored --nocapture
$env:RUST_RAG_BENCH_WORKER = (Resolve-Path apps/desktop/src-tauri/native-cpu/rust-rag-cpu-avx2.exe).Path
$env:RUST_RAG_BENCH_EXPECT_BACKEND = 'avx2'
$env:RUST_RAG_BENCH_SMOKE = '1'
cargo run --locked --offline -p rust-rag-providers --features native --example native_cpu_bench -- "$env:RUST_RAG_TEST_GGUF" 4 4 32 32 cancel
```

Windows validation on 2026-12-13 used the same existing 2,497,280,256-byte
file for two independent checks. All 14 manager tests passed including real
reference import. Import and catalog SHA-256 matching took 12,041 ms with
the development profile optimizing only the sha2 dependency. Unlink left
the original intact and the inventory reported zero managed weight bytes.
The separate provider smoke used the staged AVX2 worker. Model load took
851 ms, prompt processing took 4,232 ms for 31 tokens and first visible
output arrived at 5,208 ms. The four-token cap produced four chunks in a
5,670 ms request. Cancellation reached the consumer in under 1 ms and
the worker in 243 ms. This short smoke checks streaming and limits only.

The provider library suite passed 12 tests with two opt-in cases skipped.
The desktop Vitest suite passed 26 tests including Turkish selection and
errors, offline import, opt-in setup, confirmation on retry and progress.
TypeScript, ESLint, workspace formatting and all-target Clippy for the
manager, providers and desktop passed. No desktop release or installer was
built. Desktop UI tests use a mocked bridge. See the subsequent public CDN check below.

### Final 11.2 validation on Windows

The opt-in SDK example below accesses only Qwen3 0.6B Q4_K_M. Use an empty
local directory outside Git. Only run the two network steps with explicit
permission. Each invocation is a fresh application process.

```powershell
$root = Join-Path $env:LOCALAPPDATA 'rust-rag-validation-11-2'
cargo run --offline --locked -p rust-rag-model-management --example cdn_smoke -- "$root" pause
cargo run --offline --locked -p rust-rag-model-management --example cdn_smoke -- "$root" resume
cargo run --offline --locked -p rust-rag-model-management --example cdn_smoke -- "$root" verify
$env:RUST_RAG_TEST_GGUF = Join-Path $root 'models/native-gguf/qwen3-0-6b.gguf'
Get-FileHash -Algorithm SHA256 -LiteralPath $env:RUST_RAG_TEST_GGUF
```

Cargo offline mode applies to dependency resolution. Only pause/resume grant
the manager network permission. Verify reads the installed file locally.
Use the AVX2 smoke command above with this new path for offline generation.

On 2026-12-13 all five pinned revisions, filenames, lengths and SHA-256 values
matched publisher LFS metadata. The actual 0.6B redirect required adding
the exact host `us.aws.cdn.hf.co` to the curated allowlist. The first process
paused at 9,064,703 bytes (5,297,027 B/s, ETA 90 s). The second reported
Paused and resumed at that exact offset with a validated 206 response.
At 401,819,487 bytes the speed was 6,058,306 B/s and ETA 14 s. Completion
reported 484,220,320 bytes, 5,765,924 B/s and ETA zero. Both the manager
and PowerShell matched SHA-256
`9acfc1e001311f34b4252001b626f2e466d592a42065f66571bff3790d4e1b14`.
A third process found Installed offline. GGUF v3 reported qwen3, type 15,
311 tensors and a 32,768-token context. Both Bartowski entries use 32,768
and the three Qwen entries use 40,960.

Offline AVX2 smoke with four threads and context 4,096 loaded in 808 ms,
evaluated 31 prompt tokens in 251 ms and streamed four chunks at the
four-token limit. First visible output arrived at 1,157 ms and total time
was 1,324 ms. Cancellation reached the consumer in under 1 ms and the worker
in 90 ms. Peak working set was 926,478,336 bytes. The final weight-free
manager suite passed 15 tests including exclusive publication, simulated
interruption before inventory commit and independent store lock contention.
Provider tests passed 12 with two optional cases ignored. Desktop tests
passed 26. The process restart used the Rust SDK example, not an installed
Tauri window. Physical exFAT testing and installed GUI restart remain open.

## Phase 11.3.1 Windows CUDA

Use an isolated CUDA target and a CPU-only benchmark executable. In an
x64 developer shell with the installed 12.8 Update 1 Toolkit, libclang,
a compatible CMake generator and cached dependencies, run the following
from the workspace root. Set `$small` and `$large` to existing absolute
Qwen3 Q4_K_M GGUF paths. No command fetches weights.

```powershell
powershell -NoProfile -File .github/scripts/stage-native-cpu.ps1 -Offline
powershell -NoProfile -File .github/scripts/stage-native-cuda.ps1 -Offline -LocalSm75
$env:CARGO_TARGET_DIR = Join-Path $env:TEMP ("portable-" + [guid]::NewGuid())
$env:GGML_CPU_REPACK = 'OFF'
cargo build --offline --locked --release -p rust-rag-providers --features native --example native_cpu_bench
powershell -NoProfile -File .github/scripts/verify-portable-ggml.ps1
if ($LASTEXITCODE) { throw "Unverified portable host" }
$avx = (Resolve-Path apps/desktop/src-tauri/native-cpu/rust-rag-cpu-avx2.exe).Path
$cuda = (Resolve-Path apps/desktop/src-tauri/native-cuda/rust-rag-cuda.exe).Path
$bench = Join-Path $env:CARGO_TARGET_DIR 'release/examples/native_cpu_bench.exe'
python crates/providers/examples/measure_cuda.py --bench $bench --avx2 $avx --cuda $cuda --small $small --large $large
$env:RUST_RAG_TEST_GGUF = $large
$env:RUST_RAG_TEST_CUDA_WORKER = $cuda
cargo test --locked --offline -p rust-rag-providers --features native --lib local_gguf_ -- --ignored --test-threads=1
```

The real-model tests require automatic selection of CUDA when that worker
variable is set. Clear it to check portable CPU. The Python driver is only
for developers on a single NVIDIA GPU machine (telemetry uses index 0).
Use `--modes full partial avx2 portable` or `--sizes small large` to select
subsets. The driver fails on unexpected backend, short output, missing
telemetry or a warm weight reload. It records a fresh process load, then
five warm requests of 200 tokens each, then one cancellation. OS file
caches are not cleared. Each request creates a new inference context.

The December 2026 run used an i5-10300H, 16 GiB RAM, GTX 1650 4 GiB,
SM 7.5 and Windows driver 572.61. Local compilation used VS 2019 MSVC
14.29 for CUDA C++, nvcc 12.8.93 and a 14.44 Rust linker. All eight cases
use the same 58-token story prompt, temperature zero, thinking disabled,
context 4096, batch and microbatch 32, four generation and four batch
threads. An initial counting prompt stopped early and was excluded.
Partial CUDA keeps the remaining layers on the worker's portable CPU
kernels. The host never runs the AVX2 worker and the GPU worker together.

The first 4B full-offload attempt selected AVX2 with reason `vram`.
GGML had already initialized CUDA when the second admission check
reserved startup space again. The second check now reserves 192 MiB
of scratch plus context space. The parent still reserves 384 MiB plus
context space. With an absent worker and then absent runtime files,
0.6B explicitly reported `workerMissing` and `runtime` respectively and
streamed through AVX2. Simulated allocation errors cover the no-retry
boundary after streamed output.

### GTX 1650 measurements

Each warm cell shows the median and observed minimum-maximum when different
at the displayed precision. Cold load includes worker launch and probing
where applicable. All 40 warm requests reused weights. First means first
visible text at the Rust provider boundary. Cancellation starts 100 ms
after the prompt stage event on an extra request. The stream consumer
observed it in under 1 ms in every case. The in-process portable engine
can still spend tens of seconds finishing a native batch.

| Model | Engine | Cold load / first (ms) | Prompt tok/s | Generation tok/s | Warm first (ms) | Worker cancel (ms) |
|---|---|---:|---:|---:|---:|---:|
| 0.6B | Portable | 408 / 9826 | 6.35 (6.25-6.46) | 3.75 (3.55-3.77) | 9212 (9063-9390) | 4755 |
| 0.6B | AVX2 | 391 / 1479 | 144.28 (120.58-149.48) | 33.36 (31.61-37.51) | 500 (488-560) | 67 |
| 0.6B | CUDA 14/29 | 986 / 3583 | 24.39 (20.08-24.96) | 7.52 (7.42-7.81) | 2569 (2499-3074) | 121 |
| 0.6B | CUDA 29/29 | 1001 / 1150 | 1414.63 (1414.63-1450.00) | 136.40 (112.83-137.92) | 100 (99-104) | 83 |
| 4B | Portable | 366 / 72075 | 0.82 (0.80-0.83) | 0.66 (0.65-0.66) | 71103 (70145-72700) | 39656 |
| 4B | AVX2 | 636 / 3849 | 20.49 (20.18-20.71) | 6.56 (6.52-6.60) | 2951 (2902-2975) | 228 |
| 4B | CUDA 18/37 | 1359 / 20611 | 3.18 (3.13-3.34) | 1.26 (1.17-1.28) | 18596 (17841-18977) | 256 |
| 4B | CUDA 37/37 | 2138 / 2666 | 257.78 (257.78-258.93) | 41.95 (41.08-42.64) | 474 (470-475) | 260 |

Memory figures are MiB. The 100 ms RAM sampler tracks the inference
process, excluding the separate desktop host for worker runs. Device-wide
nvidia-smi samples every 250 ms use a 31 MiB baseline. Each run contributes
its peak memory, mean utilization and peak temperature. GGML reports a
different Windows allocation budget. For example the warm 4B full context
reported about 311 MiB available via GGML. The measured device peak was
3068 MiB. Do not equate the CUDA budget with physical residency.

| Model | Engine | Cold RAM | Warm peak RAM | GPU peak / increase | GPU utilization (%) | Peak temperature (C) |
|---|---|---:|---:|---:|---:|---:|
| 0.6B | Portable | 888 | 888 (887-888) | 31 / 0 | 0.0 | 51 (51-52) |
| 0.6B | AVX2 | 887 | 887 (885-887) | 31 / 0 | 0.0 | 54 |
| 0.6B | CUDA 14/29 | 978 | 977 (977-979) | 556 / 525 | 20.7 (19.2-21.4) | 50 (49-51) |
| 0.6B | CUDA 29/29 | 735 | 737 (736-738) | 934 / 903 | 71.0 (63.0-72.0) | 55 (54-56) |
| 4B | Portable | 3022 | 3022 (3021-3022) | 31 / 0 | 0.0 | 50 (49-52) |
| 4B | AVX2 | 3023 | 3021 (3021-3022) | 31 / 0 | 0.0 | 54 |
| 4B | CUDA 18/37 | 3053 | 3036 (3034-3052) | 1672 / 1641 | 9.9 (9.4-10.8) | 54 (50-55) |
| 4B | CUDA 37/37 | 2744 | 2746 (2745-2747) | 3068 / 3037 | 88.6 (86.8-89.2) | 60 (58-61) |

The initial portable target failed the AVX-off check. Its results were
discarded. The portable rows used a clean release target with CPU repacking
disabled, verified by the same script that rejected the old cache. The
other rows executed in separate worker binaries via IPC. The 4B full
result is near the preliminary 43.20 tokens/s LM Studio observation.
Different prompts, token counts, sampling and first-token definitions
prevent a controlled comparison. No standalone upstream CUDA benchmark
binary was available.

Both opt-in 4B CUDA tests passed on the staged worker, including automatic
selection, Turkish streaming, cached limits, cancellation and hidden
thinking. Closing the parent pipe 250 ms after the CUDA load request
stopped the worker in 141 ms. No native worker remained after testing.
The provider suite
passed 16 unit and 10 HTTP tests. Four application tests, six desktop
settings tests and 28 frontend tests passed. These runs cover the Rust
provider and frontend components separately. Installed end-to-end GUI
and multi-architecture installer validation remain outstanding.
