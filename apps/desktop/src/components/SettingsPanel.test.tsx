import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { SettingsPanel } from "./SettingsPanel";
import type { AppSettings } from "../types";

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

function renderSettings(current: AppSettings, saveError = "") {
    const onChange = vi.fn();
    render(
      <SettingsPanel
        settings={current}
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
    const portable = screen.getByRole("checkbox", { name: "Use portable CPU backend" });
    expect(portable).not.toBeChecked();
    fireEvent.click(portable);
    expect(onChange).toHaveBeenCalledWith(expect.objectContaining({ nativePortableCpu: true }));
  });
});
