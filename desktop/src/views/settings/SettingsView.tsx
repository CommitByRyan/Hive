import React from "react";
import { describeError, type ModelCapability } from "../../data";
import { Badge, Button, EmptyState, Panel, Toolbar } from "../../design";
import {
  findModel,
  formatTokenCount,
  groupModels,
  validateBaseUrl,
} from "./catalog";
import type { SettingsSaveRequest, SettingsViewProps } from "./types";
import "./settings.css";

const DEFAULT_MODEL_PREFIX = "auto/";

function redactSecrets(message: string): string {
  return message
    .replace(/(Bearer\s+)[^\s]+/gi, "$1[redacted]")
    .replace(
      /((?:api[_-]?key|token|secret|password|authorization|cookie)\s*[:=]\s*)[^\s,;]+/gi,
      "$1[redacted]",
    );
}

function pricingText(model: ModelCapability): string {
  const pricing = model.pricing;
  if (!pricing) {
    return "未公开";
  }
  const input = pricing.input;
  const output = pricing.output;
  if (input === undefined && output === undefined) {
    return "目录未提供 input/output";
  }
  const inputText =
    input === undefined ? "未公开" : `${Number(input).toLocaleString("zh-CN")}`;
  const outputText =
    output === undefined ? "未公开" : `${Number(output).toLocaleString("zh-CN")}`;
  return `输入 ${inputText} / 输出 ${outputText}`;
}

function capabilityBadges(model: ModelCapability): React.ReactNode {
  return (
    <span className="hive-settings-badges">
      <Badge tone={model.tool_call ? "success" : "neutral"}>
        {model.tool_call ? "Tools" : "无 Tools"}
      </Badge>
      <Badge tone={model.reasoning ? "info" : "neutral"}>
        {model.reasoning ? "Reasoning" : "无 Reasoning"}
      </Badge>
      <Badge tone="neutral">{pricingText(model)}</Badge>
    </span>
  );
}

function ModelRow({
  model,
  selected,
  disabled,
  onSelect,
}: {
  model: ModelCapability;
  selected: boolean;
  disabled: boolean;
  onSelect: () => void;
}) {
  const inputId = `hive-settings-model-${CSS.escape(model.id)}`;
  return (
    <li className={selected ? "hive-settings-model selected" : "hive-settings-model"}>
      <input
        id={inputId}
        type="radio"
        name="hive-settings-default-model"
        value={model.id}
        checked={selected}
        disabled={disabled}
        onChange={onSelect}
      />
      <label htmlFor={inputId}>
        <span className="hive-settings-model-name">
          {model.display_name ?? model.id}
          <code>{model.id}</code>
        </span>
        <span className="hive-settings-model-meta">
          <span>上下文 {formatTokenCount(model.context_length)}</span>
          <span>输出 {formatTokenCount(model.max_output_tokens)}</span>
          <span>
            {model.reasoning_levels.length
              ? model.reasoning_levels.join(" / ")
              : "未公开强度"}
          </span>
        </span>
        {capabilityBadges(model)}
      </label>
    </li>
  );
}

function ErrorBanner({ children }: { children: React.ReactNode }) {
  return (
    <div className="hive-settings-error" role="alert" aria-live="assertive">
      {children}
    </div>
  );
}

export function SettingsView({
  models = [],
  status = "ready",
  error = null,
  snapshot,
  saving = false,
  resetting = false,
  actions,
}: SettingsViewProps) {
  const initial = React.useRef(snapshot);
  const [baseUrl, setBaseUrl] = React.useState(snapshot?.values.baseUrl ?? "");
  const [defaultModel, setDefaultModel] = React.useState(
    snapshot?.values.defaultModel ?? "",
  );
  const [defaultEffort, setDefaultEffort] = React.useState(
    snapshot?.values.defaultEffort ?? "",
  );
  const [token, setToken] = React.useState("");
  const [dataDirectory, setDataDirectory] = React.useState(
    snapshot?.values.dataDirectory ?? "",
  );
  const [port, setPort] = React.useState(snapshot?.values.port ?? "");
  const [saveError, setSaveError] = React.useState<string | null>(null);
  const [savedMessage, setSavedMessage] = React.useState<string | null>(null);

  React.useEffect(() => {
    if (!initial.current) {
      initial.current = snapshot;
    }
  }, [snapshot]);

  React.useEffect(() => {
    if (snapshot) {
      setBaseUrl(snapshot.values.baseUrl);
      setDefaultModel(snapshot.values.defaultModel);
      setDefaultEffort(snapshot.values.defaultEffort);
      setDataDirectory(snapshot.values.dataDirectory);
      setPort(snapshot.values.port);
      setToken("");
    }
  }, [snapshot]);

  React.useEffect(() => {
    if (!defaultModel) {
      const firstAuto = models.find((model) => model.id.startsWith(DEFAULT_MODEL_PREFIX));
      setDefaultModel(firstAuto?.id ?? "");
    }
  }, [defaultModel, models]);

  const selectedModel = findModel(models, defaultModel);
  const effortOptions = selectedModel?.reasoning_levels ?? [];
  const effortValid = !selectedModel || !defaultEffort || effortOptions.includes(defaultEffort);
  const baseUrlError = status === "loading" ? null : validateBaseUrl(baseUrl);
  const modelMissing = models.length > 0 && !selectedModel;
  const tokenConfigured = snapshot?.tokenConfigured ?? false;
  const groups = React.useMemo(() => groupModels(models), [models]);
  const busy = saving || resetting || status === "loading";
  const formValid = !baseUrlError && !modelMissing && effortValid;
  const hasTokenInput = token.trim().length > 0;
  const hasToken = hasTokenInput || (!hasTokenInput && tokenConfigured);

  const runAction = async (task: () => void | Promise<void>) => {
    setSaveError(null);
    setSavedMessage(null);
    try {
      await task();
    } catch (error) {
      const described = describeError(error);
      setSaveError(redactSecrets(described.message));
    }
  };

  const save = () => {
    if (!formValid) {
      setSaveError("请先修正表单错误，再保存设置。");
      return;
    }
    const request: SettingsSaveRequest = {
      baseUrl,
      defaultModel,
      defaultEffort: effortOptions.length ? (defaultEffort || effortOptions[0]) : null,
      dataDirectory,
      port,
      token: hasTokenInput ? token : null,
    };
    void runAction(async () => {
      await actions?.save?.(request);
      setSavedMessage("设置已保存；token 未写入浏览器存储。");
    });
  };

  const reset = () => {
    void runAction(async () => {
      await actions?.reset?.();
      setSavedMessage("设置已重置为最近保存值。");
    });
  };

  if (status === "loading") {
    return (
      <Panel title="模型与设置" description="正在加载运行时模型目录。">
        <EmptyState title="目录加载中" description="加载完成后会自动展示可路由模型。" />
      </Panel>
    );
  }

  if (status === "error") {
    return (
      <Panel title="模型与设置" description="模型目录不可用，设置无法保存。">
        <EmptyState
          title="目录加载失败"
          description={error ?? "未知错误。请检查本地 Hive 服务后重试。"}
        />
      </Panel>
    );
  }

  if (status === "empty") {
    return (
      <Panel title="模型与设置" description="运行时目录为空或尚未返回模型。">
        <EmptyState
          title="暂无可用模型"
          description="请等待目录同步，或检查网关配置后重新加载。"
        />
      </Panel>
    );
  }

  return (
    <div className="hive-settings">
      <Panel
        title="模型与设置"
        description="目录来自 GET /api/models；示例不是权威，运行时返回才是当前模型列表。"
        actions={
          <Badge tone={models.length ? "success" : "warning"}>
            {models.length} 个模型
          </Badge>
        }
      >
        <section className="hive-settings-grid" aria-label="运行信息">
          <div>
            <span>数据目录</span>
            <code>{dataDirectory || "由宿主进程提供"}</code>
          </div>
          <div>
            <span>服务端口</span>
            <code>{port || "由宿主进程提供"}</code>
          </div>
          <div>
            <span>Token 状态</span>
            <Badge tone={tokenConfigured ? "success" : "warning"}>
              {tokenConfigured ? "已配置" : "未配置"}
            </Badge>
          </div>
        </section>

        {groups.map((group) => (
          <section key={group.id} className="hive-settings-group">
            <header>
              <h4>{group.label}</h4>
              <p>{group.description}</p>
            </header>
            {group.models.length ? (
              <ul>
                {group.models.map((model) => (
                  <ModelRow
                    key={model.id}
                    model={model}
                    selected={defaultModel === model.id}
                    disabled={busy}
                    onSelect={() => {
                      setDefaultModel(model.id);
                      setDefaultEffort(model.reasoning_levels[0] ?? "");
                    }}
                  />
                ))}
              </ul>
            ) : (
              <EmptyState title="本组暂无模型" description="运行时目录未返回该组成员。" />
            )}
          </section>
        ))}
      </Panel>

      <Panel
        title="默认调用设置"
        description="默认模型优先使用 auto 路由组；强度只允许该模型公告的 reasoning_levels。"
        actions={
          <Toolbar label="设置操作">
            <Button
              variant="secondary"
              onClick={reset}
              disabled={!actions?.reset || busy}
              loading={resetting}
            >
              重置
            </Button>
            <Button
              variant="primary"
              onClick={save}
              disabled={!actions?.save || !formValid || (!hasToken && !tokenConfigured)}
              loading={saving}
            >
              保存
            </Button>
          </Toolbar>
        }
      >
        <div className="hive-settings-field">
          <label htmlFor="hive-settings-base-url">Base URL *</label>
          <input
            id="hive-settings-base-url"
            value={baseUrl}
            onChange={(event) => setBaseUrl(event.target.value)}
            disabled={busy}
            placeholder="http://127.0.0.1:8765"
            aria-invalid={baseUrlError ? true : undefined}
            aria-describedby={baseUrlError ? "hive-settings-base-url-error" : undefined}
            autoComplete="url"
            spellCheck={false}
          />
          {baseUrlError ? (
            <p id="hive-settings-base-url-error" className="hive-settings-field-error">
              {baseUrlError}
            </p>
          ) : null}
        </div>

        <div className="hive-settings-field">
          <label htmlFor="hive-settings-token">API Token</label>
          <input
            id="hive-settings-token"
            type="password"
            value={token}
            onChange={(event) => setToken(event.target.value)}
            disabled={busy}
            placeholder={tokenConfigured ? "已配置；留空表示不修改" : "未配置"}
            autoComplete="off"
          />
          <p className="hive-settings-hint">
            仅在保存时回传给宿主进程；不回显、不写入 localStorage/sessionStorage、URL 或日志。
          </p>
        </div>

        <div className="hive-settings-field">
          <label htmlFor="hive-settings-model">默认模型 *</label>
          <select
            id="hive-settings-model"
            value={defaultModel}
            onChange={(event) => {
              setDefaultModel(event.target.value);
              const nextModel = findModel(models, event.target.value);
              setDefaultEffort(nextModel?.reasoning_levels[0] ?? "");
            }}
            disabled={busy}
            aria-invalid={modelMissing ? true : undefined}
          >
            {models.map((model) => (
              <option key={model.id} value={model.id}>
                {model.display_name ?? model.id}（{model.id}）
              </option>
            ))}
          </select>
          {modelMissing ? (
            <p className="hive-settings-field-error">
              默认模型不在当前目录中；请重新选择。
            </p>
          ) : null}
        </div>

        <div className="hive-settings-field">
          <label htmlFor="hive-settings-effort">默认 Reasoning Effort</label>
          <select
            id="hive-settings-effort"
            value={defaultEffort}
            onChange={(event) => setDefaultEffort(event.target.value)}
            disabled={busy || effortOptions.length === 0}
          >
            {!effortValid ? (
              <option value={defaultEffort}>{defaultEffort}（不支持）</option>
            ) : null}
            {effortOptions.length ? (
              effortOptions.map((level) => (
                <option key={level} value={level}>
                  {level}
                </option>
              ))
            ) : (
              <option value="">模型未公开强度</option>
            )}
          </select>
          {effortOptions.length ? (
            <p className="hive-settings-hint">
              可选值仅来自该模型的 reasoning_levels；空值表示使用网关默认策略。
            </p>
          ) : (
            <p className="hive-settings-hint">该模型未公告 reasoning_levels，不显示强度选择。</p>
          )}
          {!effortValid ? (
            <p className="hive-settings-field-error">
              当前强度不被该模型支持；请从列表中选择或切换模型。
            </p>
          ) : null}
        </div>

        {saveError ? <ErrorBanner>{saveError}</ErrorBanner> : null}
        {savedMessage && !saveError ? (
          <p className="hive-settings-saved" role="status">
            {savedMessage}
          </p>
        ) : null}
      </Panel>
    </div>
  );
}
