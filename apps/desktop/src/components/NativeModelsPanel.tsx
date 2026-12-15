import { useId, useState, type FormEvent } from "react";
import { Cpu, Download, FolderOpen, HardDrive, ShieldCheck } from "lucide-react";

import { nativeModelError, translate, type TranslationKey } from "../lib/i18n";
import type { NativeModelsController } from "../lib/useNativeModels";
import type { AppSettings, NativeModel, NativeModelProgress } from "../types";

type Props = {
  controller: NativeModelsController;
  locale: AppSettings["locale"];
  offline: boolean;
  selectedPath: string | null;
  onSelect: (path: string) => void | Promise<void>;
  setup?: boolean;
};

const states: Record<NativeModel["state"], TranslationKey> = {
  available: "availableModelsTab",
  installed: "installedModelsTab",
  missing: "nativeModelMissing",
  paused: "nativeModelPaused",
};

export function NativeModelsPanel({
  controller,
  locale,
  offline,
  selectedPath,
  onSelect,
  setup = false,
}: Props) {
  const id = useId();
  const [query, setQuery] = useState("");
  const [installedOnly, setInstalledOnly] = useState(false);
  const t = (key: TranslationKey) => translate(locale, key);
  const { library, download, busy, error } = controller;
  const locked = busy || download !== null;

  async function select(model: NativeModel | undefined) {
    if (model?.state !== "installed" || !model.path) return;
    try {
      await onSelect(model.path);
    } catch (reason) {
      controller.reportError(reason);
    }
  }

  async function importModel() {
    const model = await controller.importFile();
    if (setup) await select(model);
  }

  async function downloadModel(model: NativeModel) {
    if (offline || locked) return;
    const summary = [model.name, formatSize(model.bytes), model.repository, model.license]
      .filter(Boolean)
      .join("\n");
    if (!window.confirm(`${t("nativeDownloadConsent")}\n\n${summary}`)) return;
    const installed = await controller.startDownload(model.id);
    if (setup) await select(installed);
  }

  async function addSource(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const form = event.currentTarget;
    const values = new FormData(form);
    const name = String(values.get("name") ?? "").trim();
    const url = String(values.get("url") ?? "").trim();
    const sha256 = String(values.get("sha256") ?? "").trim();
    const bytes = Number(values.get("bytes"));
    if (!name || !url.startsWith("https://") || !/^[0-9a-f]{64}$/i.test(sha256) ||
      !Number.isSafeInteger(bytes) || bytes <= 0) {
      controller.reportError(t("nativeSourceInvalid"));
      return;
    }
    if (await controller.addSource({ name, url, bytes, sha256 })) form.reset();
  }

  return (
    <section className="model-library-section native-library" aria-labelledby={id}>
      <div className="native-library-toolbar">
        <h2 id={id}>{t("nativeModels")}</h2>
        <button
          className="secondary-button"
          type="button"
          disabled={locked}
          onClick={() => void importModel()}
        >
          <FolderOpen size={16} aria-hidden="true" />
          {t("selectGguf")}
        </button>
      </div>

      {busy && <p role="status">{t("nativeCheckingFiles")}</p>}

      {!setup && library && (
        <section className="settings-card native-storage-card" aria-label={t("nativeModelStorage")}>
          <div className="native-library-toolbar">
            <div>
              <h3><HardDrive size={15} aria-hidden="true" /> {t("nativeModelStorage")}</h3>
              <p className="native-model-path">{library.storagePath}</p>
              <p className="model-estimate-note">
                {t("nativeManagedSize")}: {formatSize(library.managedBytes)}
                {library.availableDiskBytes !== null && (
                  <> · {t("setupDisk")}: {formatSize(library.availableDiskBytes)}</>
                )}
              </p>
            </div>
            <button
              className="secondary-button"
              type="button"
              disabled={locked}
              onClick={() => void controller.changeStorage()}
            >
              {t("nativeChooseStorage")}
            </button>
          </div>
        </section>
      )}

      {offline && (setup ? (
        <p className="model-estimate-note">{t("nativeSetupDownloadsOff")}</p>
      ) : (
        <div className="notice-card">
          <ShieldCheck size={17} aria-hidden="true" />
          <p>{t("offlineDownloadBlocked")}</p>
        </div>
      ))}

      {error != null && (
        <div className="download-error-row">
          <p className="inline-error" role="alert">
            {nativeModelError(error, locale)}
          </p>
          {!library && (
            <button className="text-button" type="button" onClick={controller.retry}>
              {t("retryDownload")}
            </button>
          )}
        </div>
      )}

      {!library && !error && <p className="model-estimate-note" role="status">{t("loading")}</p>}

      {library?.models.length === 0 && (
        <p className="model-estimate-note">{t("nativeEmptyLibrary")}</p>
      )}

      {library && <div className="model-filter-row">
        <input aria-label={t("searchModels")} placeholder={t("searchModels")} value={query} onChange={event => setQuery(event.target.value)} />
        <label className="thinking-toggle"><input type="checkbox" checked={installedOnly} onChange={event => setInstalledOnly(event.target.checked)} />{t("installedOnly")}</label>
      </div>}
      {library && library.models.length > 0 && (
        <div className="model-list">
          {library.models.filter(model => download?.id === model.id || ((!installedOnly || model.state === "installed") && model.name.toLocaleLowerCase(locale).includes(query.toLocaleLowerCase(locale)))).map((model) => {
            const selected = Boolean(model.path && model.path === selectedPath);
            const active = download?.id === model.id ? download : null;
            const details = [
              model.architecture,
              model.parameters == null ? null : new Intl.NumberFormat(locale, {
                notation: "compact",
                maximumFractionDigits: 1,
              }).format(model.parameters),
              model.quantization,
              model.bytes > 0 ? formatSize(model.bytes) : null,
            ].filter(Boolean);
            return (
              <article className="model-card native-model-card" key={model.id}>
                <div className="model-card-icon"><Cpu size={17} aria-hidden="true" /></div>
                <div className="model-card-main">
                  <div className="model-title-row">
                    <h3>{model.name}</h3>
                    {selected && <span className="selected-badge">{t("nativeSelected")}</span>}
                    {model.recommended && (
                      <span className="recommended-badge">{t("recommended")}</span>
                    )}
                    <span className={`model-status ${model.state === "installed" ? "model-status-ready" : ""}`}>
                      {t(states[model.state])}
                    </span>
                  </div>
                  {details.length > 0 && <p>{details.join(" · ")}</p>}
                  {(model.repository || model.license || model.estimatedRamBytes != null ||
                    model.estimatedVramBytes != null || model.path) && <details className="model-technical"><summary>{t("modelDetails")}</summary>
                    <dl className="native-model-details">
                      {model.repository && <><dt>{t("nativeModelSource")}</dt><dd>{model.repository}</dd></>}
                      {model.license && <><dt>{t("nativeModelLicense")}</dt><dd>{model.license}</dd></>}
                      {model.estimatedRamBytes != null && (
                        <><dt>{t("nativeEstimatedRam")}</dt><dd>{formatSize(model.estimatedRamBytes)}</dd></>
                      )}
                      {model.estimatedVramBytes != null && (
                        <><dt>{t("nativeEstimatedVram")}</dt><dd>{formatSize(model.estimatedVramBytes)}</dd></>
                      )}
                    </dl>
                    {model.path && !setup && <p className="native-model-path">{model.path}</p>}
                  </details>}
                  {active && <DownloadProgress progress={active.progress} t={t} />}
                </div>
                <div className="model-actions">
                  {active ? (
                    <>
                      <button className="text-button" type="button" disabled={active.stopping}
                        onClick={() => void controller.controlDownload(model.id, "pause")}>
                        {t("nativePauseDownload")}
                      </button>
                      <button className="text-button" type="button" disabled={active.stopping}
                        onClick={() => void controller.controlDownload(model.id, "cancel")}>
                        {t("cancelDownload")}
                      </button>
                    </>
                  ) : (
                    <>
                      {model.state === "installed" && (
                        <button className="secondary-button model-action-button" type="button"
                          disabled={locked || selected || !model.path}
                          onClick={() => void select(model)}>
                          {t("nativeUseModel")}
                        </button>
                      )}
                      {!model.external && model.state !== "installed" && (
                        <button className="secondary-button model-action-button" type="button"
                          disabled={offline || locked} onClick={() => void downloadModel(model)}>
                          <Download size={15} aria-hidden="true" />
                          {t(controller.failedId === model.id ? "retryDownload" : model.state === "paused" ? "nativeResumeDownload" : "pullModel")}
                        </button>
                      )}
                      {model.state === "paused" && (
                        <button className="text-button" type="button" disabled={locked}
                          onClick={() => void controller.controlDownload(model.id, "cancel")}>
                          {t("cancelDownload")}
                        </button>
                      )}
                      {!setup && (model.state === "installed" || model.state === "missing" || model.external || model.id.startsWith("custom-")) && (
                        <button className="text-button danger-text" type="button" disabled={locked || (selected && model.state === "installed")}
                          onClick={() => {
                            const message = t(model.external ? "nativeUnlinkConsent" : "nativeDeleteConsent");
                            if (window.confirm(`${message}\n\n${model.name}`)) {
                              void controller.remove(model.id);
                            }
                          }}>
                          {t(model.external ? "nativeUnlinkModel" : "deleteModel")}
                        </button>
                      )}
                    </>
                  )}
                </div>
              </article>
            );
          })}
        </div>
      )}

      {!setup && (
        <details className="settings-card native-source">
          <summary>{t("nativeAddSource")}</summary>
          <form onSubmit={(event) => void addSource(event)}>
            <div className="form-grid">
              <label className="field">
                <span>{t("nativeModelName")}</span>
                <input name="name" maxLength={120} required />
              </label>
              <label className="field">
                <span>{t("nativeSourceBytes")}</span>
                <input name="bytes" type="number" min="1" step="1" required />
              </label>
              <label className="field field-wide">
                <span>{t("nativeSourceUrl")}</span>
                <input name="url" type="url" placeholder="https://" maxLength={2048} required />
              </label>
              <label className="field field-wide">
                <span>SHA-256</span>
                <input name="sha256" pattern="[0-9a-fA-F]{64}" maxLength={64} required />
              </label>
            </div>
            <button className="secondary-button" type="submit" disabled={locked}>
              {t("nativeRegisterSource")}
            </button>
          </form>
        </details>
      )}
    </section>
  );
}

function DownloadProgress({
  progress,
  t,
}: {
  progress: NativeModelProgress | null;
  t: (key: TranslationKey) => string;
}) {
  if (!progress || progress.totalBytes <= 0) {
    return <p role="status">{t("downloadStarting")}</p>;
  }
  const downloaded = Math.min(progress.downloadedBytes, progress.totalBytes);
  const percent = Math.floor(downloaded / progress.totalBytes * 100);
  const details = [
    `${formatSize(downloaded)} / ${formatSize(progress.totalBytes)}`,
    progress.bytesPerSecond ? `${formatSize(progress.bytesPerSecond)}/s` : null,
    progress.etaSeconds == null ? null : `${t("nativeEta")}: ${formatDuration(progress.etaSeconds)}`,
  ].filter(Boolean);
  return (
    <div className="native-download-progress">
      {percent === 100 && <small role="status">{t("nativeCheckingFiles")}</small>}
      <progress value={percent} max={100} aria-label={t("downloadProgress")} />
      <small>{percent}% · {details.join(" · ")}</small>
    </div>
  );
}

function formatSize(bytes: number): string {
  const mib = bytes / 1024 ** 2;
  if (mib >= 1024) return `${(mib / 1024).toFixed(1)} GiB`;
  if (mib >= 1) return `${mib.toFixed(1)} MiB`;
  if (bytes >= 1024) return `${(bytes / 1024).toFixed(1)} KiB`;
  return `${Math.floor(bytes)} B`;
}

function formatDuration(seconds: number): string {
  const rounded = Math.max(0, Math.ceil(seconds));
  const minute = Math.floor(rounded / 60);
  return `${minute}:${String(rounded % 60).padStart(2, "0")}`;
}
