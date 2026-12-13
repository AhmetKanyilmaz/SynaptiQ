import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { SettingsPanel } from "./SettingsPanel";
import type { AppSettings, NativeMetrics } from "../types";

const settings: AppSettings = {
  locale: "en",
  setupCompleted: true,
  provider: "ollama",
  model: "qwen2.5:3b",
  endpoint: "http://127.0.0.1:11434",
  nativeModelPath: null,
  nativeThreads: null,
  nativeThinking: false,
  nativeContextWindow: 4096,
  embeddingModel: "multilingual-e5-small",
  topK: 5,
  contextTokenBudget: 4096,
  contextWindow: 8192,
  maxOutputTokens: 512,
  temperature: 0.2,
  offlineMode: true,
  performanceProfile: "balanced",
  customContextTokens: null,
  customEmbeddingBatchSize: null,
  customGpuLayers: null,
};

function renderSettings(current: AppSettings, saveError = "", nativeMetrics?: NativeMetrics) {
    const onChange = vi.fn();
    render(
      <SettingsPanel
        settings={current}
        nativeMetrics={nativeMetrics}
        settingsResponse={null}
        models={[]}
        providerStatus={null}
        hardware={null}
        saveError={saveError}
        saving={false}
        previewMode={false}
        onChange={onChange}
        onSave={vi.fn()}
        onRemoveApiKey={vi.fn()}
        onCheckProvider={vi.fn()}
        onApplyProfile={vi.fn()}
        onReleaseModels={vi.fn()}
        onThemeToggle={vi.fn()}
        isDark
      />,
    );
    return onChange;
}

describe("SettingsPanel", () => {
  it("announces settings save failures", () => {
    renderSettings(settings, "Credential storage is unavailable.");
    expect(screen.getByRole("status")).toHaveTextContent(
      "Credential storage is unavailable.",
    );
  });

  it("lets a native user force the portable CPU backend", () => {
    const onChange = renderSettings({ ...settings, provider: "native" });
    const backend = screen.getByRole("combobox", { name: "Execution backend" });
    expect(backend).toHaveValue("automatic");
    fireEvent.change(backend, { target: { value: "portable" } });
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ nativePortableCpu: true }));
  });

  it("explains the last fallback and offers CUDA in Turkish", () => {
    const change = renderSettings({ ...settings, provider: "native", locale: "tr" }, "", {
      cpuBackend: "avx2", fallbackReasons: ["vram"], modelLoadMs: null,
      firstVisibleTokenMs: 487, promptTokensPerSecond: 32, tokensPerSecond: 7,
    });
    expect(screen.getByText(/GPU belleği yetersiz/)).toBeInTheDocument();
    const backend = screen.getByRole("combobox", { name: /motoru/ });
    fireEvent.change(backend, { target: { value: "cuda" } });
    expect(change).toHaveBeenCalledWith(expect.objectContaining({ nativeBackend: "cuda", nativePortableCpu: false }));
  });

  it("displays layer placement and used/free memory for the measured backend", () => {
    renderSettings({ ...settings, provider: "native" }, "", {
      cpuBackend: "cuda", fallbackReasons: [], modelLoadMs: 645, firstVisibleTokenMs: 843,
      promptTokensPerSecond: 215, tokensPerSecond: 36,
      gpu: { name: "Test GPU", driver: "572.61", computeCapability: "7.5",
        availableBytes: 1024 ** 3, usedBytes: 3 * 1024 ** 3, offloadedLayers: 18, totalLayers: 37 },
    });
    expect(screen.getByText(/Test GPU/)).toHaveTextContent("18/37");
    expect(screen.getByText(/Test GPU/)).toHaveTextContent("3072 / 1024 MiB");
    expect(screen.getByText(/843 ms/)).toBeInTheDocument();
  });
});
