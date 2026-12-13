import { useCallback, useEffect, useRef, useState } from "react";

import type {
  NativeModel,
  NativeModelLibrary,
  NativeModelProgress,
  NativeModelSource,
} from "../types";
import { bridge } from "./bridge";

type Download = {
  id: string;
  progress: NativeModelProgress | null;
  stopping: boolean;
};

type DownloadJob = {
  id: string;
  control: Promise<void> | null;
};

export function useNativeModels(enabled: boolean) {
  const [library, setLibrary] = useState<NativeModelLibrary | null>(null);
  const [error, setError] = useState<unknown>(null);
  const [failedId, setFailedId] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [download, setDownload] = useState<Download | null>(null);
  const request = useRef(0);
  const activeJob = useRef<DownloadJob | null>(null);

  const refresh = useCallback(async () => {
    const current = ++request.current;
    try {
      const next = await bridge.nativeModels();
      if (current === request.current) setLibrary(next);
    } catch (reason) {
      if (current === request.current) setError(reason);
    }
  }, []);

  useEffect(() => {
    if (enabled) void refresh();
  }, [enabled, refresh]);

  async function mutate<T>(action: () => Promise<T>): Promise<T | undefined> {
    setError(null);
    setBusy(true);
    try {
      const result = await action();
      await refresh();
      return result;
    } catch (reason) {
      setError(reason);
    } finally {
      setBusy(false);
    }
  }

  async function importFile(): Promise<NativeModel | undefined> {
    return mutate(async () => {
      const path = await bridge.selectNativeModel();
      return path ? bridge.importNativeModel(path) : undefined;
    });
  }

  async function changeStorage(): Promise<void> {
    await mutate(async () => {
      const path = await bridge.chooseNativeModelStorage();
      if (path) await bridge.setNativeModelStorage(path);
    });
  }

  async function startDownload(id: string): Promise<NativeModel | undefined> {
    if (activeJob.current) return;
    const job: DownloadJob = { id, control: null };
    activeJob.current = job;
    setFailedId(null);
    setError(null);
    setDownload({ id, progress: null, stopping: false });
    try {
      return await bridge.downloadNativeModel(id, true, (progress) => {
        setDownload((current) => current?.id === id ? { ...current, progress } : current);
      });
    } catch (reason) {
      if (reason !== "paused" && reason !== "cancelled" &&
        (!job.control || !(await job.control.then(() => true, () => false)))) {
        setFailedId(id);
        setError(reason);
      }
    } finally {
      await refresh();
      activeJob.current = null;
      setDownload(null);
    }
  }

  async function controlDownload(id: string, action: "pause" | "cancel") {
    setError(null);
    const active = activeJob.current;
    const job = active?.id === id ? active : null;
    if (!job) {
      await mutate(() => bridge.controlNativeModel(id, action));
      return;
    }
    if (job.control) return;
    setDownload((current) => current ? { ...current, stopping: true } : current);
    job.control = bridge.controlNativeModel(id, action);
    try {
      await job.control;
    } catch (reason) {
      job.control = null;
      setError(reason);
      setDownload((current) => current ? { ...current, stopping: false } : current);
    }
  }

  return {
    library,
    failedId,
    error,
    busy,
    download,
    reportError: setError,
    retry: () => {
      setError(null);
      void refresh();
    },
    importFile,
    changeStorage,
    startDownload,
    controlDownload,
    remove: (id: string) => mutate(() => bridge.removeNativeModel(id)),
    addSource: (source: NativeModelSource) => mutate(async () => {
      await bridge.addNativeModelSource(source);
      return true;
    }),
  };
}

export type NativeModelsController = ReturnType<typeof useNativeModels>;
