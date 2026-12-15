use std::num::NonZeroU32;
use std::path::Path;
use std::sync::OnceLock;
use std::time::Instant;

use llama_cpp_2::context::params::LlamaContextParams;
use llama_cpp_2::llama_backend::LlamaBackend;
use llama_cpp_2::llama_batch::LlamaBatch;
use llama_cpp_2::model::{LlamaChatMessage, LlamaModel, params::LlamaModelParams};
use llama_cpp_2::sampling::LlamaSampler;
use llama_cpp_2::token::LlamaToken;

use super::{
    CancellationToken, EngineBackend, GenerationRequest, LlmError, NativeMetrics, NativeStage,
    OutputDecoder, Work, millis,
};

pub(super) struct CpuBackend;

// llama.cpp initializes its backend once per process. Request, model and context
// state are owned by the individual engines.
fn backend() -> Result<&'static LlamaBackend, LlmError> {
    #[cfg(target_arch = "x86_64")]
    if matches!(option_env!("GGML_AVX2"), Some("ON"))
        && !(std::is_x86_feature_detected!("avx2")
            && std::is_x86_feature_detected!("fma")
            && std::is_x86_feature_detected!("f16c")
            && std::is_x86_feature_detected!("bmi2"))
    {
        return Err(LlmError::Configuration(
            "this native build requires AVX2, FMA, F16C and BMI2; use the portable build on this CPU"
                .into(),
        ));
    }
    static BACKEND: OnceLock<Result<LlamaBackend, llama_cpp_2::LlamaCppError>> = OnceLock::new();
    BACKEND
        .get_or_init(|| {
            let mut backend = LlamaBackend::init()?;
            backend.void_logs();
            Ok(backend)
        })
        .as_ref()
        .map_err(|_| LlmError::NativeUnavailable)
}

pub(super) fn load_layers(
    path: &Path,
    cancellation: &CancellationToken,
    layers: u32,
) -> Result<LlamaModel, LlmError> {
    let cancellation = cancellation.clone();
    let params = LlamaModelParams::default()
        .with_n_gpu_layers(layers)
        .with_progress_callback(move |_| !cancellation.is_cancelled());
    LlamaModel::load_from_file(backend()?, path, &params).map_err(|_| LlmError::InvalidModel)
}

#[cfg(all(windows, target_arch = "x86_64"))]
pub(super) fn cuda_device() -> Result<llama_cpp_2::LlamaBackendDevice, LlmError> {
    if !backend()?.supports_gpu_offload() {
        return Err(LlmError::NativeUnavailable);
    }
    llama_cpp_2::list_llama_ggml_backend_devices()
        .into_iter()
        .find(|d| d.backend == "CUDA" && d.memory_total > 0)
        .ok_or(LlmError::NativeUnavailable)
}

impl EngineBackend for CpuBackend {
    type Model = LlamaModel;

    fn load(&self, path: &Path, cancellation: &CancellationToken) -> Result<LlamaModel, LlmError> {
        load_layers(path, cancellation, 0)
    }

    fn count(&self, model: &LlamaModel, work: &Work) -> Result<crate::PromptTokenCount, LlmError> {
        work.check_cancel()?;
        let tokens = chat_tokens(model, &work.request, work.config.thinking)?;
        work.check_cancel()?;
        Ok(crate::PromptTokenCount {
            prompt_tokens: tokens.len(),
            context_limit: work
                .request
                .settings
                .context_window
                .min(model.n_ctx_train() as usize),
        })
    }

    fn generate(
        &self,
        model: &LlamaModel,
        work: &Work,
        metrics: &mut NativeMetrics,
    ) -> Result<(), LlmError> {
        let settings = &work.request.settings;
        let tokens = chat_tokens(model, &work.request, work.config.thinking)?;
        metrics.prompt_tokens = tokens.len();
        let capacity = settings.context_window.min(model.n_ctx_train() as usize);
        if tokens.is_empty() || tokens.len().saturating_add(settings.max_output_tokens) > capacity {
            return Err(LlmError::Configuration("prompt and output exceed the native model context; reduce retrieval or output limits".into()));
        }
        let batch_size = work.config.prompt_batch;
        let offload =
            work.config.execution == super::ExecutionBackend::Cuda && cfg!(feature = "cuda-worker");
        let params = LlamaContextParams::default()
            .with_n_ctx(NonZeroU32::new(capacity as u32))
            .with_n_batch(batch_size as u32)
            .with_n_ubatch(work.config.prompt_microbatch as u32)
            .with_n_threads(work.config.threads)
            .with_n_threads_batch(work.config.batch_threads.unwrap_or(work.config.threads))
            .with_offload_kqv(offload)
            .with_op_offload(offload);
        let creating = Instant::now();
        let mut context = model
            .new_context(backend()?, params)
            .map_err(|_| LlmError::NativeOutOfMemory)?;
        metrics.context_creation_ms = Some(millis(creating));
        #[cfg(all(windows, target_arch = "x86_64"))]
        if offload && let Some(gpu) = &mut metrics.gpu {
            let device = cuda_device()?;
            let free = device.memory_free as u64;
            gpu.incremental_bytes = gpu.available_bytes.saturating_sub(free);
            gpu.available_bytes = free;
            gpu.used_bytes = gpu.total_bytes.saturating_sub(free);
        }
        let mut batch = LlamaBatch::new(batch_size, 1);
        let mut position = 0;
        work.report(NativeStage::EvaluatingPrompt);
        work.progress()?;
        let evaluating = Instant::now();
        for chunk in tokens.chunks(batch_size) {
            work.check_cancel()?;
            batch.clear();
            for &token in chunk {
                position += 1;
                batch
                    .add(token, position - 1, &[0], position as usize == tokens.len())
                    .map_err(|_| LlmError::NativeUnavailable)?;
            }
            context
                .decode(&mut batch)
                .map_err(|_| LlmError::NativeDecode)?;
            work.progress()?;
        }
        metrics.prompt_evaluation_ms = Some(millis(evaluating));
        let mut sampler = if settings.temperature == 0.0 {
            LlamaSampler::greedy()
        } else {
            LlamaSampler::chain_simple([
                LlamaSampler::top_k(20),
                LlamaSampler::top_p(if work.config.thinking { 0.95 } else { 0.8 }, 1),
                LlamaSampler::temp(settings.temperature),
                LlamaSampler::dist(u32::MAX),
            ])
        };
        let vocab = model.vocab();
        let mut decoder = OutputDecoder::default();
        work.report(NativeStage::Generating);
        let generating = Instant::now();
        let result = (|| {
            work.check_cancel()?;
            for index in 0..settings.max_output_tokens {
                work.check_cancel()?;
                let token = sampler.sample(&context, -1);
                metrics
                    .first_sample_ms
                    .get_or_insert_with(|| millis(work.submitted));
                if vocab.is_eog(token) {
                    metrics.stop_reason = Some("end_of_generation");
                    break;
                }
                metrics.generated_tokens += 1;
                let piece = vocab.token_to_piece(token, true, None);
                let reasoning_before = decoder.is_reasoning();
                let visible = decoder.push(&piece);
                if reasoning_before || decoder.is_reasoning() {
                    metrics.reasoning_tokens += 1;
                }
                if reasoning_before != decoder.is_reasoning() {
                    work.report(if decoder.is_reasoning() {
                        NativeStage::Thinking
                    } else {
                        NativeStage::Generating
                    });
                }
                if !visible.trim().is_empty() {
                    metrics
                        .first_visible_token_ms
                        .get_or_insert_with(|| millis(work.submitted));
                }
                work.write(visible)?;
                if index + 1 == settings.max_output_tokens {
                    metrics.stop_reason = Some("token_limit");
                    break;
                }
                batch.clear();
                batch
                    .add(token, position, &[0], true)
                    .map_err(|_| LlmError::NativeUnavailable)?;
                position += 1;
                context
                    .decode(&mut batch)
                    .map_err(|_| LlmError::NativeDecode)?;
            }
            let tail = decoder.finish();
            if !tail.trim().is_empty() {
                metrics
                    .first_visible_token_ms
                    .get_or_insert_with(|| millis(work.submitted));
            }
            work.write(tail)?;
            if metrics.first_visible_token_ms.is_none() {
                return Err(LlmError::NativeNoAnswer);
            }
            Ok(())
        })();
        metrics.generation_ms = Some(millis(generating));
        let seconds = generating.elapsed().as_secs_f64();
        if seconds > 0.0 {
            metrics.tokens_per_second = Some(metrics.generated_tokens as f64 / seconds);
        }
        result
    }
}

pub(super) fn chat_tokens(
    model: &LlamaModel,
    request: &GenerationRequest,
    thinking: bool,
) -> Result<Vec<LlamaToken>, LlmError> {
    let template = model
        .chat_template(None)
        .map_err(|_| LlmError::UnsupportedChatTemplate)?;
    let vocab = model.vocab();
    let arch = model
        .meta_val_str("general.architecture")
        .unwrap_or_default();
    let template_text = template
        .to_str()
        .map_err(|_| LlmError::UnsupportedChatTemplate)?;
    if matches!(arch.as_str(), "qwen3" | "qwen3moe") && template_text.contains("<|im_start|>") {
        let hybrid = template_text.contains("enable_thinking");
        let suffix = qwen_suffix(hybrid, thinking)?;
        // Parse special tokens only in the trusted ChatML delimiters.
        let system = request.system_prompt.trim();
        let mut tokens = if system.is_empty() {
            vocab.tokenize(b"<|im_start|>user\n", true, true)
        } else {
            let mut tokens = vocab.tokenize(b"<|im_start|>system\n", true, true);
            tokens.extend(vocab.tokenize(system.as_bytes(), false, false));
            tokens.extend(vocab.tokenize(b"<|im_end|>\n<|im_start|>user\n", false, true));
            tokens
        };
        tokens.extend(vocab.tokenize(request.user_prompt.as_bytes(), false, false));
        tokens.extend(vocab.tokenize(b"<|im_end|>\n<|im_start|>assistant\n", false, true));
        tokens.extend(vocab.tokenize(suffix.as_bytes(), false, true));
        return Ok(tokens);
    }
    if thinking {
        return Err(LlmError::UnsupportedChatTemplate);
    }
    let messages = [
        ("system", &request.system_prompt),
        ("user", &request.user_prompt),
    ]
    .into_iter()
    .filter(|(role, content)| *role != "system" || !content.is_empty())
    .map(|(role, content)| LlamaChatMessage::new(role.to_owned(), content.clone()))
    .collect::<Result<Vec<_>, _>>()
    .map_err(|_| LlmError::UnsupportedChatTemplate)?;
    let text = model
        .apply_chat_template(&template, &messages, true)
        .map_err(|_| LlmError::UnsupportedChatTemplate)?;
    Ok(vocab.tokenize(text.as_bytes(), true, true))
}

pub(super) fn qwen_suffix(hybrid: bool, thinking: bool) -> Result<&'static str, LlmError> {
    match (hybrid, thinking) {
        (true, false) => Ok("<think>\n\n</think>\n\n"),
        (false, true) => Err(LlmError::UnsupportedChatTemplate),
        _ => Ok(""),
    }
}
