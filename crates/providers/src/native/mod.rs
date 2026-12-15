//! Offline GGUF generation. Each engine owns its worker and cache.
#[cfg(any(all(windows, target_arch = "x86_64"), test))]
mod cpu;
#[cfg(any(all(windows, target_arch = "x86_64"), test))]
mod cuda;
mod llama;
mod output;
#[cfg(all(windows, target_arch = "x86_64"))]
mod process;
#[cfg(test)]
mod tests;

use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, TryLockError, mpsc};
use std::time::{Duration, Instant, SystemTime};

use async_trait::async_trait;
use tokio::sync::mpsc as async_mpsc;

#[cfg(test)]
use crate::GenerationSettings;
use crate::{
    CancellationToken, GenerationRequest, GenerationStream, LlmError, LlmProvider,
    ModelAvailability,
};
use output::OutputDecoder;

/// Native provider identifier used in persisted settings.
pub const NATIVE_PROVIDER_ID: &str = "native";
pub const DEFAULT_CONTEXT_WINDOW: usize = 4_096;

/// Entry point for the bundled worker's private stdio protocol.
#[doc(hidden)]
#[cfg(all(windows, target_arch = "x86_64"))]
pub fn run_windows_cpu_worker() -> std::io::Result<()> {
    process::serve()
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum NativeStage {
    Loading,
    Preparing,
    EvaluatingPrompt,
    Thinking,
    Generating,
}

/// Per-model execution preference. GPU access requires a trusted worker supplied by the host.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ExecutionBackend {
    #[default]
    Automatic,
    Portable,
    Avx2,
    Cuda,
}

#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GpuMetrics {
    pub name: String,
    pub compute_capability: String,
    pub driver: String,
    pub total_bytes: u64,
    pub available_bytes: u64,
    pub used_bytes: u64,
    pub incremental_bytes: u64,
    pub offloaded_layers: u32,
    pub total_layers: u32,
}

#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NativeMetrics {
    #[serde(skip_deserializing)]
    pub cpu_backend: &'static str,
    #[serde(default)]
    pub gpu: Option<GpuMetrics>,
    #[serde(default)]
    pub fallback_reasons: Vec<String>,
    #[serde(skip)]
    streamed: bool,
    pub cpu_instruction_sets: Vec<String>,
    pub peak_working_set_bytes: Option<u64>,
    pub model_load_ms: Option<u64>,
    pub context_creation_ms: Option<u64>,
    pub prompt_tokens: usize,
    pub prompt_evaluation_ms: Option<u64>,
    pub prompt_tokens_per_second: Option<f64>,
    pub first_sample_ms: Option<u64>,
    pub first_visible_token_ms: Option<u64>,
    pub generated_tokens: usize,
    pub reasoning_tokens: usize,
    pub generation_ms: Option<u64>,
    pub tokens_per_second: Option<f64>,
    pub total_ms: u64,
    pub cpu_threads: i32,
    pub batch_threads: i32,
    pub prompt_batch: usize,
    pub prompt_microbatch: usize,
    #[serde(skip_deserializing)]
    pub stop_reason: Option<&'static str>,
}

fn millis(start: Instant) -> u64 {
    start.elapsed().as_millis() as u64
}

/// Settings specific to a local model. Context, output and sampling limits
/// are supplied on each generation request via the standard provider API.
#[derive(Clone, Debug)]
pub struct NativeModelConfig {
    path: PathBuf,
    threads: i32,
    batch_threads: Option<i32>,
    prompt_batch: usize,
    prompt_microbatch: usize,
    optimized_batches: Option<(usize, usize)>,
    thinking: bool,
    execution: ExecutionBackend,
    gpu_layers: Option<u32>,
    memory_budget: Option<u64>,
    output_timeout: Duration,
}

impl NativeModelConfig {
    pub fn new(path: impl Into<PathBuf>) -> Result<Self, LlmError> {
        let path = path.into();
        Self::validate_path(&path)?;
        let threads = std::thread::available_parallelism().map_or(1, |count| count.get().min(4));
        Ok(Self {
            path,
            threads: threads as i32,
            batch_threads: None,
            prompt_batch: 32,
            prompt_microbatch: 32,
            optimized_batches: None,
            thinking: false,
            execution: ExecutionBackend::Automatic,
            gpu_layers: None,
            memory_budget: None,
            output_timeout: Duration::from_secs(180),
        })
    }

    /// Validate a local, absolute GGUF path without touching the filesystem.
    pub fn validate_path(path: &Path) -> Result<(), LlmError> {
        validate_local_path(path)?;
        if path
            .extension()
            .is_some_and(|value| value.eq_ignore_ascii_case("gguf"))
        {
            Ok(())
        } else {
            Err(LlmError::Configuration(
                "select a file with a .gguf extension".into(),
            ))
        }
    }

    pub fn with_threads(mut self, threads: usize) -> Result<Self, LlmError> {
        if !(1..=256).contains(&threads) {
            return Err(LlmError::Configuration(
                "native CPU threads must be between 1 and 256".into(),
            ));
        }
        self.threads = threads as i32;
        Ok(self)
    }

    /// Set prompt-evaluation threads independently of autoregressive generation.
    pub fn with_batch_threads(mut self, threads: usize) -> Result<Self, LlmError> {
        if !(1..=256).contains(&threads) {
            return Err(LlmError::Configuration(
                "native batch threads must be between 1 and 256".into(),
            ));
        }
        self.batch_threads = Some(threads as i32);
        Ok(self)
    }

    /// A logical batch is one cancellation interval. Its microbatches bound each GGML operation.
    pub fn with_prompt_batches(
        mut self,
        batch: usize,
        microbatch: usize,
    ) -> Result<Self, LlmError> {
        Self::validate_prompt_batches(batch, microbatch)?;
        self.prompt_batch = batch;
        self.prompt_microbatch = microbatch;
        Ok(self)
    }

    /// Tune the optimized worker while retaining portable cancellation intervals.
    pub fn with_optimized_prompt_batches(
        mut self,
        batch: usize,
        microbatch: usize,
    ) -> Result<Self, LlmError> {
        Self::validate_prompt_batches(batch, microbatch)?;
        self.optimized_batches = Some((batch, microbatch));
        Ok(self)
    }

    fn validate_prompt_batches(batch: usize, microbatch: usize) -> Result<(), LlmError> {
        if !(1..=512).contains(&batch) || !(1..=batch).contains(&microbatch) {
            return Err(LlmError::Configuration(
                "native prompt batch must be 1 to 512 and microbatch must fit inside it".into(),
            ));
        }
        Ok(())
    }

    #[must_use]
    pub fn with_thinking(mut self, thinking: bool) -> Self {
        self.thinking = thinking;
        self
    }

    /// Force the portable kernel even when an optimized worker is installed.
    #[must_use]
    pub fn with_portable_cpu(mut self, portable: bool) -> Self {
        self.execution = if portable {
            ExecutionBackend::Portable
        } else {
            ExecutionBackend::Automatic
        };
        self
    }

    /// Use None for full offload or a positive layer cap for hybrid execution.
    #[must_use]
    pub fn with_execution(mut self, backend: ExecutionBackend, gpu_layers: Option<u32>) -> Self {
        self.execution = backend;
        self.gpu_layers = gpu_layers;
        self
    }

    /// Optional preflight ceiling for weights and estimated working memory.
    #[must_use]
    pub fn with_memory_budget(mut self, bytes: u64) -> Self {
        self.memory_budget = Some(bytes);
        self
    }

    /// Maximum time without visible output or a completed prompt batch.
    pub fn with_output_timeout(mut self, timeout: Duration) -> Result<Self, LlmError> {
        if timeout.is_zero() {
            return Err(LlmError::Configuration(
                "native output timeout must be positive".into(),
            ));
        }
        self.output_timeout = timeout;
        Ok(self)
    }
}

/// A native runtime with an isolated model cache and one blocking worker.
/// Cloning shares that engine. Construct another engine for isolated use.
#[derive(Clone)]
pub struct NativeEngine {
    worker: mpsc::SyncSender<Work>,
}

/// Hosts may share a gate across isolated engines to serialize model loads.
#[derive(Clone, Default)]
pub struct NativeLoadGate(Arc<Mutex<()>>);

impl NativeEngine {
    pub fn new(idle_timeout: Duration) -> Result<Self, LlmError> {
        Self::with_load_gate(idle_timeout, NativeLoadGate::default())
    }

    pub fn with_load_gate(idle_timeout: Duration, gate: NativeLoadGate) -> Result<Self, LlmError> {
        Self::spawn(llama::CpuBackend, idle_timeout, gate)
    }

    /// Enable a host-supplied, trusted Windows x64 worker. A missing worker
    /// or unsupported CPU uses the portable backend in the current process.
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn with_windows_cpu_worker(
        idle_timeout: Duration,
        gate: NativeLoadGate,
        worker_path: PathBuf,
    ) -> Result<Self, LlmError> {
        validate_local_path(&worker_path)?;
        Self::spawn(
            process::AdaptiveCpu::new(worker_path, None),
            idle_timeout,
            gate,
        )
    }

    /// Host-owned absolute worker paths. Only the isolated CUDA process loads CUDA DLLs.
    #[cfg(all(windows, target_arch = "x86_64"))]
    pub fn with_windows_workers(
        idle_timeout: Duration,
        gate: NativeLoadGate,
        cpu: PathBuf,
        cuda: PathBuf,
    ) -> Result<Self, LlmError> {
        validate_local_path(&cpu)?;
        validate_local_path(&cuda)?;
        Self::spawn(
            process::AdaptiveCpu::new(cpu, Some(cuda)),
            idle_timeout,
            gate,
        )
    }

    fn spawn<B: EngineBackend>(
        backend: B,
        idle_timeout: Duration,
        gate: NativeLoadGate,
    ) -> Result<Self, LlmError> {
        if idle_timeout.is_zero() {
            return Err(LlmError::Configuration(
                "native model idle timeout must be positive".into(),
            ));
        }
        let (worker, queue) = mpsc::sync_channel(1);
        std::thread::Builder::new()
            .name("rust-rag-inference".to_owned())
            .spawn(move || run_worker(backend, queue, idle_timeout, gate))
            .map_err(|_| LlmError::NativeUnavailable)?;
        Ok(Self { worker })
    }

    pub fn provider(&self, config: NativeModelConfig) -> NativeProvider {
        NativeProvider {
            resource_guard: None,
            engine: self.clone(),
            model: config
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            config,
            status: None,
            diagnostics: None,
        }
    }
}

/// Implements the same streaming interface used by remote and Ollama providers.
pub struct NativeProvider {
    resource_guard: Option<Arc<dyn Send + Sync>>,
    engine: NativeEngine,
    config: NativeModelConfig,
    model: String,
    status: Option<Arc<dyn Fn(NativeStage) + Send + Sync>>,
    diagnostics: Option<Arc<dyn Fn(NativeMetrics) + Send + Sync>>,
}

/// Check the same CPU and OS requirements used by the Windows dispatcher.
pub fn optimized_cpu_supported() -> bool {
    #[cfg(all(windows, target_arch = "x86_64"))]
    {
        cpu::select_optimized(cpu::detect(), false, true)
    }
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    {
        false
    }
}

impl NativeProvider {
    /// Retain a host model lease until queued and running work has drained.
    #[must_use]
    pub fn with_resource_guard(mut self, guard: impl Send + Sync + 'static) -> Self {
        self.resource_guard = Some(Arc::new(guard));
        self
    }

    /// Observe phase transitions on the blocking worker. The callback should return promptly.
    #[must_use]
    pub fn with_status(mut self, observer: impl Fn(NativeStage) + Send + Sync + 'static) -> Self {
        self.status = Some(Arc::new(observer));
        self
    }

    /// Observe request timings and counts without model paths, prompts or output text.
    #[must_use]
    pub fn with_diagnostics(
        mut self,
        observer: impl Fn(NativeMetrics) + Send + Sync + 'static,
    ) -> Self {
        self.diagnostics = Some(Arc::new(observer));
        self
    }
}

#[async_trait]
impl LlmProvider for NativeProvider {
    fn id(&self) -> &'static str {
        NATIVE_PROVIDER_ID
    }

    fn model(&self) -> &str {
        &self.model
    }

    fn endpoint_is_remote(&self) -> bool {
        false
    }

    async fn check_availability(&self) -> Result<ModelAvailability, LlmError> {
        let path = self.config.path.clone();
        tokio::task::spawn_blocking(move || inspect_model(&path))
            .await
            .map_err(|_| LlmError::NativeUnavailable)??;
        Ok(ModelAvailability {
            provider: self.id(),
            model: self.model.clone(),
            available: true,
        })
    }

    async fn count_prompt_tokens(
        &self,
        request: GenerationRequest,
        cancellation: CancellationToken,
    ) -> Result<Option<crate::PromptTokenCount>, LlmError> {
        request.settings.validate()?;
        if request.settings.context_window > 65_536
            || request.settings.max_output_tokens >= request.settings.context_window
        {
            return Err(LlmError::Configuration(
                "native output must fit in the context window".into(),
            ));
        }
        if cancellation.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let cancel = cancellation.child_token();
        let _guard = cancel.clone().drop_guard();
        let (output, mut receiver) = async_mpsc::channel(16);
        let work = Work {
            count_only: true,
            _resource_guard: self.resource_guard.clone(),
            config: self.config.clone(),
            request,
            cancel: cancel.clone(),
            output,
            status: self.status.clone(),
            diagnostics: None,
            submitted: Instant::now(),
            timed_out: Arc::new(AtomicBool::new(false)),
            #[cfg(all(windows, target_arch = "x86_64"))]
            memory_pid: Arc::new(std::sync::atomic::AtomicU32::new(std::process::id())),
        };
        self.engine
            .worker
            .try_send(work)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => LlmError::NativeBusy,
                mpsc::TrySendError::Disconnected(_) => LlmError::NativeUnavailable,
            })?;
        let mut count = None;
        loop {
            let next = tokio::select! {
                biased;
                () = cancel.cancelled() => return Err(LlmError::Cancelled),
                result = tokio::time::timeout(self.config.output_timeout, receiver.recv()) => {
                    result.map_err(|_| LlmError::NativeOutputTimeout)?
                }
            };
            match next {
                Some(WorkerOutput::Count(value)) => count = Some(value),
                Some(WorkerOutput::Progress) => {}
                Some(WorkerOutput::Finished(result)) => {
                    result?;
                    return count.map(Some).ok_or(LlmError::NativeUnavailable);
                }
                _ => return Err(LlmError::NativeUnavailable),
            }
        }
    }

    async fn generate_stream(
        &self,
        request: GenerationRequest,
        cancellation: CancellationToken,
    ) -> Result<GenerationStream, LlmError> {
        request.settings.validate()?;
        if request.settings.context_window > 65_536
            || request.settings.max_output_tokens >= request.settings.context_window
        {
            return Err(LlmError::Configuration(
                "native output must fit in a context window of at most 65536 tokens".into(),
            ));
        }
        if cancellation.is_cancelled() {
            return Err(LlmError::Cancelled);
        }
        let cancel = cancellation.child_token();
        let guard = cancel.clone().drop_guard();
        let timed_out = Arc::new(AtomicBool::new(false));
        let (output, mut receiver) = async_mpsc::channel(16);
        let work = Work {
            _resource_guard: self.resource_guard.clone(),
            count_only: false,
            config: self.config.clone(),
            request,
            cancel: cancel.clone(),
            output,
            status: self.status.clone(),
            diagnostics: self.diagnostics.clone(),
            submitted: Instant::now(),
            timed_out: Arc::clone(&timed_out),
            #[cfg(all(windows, target_arch = "x86_64"))]
            memory_pid: Arc::new(std::sync::atomic::AtomicU32::new(std::process::id())),
        };
        let output_timeout = self.config.output_timeout;
        self.engine
            .worker
            .try_send(work)
            .map_err(|error| match error {
                mpsc::TrySendError::Full(_) => LlmError::NativeBusy,
                mpsc::TrySendError::Disconnected(_) => LlmError::NativeUnavailable,
            })?;
        Ok(Box::pin(async_stream::stream! {
            let _guard = guard;
            let mut deadline = tokio::time::Instant::now() + output_timeout;
            loop {
                let item = tokio::select! {
                    biased;
                    () = cancel.cancelled() => Some(WorkerOutput::Finished(Err(LlmError::Cancelled))),
                    item = receiver.recv() => item,
                    () = tokio::time::sleep_until(deadline) => {
                        timed_out.store(true, Ordering::Relaxed);
                        cancel.cancel();
                        Some(WorkerOutput::Finished(Err(LlmError::NativeOutputTimeout)))
                    },
                };
                match item {
                    Some(WorkerOutput::Progress) => deadline = tokio::time::Instant::now() + output_timeout,
                    Some(WorkerOutput::Text(text)) => {
                        if !text.trim().is_empty() {
                            deadline = tokio::time::Instant::now() + output_timeout;
                        }
                        yield Ok(text);
                    }
                    Some(WorkerOutput::Count(_)) => { yield Err(LlmError::NativeUnavailable); break; }
                    Some(WorkerOutput::Finished(Ok(()))) => break,
                    Some(WorkerOutput::Finished(Err(error))) => { yield Err(error); break; }
                    None => { yield Err(LlmError::NativeUnavailable); break; }
                }
            }
        }))
    }
}

enum WorkerOutput {
    Progress,
    Text(String),
    Count(crate::PromptTokenCount),
    Finished(Result<(), LlmError>),
}

struct Work {
    count_only: bool,
    _resource_guard: Option<Arc<dyn Send + Sync>>,
    config: NativeModelConfig,
    request: GenerationRequest,
    cancel: CancellationToken,
    output: async_mpsc::Sender<WorkerOutput>,
    status: Option<Arc<dyn Fn(NativeStage) + Send + Sync>>,
    diagnostics: Option<Arc<dyn Fn(NativeMetrics) + Send + Sync>>,
    submitted: Instant,
    timed_out: Arc<AtomicBool>,
    #[cfg(all(windows, target_arch = "x86_64"))]
    memory_pid: Arc<std::sync::atomic::AtomicU32>,
}

impl Work {
    fn check_cancel(&self) -> Result<(), LlmError> {
        if self.cancel.is_cancelled() || self.output.is_closed() {
            Err(LlmError::Cancelled)
        } else {
            Ok(())
        }
    }

    fn write(&self, text: String) -> Result<(), LlmError> {
        self.check_cancel()?;
        if !text.is_empty() {
            self.send(WorkerOutput::Text(text))?;
        }
        Ok(())
    }

    fn progress(&self) -> Result<(), LlmError> {
        self.send(WorkerOutput::Progress)
    }

    fn send(&self, mut value: WorkerOutput) -> Result<(), LlmError> {
        loop {
            self.check_cancel()?;
            match self.output.try_send(value) {
                Ok(()) => return Ok(()),
                Err(async_mpsc::error::TrySendError::Closed(_)) => return Err(LlmError::Cancelled),
                Err(async_mpsc::error::TrySendError::Full(pending)) => {
                    value = pending;
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
        }
    }

    fn report(&self, stage: NativeStage) {
        if let Some(observer) = &self.status {
            observer(stage);
        }
    }
}

// The cache lifecycle and provider API are independent of the CPU implementation.
trait EngineBackend: Send + 'static {
    type Model;
    fn load(&self, path: &Path, cancellation: &CancellationToken) -> Result<Self::Model, LlmError>;
    fn optimized(&self, _work: &Work) -> bool {
        false
    }
    fn load_for(
        &self,
        path: &Path,
        work: &Work,
        _optimized: bool,
    ) -> Result<Self::Model, LlmError> {
        self.load(path, &work.cancel)
    }
    fn reusable(&self, _model: &Self::Model) -> bool {
        true
    }
    fn count(
        &self,
        _model: &Self::Model,
        _work: &Work,
    ) -> Result<crate::PromptTokenCount, LlmError> {
        Err(LlmError::NativeUnavailable)
    }
    fn generate(
        &self,
        model: &Self::Model,
        work: &Work,
        metrics: &mut NativeMetrics,
    ) -> Result<(), LlmError>;
}

#[derive(Eq, PartialEq)]
struct ModelFile {
    path: PathBuf,
    bytes: u64,
    modified: Option<SystemTime>,
    optimized: bool,
    execution: ExecutionBackend,
    gpu_layers: Option<u32>,
    context: usize,
}

fn validate_local_path(path: &Path) -> Result<(), LlmError> {
    let text = path.as_os_str().to_string_lossy();
    #[cfg(windows)]
    let local_prefix = matches!(
        path.components().next(),
        Some(std::path::Component::Prefix(prefix))
            if matches!(prefix.kind(), std::path::Prefix::Disk(_) | std::path::Prefix::VerbatimDisk(_))
    );
    #[cfg(not(windows))]
    let local_prefix = !text.starts_with("//");
    if path.is_absolute() && local_prefix && !text.contains("://") && !text.contains('\0') {
        Ok(())
    } else {
        Err(LlmError::Configuration(
            "select an absolute local GGUF file path".into(),
        ))
    }
}

fn inspect_model(path: &Path) -> Result<ModelFile, LlmError> {
    NativeModelConfig::validate_path(path)?;
    let path = fs::canonicalize(path).map_err(|_| LlmError::InvalidModel)?;
    validate_local_path(&path)?;
    let metadata = fs::metadata(&path).map_err(|_| LlmError::InvalidModel)?;
    if !metadata.is_file() || metadata.len() < 24 {
        return Err(LlmError::InvalidModel);
    }
    let mut file = File::open(&path).map_err(|_| LlmError::InvalidModel)?;
    let mut magic = [0_u8; 4];
    file.read_exact(&mut magic)
        .map_err(|_| LlmError::InvalidModel)?;
    if &magic != b"GGUF" {
        return Err(LlmError::InvalidModel);
    }
    Ok(ModelFile {
        path,
        bytes: metadata.len(),
        modified: metadata.modified().ok(),
        optimized: false,
        execution: ExecutionBackend::Automatic,
        gpu_layers: None,
        context: 0,
    })
}

fn run_worker<B: EngineBackend>(
    backend: B,
    queue: mpsc::Receiver<Work>,
    idle_timeout: Duration,
    gate: NativeLoadGate,
) {
    let mut cached = None;
    loop {
        let mut work = match if cached.is_some() {
            queue.recv_timeout(idle_timeout)
        } else {
            queue
                .recv()
                .map_err(|_| mpsc::RecvTimeoutError::Disconnected)
        } {
            Ok(work) => work,
            Err(mpsc::RecvTimeoutError::Timeout) => {
                cached = None;
                continue;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => break,
        };
        let mut metrics = NativeMetrics {
            cpu_backend: "portable",
            cpu_threads: work.config.threads,
            batch_threads: work.config.batch_threads.unwrap_or(work.config.threads),
            prompt_batch: work.config.prompt_batch,
            prompt_microbatch: work.config.prompt_microbatch,
            ..NativeMetrics::default()
        };
        #[cfg(all(windows, target_arch = "x86_64"))]
        let memory = work
            .diagnostics
            .as_ref()
            .and_then(|_| process::MemoryPeak::start(Arc::clone(&work.memory_pid)));
        let mut result = execute(&backend, &work, &mut cached, &gate, &mut metrics);
        if metrics.cpu_backend == "cuda"
            && !metrics.streamed
            && !work.cancel.is_cancelled()
            && matches!(
                result,
                Err(LlmError::NativeOutOfMemory
                    | LlmError::NativeUnavailable
                    | LlmError::NativeDecode)
            )
        {
            let reason = if matches!(result, Err(LlmError::NativeOutOfMemory)) {
                "vram"
            } else {
                "cudaExecution"
            };
            drop(cached.take());
            work.config.execution = ExecutionBackend::Avx2;
            metrics = NativeMetrics {
                cpu_backend: "portable",
                fallback_reasons: vec![reason.to_owned()],
                cpu_threads: metrics.cpu_threads,
                batch_threads: metrics.batch_threads,
                prompt_batch: work.config.prompt_batch,
                prompt_microbatch: work.config.prompt_microbatch,
                ..NativeMetrics::default()
            };
            result = execute(&backend, &work, &mut cached, &gate, &mut metrics);
        }
        #[cfg(all(windows, target_arch = "x86_64"))]
        if let Some(memory) = memory {
            metrics.peak_working_set_bytes = memory.finish();
        }
        metrics.prompt_tokens_per_second = metrics
            .prompt_evaluation_ms
            .filter(|ms| *ms > 0)
            .map(|ms| metrics.prompt_tokens as f64 * 1000.0 / ms as f64);
        metrics.total_ms = millis(work.submitted);
        metrics.stop_reason = match &result {
            Err(LlmError::Cancelled) if work.timed_out.load(Ordering::Relaxed) => {
                Some("output_timeout")
            }
            Err(LlmError::Cancelled) => Some("cancelled"),
            Err(_) if metrics.stop_reason.is_none() => Some("error"),
            _ => metrics.stop_reason,
        };
        if let Some(observer) = &work.diagnostics {
            observer(metrics);
        }
        let _ = work.send(WorkerOutput::Finished(result));
    }
}

fn execute<B: EngineBackend>(
    backend: &B,
    work: &Work,
    cached: &mut Option<(ModelFile, B::Model)>,
    gate: &NativeLoadGate,
    metrics: &mut NativeMetrics,
) -> Result<(), LlmError> {
    work.check_cancel()?;
    let mut file = inspect_model(&work.config.path)?;
    file.optimized = backend.optimized(work);
    file.execution = work.config.execution;
    file.gpu_layers = work.config.gpu_layers;
    file.context = work.request.settings.context_window;
    if let Some(budget) = work.config.memory_budget {
        // The KV cache is model-dependent. This is an early admission estimate.
        let estimate = file
            .bytes
            .saturating_add(256 * 1024 * 1024)
            .saturating_add(work.request.settings.context_window as u64 * 128 * 1024);
        if estimate > budget {
            return Err(LlmError::NativeOutOfMemory);
        }
    }
    if cached
        .as_ref()
        .is_none_or(|(current, model)| current != &file || !backend.reusable(model))
    {
        drop(cached.take());
        work.report(NativeStage::Loading);
        let _load = loop {
            work.check_cancel()?;
            match gate.0.try_lock() {
                Ok(guard) => break guard,
                Err(TryLockError::Poisoned(_)) => return Err(LlmError::NativeUnavailable),
                Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(5)),
            }
        };
        let started = Instant::now();
        let loaded = backend.load_for(&file.path, work, file.optimized);
        metrics.model_load_ms = Some(millis(started));
        work.check_cancel()?;
        *cached = Some((file, loaded?));
    }
    work.check_cancel()?;
    work.report(NativeStage::Preparing);
    let (_, model) = cached.as_ref().ok_or(LlmError::NativeUnavailable)?;
    #[cfg(target_arch = "x86_64")]
    metrics.cpu_instruction_sets.push("sse2".into());
    #[cfg(target_arch = "aarch64")]
    metrics.cpu_instruction_sets.push("neon".into());
    let result = if work.count_only {
        let count = backend.count(model, work)?;
        work.send(WorkerOutput::Count(count))
    } else {
        backend.generate(model, work, metrics)
    };
    if (work.config.execution == ExecutionBackend::Cuda && metrics.cpu_backend != "cuda"
        || work.config.execution == ExecutionBackend::Avx2 && metrics.cpu_backend == "portable")
        && metrics.fallback_reasons.is_empty()
    {
        metrics.fallback_reasons.push("workerMissing".into());
    }
    result
}
