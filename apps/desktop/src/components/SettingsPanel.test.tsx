import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi, afterEach } from "vitest";

afterEach(cleanup);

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

function renderSettings(current: AppSettings, saveError = "", nativeMetrics?: NativeMetrics, check=vi.fn(), saved=false) {
    const onChange = vi.fn();
    render(
      <SettingsPanel
        settings={current}
        nativeMetrics={nativeMetrics}
        settingsResponse={saved?{...current,apiKeyConfigured:true,credentialStoreError:null}:null}
        models={[]}
        providerStatus={null}
        hardware={null}
        saveError={saveError}
        saving={false}
        previewMode={false}
        onChange={onChange}
        onSave={vi.fn()}
        onRemoveApiKey={vi.fn()}
        onCheckProvider={check}
        onApplyProfile={vi.fn()}
        onReleaseModels={vi.fn()}
        onThemeToggle={vi.fn()}
        isDark
      />,
    );
    return onChange;
}

describe("SettingsPanel", () => {
  it("navigates categories while retaining provider and privacy controls", () => {
    const onChange = renderSettings(settings);
    fireEvent.click(screen.getByRole("button", { name: "Privacy" }));
    const offline = screen.getByRole("checkbox", { name: "Explicit offline mode" });
    expect(offline).toBeChecked();
    fireEvent.click(offline);
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ offlineMode: false }));
    fireEvent.click(screen.getByRole("button", { name: "Providers" }));
    expect(screen.getByRole("combobox", { name: "Provider" })).toBeVisible();
  });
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

it("distinguishes pending credentials and prevents repeated remote checks",async()=>{
  const confirm=vi.spyOn(window,"confirm").mockReturnValue(true);
  try{
    const check=vi.fn().mockRejectedValue("OpenAI-compatible endpoint returned HTTP status 401");
    renderSettings({...settings,provider:"openai-compatible",offlineMode:false,endpoint:"https://example.invalid/v1"},"",undefined,check,true);
    const key=screen.getByLabelText("API key");
    const button=screen.getByRole("button",{name:"Check connection"});
    fireEvent.change(key,{target:{value:"fixture-only"}});
    expect(screen.getByText(/entered but not saved/)).toBeVisible();
    fireEvent.click(button);
    expect(check).not.toHaveBeenCalled();
    fireEvent.change(key,{target:{value:""}});
    fireEvent.click(button);
    expect(button).toBeDisabled();
    expect(await screen.findByText(/Authentication failed/)).toBeVisible();
    expect(check).toHaveBeenCalledWith(true);
    expect(button).toBeEnabled();
  }finally{confirm.mockRestore();}
});
