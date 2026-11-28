import type { ModelCapability } from "../../data";

export type SettingsStatus = "empty" | "loading" | "error" | "ready";

export interface SettingsModelGroup {
  id: string;
  label: string;
  description: string;
  models: ModelCapability[];
}

export interface SettingsValues {
  baseUrl: string;
  defaultModel: string;
  defaultEffort: string;
  dataDirectory: string;
  port: string;
}

export interface SettingsSnapshot {
  values: SettingsValues;
  tokenConfigured: boolean;
}

export interface SettingsSaveRequest {
  baseUrl: string;
  defaultModel: string;
  defaultEffort: string | null;
  dataDirectory: string;
  port: string;
  token: string | null;
}

export interface SettingsActions {
  save?: (request: SettingsSaveRequest) => void | Promise<void>;
  reset?: () => void | Promise<void>;
}

export interface SettingsViewProps {
  models?: ModelCapability[];
  status?: SettingsStatus;
  error?: string | null;
  snapshot?: SettingsSnapshot;
  saving?: boolean;
  resetting?: boolean;
  actions?: SettingsActions;
}
