//! Offline benchmark for an existing local GGUF. See TESTING.md.
use std::error::Error;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use rust_rag_providers::native::{ExecutionBackend, NativeEngine, NativeModelConfig, NativeStage};
use rust_rag_providers::{
    CancellationToken, GenerationRequest, GenerationSettings, LlmError, LlmProvider,
};

#[tokio::main(flavor = "current_thread")]
async fn main() -> Result<(), Box<dyn Error>> {
    let mut args = std::env::args_os().skip(1);
    let model = PathBuf::from(args.next().ok_or(
        "usage: native_cpu_bench <absolute GGUF> [generation threads] [batch threads] [batch] [microbatch] [cancel]",
    )?);
    let parse = |value: Option<std::ffi::OsString>, default: usize| {
        value
            .map(|value| value.to_string_lossy().parse())
            .transpose()
            .map(|value| value.unwrap_or(default))
    };
    let threads = parse(args.next(), 4)?;
    let batch_threads = parse(args.next(), threads)?;
    let batch = parse(args.next(), 32)?;
    let microbatch = parse(args.next(), batch)?;
    let measure_cancel = args.next().is_some_and(|value| value == "cancel");
    let idle = Duration::from_secs(30);
    #[cfg(all(windows, target_arch = "x86_64"))]
    let engine = match std::env::var_os("RUST_RAG_BENCH_WORKER") {
        Some(path) => match std::env::var_os("RUST_RAG_BENCH_CUDA") {
            Some(cuda) => NativeEngine::with_windows_workers(
                idle,
                Default::default(),
                path.into(),
                cuda.into(),
            )?,
            None => NativeEngine::with_windows_cpu_worker(idle, Default::default(), path.into())?,
        },
        None => NativeEngine::new(idle)?,
    };
    #[cfg(not(all(windows, target_arch = "x86_64")))]
    let engine = NativeEngine::new(idle)?;
    let config = NativeModelConfig::new(model)?
        .with_threads(threads)?
        .with_batch_threads(batch_threads)?
        .with_prompt_batches(batch, microbatch)?
        .with_execution(
            if std::env::var_os("RUST_RAG_BENCH_PORTABLE").is_some() {
                ExecutionBackend::Portable
            } else if std::env::var_os("RUST_RAG_BENCH_CUDA").is_some() {
                ExecutionBackend::Cuda
            } else {
                ExecutionBackend::Avx2
            },
            std::env::var("RUST_RAG_BENCH_LAYERS")
                .ok()
                .map(|s| s.parse())
                .transpose()?,
        );
    let mut request = GenerationRequest {
        system_prompt: "You are a helpful assistant. Answer briefly in Turkish.".into(),
        user_prompt: concat!(
            "Bir belge arama uygulamasında kurulum, kullanım ve çalışma alanı ayarlarını düşün. ",
            "Belgeler bilgisayarda kalır ve kaynaklar sayfa numarasıyla gösterilir. ",
            "Uygulamayı ilk kez açan kullanıcıya tek kısa cümleyle nasıl yardım edersin?"
        )
        .into(),
        settings: GenerationSettings {
            context_window: 4096,
            max_output_tokens: 12,
            temperature: 0.0,
        },
    };
    if std::env::var_os("RUST_RAG_BENCH_SMOKE").is_some() {
        request.user_prompt = "Merhaba".into();
        request.settings.max_output_tokens = 4;
    }
    println!(
        "threads={threads} batch_threads={batch_threads} batch={batch} microbatch={microbatch}"
    );
    let repeats = std::env::var("RUST_RAG_BENCH_RUNS")
        .ok()
        .map(|s| s.parse::<usize>())
        .transpose()?
        .unwrap_or(1);
    if repeats > 1 {
        request.system_prompt = "You are a novelist. Always write long detailed stories.".into();
        request.user_prompt = "Write a 3000-word adventure story about a lost ship in the Arctic. Include many scenes and dialogues. Begin with Chapter One.".into();
        request.settings.max_output_tokens = 200;
    }
    let (metrics_tx, metrics_rx) = std::sync::mpsc::channel();
    let provider = engine
        .provider(config.clone())
        .with_diagnostics(move |metrics| {
            let _ = metrics_tx.send(metrics);
        });
    for run in 0..repeats {
        let mut stream = provider
            .generate_stream(request.clone(), CancellationToken::new())
            .await?;
        let mut answer = String::new();
        let mut chunks = 0;
        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            chunks += 1;
            answer.push_str(&chunk);
        }
        if answer.trim().is_empty() {
            return Err("no visible tokens".into());
        }
        let metrics = metrics_rx.recv_timeout(Duration::from_secs(1))?;
        if let Ok(expected) = std::env::var("RUST_RAG_BENCH_EXPECT_BACKEND")
            && metrics.cpu_backend != expected
        {
            return Err(format!(
                "expected CPU backend {expected}, got {}",
                metrics.cpu_backend
            )
            .into());
        }
        if repeats > 1
            && (metrics.generated_tokens < 200 || (run > 0 && metrics.model_load_ms.is_some()))
        {
            return Err(format!(
                "invalid sustained run {}: {} tokens, load {:?}, stop {:?}",
                run + 1,
                metrics.generated_tokens,
                metrics.model_load_ms,
                metrics.stop_reason
            )
            .into());
        }
        println!("{}", serde_json::to_string(&metrics)?);
        println!("stream_chunks={chunks}");
        if let Some(ms) = metrics.prompt_evaluation_ms.filter(|&ms| ms > 0) {
            println!(
                "prompt_tokens_per_second={:.2}",
                metrics.prompt_tokens as f64 * 1000.0 / ms as f64
            );
        }
    }
    if measure_cancel {
        let (stage_tx, mut stage_rx) = tokio::sync::mpsc::unbounded_channel();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel();
        let provider = engine
            .provider(config)
            .with_status(move |stage| {
                let _ = stage_tx.send(stage);
            })
            .with_diagnostics(move |metrics| {
                let _ = finished_tx.send(metrics);
            });
        let cancel = CancellationToken::new();
        let mut stream = provider.generate_stream(request, cancel.clone()).await?;
        tokio::time::timeout(Duration::from_secs(30), async {
            while stage_rx
                .recv()
                .await
                .is_some_and(|stage| stage != NativeStage::EvaluatingPrompt)
            {}
        })
        .await?;
        tokio::time::sleep(Duration::from_millis(100)).await;
        let started = Instant::now();
        cancel.cancel();
        if !matches!(stream.next().await, Some(Err(LlmError::Cancelled))) {
            return Err("cancellation was not propagated".into());
        }
        let consumer_ms = started.elapsed().as_millis();
        let metrics = finished_rx.recv_timeout(Duration::from_secs(180))?;
        if metrics.stop_reason != Some("cancelled") {
            return Err("worker did not observe cancellation".into());
        }
        println!(
            "cancel_consumer_ms={consumer_ms} cancel_worker_ms={}",
            started.elapsed().as_millis()
        );
    }
    Ok(())
}
