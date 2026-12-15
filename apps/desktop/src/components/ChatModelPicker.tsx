import { useState } from "react";
import { Check, ChevronDown, Search, Settings2 } from "lucide-react";
import { translate, providerLabel } from "../lib/i18n";
import type { AppSettings, NativeMetrics, NativeModel } from "../types";

type Props = {
  settings: AppSettings;
  activeModel: string;
  providerModels: string[];
  nativeModels: NativeModel[];
  metrics: NativeMetrics | null;
  disabled: boolean;
  onNative: (path: string) => void;
  onProviderModel: (name: string) => void;
  onManage: () => void;
};

export function ChatModelPicker({ settings, activeModel, providerModels, nativeModels, metrics, disabled, onNative, onProviderModel, onManage }: Props) {
  const [search, setSearch] = useState("");
  const t = (key: Parameters<typeof translate>[1]) => translate(settings.locale, key);
  const filename = settings.nativeModelPath?.split(/[\\/]/).at(-1);
  const selected = settings.provider === "native"
    ? nativeModels.find(model => model.path === settings.nativeModelPath)?.name ?? filename?.replace(/\.gguf$/i, "").replaceAll(/[-_]+/g, " ")
    : activeModel;
  const backend = settings.provider !== "native" ? providerLabel(settings.locale, settings.provider)
    : metrics ? ({ cuda: "NVIDIA CUDA", avx2: "CPU AVX2", portable: "CPU Portable" } as const)[metrics.cpuBackend]
      : t("backendNotYetActive");
  const query = search.toLocaleLowerCase(settings.locale);
  const installed = nativeModels.filter(model => model.state === "installed" && model.path && model.name.toLocaleLowerCase(settings.locale).includes(query));
  const currentExternal = settings.provider === "native" && settings.nativeModelPath &&
    !nativeModels.some(model => model.path === settings.nativeModelPath) && selected?.toLocaleLowerCase(settings.locale).includes(query);
  const providers = [...new Set([activeModel, ...providerModels])].filter(name => name && name.toLocaleLowerCase(settings.locale).includes(query));
  return <details className="model-menu">
    <summary aria-label={t("model")}><span className="model-menu-heading"><strong>{selected || t("selectModel")}</strong><small>{backend}</small></span><ChevronDown size={16} /></summary>
    <div className="model-menu-popover">
      {settings.provider === "native" && filename && <p className="model-full-name" title={filename}>{filename}</p>}
      <label className="model-menu-search"><Search size={15} /><span className="sr-only">{t("searchModels")}</span><input value={search} onChange={event => setSearch(event.target.value)} placeholder={t("searchModels")} /></label>
      <div className="model-menu-list">
        {currentExternal && <button type="button" disabled={disabled} onClick={() => onNative(settings.nativeModelPath!)}><span>{selected}<small>{t("externalModel")}</small></span><Check size={16} /></button>}
        {installed.map(model => <button type="button" key={model.id} disabled={disabled} onClick={() => onNative(model.path!)}><span>{model.name}<small>{model.external ? t("externalModel") : t("localProviderSelected")}</small></span>{settings.provider === "native" && settings.nativeModelPath === model.path && <Check size={16} />}</button>)}
        {settings.provider !== "native" && providers.map(name => <button type="button" key={name} disabled={disabled} onClick={() => onProviderModel(name)}><span>{name}<small>{providerLabel(settings.locale, settings.provider)}</small></span>{name === activeModel && <Check size={16} />}</button>)}
        {settings.provider !== "native" && <label className="model-menu-custom"><span>{t("model")}</span><input aria-label={t("model")} value={activeModel} onChange={event => onProviderModel(event.target.value)} disabled={disabled} maxLength={256} /></label>}
      </div>
      <button type="button" className="model-menu-manage" onClick={onManage}><Settings2 size={15} />{t("manageModels")}</button>
    </div>
  </details>;
}
