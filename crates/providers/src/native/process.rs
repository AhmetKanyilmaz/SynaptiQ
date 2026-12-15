//! Private, versioned stdio transport for the Windows x64 inference workers.
use super::*;
use super::{cpu, llama::CpuBackend};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use std::io::{self, BufReader, Write};
use std::os::windows::process::CommandExt;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::AtomicU32;
use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System};

const PROTOCOL: u32 = 2;
const MAX_FRAME: usize = 8 * 1024 * 1024;
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Serialize, Deserialize)]
enum Request {
    Load(PathBuf),
    LoadCuda(PathBuf, Option<u32>, usize, String, String),
    Count {
        request: GenerationRequest,
        thinking: bool,
    },
    Generate {
        request: GenerationRequest,
        threads: usize,
        batch_threads: usize,
        batch: usize,
        microbatch: usize,
        thinking: bool,
    },
}

#[derive(Serialize, Deserialize)]
enum Reply {
    Ready(u32),
    Loaded(Result<(), Failure>),
    CudaLoaded(GpuMetrics),
    Stage(NativeStage),
    Progress,
    Counted(Result<crate::PromptTokenCount, Failure>),
    Text(String),
    Done(Box<NativeMetrics>, Option<String>, Result<(), Failure>),
}

#[derive(Serialize, Deserialize)]
enum Failure {
    Configuration(String),
    InvalidModel,
    UnsupportedTemplate,
    OutOfMemory,
    Decode,
    NoAnswer,
    Unavailable,
}

impl From<LlmError> for Failure {
    fn from(error: LlmError) -> Self {
        match error {
            LlmError::Configuration(message) => Self::Configuration(message),
            LlmError::InvalidModel => Self::InvalidModel,
            LlmError::UnsupportedChatTemplate => Self::UnsupportedTemplate,
            LlmError::NativeOutOfMemory => Self::OutOfMemory,
            LlmError::NativeDecode => Self::Decode,
            LlmError::NativeNoAnswer => Self::NoAnswer,
            _ => Self::Unavailable,
        }
    }
}

impl From<Failure> for LlmError {
    fn from(error: Failure) -> Self {
        match error {
            Failure::Configuration(message) => Self::Configuration(message),
            Failure::InvalidModel => Self::InvalidModel,
            Failure::UnsupportedTemplate => Self::UnsupportedChatTemplate,
            Failure::OutOfMemory => Self::NativeOutOfMemory,
            Failure::Decode => Self::NativeDecode,
            Failure::NoAnswer => Self::NativeNoAnswer,
            Failure::Unavailable => Self::NativeUnavailable,
        }
    }
}

fn send_frame(mut writer: impl Write, value: &impl Serialize) -> io::Result<()> {
    let body = serde_json::to_vec(value)?;
    if body.len() > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    writer.write_all(&(body.len() as u32).to_le_bytes())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn read_frame<T: DeserializeOwned>(mut reader: impl Read) -> io::Result<T> {
    let mut header = [0; 4];
    reader.read_exact(&mut header)?;
    let length = u32::from_le_bytes(header) as usize;
    if length > MAX_FRAME {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body)?;
    Ok(serde_json::from_slice(&body)?)
}

#[cfg(test)]
#[test]
fn protocol_preserves_utf8_and_rejects_oversized_frames() {
    let text = "İstanbul’da ölçüm";
    let mut wire = Vec::new();
    send_frame(&mut wire, &Reply::Text(text.into())).unwrap();
    assert!(matches!(read_frame(&wire[..]).unwrap(), Reply::Text(decoded) if decoded == text));
    let mut count_wire = Vec::new();
    send_frame(
        &mut count_wire,
        &Reply::Counted(Ok(crate::PromptTokenCount {
            prompt_tokens: 123,
            context_limit: 4096,
        })),
    )
    .unwrap();
    assert!(
        matches!(read_frame(&count_wire[..]).unwrap(), Reply::Counted(Ok(count))
        if count.prompt_tokens == 123 && count.context_limit == 4096)
    );
    assert!(!matches!(Reply::Ready(1), Reply::Ready(PROTOCOL)));
    let header = (MAX_FRAME as u32 + 1).to_le_bytes();
    assert_eq!(
        read_frame::<Reply>(&header[..]).err().unwrap().kind(),
        io::ErrorKind::InvalidData
    );
}

pub(super) struct AdaptiveCpu {
    path: PathBuf,
    features: cpu::CpuFeatures,
    cuda_path: Option<PathBuf>,
}

pub(super) struct Model {
    inner: Selected,
    reasons: Vec<String>,
}
enum Selected {
    Portable(<CpuBackend as EngineBackend>::Model),
    Optimized(Box<Mutex<Process>>),
}

impl AdaptiveCpu {
    pub(super) fn new(path: PathBuf, cuda_path: Option<PathBuf>) -> Self {
        Self {
            path,
            features: cpu::detect(),
            cuda_path,
        }
    }
}

impl EngineBackend for AdaptiveCpu {
    type Model = Model;

    fn optimized(&self, work: &Work) -> bool {
        cpu::select_optimized(
            self.features,
            work.config.execution == ExecutionBackend::Portable,
            self.path.is_file(),
        )
    }

    fn load(&self, path: &Path, cancel: &CancellationToken) -> Result<Model, LlmError> {
        Ok(Model {
            inner: Selected::Portable(CpuBackend.load(path, cancel)?),
            reasons: vec![],
        })
    }

    fn load_for(&self, path: &Path, work: &Work, optimized: bool) -> Result<Model, LlmError> {
        let mut reasons = Vec::new();
        if matches!(
            work.config.execution,
            ExecutionBackend::Automatic | ExecutionBackend::Cuda
        ) {
            if let Some(cuda_path) = &self.cuda_path {
                match Process::start_cuda(cuda_path, path, work) {
                    Ok(process) => {
                        return Ok(Model {
                            inner: Selected::Optimized(Box::new(Mutex::new(process))),
                            reasons,
                        });
                    }
                    Err(reason) => {
                        work.check_cancel()?;
                        reasons.push(reason.to_owned());
                    }
                }
            } else if work.config.execution == ExecutionBackend::Cuda {
                reasons.push("workerMissing".into());
            }
        }
        if optimized {
            let start = || {
                let process = Process::start(&self.path, work, None)?;
                process.send(Request::Load(path.to_owned()))?;
                match process.receive(work)? {
                    Reply::Loaded(result) => {
                        result.map_err(LlmError::from)?;
                        Ok(process)
                    }
                    _ => Err(LlmError::NativeUnavailable),
                }
            };
            match start() {
                Ok(process) => {
                    return Ok(Model {
                        inner: Selected::Optimized(Box::new(Mutex::new(process))),
                        reasons,
                    });
                }
                Err(LlmError::NativeUnavailable) => {
                    work.check_cancel()?;
                    reasons.push("avx2".into());
                }
                Err(error) => return Err(error),
            }
        } else if work.config.execution != ExecutionBackend::Portable {
            reasons.push("avx2".into());
        }
        work.memory_pid.store(std::process::id(), Ordering::Relaxed);
        let mut model = self.load(path, &work.cancel)?;
        model.reasons = reasons;
        Ok(model)
    }

    fn reusable(&self, model: &Model) -> bool {
        match &model.inner {
            Selected::Portable(_) => true,
            Selected::Optimized(process) => process.lock().is_ok_and(|mut process| {
                process.alive && matches!(process.child.try_wait(), Ok(None))
            }),
        }
    }

    fn count(&self, model: &Model, work: &Work) -> Result<crate::PromptTokenCount, LlmError> {
        match &model.inner {
            Selected::Portable(model) => CpuBackend.count(model, work),
            Selected::Optimized(process) => {
                let mut process = process.lock().map_err(|_| LlmError::NativeUnavailable)?;
                let result = process.count(work);
                if result.is_err() {
                    process.stop();
                }
                result
            }
        }
    }

    fn generate(
        &self,
        model: &Model,
        work: &Work,
        metrics: &mut NativeMetrics,
    ) -> Result<(), LlmError> {
        metrics.fallback_reasons.extend_from_slice(&model.reasons);
        match &model.inner {
            Selected::Portable(model) => CpuBackend.generate(model, work, metrics),
            Selected::Optimized(process) => {
                let mut process = process.lock().map_err(|_| LlmError::NativeUnavailable)?;
                let result = process.generate(work, metrics);
                if result.is_err() {
                    process.stop();
                }
                result
            }
        }
    }
}

pub(super) struct Process {
    child: Child,
    input: Option<mpsc::SyncSender<Request>>,
    replies: mpsc::Receiver<Reply>,
    alive: bool,
    gpu: Option<GpuMetrics>,
}

impl Process {
    fn start_cuda(worker: &Path, path: &Path, work: &Work) -> Result<Self, &'static str> {
        let device = cuda::probe(worker, work)?;
        let layers = work.config.gpu_layers;
        let context = work.request.settings.context_window;
        if !cuda::fits(
            device.free,
            fs::metadata(path).map_err(|_| "cudaLoad")?.len(),
            context,
            layers,
            false,
        ) {
            return Err("vram");
        }
        let mut process = Self::start(worker, work, Some(&device.uuid)).map_err(|_| "runtime")?;
        process
            .send(Request::LoadCuda(
                path.into(),
                layers,
                context,
                device.capability,
                device.driver,
            ))
            .map_err(|_| "cudaLoad")?;
        match process.receive(work).map_err(|_| "cudaLoad")? {
            Reply::CudaLoaded(info) => {
                process.gpu = Some(info);
                Ok(process)
            }
            Reply::Loaded(Err(Failure::OutOfMemory)) => Err("vram"),
            Reply::Loaded(Err(Failure::Unavailable)) => Err("runtime"),
            _ => Err("cudaLoad"),
        }
    }

    fn start(path: &Path, work: &Work, device: Option<&str>) -> Result<Self, LlmError> {
        work.check_cancel()?;
        let parent = path.parent().ok_or(LlmError::NativeUnavailable)?;
        let parent = fs::canonicalize(parent).map_err(|_| LlmError::NativeUnavailable)?;
        let executable = fs::canonicalize(path).map_err(|_| LlmError::NativeUnavailable)?;
        if executable.parent() != Some(parent.as_path()) || !executable.is_file() {
            return Err(LlmError::NativeUnavailable);
        }
        validate_local_path(&executable)?;
        let mut command = Command::new(executable);
        command.env_clear();
        if let Some(uuid) = device {
            command.env("CUDA_VISIBLE_DEVICES", uuid);
            if let Some(root) = std::env::var_os("SystemRoot") {
                command.env("SystemRoot", root);
            }
        }
        let child = command
            .current_dir(parent)
            .arg("--stdio-v1")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| LlmError::NativeUnavailable)?;
        let (send, replies) = mpsc::sync_channel(16);
        let mut process = Self {
            child,
            input: None,
            replies,
            alive: true,
            gpu: None,
        };
        work.memory_pid.store(process.child.id(), Ordering::Relaxed);
        let mut stdin = process
            .child
            .stdin
            .take()
            .ok_or(LlmError::NativeUnavailable)?;
        let (input, requests) = mpsc::sync_channel(1);
        process.input = Some(input);
        std::thread::Builder::new()
            .name("rust-rag-cpu-input".into())
            .spawn(move || {
                while let Ok(request) = requests.recv() {
                    if send_frame(&mut stdin, &request).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| LlmError::NativeUnavailable)?;
        let stdout = process
            .child
            .stdout
            .take()
            .ok_or(LlmError::NativeUnavailable)?;
        std::thread::Builder::new()
            .name("rust-rag-cpu-pipe".into())
            .spawn(move || {
                let mut stdout = BufReader::new(stdout);
                while let Ok(reply) = read_frame(&mut stdout) {
                    if send.send(reply).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| LlmError::NativeUnavailable)?;
        match process.receive_until(work, Some(Instant::now() + Duration::from_secs(5)))? {
            Reply::Ready(PROTOCOL) => Ok(process),
            _ => Err(LlmError::NativeUnavailable),
        }
    }

    fn send(&self, request: Request) -> Result<(), LlmError> {
        let input = self.input.as_ref().ok_or(LlmError::NativeUnavailable)?;
        input
            .try_send(request)
            .map_err(|_| LlmError::NativeUnavailable)
    }

    fn receive(&self, work: &Work) -> Result<Reply, LlmError> {
        self.receive_until(work, None)
    }

    fn receive_until(&self, work: &Work, deadline: Option<Instant>) -> Result<Reply, LlmError> {
        loop {
            work.check_cancel()?;
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Err(LlmError::NativeUnavailable);
            }
            match self.replies.recv_timeout(Duration::from_millis(20)) {
                Ok(reply) => return Ok(reply),
                Err(mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(LlmError::NativeUnavailable);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
            }
        }
    }

    fn count(&mut self, work: &Work) -> Result<crate::PromptTokenCount, LlmError> {
        self.send(Request::Count {
            request: work.request.clone(),
            thinking: work.config.thinking,
        })?;
        match self.receive(work)? {
            Reply::Counted(result) => result.map_err(Into::into),
            _ => Err(LlmError::NativeUnavailable),
        }
    }

    fn generate(&mut self, work: &Work, metrics: &mut NativeMetrics) -> Result<(), LlmError> {
        work.memory_pid.store(self.child.id(), Ordering::Relaxed);
        if self.gpu.is_some() {
            metrics.cpu_backend = "cuda";
            metrics.gpu = self.gpu.clone();
        } else {
            metrics.cpu_backend = "avx2";
            metrics.cpu_instruction_sets = cpu::INSTRUCTIONS
                .iter()
                .map(|name| (*name).into())
                .collect();
        }
        let offset = millis(work.submitted);
        (metrics.prompt_batch, metrics.prompt_microbatch) = work
            .config
            .optimized_batches
            .unwrap_or((work.config.prompt_batch, work.config.prompt_microbatch));
        self.send(Request::Generate {
            request: work.request.clone(),
            threads: work.config.threads as usize,
            batch_threads: work.config.batch_threads.unwrap_or(work.config.threads) as usize,
            batch: metrics.prompt_batch,
            microbatch: metrics.prompt_microbatch,
            thinking: work.config.thinking,
        })?;
        loop {
            match self.receive(work)? {
                Reply::Stage(stage) => work.report(stage),
                Reply::Progress => work.progress()?,
                Reply::Text(text) => {
                    if !text.trim().is_empty() {
                        metrics
                            .first_visible_token_ms
                            .get_or_insert_with(|| millis(work.submitted));
                    }
                    metrics.streamed |= !text.is_empty();
                    work.write(text)?;
                }
                Reply::Done(child, stop_reason, result) => {
                    if self.gpu.is_some() {
                        metrics.gpu = child.gpu.or_else(|| self.gpu.clone());
                    }
                    metrics.context_creation_ms = child.context_creation_ms;
                    metrics.prompt_tokens = child.prompt_tokens;
                    metrics.prompt_evaluation_ms = child.prompt_evaluation_ms;
                    metrics.first_sample_ms = child
                        .first_sample_ms
                        .map(|time| time.saturating_add(offset));
                    metrics.generated_tokens = child.generated_tokens;
                    metrics.reasoning_tokens = child.reasoning_tokens;
                    metrics.generation_ms = child.generation_ms;
                    metrics.tokens_per_second = child.tokens_per_second;
                    metrics.stop_reason = match stop_reason.as_deref() {
                        Some("end_of_generation") => Some("end_of_generation"),
                        Some("token_limit") => Some("token_limit"),
                        _ => None,
                    };
                    return result.map_err(Into::into);
                }
                _ => return Err(LlmError::NativeUnavailable),
            }
        }
    }

    fn stop(&mut self) {
        if self.alive {
            self.alive = false;
            drop(self.input.take());
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(super) struct MemoryPeak {
    stop: mpsc::Sender<()>,
    sampler: std::thread::JoinHandle<Option<u64>>,
}

impl MemoryPeak {
    pub(super) fn start(pid: Arc<AtomicU32>) -> Option<Self> {
        let (stop, stopped) = mpsc::channel();
        let sampler = std::thread::Builder::new()
            .name("rust-rag-cpu-memory".into())
            .spawn(move || {
                let mut system = System::new();
                let mut tracked = 0;
                let mut peak = None;
                loop {
                    let current = pid.load(Ordering::Relaxed);
                    if tracked != current {
                        peak = None;
                        tracked = current;
                    }
                    let target = Pid::from_u32(current);
                    system.refresh_processes_specifics(
                        ProcessesToUpdate::Some(&[target]),
                        true,
                        ProcessRefreshKind::nothing().with_memory(),
                    );
                    if let Some(process) = system.process(target) {
                        peak = peak.max(Some(process.memory()));
                    }
                    if stopped.recv_timeout(Duration::from_millis(100))
                        != Err(mpsc::RecvTimeoutError::Timeout)
                    {
                        return peak;
                    }
                }
            })
            .ok()?;
        Some(Self { stop, sampler })
    }

    pub(super) fn finish(self) -> Option<u64> {
        let _ = self.stop.send(());
        self.sampler.join().ok().flatten()
    }
}

fn emit(reply: Reply) -> io::Result<()> {
    send_frame(io::stdout().lock(), &reply)
}

pub(super) fn serve() -> io::Result<()> {
    if !cfg!(feature = "cuda-worker")
        && (option_env!("GGML_AVX2") != Some("ON")
            || option_env!("GGML_CPU_REPACK") != Some("OFF")
            || !cpu::select_optimized(cpu::detect(), false, true))
    {
        return Err(io::ErrorKind::Unsupported.into());
    }
    let (requests, input) = mpsc::sync_channel(1);
    // Keep watching the parent's pipe during native calls. The parent owns
    // the writer, so EOF must stop even a worker that is still in llama.cpp.
    std::thread::Builder::new()
        .name("rust-rag-cpu-parent".into())
        .spawn(move || {
            let mut stdin = BufReader::new(io::stdin().lock());
            loop {
                match read_frame(&mut stdin) {
                    Ok(request) => {
                        if requests.try_send(request).is_err() {
                            std::process::exit(1);
                        }
                    }
                    Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                        std::process::exit(0);
                    }
                    Err(_) => std::process::exit(1),
                }
            }
        })?;
    emit(Reply::Ready(PROTOCOL))?;
    let (path, gpu) = match input.recv() {
        Ok(Request::Load(path)) if !cfg!(feature = "cuda-worker") => (path, None),
        Ok(Request::LoadCuda(path, layers, context, capability, driver))
            if cfg!(feature = "cuda-worker") =>
        {
            let Ok(d) = llama::cuda_device() else {
                return emit(Reply::Loaded(Err(Failure::Unavailable)));
            };
            if !cuda::fits(
                d.memory_free as u64,
                fs::metadata(&path)?.len(),
                context,
                layers,
                true,
            ) {
                return emit(Reply::Loaded(Err(Failure::OutOfMemory)));
            }
            let info = GpuMetrics {
                name: d.description,
                compute_capability: capability,
                driver,
                total_bytes: d.memory_total as u64,
                available_bytes: d.memory_free as u64,
                used_bytes: 0,
                incremental_bytes: 0,
                offloaded_layers: layers.unwrap_or(i32::MAX as u32),
                total_layers: 0,
            };
            (path, Some(info))
        }
        _ => return Err(io::ErrorKind::InvalidData.into()),
    };
    let layers = gpu.as_ref().map_or(0, |gpu| gpu.offloaded_layers);
    let model = match inspect_model(&path)
        .and_then(|file| llama::load_layers(&file.path, &CancellationToken::new(), layers))
    {
        Ok(m) => m,
        Err(error) => return emit(Reply::Loaded(Err(error.into()))),
    };
    let mut gpu = gpu;
    if let Some(info) = &mut gpu {
        info.total_layers = model.n_layer() + 1;
        info.offloaded_layers = layers.min(info.total_layers);
        emit(Reply::CudaLoaded(info.clone()))?;
    } else {
        emit(Reply::Loaded(Ok(())))?;
    }
    loop {
        let (request, config) = match input.recv() {
            Ok(Request::Count { request, thinking }) => {
                let result = llama::chat_tokens(&model, &request, thinking).map(|tokens| {
                    crate::PromptTokenCount {
                        prompt_tokens: tokens.len(),
                        context_limit: request
                            .settings
                            .context_window
                            .min(model.n_ctx_train() as usize),
                    }
                });
                emit(Reply::Counted(result.map_err(Into::into)))?;
                continue;
            }
            Ok(Request::Generate {
                request,
                threads,
                batch_threads,
                batch,
                microbatch,
                thinking,
            }) => {
                let config = NativeModelConfig::new(&path)
                    .and_then(|config| config.with_threads(threads))
                    .and_then(|config| config.with_batch_threads(batch_threads))
                    .and_then(|config| config.with_prompt_batches(batch, microbatch))
                    .map(|config| config.with_thinking(thinking));
                (request, config)
            }
            _ => return Err(io::ErrorKind::InvalidData.into()),
        };
        let mut metrics = NativeMetrics {
            gpu: gpu.clone(),
            ..NativeMetrics::default()
        };
        let result = config.and_then(|mut config| {
            if gpu.is_some() {
                config.execution = ExecutionBackend::Cuda;
            }
            request.settings.validate()?;
            if request.settings.context_window > 65_536
                || request.settings.max_output_tokens >= request.settings.context_window
            {
                return Err(LlmError::Configuration(
                    "native output must fit in the context window".into(),
                ));
            }
            let (output, mut receiver) = async_mpsc::channel(16);
            let work = Work {
                count_only: false,
                _resource_guard: None,
                config,
                request,
                cancel: CancellationToken::new(),
                output,
                status: Some(Arc::new(|stage| {
                    let _ = emit(Reply::Stage(stage));
                })),
                diagnostics: None,
                submitted: Instant::now(),
                timed_out: Arc::default(),
                memory_pid: Arc::new(AtomicU32::new(std::process::id())),
            };
            std::thread::scope(|scope| {
                scope.spawn(move || {
                    while let Some(item) = receiver.blocking_recv() {
                        let result = match item {
                            WorkerOutput::Progress => emit(Reply::Progress),
                            WorkerOutput::Text(text) => emit(Reply::Text(text)),
                            WorkerOutput::Count(_) => break,
                            WorkerOutput::Finished(_) => break,
                        };
                        if result.is_err() {
                            break;
                        }
                    }
                });
                let result = CpuBackend.generate(&model, &work, &mut metrics);
                drop(work);
                result
            })
        });
        let reason = metrics.stop_reason.map(str::to_owned);
        emit(Reply::Done(
            Box::new(metrics),
            reason,
            result.map_err(Into::into),
        ))?;
    }
}
