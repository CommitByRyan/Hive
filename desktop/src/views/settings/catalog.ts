import type { ModelCapability } from "../../data";
import type { SettingsModelGroup } from "./types";

export const SETTINGS_MODEL_GROUP_ORDER = [
  "auto",
  "workbuddy",
  "workbuddy-ai",
  "qoder-cn",
] as const;

const GROUP_LABELS: Record<string, { label: string; description: string }> = {
  auto: {
    label: "auto 路由组",
    description: "默认推荐；由网关根据任务自动选择成员模型。",
  },
  workbuddy: {
    label: "workbuddy 固定路由",
    description: "固定 WorkBuddy 路由；仅在明确需要固定行为时使用。",
  },
  "workbuddy-ai": {
    label: "workbuddy-ai 固定路由",
    description: "固定 WorkBuddy AI 路由；仅显示运行时返回的成员。",
  },
  "qoder-cn": {
    label: "qoder-cn 固定路由",
    description: "固定 Qoder CN 路由；仅显示运行时返回的成员。",
  },
};

export function groupModels(models: ModelCapability[]): SettingsModelGroup[] {
  const groups = new Map<string, ModelCapability[]>();
  for (const model of models) {
    const group = model.id.split("/", 1)[0] ?? "";
    if (!SETTINGS_MODEL_GROUP_ORDER.includes(group as never)) {
      continue;
    }
    const members = groups.get(group) ?? [];
    members.push(model);
    groups.set(group, members);
  }

  return SETTINGS_MODEL_GROUP_ORDER.map((id) => {
    const metadata = GROUP_LABELS[id] ?? { label: id, description: "固定路由。" };
    return {
      id,
      label: metadata.label,
      description: metadata.description,
      models: groups.get(id) ?? [],
    };
  });
}

export function findModel(
  models: ModelCapability[] | undefined,
  id: string,
): ModelCapability | undefined {
  return models?.find((model) => model.id === id);
}

export function validateBaseUrl(value: string): string | null {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return "Base URL 必须是合法 URL，例如 http://127.0.0.1:8765。";
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return "Base URL 只支持 http 或 https。";
  }
  const host = url.hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (!["127.0.0.1", "localhost", "::1"].includes(host)) {
    return "Base URL 主机必须是 127.0.0.1、localhost 或 ::1。";
  }
  if (url.port === "" || !/^\d+$/.test(url.port)) {
    return "Base URL 必须包含显式端口，例如 http://127.0.0.1:8765。";
  }
  const port = Number(url.port);
  if (!Number.isSafeInteger(port) || port < 1 || port > 65535) {
    return "Base URL 端口必须在 1–65535 之间。";
  }
  if (url.username || url.password || url.search || url.hash) {
    return "Base URL 不应包含用户信息、查询参数或片段。";
  }
  return null;
}

export function formatTokenCount(value: number | null | undefined): string {
  if (value === null || value === undefined || !Number.isFinite(value)) {
    return "未公开";
  }
  return new Intl.NumberFormat("zh-CN", { notation: "compact" }).format(value);
}
