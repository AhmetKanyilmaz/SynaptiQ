import type { AppSettings } from "../types";

export function endpointIsRemote(endpoint: string): boolean {
  try {
    const hostname = new URL(endpoint).hostname;
    return !["localhost", "127.0.0.1", "::1", "[::1]"].includes(hostname);
  } catch {
    return true;
  }
}

export function isRemoteSettings(settings: AppSettings): boolean {
  return settings.provider !== "native" &&
    (settings.provider !== "ollama" || endpointIsRemote(settings.endpoint));
}

