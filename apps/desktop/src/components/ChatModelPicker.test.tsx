import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ChatModelPicker } from "./ChatModelPicker";
import type { AppSettings, NativeModel } from "../types";

describe("chat model picker", () => {
  it("filters the actual installed inventory and selects an external model", () => {
    const onNative = vi.fn();
    const settings = { locale: "tr", provider: "native", nativeModelPath: "C:/old.gguf" } as AppSettings;
    const models = [
      { id: "one", name: "Alpha", path: "C:/alpha.gguf", state: "installed", external: true },
      { id: "two", name: "Beta", path: "C:/beta.gguf", state: "installed", external: false },
      { id: "three", name: "Absent", state: "missing" },
    ] as NativeModel[];
    render(<ChatModelPicker settings={settings} activeModel="" providerModels={[]} nativeModels={models} metrics={null} disabled={false} onNative={onNative} onProviderModel={vi.fn()} onManage={vi.fn()} />);
    fireEvent.click(screen.getByLabelText("Üretim modeli"));
    fireEvent.change(screen.getByPlaceholderText("Modellerde ara"), { target: { value: "alpha" } });
    expect(screen.queryByText("Beta")).not.toBeInTheDocument();
    expect(screen.queryByText("Absent")).not.toBeInTheDocument();
    fireEvent.click(screen.getByText("Alpha"));
    expect(onNative).toHaveBeenCalledWith("C:/alpha.gguf");
    expect(screen.getByText("Hazır")).toBeInTheDocument();
  });
});
