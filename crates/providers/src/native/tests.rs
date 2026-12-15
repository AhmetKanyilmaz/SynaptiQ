use super::*;
use futures_util::StreamExt;

#[test]
fn optimized_worker_requires_every_feature_and_can_be_disabled() {
    use super::cpu::{INSTRUCTIONS, select_optimized};

    let all = [true; INSTRUCTIONS.len()];
    assert!(select_optimized(all, false, true));
    assert!(!select_optimized(all, true, true));
    assert!(!select_optimized(all, false, false));
    for index in 0..all.len() {
        let mut missing = all;
        missing[index] = false;
        assert!(!select_optimized(missing, false, true));
    }
}

#[test]
fn model_configuration_rejects_network_and_invalid_parameters() {
    for path in [
        "https://example.invalid/model.gguf",
        "//server/share/model.gguf",
        r"\\server\share\model.gguf",
        "relative.gguf",
    ] {
        assert!(NativeModelConfig::new(path).is_err());
    }
    let path = std::env::temp_dir().join("model.gguf");
    assert!(
        NativeModelConfig::new(&path)
            .unwrap()
            .with_threads(0)
            .is_err()
    );
    let config = NativeModelConfig::new(path).unwrap();
    assert!(config.clone().with_batch_threads(0).is_err());
    assert!(config.clone().with_prompt_batches(32, 0).is_err());
    assert!(config.clone().with_prompt_batches(32, 64).is_err());
    assert!(config.with_prompt_batches(128, 32).is_ok());
}

#[test]
fn thinking_and_utf8_survive_token_boundaries() {
    let mut decoder = OutputDecoder::default();
    let mut answer = String::new();
    for bytes in [
        b"<thi".as_slice(),
        b"nk>private</th",
        b"ink> T\xc3",
        b"\xbcrk\xc3",
        b"\xa7e",
    ] {
        answer.push_str(&decoder.push(bytes));
    }
    answer.push_str(&decoder.finish());
    assert_eq!(answer, " Türkçe");
    assert_eq!(
        llama::qwen_suffix(true, false).unwrap(),
        "<think>\n\n</think>\n\n"
    );
    assert_eq!(llama::qwen_suffix(true, true).unwrap(), "");
    assert_eq!(llama::qwen_suffix(false, false).unwrap(), "");
    assert!(llama::qwen_suffix(false, true).is_err());
}

#[tokio::test]
async fn worker_streams_and_cancels() {
    struct Fake;
    impl EngineBackend for Fake {
        type Model = ();
        fn load(&self, _: &Path, _: &CancellationToken) -> Result<(), LlmError> {
            Ok(())
        }
        fn generate(&self, _: &(), work: &Work, _: &mut NativeMetrics) -> Result<(), LlmError> {
            work.write("Türkçe".to_owned())?;
            while !work.cancel.is_cancelled() && !work.output.is_closed() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(LlmError::Cancelled)
        }
    }
    let engine =
        NativeEngine::spawn(Fake, Duration::from_millis(10), NativeLoadGate::default()).unwrap();
    let model = TestFile::new(b"GGUF\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    let provider = engine.provider(NativeModelConfig::new(&model.0).unwrap());
    let cancellation = CancellationToken::new();
    let mut stream = provider
        .generate_stream(request(), cancellation.clone())
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap().unwrap(), "Türkçe");
    cancellation.cancel();
    assert_eq!(stream.next().await.unwrap(), Err(LlmError::Cancelled));
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn worker_with_no_visible_output_times_out() {
    struct Silent;
    impl EngineBackend for Silent {
        type Model = ();
        fn load(&self, _: &Path, _: &CancellationToken) -> Result<(), LlmError> {
            Ok(())
        }
        fn generate(&self, _: &(), work: &Work, _: &mut NativeMetrics) -> Result<(), LlmError> {
            work.progress()?;
            while !work.cancel.is_cancelled() {
                std::thread::sleep(Duration::from_millis(1));
            }
            Err(LlmError::Cancelled)
        }
    }
    let engine =
        NativeEngine::spawn(Silent, Duration::from_secs(1), NativeLoadGate::default()).unwrap();
    let file = TestFile::new(b"GGUF\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    let config = NativeModelConfig::new(&file.0)
        .unwrap()
        .with_output_timeout(Duration::from_millis(30))
        .unwrap();
    let provider = engine.provider(config);
    let cancellation = CancellationToken::new();
    let mut stream = provider
        .generate_stream(request(), cancellation.clone())
        .await
        .unwrap();
    assert_eq!(
        stream.next().await.unwrap(),
        Err(LlmError::NativeOutputTimeout)
    );
    assert!(!cancellation.is_cancelled());
    assert!(stream.next().await.is_none());
}

#[tokio::test]
async fn model_cache_reuses_evicts_and_is_isolated() {
    struct Fake(mpsc::Sender<()>);
    struct Model(mpsc::Sender<()>);
    impl Drop for Model {
        fn drop(&mut self) {
            let _ = self.0.send(());
        }
    }
    impl EngineBackend for Fake {
        type Model = Model;
        fn load(&self, _: &Path, _: &CancellationToken) -> Result<Model, LlmError> {
            self.0.send(()).unwrap();
            Ok(Model(self.0.clone()))
        }
        fn generate(&self, _: &Model, work: &Work, _: &mut NativeMetrics) -> Result<(), LlmError> {
            work.write("answer".to_owned())
        }
    }
    async fn generate(provider: &NativeProvider) {
        let mut stream = provider
            .generate_stream(request(), CancellationToken::new())
            .await
            .unwrap();
        assert_eq!(stream.next().await.unwrap().unwrap(), "answer");
        assert!(stream.next().await.is_none());
    }
    let file = TestFile::new(b"GGUF\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    let config = NativeModelConfig::new(&file.0).unwrap();
    let (first, first_events) = mpsc::channel();
    let engine = NativeEngine::spawn(
        Fake(first),
        Duration::from_millis(500),
        NativeLoadGate::default(),
    )
    .unwrap();
    let provider = engine.provider(config.clone());
    generate(&provider).await;
    first_events.recv_timeout(Duration::from_secs(5)).unwrap(); // first load
    generate(&provider).await;
    assert!(first_events.try_recv().is_err()); // uses the cached model
    let (second, second_events) = mpsc::channel();
    let separate = NativeEngine::spawn(
        Fake(second),
        Duration::from_secs(5),
        NativeLoadGate::default(),
    )
    .unwrap();
    generate(&separate.provider(config)).await;
    second_events.recv_timeout(Duration::from_secs(5)).unwrap(); // independent load
    first_events.recv_timeout(Duration::from_secs(5)).unwrap(); // idle drop
    generate(&provider).await;
    first_events.recv_timeout(Duration::from_secs(5)).unwrap(); // reload after eviction
}

#[tokio::test]
async fn memory_budget_rejects_before_native_load() {
    let engine = NativeEngine::new(Duration::from_secs(1)).unwrap();
    let model = TestFile::new(b"GGUF\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    let provider = engine.provider(
        NativeModelConfig::new(&model.0)
            .unwrap()
            .with_memory_budget(1),
    );
    let mut stream = provider
        .generate_stream(request(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(
        stream.next().await.unwrap(),
        Err(LlmError::NativeOutOfMemory)
    );
}

#[tokio::test]
async fn invalid_model_is_rejected_without_loading_backend() {
    let engine = NativeEngine::new(Duration::from_secs(1)).unwrap();
    let model = TestFile::new(b"invalid");
    let provider = engine.provider(NativeModelConfig::new(&model.0).unwrap());
    assert!(!provider.endpoint_is_remote());
    assert_eq!(
        provider.check_availability().await,
        Err(LlmError::InvalidModel)
    );
    let mut stream = provider
        .generate_stream(request(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap(), Err(LlmError::InvalidModel));
}

#[tokio::test]
async fn malformed_gguf_reaches_native_loader_and_returns_an_error() {
    let engine = NativeEngine::new(Duration::from_secs(1)).unwrap();
    let model = TestFile::new(b"GGUF\xff\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
    let provider = engine.provider(NativeModelConfig::new(&model.0).unwrap());
    let mut stream = provider
        .generate_stream(request(), CancellationToken::new())
        .await
        .unwrap();
    assert_eq!(stream.next().await.unwrap(), Err(LlmError::InvalidModel));
}

fn local_test_engine() -> NativeEngine {
    let idle = Duration::from_secs(30);
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let Some(worker) = std::env::var_os("RUST_RAG_TEST_AVX2_WORKER") {
        return NativeEngine::with_windows_cpu_worker(
            idle,
            Default::default(),
            PathBuf::from(worker),
        )
        .unwrap();
    }
    #[cfg(all(windows, target_arch = "x86_64"))]
    if let Some(worker) = std::env::var_os("RUST_RAG_TEST_CUDA_WORKER") {
        let worker = PathBuf::from(worker);
        return NativeEngine::with_windows_workers(
            idle,
            Default::default(),
            worker.with_file_name("rust-rag-cpu-avx2.exe"),
            worker,
        )
        .unwrap();
    }
    NativeEngine::new(idle).unwrap()
}

fn assert_local_backend(metrics: &NativeMetrics) {
    if std::env::var_os("RUST_RAG_TEST_CUDA_WORKER").is_some() {
        assert_eq!(
            metrics.cpu_backend, "cuda",
            "{:?}",
            metrics.fallback_reasons
        );
        assert!(metrics.fallback_reasons.is_empty());
        let gpu = metrics.gpu.as_ref().unwrap();
        assert!(gpu.total_layers > 0);
        assert_eq!(gpu.offloaded_layers, gpu.total_layers);
    } else if std::env::var_os("RUST_RAG_TEST_OLD_WORKER").is_some() {
        assert_eq!(metrics.cpu_backend, "portable");
        assert!(
            metrics
                .fallback_reasons
                .iter()
                .any(|reason| reason == "avx2")
        );
    } else if std::env::var_os("RUST_RAG_TEST_AVX2_WORKER").is_some() {
        assert_eq!(metrics.cpu_backend, "avx2");
    } else {
        assert_eq!(metrics.cpu_backend, "portable");
    }
}

#[tokio::test]
#[ignore = "requires a local GGUF, supplied explicitly through RUST_RAG_TEST_GGUF"]
async fn local_gguf_smoke() {
    let path = std::env::var_os("RUST_RAG_TEST_GGUF").expect("set an absolute local GGUF path");
    let engine = local_test_engine();
    let (measurements, diagnostics) = mpsc::channel();
    let provider = engine
        .provider(NativeModelConfig::new(PathBuf::from(path)).unwrap())
        .with_status(|stage| eprintln!("{stage:?}"))
        .with_diagnostics(move |metrics| {
            eprintln!("{}", serde_json::to_string(&metrics).unwrap());
            let _ = measurements.send(metrics);
        });
    let mut greeting = request();
    greeting.system_prompt.clear();
    greeting.user_prompt = "Merhaba".into();
    greeting.settings.context_window = 4096;
    greeting.settings.temperature = 0.2;
    let counted = provider
        .count_prompt_tokens(greeting.clone(), CancellationToken::new())
        .await
        .unwrap()
        .expect("native provider supports counting");
    assert!(counted.prompt_tokens > 0);
    assert!(counted.context_limit >= counted.prompt_tokens + greeting.settings.max_output_tokens);
    let cancelled = CancellationToken::new();
    cancelled.cancel();
    assert!(matches!(
        provider
            .count_prompt_tokens(greeting.clone(), cancelled)
            .await,
        Err(LlmError::Cancelled)
    ));
    let mut stream = provider
        .generate_stream(greeting.clone(), CancellationToken::new())
        .await
        .unwrap();
    let mut text = String::new();
    let mut chunks = 0;
    while let Some(piece) = stream.next().await {
        let piece = piece.unwrap();
        eprint!("{piece}");
        text.push_str(&piece);
        chunks += 1;
    }
    eprintln!();
    assert!(chunks > 1, "expected incremental output");
    assert!(!text.contains('\u{fffd}'));
    assert!(
        ["merhaba", "selam", "nasıl"]
            .iter()
            .any(|word| text.to_lowercase().contains(word)),
        "{text:?}"
    );
    let metrics = diagnostics.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(metrics.prompt_tokens, counted.prompt_tokens);
    assert!(
        metrics.model_load_ms.is_none(),
        "generation should reuse the counted model"
    );
    assert_local_backend(&metrics);
    assert!(metrics.generated_tokens <= greeting.settings.max_output_tokens);
    assert!(metrics.first_visible_token_ms.is_some());

    greeting.settings.max_output_tokens = 2;
    let mut limited = provider
        .generate_stream(greeting.clone(), CancellationToken::new())
        .await
        .unwrap();
    while let Some(piece) = limited.next().await {
        piece.unwrap();
    }
    let metrics = diagnostics.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(metrics.generated_tokens, 2);
    assert_eq!(metrics.stop_reason, Some("token_limit"));
    assert!(
        metrics.model_load_ms.is_none(),
        "should reuse the loaded model"
    );

    let mut too_long = greeting.clone();
    too_long.user_prompt = "word ".repeat(5000);
    let long_count = provider
        .count_prompt_tokens(too_long.clone(), CancellationToken::new())
        .await
        .unwrap()
        .unwrap();
    assert!(long_count.prompt_tokens > long_count.context_limit);
    let mut rejected = provider
        .generate_stream(too_long, CancellationToken::new())
        .await
        .unwrap();
    assert!(matches!(
        rejected.next().await,
        Some(Err(LlmError::Configuration(_)))
    ));
    let _ = diagnostics.recv_timeout(Duration::from_secs(1)).unwrap();

    greeting.settings.max_output_tokens = 64;
    let stop = CancellationToken::new();
    let mut cancelled = provider
        .generate_stream(greeting, stop.clone())
        .await
        .unwrap();
    assert!(!cancelled.next().await.unwrap().unwrap().is_empty());
    stop.cancel();
    assert_eq!(cancelled.next().await.unwrap(), Err(LlmError::Cancelled));
}

#[tokio::test]
#[ignore = "requires a local hybrid Qwen3 GGUF through RUST_RAG_TEST_GGUF"]
async fn local_gguf_thinking_budget() {
    let path = std::env::var_os("RUST_RAG_TEST_GGUF").expect("set an absolute local GGUF path");
    let engine = local_test_engine();
    let (measurements, diagnostics) = mpsc::channel();
    let provider = engine
        .provider(
            NativeModelConfig::new(PathBuf::from(path))
                .unwrap()
                .with_thinking(true),
        )
        .with_diagnostics(move |metrics| {
            eprintln!("{}", serde_json::to_string(&metrics).unwrap());
            let _ = measurements.send(metrics);
        });
    let mut greeting = request();
    greeting.system_prompt.clear();
    greeting.user_prompt = "Merhaba".into();
    greeting.settings.max_output_tokens = 12;
    let mut stream = provider
        .generate_stream(greeting, CancellationToken::new())
        .await
        .unwrap();
    let mut ended_without_answer = false;
    while let Some(item) = stream.next().await {
        match item {
            Ok(text) => assert!(text.trim().is_empty(), "hidden reasoning was emitted"),
            Err(LlmError::NativeNoAnswer) => ended_without_answer = true,
            Err(error) => panic!("{error}"),
        }
    }
    let metrics = diagnostics.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_local_backend(&metrics);
    assert!(metrics.reasoning_tokens > 0);
    assert_eq!(metrics.generated_tokens, 12);
    assert_eq!(metrics.stop_reason, Some("token_limit"));
    assert!(ended_without_answer);
}

fn request() -> GenerationRequest {
    GenerationRequest {
        system_prompt: "Provide a short answer.".to_owned(),
        user_prompt: "Türkçe merhaba de.".to_owned(),
        settings: GenerationSettings {
            context_window: 512,
            max_output_tokens: 64,
            temperature: 0.0,
        },
    }
}

struct TestFile(PathBuf);

impl TestFile {
    fn new(bytes: &[u8]) -> Self {
        use std::sync::atomic::{AtomicUsize, Ordering};
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("rust-rag-native-{}-{id}.gguf", std::process::id()));
        std::fs::write(&path, bytes).unwrap();
        Self(path)
    }
}

impl Drop for TestFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

#[tokio::test]
async fn cuda_oom_may_retry_only_before_streaming() {
    struct Simulated(bool);
    impl EngineBackend for Simulated {
        type Model = ();
        fn load(&self, _: &Path, _: &CancellationToken) -> Result<(), LlmError> {
            Ok(())
        }
        fn generate(
            &self,
            _: &(),
            work: &Work,
            metrics: &mut NativeMetrics,
        ) -> Result<(), LlmError> {
            if work.config.execution == ExecutionBackend::Cuda {
                metrics.cpu_backend = "cuda";
                if self.0 {
                    work.write("partial".into())?;
                    metrics.streamed = true;
                }
                Err(LlmError::NativeOutOfMemory)
            } else {
                assert_eq!(metrics.fallback_reasons, ["vram"]);
                work.write("cpu".into())
            }
        }
    }
    for started in [true, false] {
        let engine = NativeEngine::spawn(
            Simulated(started),
            Duration::from_secs(1),
            Default::default(),
        )
        .unwrap();
        let file = TestFile::new(b"GGUF\x03\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0");
        let provider = engine.provider(
            NativeModelConfig::new(&file.0)
                .unwrap()
                .with_execution(ExecutionBackend::Cuda, None),
        );
        let mut stream = provider
            .generate_stream(request(), CancellationToken::new())
            .await
            .unwrap();
        if started {
            assert_eq!(stream.next().await.unwrap().unwrap(), "partial");
            assert_eq!(
                stream.next().await.unwrap(),
                Err(LlmError::NativeOutOfMemory)
            );
        } else {
            assert_eq!(stream.next().await.unwrap().unwrap(), "cpu");
        }
        assert!(stream.next().await.is_none());
    }
}
