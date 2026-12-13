import {
  cleanup,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { SetupWizard } from "./SetupWizard";
import { bridge } from "../lib/bridge";
import type { AppSettings, SystemOverview } from "../types";

const settings: AppSettings = {
  locale: "en",
  setupCompleted: false,
  provider: "ollama",
  model: "qwen2.5:3b",
  endpoint: "http://127.0.0.1:11434",
  nativeModelPath: null,
  nativeThreads: null,
  nativePortableCpu: false,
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

const overview: SystemOverview = {
  totalMemoryBytes: 16 * 1024 ** 3,
  availableMemoryBytes: 8 * 1024 ** 3,
  availableDiskBytes: 40 * 1024 ** 3,
  cpuCores: 8,
  ollamaInstalled: true,
  ollamaVersion: "ollama 0.5",
  ollamaRunning: true,
  ollamaError: null,
  installedModels: [],
};

describe("SetupWizard", () => {
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("requires a selected GGUF for native setup and keeps it offline", async () => {
    const installed = {
      id: "local-qwen",
      name: "Qwen",
      architecture: "qwen",
      bytes: 1024,
      path: "C:/models/qwen.gguf",
      state: "installed" as const,
      external: true,
      recommended: false,
    };
    vi.spyOn(bridge, "nativeModels").mockResolvedValue({
      storagePath: "C:/data/models",
      models: [installed],
      managedBytes: 0,
      availableDiskBytes: null,
    });
    const register = vi.spyOn(bridge, "importNativeModel").mockResolvedValue(installed);
    const select = vi.spyOn(bridge, "selectNativeModel").mockResolvedValue("C:/models/qwen.gguf");
    try {
      const onComplete = vi.fn().mockResolvedValue(undefined);
      render(<SetupWizard settings={settings} overview={null} busy={false} onComplete={onComplete} />);
      fireEvent.click(screen.getByRole("button", { name: /Native local/ }));
      fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
      expect(onComplete).not.toHaveBeenCalled();
      fireEvent.click(screen.getByRole("button", { name: "Select GGUF file" }));
      await screen.findByText("C:/models/qwen.gguf");
      expect(register).toHaveBeenCalledWith("C:/models/qwen.gguf");
      fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
      await waitFor(() => expect(onComplete).toHaveBeenCalledOnce());
      expect(onComplete.mock.calls[0][0]).toMatchObject({
        provider: "native",
        nativeModelPath: "C:/models/qwen.gguf",
        nativeContextWindow: 4096,
        offlineMode: true,
      });
      expect(onComplete.mock.calls[0][1]).toBeUndefined();
    } finally {
      select.mockRestore();
    }
  });

  it("completes local setup without enabling external access", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    render(
      <SetupWizard
        settings={settings}
        overview={overview}
        busy={false}
        onComplete={onComplete}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));

    await waitFor(() => expect(onComplete).toHaveBeenCalledOnce());
    expect(onComplete.mock.calls[0][0]).toMatchObject({
      setupCompleted: true,
      provider: "ollama",
      offlineMode: true,
    });
    expect(onComplete.mock.calls[0][1]).toBeUndefined();
  });

  it("enables setup downloads explicitly and restores offline mode when finished", async () => {
    const available = {
      id: "catalog-qwen",
      name: "Qwen",
      architecture: "qwen3",
      bytes: 1024,
      state: "available" as const,
      external: false,
      recommended: true,
    };
    vi.spyOn(bridge, "nativeModels").mockResolvedValue({
      storagePath: "C:/data/models",
      models: [available],
      managedBytes: 0,
      availableDiskBytes: null,
    });
    const enable = vi.spyOn(bridge, "enableNativeModelSetupDownloads").mockResolvedValue();
    const download = vi.spyOn(bridge, "downloadNativeModel").mockResolvedValue({
      ...available,
      state: "installed",
      path: "C:/data/models/qwen.gguf",
    });
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
    const onComplete = vi.fn().mockResolvedValue(undefined);
    render(<SetupWizard settings={settings} overview={null} busy={false} onComplete={onComplete} />);
    fireEvent.click(screen.getByRole("button", { name: /Native local/ }));
    const action = await screen.findByRole("button", { name: "Download" });
    expect(action).toBeDisabled();
    expect(enable).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Enable downloads for setup" }));
    await waitFor(() => expect(action).toBeEnabled());
    expect(enable).toHaveBeenCalledOnce();

    fireEvent.click(action);
    expect(download).not.toHaveBeenCalled();
    confirm.mockReturnValue(true);
    fireEvent.click(action);
    await screen.findByText("C:/data/models/qwen.gguf");
    fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
    await waitFor(() => expect(onComplete).toHaveBeenCalledOnce());
    expect(onComplete.mock.calls[0][0]).toMatchObject({
      provider: "native",
      nativeModelPath: "C:/data/models/qwen.gguf",
      offlineMode: true,
    });
  });

  it("requires explicit consent and an API key before external setup", async () => {
    const onComplete = vi.fn().mockResolvedValue(undefined);
    render(
      <SetupWizard
        settings={settings}
        overview={overview}
        busy={false}
        onComplete={onComplete}
      />,
    );

    fireEvent.click(screen.getByText("External API", { exact: true }));
    fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));
    expect(onComplete).not.toHaveBeenCalled();

    fireEvent.click(
      screen.getByRole("checkbox", {
        name: /I understand that selected questions/,
      }),
    );
    fireEvent.change(screen.getByLabelText(/API key/), {
      target: { value: "example-not-a-secret" },
    });
    fireEvent.click(screen.getByRole("button", { name: "Finish setup" }));

    await waitFor(() => expect(onComplete).toHaveBeenCalledOnce());
    expect(onComplete.mock.calls[0][0]).toMatchObject({
      setupCompleted: true,
      provider: "openai",
      offlineMode: false,
    });
    expect(onComplete.mock.calls[0][1]).toBe("example-not-a-secret");
  });
});
