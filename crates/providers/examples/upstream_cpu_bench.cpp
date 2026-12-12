// Direct llama.cpp reference for native_cpu_bench on Qwen3. See TESTING.md.
#include "llama.h"

#include <atomic>
#include <chrono>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <thread>
#include <vector>

using Clock = std::chrono::steady_clock;
using namespace std::chrono_literals;

static double ms(Clock::time_point start) {
    return std::chrono::duration<double, std::milli>(Clock::now() - start).count();
}

int main(int argc, char ** argv) {
    if (argc < 6) return 2;
    const int threads = std::atoi(argv[2]);
    const int batch_threads = std::atoi(argv[3]);
    const int batch_size = std::atoi(argv[4]);
    const int microbatch = std::atoi(argv[5]);
    if (threads < 1 || batch_threads < 1 || batch_size < 1 ||
        batch_size > 512 || microbatch < 1 || microbatch > batch_size) return 2;

    llama_log_set([](ggml_log_level, const char *, void *) {}, nullptr);
    llama_backend_init();
    std::printf("%s\n", llama_print_system_info());
    auto model_params = llama_model_default_params();
    model_params.n_gpu_layers = 0;
    const auto started = Clock::now();
    auto * model = llama_model_load_from_file(argv[1], model_params);
    const double load_ms = ms(started);
    if (!model) return 3;
    const auto * vocab = llama_model_get_vocab(model);
    const char * chat_template = llama_model_chat_template(model, nullptr);
    if (!chat_template || !std::strstr(chat_template, "<|im_start|>")) return 3;
    std::vector<llama_token> prompt;
    const auto append = [&](const char * piece, bool add_special, bool parse_special) {
        llama_token tokens[512];
        const int count = llama_tokenize(vocab, piece, static_cast<int>(std::strlen(piece)),
                                         tokens, 512, add_special, parse_special);
        if (count < 0) std::exit(4);
        prompt.insert(prompt.end(), tokens, tokens + count);
    };
    append("<|im_start|>system\n", true, true);
    append("You are a helpful assistant. Answer briefly in Turkish.", false, false);
    append("<|im_end|>\n<|im_start|>user\n", false, true);
    append("Bir belge arama uygulamasında kurulum, kullanım ve çalışma alanı ayarlarını düşün. "
           "Belgeler bilgisayarda kalır ve kaynaklar sayfa numarasıyla gösterilir. "
           "Uygulamayı ilk kez açan kullanıcıya tek kısa cümleyle nasıl yardım edersin?", false, false);
    append("<|im_end|>\n<|im_start|>assistant\n", false, true);
    if (std::strstr(chat_template, "enable_thinking")) append("<think>\n\n</think>\n\n", false, true);

    auto params = llama_context_default_params();
    params.n_ctx = 4096;
    params.n_batch = batch_size;
    params.n_ubatch = microbatch;
    params.n_threads = threads;
    params.n_threads_batch = batch_threads;
    params.offload_kqv = false;
    params.op_offload = false;
    auto * context = llama_init_from_model(model, params);
    if (!context) return 5;
    auto batch = llama_batch_init(batch_size, 0, 1);
    const auto add = [&](llama_token token, int position, bool logits) {
        const int i = batch.n_tokens++;
        batch.token[i] = token;
        batch.pos[i] = position;
        batch.n_seq_id[i] = 1;
        batch.seq_id[i][0] = 0;
        batch.logits[i] = logits;
    };
    const auto prefill = [&](const std::atomic<bool> & cancel) {
        for (size_t i = 0; i < prompt.size();) {
            if (cancel.load()) return false;
            batch.n_tokens = 0;
            while (i < prompt.size() && batch.n_tokens < batch_size) {
                add(prompt[i], static_cast<int>(i), i + 1 == prompt.size());
                ++i;
            }
            if (llama_decode(context, batch) != 0) return false;
        }
        return true;
    };
    std::atomic<bool> cancel{false};
    const auto evaluating = Clock::now();
    if (!prefill(cancel)) return 6;
    const double prompt_ms = ms(evaluating);
    auto * sampler = llama_sampler_init_greedy();
    const auto generating = Clock::now();
    double first_ms = 0;
    int count = 0;
    while (count < 12) {
        const auto token = llama_sampler_sample(sampler, context, -1);
        if (llama_vocab_is_eog(vocab, token)) break;
        if (count == 0) first_ms = ms(started);
        if (++count == 12) break;
        batch.n_tokens = 0;
        add(token, static_cast<int>(prompt.size()) + count - 1, true);
        if (llama_decode(context, batch) != 0) return 7;
    }
    const double gen_ms = ms(generating);
    std::printf("prompt_tokens=%zu prompt_ms=%.2f prompt_tps=%.2f generated=%d gen_ms=%.2f gen_tps=%.2f first_sample_ms=%.2f load_ms=%.2f\n",
                prompt.size(), prompt_ms, prompt.size() * 1000 / prompt_ms, count, gen_ms,
                count * 1000 / gen_ms, first_ms, load_ms);
    std::fflush(stdout);

    if (argc > 6 && std::strcmp(argv[6], "cancel") == 0) {
        llama_memory_clear(llama_get_memory(context), true);
        Clock::time_point cancelled;
        std::thread stopper([&] {
            std::this_thread::sleep_for(100ms);
            cancelled = Clock::now();
            cancel = true;
        });
        const bool completed = prefill(cancel);
        const auto finished = Clock::now();
        stopper.join();
        if (completed) return 8;
        std::printf("cancel_worker_ms=%.2f\n",
                    std::chrono::duration<double, std::milli>(finished - cancelled).count());
    }
    llama_sampler_free(sampler);
    llama_batch_free(batch);
    llama_free(context);
    llama_model_free(model);
    llama_backend_free();
    return count == 0 ? 9 : 0;
}
