import { useState } from "react";
import { Check, KeyRound, Link2, Save, ShieldCheck, WifiOff } from "lucide-react";

import { PerformancePanel } from "./PerformancePanel";
import symbol from "../assets/synaptiq-symbol.svg";
import { bridge } from "../lib/bridge";
import { isRemoteSettings } from "../lib/providerStatus";
import { desktopError,providerLabel, translate } from "../lib/i18n";
import type {
  AppSettings,
  NativeMetrics,
  CustomPerformanceTuning,
  EmbeddingModelStatus,
  HardwareRecommendations,
  PerformanceProfile,
  ProviderId,
  ProviderStatus,
  SettingsResponse,
} from "../types";

type Props = {
  nativeMetrics?: NativeMetrics | null;
  settings: AppSettings;
  settingsResponse: SettingsResponse | null;
  models: EmbeddingModelStatus[];
  providerStatus: ProviderStatus | null;
  hardware: HardwareRecommendations | null;
  saveError: string | null;
  saving: boolean;
  previewMode: boolean;
  onChange: (settings: AppSettings) => void;
  onSave: (settings: AppSettings, apiKey?: string) => Promise<void>;
  onRemoveApiKey: () => Promise<void>;
  onCheckProvider: (confirmRemote: boolean) => Promise<void>;
  onApplyProfile: (
    profile: PerformanceProfile,
    custom?: CustomPerformanceTuning,
  ) => Promise<void>;
  onReleaseModels: () => Promise<boolean>;
  onThemeToggle: () => void;
  isDark: boolean;
};

const providers: ProviderId[] = [
  "native",
  "ollama",
  "openai",
  "gemini",
  "anthropic",
  "openai-compatible",
];

export function SettingsPanel({
  nativeMetrics,
  settings,
  settingsResponse,
  models,
  providerStatus,
  hardware,
  saveError,
  saving,
  previewMode,
  onChange,
  onSave,
  onRemoveApiKey,
  onCheckProvider,
  onApplyProfile,
  onReleaseModels,
  onThemeToggle,
  isDark,
}: Props) {
  const [apiKey, setApiKey] = useState("");
  const [category, setCategory] = useState<"general" | "appearance" | "aiModels" | "providers" | "performance" | "documents" | "privacy" | "about">("providers");
  const [localMessage, setLocalMessage] = useState<string | null>(null);
  const t = (key: Parameters<typeof translate>[1]) =>
    translate(settings.locale, key);
  const isNative = settings.provider === "native";
  const usesApiKey = !isNative && settings.provider !== "ollama";
  const isRemote = isRemoteSettings(settings);
  const [checking,setChecking]=useState(false);
  const [connectionError,setConnectionError]=useState("");
  const providerKeyStatus =
    settingsResponse?.provider === settings.provider && settingsResponse.endpoint===settings.endpoint ? settingsResponse : null;

  const update = <K extends keyof AppSettings>(
    key: K,
    value: AppSettings[K],
  ) => {
    if (key === "provider" || key === "endpoint") setApiKey("");
    setConnectionError("");setLocalMessage(null);
    onChange({ ...settings, [key]: value });
  };

  const submit = async (event: React.FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    setLocalMessage(null);
    try {
      setConnectionError("");
      await onSave(settings, usesApiKey ? apiKey.trim() || undefined : undefined);
      setApiKey("");
      setLocalMessage(t("saved"));
    } catch (error) {
      setLocalMessage(error instanceof Error ? error.message : t("error"));
    }
  };

  const checkProvider = async () => {
    if (checking) return;
    if(apiKey || !providerKeyStatus || providerKeyStatus.model!==settings.model ||
        providerKeyStatus.offlineMode!==settings.offlineMode || providerKeyStatus.nativeModelPath!==settings.nativeModelPath){
      setConnectionError(t("saveBeforeCheck"));return;
    }
    if (isRemote && !window.confirm(t("remoteDisclosure"))) return;
    setConnectionError(""); setChecking(true);
    setLocalMessage(null);
    try {
      await onCheckProvider(isRemote);
    } catch (error) {
      setConnectionError(desktopError(error, settings.locale));
    } finally {setChecking(false);}
  };

  const selectModel = async () => {
    setLocalMessage(null);
    try {
      const path = await bridge.selectNativeModel();
      if (path) update("nativeModelPath", path);
    } catch (error) {
      setLocalMessage(error instanceof Error ? error.message : t("error"));
    }
  };

  return (
    <section className="page-section settings-page" aria-labelledby="settings-heading">
      <div className="page-heading-row">
        <div>
          <p className="eyebrow">{t("settings")}</p>
          <h1 id="settings-heading">{t("settingsTitle")}</h1>
        </div>
        <span className="local-only-badge">
          <ShieldCheck size={15} aria-hidden="true" />
          {t(settings.offlineMode?"offline":"online")}
        </span>
      </div>

      <div className="settings-layout">
      <nav className="settings-navigation" aria-label={t("settings")}>
        {(["general", "appearance", "aiModels", "providers", "performance", "documents", "privacy", "about"] as const).map(item =>
          <button type="button" key={item} aria-pressed={category === item} onClick={() => setCategory(item)}>{t(item === "documents" ? "documentSettings" : item === "about" ? "aboutSynaptiq" : item)}</button>)}
      </nav>
      <form className="settings-form" onSubmit={(event) => void submit(event)}>
        <section className="settings-card" hidden={category !== "providers" && category !== "aiModels"}>
          <div className="settings-card-heading">
            <div className="settings-icon"><Link2 size={18} /></div>
            <div>
              <h2>{t("provider")}</h2>
              {!isNative && <p>{t("remoteDisclosure")}</p>}
            </div>
          </div>

          <div className="form-grid">
            <label className="field">
              <span>{t("provider")}</span>
              <select
                value={settings.provider}
                onChange={(event) =>
                  update("provider", event.target.value as ProviderId)
                }
              >
                {providers.map((provider) => (
                  <option value={provider} key={provider}>
                    {providerLabel(settings.locale, provider)}
                  </option>
                ))}
              </select>
            </label>
            {isNative ? (
              <>
                <div className="field field-wide">
                  <button type="button" className="secondary-button" onClick={() => void selectModel()} disabled={previewMode}>
                    {t("selectGguf")}
                  </button>
                  <small>{settings.nativeModelPath ?? t("noGguf")}</small>
                </div>
                <label className="field">
                  <span>{t("nativeThreads")}</span>
                  <input
                    type="number"
                    min={1}
                    max={256}
                    value={settings.nativeThreads ?? ""}
                    onChange={(event) => update("nativeThreads", event.target.value ? Number(event.target.value) : null)}
                  />
                </label>
                <label className="field">
                  <span>{t("executionBackend")}</span>
                  <select value={settings.nativePortableCpu ? "portable" : settings.nativeBackend ?? "automatic"}
                    onChange={(event) => onChange({ ...settings, nativeBackend: event.target.value as AppSettings["nativeBackend"],
                      nativePortableCpu: event.target.value === "portable" })}>
                    <option value="automatic">{t("backendAuto")}</option>
                    <option value="portable">{t("backendPortable")}</option>
                    <option value="avx2">CPU AVX2</option>
                    <option value="cuda">NVIDIA CUDA</option>
                  </select>
                </label>
                {!settings.nativePortableCpu && !["portable", "avx2"].includes(settings.nativeBackend ?? "") && (
                  <label className="field">
                    <span>{t("nativeLayers")}</span>
                    <input type="number" min={1} max={1024} value={settings.nativeGpuLayers ?? ""}
                      onChange={(event) => update("nativeGpuLayers", event.target.value ? Number(event.target.value) : null)} />
                  </label>
                )}
                {nativeMetrics && <InferenceReport metrics={nativeMetrics} locale={settings.locale} />}
                <label className="field">
                  <span>{t("nativeThinking")}</span>
                  <input type="checkbox" checked={settings.nativeThinking}
                    onChange={(event) => update("nativeThinking", event.target.checked)}
                  />
                </label>
              </>
            ) : <>
            <label className="field">
              <span>{t("model")}</span>
              <input
                value={settings.model}
                maxLength={256}
                onChange={(event) => update("model", event.target.value)}
                autoComplete="off"
                required={category === "providers" || category === "aiModels"}
              />
            </label>
            <label className="field field-wide">
              <span>{t("endpoint")}</span>
              <input
                type="url"
                value={settings.endpoint}
                maxLength={2048}
                onChange={(event) => update("endpoint", event.target.value)}
                autoComplete="url"
                required={category === "providers" || category === "aiModels"}
              />
              <small>{t("endpointRules")}</small>
            </label>
            </>}
          </div>

          {usesApiKey && (
            <div className="field key-field">
              <label htmlFor="provider-key">{t("apiKey")}</label>
              <div className="key-entry-row">
                <KeyRound size={17} aria-hidden="true" />
                <input
                  id="provider-key"
                  type="password"
                  value={apiKey}
                  maxLength={4096}
                  onChange={(event) => {setApiKey(event.target.value);setConnectionError("");setLocalMessage(null);}}
                  autoComplete="new-password"
                  aria-describedby="key-status"
                />
              </div>
              <small id="key-status">
                {apiKey ? t("unsavedKey") : providerKeyStatus?.apiKeyConfigured
                  ? t("apiKeyStored")
                  : t("apiKeyMissing")}
              </small>
              {providerKeyStatus?.credentialStoreError && (
                <small className="inline-error">
                  {desktopError(providerKeyStatus.credentialStoreError,settings.locale)}
                </small>
              )}
              {providerKeyStatus?.apiKeyConfigured && !checking && (
                <button
                  type="button"
                  className="text-button danger-text"
                  onClick={() =>
                    void onRemoveApiKey().catch((error: unknown) =>
                      setLocalMessage(
                        error instanceof Error ? error.message : t("error"),
                      ),
                    )
                  }
                >
                  {t("removeKey")}
                </button>
              )}
            </div>
          )}

          <div className="settings-actions">
            <button
              className="secondary-button"
              type="button"
              onClick={() => void checkProvider()}
              disabled={previewMode || checking || saving || (isRemote && settings.offlineMode)}
            >
              <Link2 size={16} aria-hidden="true" />
              {t(checking ? "testingConnection" : isNative ? "checkGguf" : "checkConnection")}
            </button>
            {connectionError && <span className="inline-error" role="alert">{connectionError}</span>}
            {!connectionError && !apiKey && !checking && providerStatus?.provider === settings.provider && (
              <span
                className={`connection-result ${
                  providerStatus.available ? "connection-success" : "inline-error"
                }`}
                role="status"
              >
                {providerStatus.available ? t(isNative ? "ggufAvailable" : "connected") : t(isRemote?"badModel":"unavailable")}
              </span>
            )}
          </div>
        </section>

        <section className="settings-card" hidden={category !== "privacy"}>
          <div className="settings-card-heading">
            <div className="settings-icon"><WifiOff size={18} /></div>
            <div>
              <h2>{t("offlineMode")}</h2>
              <p>{t("offlineDescription")}</p>
            </div>
          </div>
          <label className="switch-row">
            <input
              type="checkbox"
              checked={settings.offlineMode}
              onChange={(event) => update("offlineMode", event.target.checked)}
            />
            <span>{t("offlineMode")}</span>
          </label>
          {isRemote && (
            <p className="privacy-disclosure">{t("remoteDisclosure")}</p>
          )}
        </section>

        <div hidden={category !== "performance"}><PerformancePanel
          settings={settings}
          recommendations={hardware}
          onApplyProfile={onApplyProfile}
          onReleaseModels={onReleaseModels}
        /></div>

        <section className="settings-card" hidden={!(["general", "appearance", "aiModels", "documents"] as string[]).includes(category)}>
          <div className="settings-card-heading">
            <div className="settings-icon"><Save size={18} /></div>
            <div>
              <h2>{t("settings")}</h2>
              <p>{t("localPreferences")}</p>
            </div>
          </div>
          <div className="form-grid">
            <label className="field" hidden={category !== "documents"}>
              <span>{t("embeddingModel")}</span>
              <select
                value={settings.embeddingModel}
                onChange={(event) => update("embeddingModel", event.target.value)}
              >
                {(models.length > 0
                  ? models.map((model) => model.id)
                  : ["multilingual-e5-small", "bge-m3"]
                ).map((id) => (
                  <option value={id} key={id}>{id}</option>
                ))}
              </select>
            </label>
            <label className="field" hidden={category !== "documents"}>
              <span>{t("topK")}</span>
              <input
                type="number"
                min={1}
                max={50}
                value={settings.topK}
                onChange={(event) => update("topK", Number(event.target.value))}
              />
            </label>
            <label className="field" hidden={category !== "aiModels"}>
              <span>{t("temperature")}</span>
              <input
                type="number"
                min={0}
                max={2}
                step={0.1}
                value={settings.temperature}
                onChange={(event) =>
                  update("temperature", Number(event.target.value))
                }
              />
            </label>
            <label className="field" hidden={category !== "aiModels"}>
              <span>{t("contextWindow")}</span>
              <input
                type="number"
                min={256}
                max={65536}
                step={256}
                value={isNative ? settings.nativeContextWindow : settings.contextWindow}
                onChange={(event) =>
                  update(isNative ? "nativeContextWindow" : "contextWindow", Number(event.target.value))
                }
              />
            </label>
            <label className="field" hidden={category !== "general"}>
              <span>{t("language")}</span>
              <select
                value={settings.locale}
                onChange={(event) =>
                  update("locale", event.target.value as AppSettings["locale"])
                }
              >
                <option value="en">{t("english")}</option>
                <option value="tr">{t("turkish")}</option>
              </select>
            </label>
            <label className="field" hidden={category !== "appearance"}>
              <span>{t("theme")}</span>
              <button
                type="button"
                className="secondary-button theme-button"
                onClick={onThemeToggle}
              >
                <span>{isDark ? t("dark") : t("light")}</span>
                <Check size={16} aria-hidden="true" />
              </button>
            </label>
          </div>
        </section>

        <section className="settings-card" hidden={category !== "about"}>
          <div className="settings-card-heading"><img src={symbol} alt="" width="40" height="40" /><div><h2>{t("aboutSynaptiq")}</h2><p>{t("welcomeBody")}</p></div></div>
        </section>

        {(localMessage || saveError) && (
          <p
            className={saveError || localMessage !== t("saved") ? "inline-error form-message" : "success-message form-message"}
            role="status"
          >
            {saveError ?? localMessage}
          </p>
        )}
        <div className="settings-footer">
          <button type="submit" className="primary-button" disabled={saving || checking}>
            <Save size={16} aria-hidden="true" />
            {saving ? t("saving") : t("save")}
          </button>
        </div>
      </form>
      </div>
    </section>
  );
}

export function InferenceReport({ metrics: m, locale }: { metrics: NativeMetrics; locale: AppSettings["locale"] }) {
  const t = (key: Parameters<typeof translate>[1]) => translate(locale, key);
  const speed = (n: number | null) => n == null ? "?" : n.toFixed(2);
  const gpu = m.gpu;
  const reasons: Record<string, Parameters<typeof translate>[1]> = {
    driver: "fallbackDriver", gpuMissing: "fallbackGpu", gpuUnsupported: "fallbackCapability",
    runtime: "fallbackRuntime", vram: "fallbackVram", cudaLoad: "fallbackLoad",
    cudaExecution: "fallbackExecution", workerMissing: "fallbackWorker", avx2: "fallbackAvx",
  };
  return (
    <section className="field field-wide" aria-label={t("lastInference")}>
      <strong>
        {t("lastInference")} · {m.cpuBackend === "cuda" ? "NVIDIA CUDA" : m.cpuBackend === "avx2" ? "CPU AVX2" : t("backendPortable")}
      </strong>
      {gpu && <small>{gpu.name} · SM {gpu.computeCapability} · {gpu.driver} · {t("customGpuLayers")} {gpu.offloadedLayers}/{gpu.totalLayers}
        {" · "}{t("vramUsage")} {Math.round(gpu.usedBytes / 1048576)} / {Math.round(gpu.availableBytes / 1048576)} MiB</small>}
      <small>{t("inferenceRate")} {speed(m.promptTokensPerSecond)} / {speed(m.tokensPerSecond)} token/s</small>
      <small>{t("firstVisible")} {m.firstVisibleTokenMs ?? "?"} ms · {t("loadDuration")} {m.modelLoadMs == null ? t("modelReused") : m.modelLoadMs + " ms"}</small>
      <small>{t("generatedCount")} {m.generatedTokens??"—"} · {t("inferenceDuration")} {m.totalMs??"—"} ms</small>
      {m.fallbackReasons.map((reason) => <small key={reason}>{t("backendFallback")} · {t(reasons[reason] ?? "fallbackExecution")}</small>)}
    </section>
  );
}
