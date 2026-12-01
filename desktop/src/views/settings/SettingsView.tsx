import React from "react";
import { type ModelCapability } from "../../data";
import { describeActionError } from "../../data/errors";
import { Badge, Button, EmptyState, Panel, Toolbar, WorkspaceLayout } from "../../design";
import { useI18n, type TranslationKey } from "../../i18n";
import { findModel, groupModels } from "./catalog";
import type { SettingsSaveRequest, SettingsViewProps } from "./types";
import "./settings.css";

const DEFAULT_MODEL_PREFIX = "auto/";

const GROUP_I18N: Record<string, { label: TranslationKey; desc: TranslationKey }> = {
  auto: { label: "settings.groupAutoLabel", desc: "settings.groupAutoDesc" },
  workbuddy: { label: "settings.groupWorkbuddyLabel", desc: "settings.groupWorkbuddyDesc" },
  "workbuddy-ai": {
    label: "settings.groupWorkbuddyAiLabel",
    desc: "settings.groupWorkbuddyAiDesc",
  },
  "qoder-cn": { label: "settings.groupQoderCnLabel", desc: "settings.groupQoderCnDesc" },
};

function redactSecrets(message: string): string {
  return message
    .replace(/(Bearer\s+)[^\s]+/gi, "$1[redacted]")
    .replace(
      /((?:api[_-]?key|token|secret|password|authorization|cookie)\s*[:=]\s*)[^\s,;]+/gi,
      "$1[redacted]",
    );
}

function validateBaseUrlKey(value: string): TranslationKey | null {
  let url: URL;
  try {
    url = new URL(value);
  } catch {
    return "settings.urlInvalid";
  }
  if (url.protocol !== "http:" && url.protocol !== "https:") {
    return "settings.urlProtocol";
  }
  const host = url.hostname.toLowerCase().replace(/^\[|\]$/g, "");
  if (!["127.0.0.1", "localhost", "::1"].includes(host)) {
    return "settings.urlHost";
  }
  if (url.port === "" || !/^\d+$/.test(url.port)) {
    return "settings.urlPortRequired";
  }
  const port = Number(url.port);
  if (!Number.isSafeInteger(port) || port < 1 || port > 65535) {
    return "settings.urlPortRange";
  }
  if (url.username || url.password || url.search || url.hash) {
    return "settings.urlNoAuthQuery";
  }
  return null;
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
  const { lang, t } = useI18n();
  const inputId = `hive-settings-model-${CSS.escape(model.id)}`;

  const formatCompact = (value: number | null | undefined): string => {
    if (value === null || value === undefined || !Number.isFinite(value)) {
      return t("settings.unpublished");
    }
    return new Intl.NumberFormat(lang, { notation: "compact" }).format(value);
  };

  const pricingText = (): string => {
    const pricing = model.pricing;
    if (!pricing) {
      return t("settings.pricingUnpublished");
    }
    const input = pricing.input;
    const output = pricing.output;
    if (input === undefined && output === undefined) {
      return t("settings.pricingMissing");
    }
    const inputText =
      input === undefined ? t("settings.unpublished") : Number(input).toLocaleString(lang);
    const outputText =
      output === undefined ? t("settings.unpublished") : Number(output).toLocaleString(lang);
    return t("settings.pricingFormat", { input: inputText, output: outputText });
  };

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
          <span>{model.display_name ?? model.id}</span>
          <code>{model.id}</code>
        </span>
        <span className="hive-settings-model-meta">
          <span>{t("settings.contextLabel", { count: formatCompact(model.context_length) })}</span>
          <span>{t("settings.outputLabel", { count: formatCompact(model.max_output_tokens) })}</span>
          <span>
            {model.reasoning_levels.length
              ? model.reasoning_levels.join(" / ")
              : t("settings.levelsUnpublished")}
          </span>
        </span>
        <span className="hive-settings-badges">
          <Badge tone={model.tool_call ? "success" : "neutral"}>
            {model.tool_call ? t("settings.toolsSupported") : t("settings.toolsUnsupported")}
          </Badge>
          <Badge tone={model.reasoning ? "info" : "neutral"}>
            {model.reasoning
              ? t("settings.reasoningSupported")
              : t("settings.reasoningUnsupported")}
          </Badge>
          <Badge tone="neutral">{pricingText()}</Badge>
        </span>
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
  const { t } = useI18n();
  const initial = React.useRef(snapshot);
  const [baseUrl, setBaseUrl] = React.useState(snapshot?.values.baseUrl ?? "");
  const [defaultModel, setDefaultModel] = React.useState(
    snapshot?.values.defaultModel ?? "",
  );
  const [defaultEffort, setDefaultEffort] = React.useState(
    snapshot?.values.defaultEffort ?? "",
  );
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
  const baseUrlErrorKey = status === "loading" ? null : validateBaseUrlKey(baseUrl);
  const baseUrlError = baseUrlErrorKey ? t(baseUrlErrorKey) : null;
  const modelMissing = models.length > 0 && !selectedModel;
  const tokenConfigured = snapshot?.tokenConfigured ?? false;
  const groups = React.useMemo(() => groupModels(models), [models]);
  const busy = saving || resetting || status === "loading";
  const formValid = !baseUrlError && !modelMissing && effortValid;

  const runAction = async (task: () => void | Promise<void>) => {
    setSaveError(null);
    setSavedMessage(null);
    try {
      await task();
    } catch (caught) {
      setSaveError(redactSecrets(describeActionError(caught)));
    }
  };

  const save = () => {
    if (!formValid) {
      setSaveError(t("settings.fixErrorsBeforeSave"));
      return;
    }
    const request: SettingsSaveRequest = {
      baseUrl,
      defaultModel,
      defaultEffort: effortOptions.length ? (defaultEffort || effortOptions[0]) : null,
      dataDirectory,
      port,
    };
    void runAction(async () => {
      await actions?.save?.(request);
      setSavedMessage(t("settings.savedMessage"));
    });
  };

  const reset = () => {
    void runAction(async () => {
      await actions?.reset?.();
      setSavedMessage(t("settings.resetMessage"));
    });
  };

  if (status === "loading") {
    return (
      <WorkspaceLayout mode="settings" title={t("settings.title")} description={t("settings.loadingDesc")}>
        <EmptyState title={t("settings.loadingTitle")} description={t("settings.loadingBody")} />
      </WorkspaceLayout>
    );
  }

  if (status === "error") {
    return (
      <WorkspaceLayout mode="settings" title={t("settings.title")} description={t("settings.errorDesc")}>
        <EmptyState
          title={t("settings.errorTitle")}
          description={error ?? t("settings.errorFallback")}
        />
      </WorkspaceLayout>
    );
  }

  if (status === "empty") {
    return (
      <WorkspaceLayout mode="settings" title={t("settings.title")} description={t("settings.emptyDesc")}>
        <EmptyState title={t("settings.emptyTitle")} description={t("settings.emptyBody")} />
      </WorkspaceLayout>
    );
  }

  return (
    <WorkspaceLayout
      mode="settings"
      title={t("settings.title")}
      description={t("settings.desc")}
      toolbar={
        <Toolbar label={t("settings.actionsAria")}>
          <Badge tone={models.length ? "success" : "warning"}>
            {t("settings.modelCount", { count: models.length })}
          </Badge>
          <Button
            variant="secondary"
            onClick={reset}
            disabled={!actions?.reset || busy}
            loading={resetting}
          >
            {t("settings.reset")}
          </Button>
          <Button
            variant="primary"
            onClick={save}
            disabled={!actions?.save || !formValid}
            loading={saving}
          >
            {t("settings.save")}
          </Button>
        </Toolbar>
      }
    >
      <div className="hive-settings hive-settings-columns">
        <div className="hive-settings-catalog">
          <Panel title={t("settings.runtimeAria")}>
            <section className="hive-settings-grid" aria-label={t("settings.runtimeAria")}>
              <div>
                <span>{t("settings.dataDirLabel")}</span>
                <code>{dataDirectory || t("settings.hostProvided")}</code>
              </div>
              <div>
                <span>{t("settings.portLabel")}</span>
                <code>{port || t("settings.hostProvided")}</code>
              </div>
              <div>
                <span>{t("settings.tokenStatusLabel")}</span>
                <Badge tone={tokenConfigured ? "success" : "warning"}>
                  {tokenConfigured ? t("sidecar.tokenConfigured") : t("sidecar.tokenUnconfigured")}
                </Badge>
              </div>
            </section>
          </Panel>

          <Panel title={t("settings.title")} description={t("settings.desc")}>
            {groups.map((group) => {
              const meta = GROUP_I18N[group.id];
              return (
                <section key={group.id} className="hive-settings-group">
                  <header>
                    <h4>{meta ? t(meta.label) : group.label}</h4>
                    <p>{meta ? t(meta.desc) : t("settings.groupFallbackDesc")}</p>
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
                    <EmptyState
                      title={t("settings.groupEmptyTitle")}
                      description={t("settings.groupEmptyDesc")}
                    />
                  )}
                </section>
              );
            })}
          </Panel>
        </div>

        <aside className="hive-settings-form-col">
          <Panel
            title={t("settings.formTitle")}
            description={t("settings.formDesc")}
            actions={
              <Toolbar label={t("settings.actionsAria")}>
                <Button
                  variant="secondary"
                  onClick={reset}
                  disabled={!actions?.reset || busy}
                  loading={resetting}
                >
                  {t("settings.reset")}
                </Button>
                <Button
                  variant="primary"
                  onClick={save}
                  disabled={!actions?.save || !formValid}
                  loading={saving}
                >
                  {t("settings.save")}
                </Button>
              </Toolbar>
            }
          >
            <div className="hive-settings-field">
              <label htmlFor="hive-settings-base-url">{t("settings.baseUrlLabel")}</label>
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
              <label>{t("settings.tokenLabel")}</label>
              <p className="hive-settings-token-note">{t("settings.tokenReadonlyNote")}</p>
            </div>

            <div className="hive-settings-field">
              <label htmlFor="hive-settings-model">{t("settings.defaultModelLabel")}</label>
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
                    {model.display_name ?? model.id} ({model.id})
                  </option>
                ))}
              </select>
              {modelMissing ? (
                <p className="hive-settings-field-error">{t("settings.modelMissingError")}</p>
              ) : null}
            </div>

            <div className="hive-settings-field">
              <label htmlFor="hive-settings-effort">{t("settings.defaultEffortLabel")}</label>
              <select
                id="hive-settings-effort"
                value={defaultEffort}
                onChange={(event) => setDefaultEffort(event.target.value)}
                disabled={busy || effortOptions.length === 0}
              >
                {!effortValid ? (
                  <option value={defaultEffort}>
                    {t("settings.effortUnsupportedOption", { level: defaultEffort })}
                  </option>
                ) : null}
                {effortOptions.length ? (
                  effortOptions.map((level) => (
                    <option key={level} value={level}>
                      {level}
                    </option>
                  ))
                ) : (
                  <option value="">{t("settings.effortEmptyOption")}</option>
                )}
              </select>
              {effortOptions.length ? (
                <p className="hive-settings-hint">{t("settings.effortHint")}</p>
              ) : (
                <p className="hive-settings-hint">{t("settings.effortEmptyHint")}</p>
              )}
              {!effortValid ? (
                <p className="hive-settings-field-error">{t("settings.effortInvalidError")}</p>
              ) : null}
            </div>

            {saveError ? <ErrorBanner>{saveError}</ErrorBanner> : null}
            {savedMessage && !saveError ? (
              <p className="hive-settings-saved" role="status">
                {savedMessage}
              </p>
            ) : null}
          </Panel>
        </aside>
      </div>
    </WorkspaceLayout>
  );
}
