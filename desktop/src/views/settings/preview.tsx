import React from "react";
import { AppShell, Badge, Button, Toolbar } from "../../design";
import { SettingsView } from "./SettingsView";
import { settingsModels } from "./fixtures";
import type { SettingsStatus } from "./types";
import "./settings.css";

const snapshot = {
  values: {
    baseUrl: "http://127.0.0.1:8765",
    defaultModel: "auto/deepseek-v4-pro",
    defaultEffort: "xhigh",
    dataDirectory: "C:\\Users\\24096\\AppData\\Roaming\\Hive",
    port: "8765",
  },
  tokenConfigured: true,
};

const scenarioLabels = {
  catalog: "完整目录",
  empty: "空目录",
  loading: "加载中",
  error: "加载失败",
  invalidEffort: "非法强度",
  tokenUnset: "Token 未配置",
  saveError: "保存失败",
} as const;

type Scenario = keyof typeof scenarioLabels;

export function SettingsPreview() {
  const [scenario, setScenario] = React.useState<Scenario>("catalog");
  const [saving, setSaving] = React.useState(false);
  const [resetting, setResetting] = React.useState(false);
  const [failSave, setFailSave] = React.useState(false);

  const actions = React.useMemo(
    () => ({
      save: async () => {
        setSaving(true);
        await new Promise((resolve) => setTimeout(resolve, 500));
        setSaving(false);
        if (failSave) {
          throw new Error("宿主保存失败：本地配置文件不可写（示例不含密钥）。");
        }
      },
      reset: async () => {
        setResetting(true);
        await new Promise((resolve) => setTimeout(resolve, 400));
        setResetting(false);
      },
    }),
    [failSave],
  );

  const status: SettingsStatus =
    scenario === "loading"
      ? "loading"
      : scenario === "error"
        ? "error"
        : scenario === "empty"
          ? "empty"
          : "ready";
  const currentSnapshot =
    scenario === "invalidEffort"
      ? {
          ...snapshot,
          values: { ...snapshot.values, defaultEffort: "ultra" },
        }
      : scenario === "tokenUnset"
        ? { ...snapshot, tokenConfigured: false }
        : snapshot;

  return (
    <AppShell
      header={
        <div className="hive-settings-preview-header">
          <strong>Settings Preview</strong>
          <Toolbar label="Settings fixtures">
            {(Object.keys(scenarioLabels) as Scenario[]).map((key) => (
              <Button
                key={key}
                selected={scenario === key}
                onClick={() => {
                  setScenario(key);
                  setFailSave(key === "saveError");
                }}
              >
                {scenarioLabels[key]}
              </Button>
            ))}
            <Badge tone="info">fixtures</Badge>
          </Toolbar>
        </div>
      }
      sidebar={<div />}
    >
      <SettingsView
        models={status === "ready" || scenario === "invalidEffort" ? settingsModels : []}
        status={status}
        error={
          scenario === "error"
            ? "无法连接本地 Hive API；请确认服务已启动并重试。"
            : null
        }
        snapshot={scenario === "loading" ? undefined : currentSnapshot}
        saving={saving}
        resetting={resetting}
        actions={actions}
      />
    </AppShell>
  );
}
