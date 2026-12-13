import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, describe, expect, it, vi } from "vitest";

import { bridge } from "../lib/bridge";
import { useNativeModels } from "../lib/useNativeModels";
import type { NativeModel, NativeModelLibrary } from "../types";
import { NativeModelsPanel } from "./NativeModelsPanel";

const model: NativeModel = {
  id: "qwen",
  name: "Qwen",
  architecture: "qwen3",
  bytes: 1024,
  state: "available",
  external: false,
  recommended: true,
  repository: "Qwen/example",
  license: "Apache-2.0",
};

function library(models: NativeModel[]): NativeModelLibrary {
  return {
    storagePath: "C:/data/models",
    models,
    managedBytes: 0,
    availableDiskBytes: 4000,
  };
}

function TestPanel({ offline, locale = "en", select = vi.fn() }: { offline: boolean; locale?: "tr" | "en"; select?: (path: string) => void }) {
  const controller = useNativeModels(true);
  return (
    <NativeModelsPanel
      controller={controller}
      locale={locale}
      offline={offline}
      selectedPath={null}
      onSelect={select}
    />
  );
}

describe("NativeModelsPanel", () => {
  afterEach(() => {
    cleanup();
    vi.restoreAllMocks();
  });

  it("selects installed files and explains invalid GGUF imports in Turkish", async () => {
    const path = "C:/data/models/test.gguf";
    const select = vi.fn();
    vi.spyOn(bridge, "nativeModels").mockResolvedValue(library([{ ...model, path, state: "installed" }]));
    vi.spyOn(bridge, "selectNativeModel").mockResolvedValue(path);
    vi.spyOn(bridge, "importNativeModel").mockRejectedValue("invalidGguf");
    render(<TestPanel offline locale="tr" select={select} />);
    fireEvent.click(await screen.findByRole("button", { name: "Modeli kullan" }));
    expect(select).toHaveBeenCalledWith(path);
    fireEvent.click(screen.getByRole("button", { name: /GGUF dosyas/ }));
    expect(await screen.findByRole("alert")).toHaveTextContent(/GGUF modeli/);
  });

  it("blocks downloads offline and requires confirmation online", async () => {
    vi.spyOn(bridge, "nativeModels").mockResolvedValue(library([model]));
    const download = vi.spyOn(bridge, "downloadNativeModel");
    const confirm = vi.spyOn(window, "confirm").mockReturnValue(false);
    const { rerender } = render(<TestPanel offline />);
    const action = await screen.findByRole("button", { name: "Download" });
    expect(action).toBeDisabled();
    fireEvent.click(action);
    expect(confirm).not.toHaveBeenCalled();

    rerender(<TestPanel offline={false} />);
    fireEvent.click(action);
    expect(confirm).toHaveBeenCalledWith(expect.stringContaining("Qwen/example"));
    expect(download).not.toHaveBeenCalled();
    expect(screen.getByText("Apache-2.0")).toBeInTheDocument();
  });

  it("shows progress and refreshes a paused download for later resumption", async () => {
    const list = vi.spyOn(bridge, "nativeModels").mockResolvedValue(library([model]));
    let interrupt!: (reason: Error) => void;
    const pending = new Promise<NativeModel>((_resolve, reject) => { interrupt = reject; });
    const download = vi.spyOn(bridge, "downloadNativeModel").mockImplementation(
      (_id, _consent, onProgress) => {
        onProgress({
          id: model.id,
          downloadedBytes: 256,
          totalBytes: 1024,
          bytesPerSecond: 64,
          etaSeconds: 12,
        });
        return pending;
      },
    );
    const control = vi.spyOn(bridge, "controlNativeModel").mockImplementation(async () => {
      list.mockResolvedValue(library([{ ...model, state: "paused" }]));
      interrupt(new Error("paused"));
    });
    vi.spyOn(window, "confirm").mockReturnValue(true);
    render(<TestPanel offline={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Download" }));
    expect(download).toHaveBeenCalledWith(model.id, true, expect.any(Function));
    expect(await screen.findByRole("progressbar", { name: "Downloading" })).toHaveValue(25);

    fireEvent.click(screen.getByRole("button", { name: "Pause download" }));
    expect(await screen.findByRole("button", { name: "Resume download" })).toBeEnabled();
    expect(control).toHaveBeenCalledWith(model.id, "pause");
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("requires consent again when retrying a failed transfer", async () => {
    vi.spyOn(bridge, "nativeModels").mockResolvedValue(library([model]));
    const consent = vi.spyOn(window, "confirm").mockReturnValueOnce(true).mockReturnValueOnce(false);
    const download = vi.spyOn(bridge, "downloadNativeModel").mockRejectedValue("integrity");
    render(<TestPanel offline={false} />);
    fireEvent.click(await screen.findByRole("button", { name: "Download" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("SHA-256");
    fireEvent.click(await screen.findByRole("button", { name: "Retry" }));
    expect(consent).toHaveBeenCalledTimes(2);
    expect(download).toHaveBeenCalledOnce();
  });

  it("changes the storage folder only after a directory is chosen", async () => {
    const list = vi.spyOn(bridge, "nativeModels").mockResolvedValue(library([]));
    vi.spyOn(bridge, "chooseNativeModelStorage").mockResolvedValue("D:/models");
    const set = vi.spyOn(bridge, "setNativeModelStorage").mockImplementation(async () => {
      list.mockResolvedValue({ ...library([]), storagePath: "D:/models" });
    });
    render(<TestPanel offline />);
    fireEvent.click(await screen.findByRole("button", { name: "Choose storage folder" }));
    await waitFor(() => expect(set).toHaveBeenCalledWith("D:/models"));
    expect(await screen.findByText("D:/models")).toBeInTheDocument();
  });
});
