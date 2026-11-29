import { invoke } from "@tauri-apps/api/core";

export type SidecarStatus = "stopped" | "starting" | "running" | "error";

export interface SidecarState {
  status: SidecarStatus;
  executable_path: string | null;
  data_dir: string | null;
  port: number | null;
  base_url: string | null;
  token_configured: boolean;
  last_error: string | null;
}

export interface SidecarSession {
  status: "running";
  base_url: string;
  port: number;
  token: string;
}

export interface SidecarConfig {
  executable_path: string | null;
  data_dir: string | null;
  token_configured: boolean;
}

export function sidecarStatus(): Promise<SidecarState> {
  return invoke<SidecarState>("sidecar_status");
}

export function sidecarSession(): Promise<SidecarSession> {
  return invoke<SidecarSession>("sidecar_session");
}

export function sidecarStart(): Promise<SidecarState> {
  return invoke<SidecarState>("sidecar_start", {});
}

export function createSidecarStartCoordinator(): (
  start: () => Promise<SidecarState>,
) => Promise<SidecarState> {
  let inFlight: Promise<SidecarState> | null = null;
  return (start) => {
    if (!inFlight) {
      inFlight = start().finally(() => {
        inFlight = null;
      });
    }
    return inFlight;
  };
}

export function sidecarStop(): Promise<SidecarState> {
  return invoke<SidecarState>("sidecar_stop");
}

export function sidecarConfig(): Promise<SidecarConfig> {
  return invoke<SidecarConfig>("sidecar_config");
}

export function describeInvokeError(error: unknown): string {
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object") {
    const record = error as { code?: unknown; message?: unknown };
    if (typeof record.message === "string") {
      return typeof record.code === "string"
        ? `${record.code}: ${record.message}`
        : record.message;
    }
    try {
      return JSON.stringify(error);
    } catch {
      return String(error);
    }
  }
  return String(error);
}
