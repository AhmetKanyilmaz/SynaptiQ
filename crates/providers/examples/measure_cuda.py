"""Developer-only offline matrix for an existing native_cpu_bench release executable.

The benchmark executable and workers must be trusted local builds. No downloads.
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import threading
import time


def summary(values):
    return [round(x, 2) for x in (statistics.median(values), min(values), max(values))]


def measure(args, model, backend, layers):
    env = {k: v for k, v in os.environ.items() if not k.startswith("RUST_RAG_BENCH_")}
    env["RUST_RAG_BENCH_RUNS"] = "6"
    env["RUST_RAG_BENCH_WORKER"] = str(args.avx2.resolve(strict=True))
    env["RUST_RAG_BENCH_EXPECT_BACKEND"] = "cuda" if backend in ("partial", "full") else backend
    if backend == "portable":
        env["RUST_RAG_BENCH_PORTABLE"] = "1"
    if backend in ("partial", "full"):
        env["RUST_RAG_BENCH_CUDA"] = str(args.cuda.resolve(strict=True))
    if backend == "partial":
        env["RUST_RAG_BENCH_LAYERS"] = str(layers)
    smi = Path(os.environ["SystemRoot"]) / "System32" / "nvidia-smi.exe"
    samples = []
    ready = threading.Event()
    monitor = subprocess.Popen(
        [str(smi), "-i", "0", "--query-gpu=memory.used,utilization.gpu,temperature.gpu",
         "--format=csv,noheader,nounits", "-lms", "250"],
        stdout=subprocess.PIPE, text=True, creationflags=subprocess.CREATE_NO_WINDOW,
    )

    def sample():
        for line in monitor.stdout:
            try:
                used, utilization, temperature = map(int, line.strip().split(","))
            except ValueError:
                continue
            samples.append((used, utilization, temperature))
            ready.set()

    reader = threading.Thread(target=sample, daemon=True)
    reader.start()
    runs = []
    try:
        if not ready.wait(10):
            raise RuntimeError("No NVIDIA telemetry")
        baseline = samples[0][0]
        start = len(samples)
        command = [str(args.bench.resolve(strict=True)), str(model.resolve(strict=True)),
                   "4", "4", "32", "32", "cancel"]
        process = subprocess.Popen(command, env=env, stdout=subprocess.PIPE, text=True)
        try:
            for line in process.stdout:
                if line.startswith("cancel_consumer_ms="):
                    cancellation = line.strip()
                if not line.startswith("{"):
                    continue
                metrics = json.loads(line)
                end = len(samples)
                rows = samples[start:end]
                start = end
                if not rows or metrics["generatedTokens"] != 200:
                    raise RuntimeError("Incomplete measurement")
                metrics["peakMiB"] = max(row[0] for row in rows)
                metrics["deltaMiB"] = metrics["peakMiB"] - baseline
                metrics["meanGpuPct"] = statistics.mean(row[1] for row in rows)
                metrics["peakC"] = max(row[2] for row in rows)
                runs.append(metrics)
                print(json.dumps(dict(model=model.name, mode=backend, run=len(runs), **metrics)), flush=True)
            if process.wait() or len(runs) != 6:
                raise RuntimeError("Backend failed, changed or stopped before 200 tokens")
        finally:
            if process.poll() is None:
                process.kill()
                process.wait()
    finally:
        monitor.terminate()
        monitor.wait()
        reader.join()
    fields = ["promptTokensPerSecond", "tokensPerSecond", "firstVisibleTokenMs",
              "peakWorkingSetBytes", "peakMiB", "deltaMiB", "meanGpuPct", "peakC"]
    warm = {key: summary([run[key] for run in runs[1:]]) for key in fields}
    print(json.dumps(dict(model=model.name, mode=backend, coldMs=runs[0]["modelLoadMs"],
                          baselineMiB=baseline, cancellation=cancellation, medianMinMax=warm)), flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser()
    for key in ("bench", "avx2", "cuda", "small", "large"):
        parser.add_argument("--" + key, type=Path, required=True)
    parser.add_argument("--modes", nargs="+", choices=["portable", "avx2", "partial", "full"],
                        default=["full", "partial", "avx2", "portable"])
    parser.add_argument("--sizes", nargs="+", choices=["small", "large"], default=["small", "large"])
    args = parser.parse_args()
    for mode in args.modes:
        for size in args.sizes:
            measure(args, getattr(args, size), mode, 14 if size == "small" else 18)
            time.sleep(3)
