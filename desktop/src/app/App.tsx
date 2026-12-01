import React from "react";
import type { Mission } from "../data";
import { AppShell, Badge, Button, Panel, Sidebar, StatusDot } from "../design";
import { useI18n } from "../i18n";
import { PlanPage, ReviewPage, SettingsPage, ThreadPage } from "./pages";
import { navigate, routeHref, useRoute, type Route } from "./router";
import type { DesktopController } from "./useDesktop";
import { useDesktop } from "./useDesktop";

const ROUTES: Route[] = ["thread", "plan", "review", "settings"];

const ROUTE_KEYS: Record<Route, "nav.thread" | "nav.plan" | "nav.review" | "nav.settings"> = {
  thread: "nav.thread",
  plan: "nav.plan",
  review: "nav.review",
  settings: "nav.settings",
};

export function App() {
  const desktop = useDesktop();
  const route = useRoute();
  const { t } = useI18n();

  return (
    <AppShell
      header={<AppHeader desktop={desktop} />}
      sidebar={<AppSidebar desktop={desktop} route={route} />}
    >
      {desktop.bootError ? (
        <Panel title={t("sidecar.errorTitle")} description={t("sidecar.errorDesc")}>
          <p className="hive-app-error" role="alert">
            {desktop.bootError}
          </p>
          <p className="hive-app-muted">{t("sidecar.errorHint")}</p>
          <Button
            variant="primary"
            onClick={() => void desktop.boot()}
            loading={desktop.bootState === "starting"}
          >
            {t("sidecar.retryBoot")}
          </Button>
        </Panel>
      ) : null}

      <RouteSlot active={route === "thread"} data-hive-route="thread">
        <ThreadPage
          snapshot={desktop.snapshot}
          loadingOlder={desktop.loadingOlder}
          actions={desktop.threadActions}
          actionError={desktop.threadActionError}
          onPostMessage={desktop.onPostMessage}
          posting={desktop.postingMessage}
        />
      </RouteSlot>
      <RouteSlot active={route === "plan"} data-hive-route="plan">
        <PlanPage snapshot={desktop.snapshot} control={desktop.planControl} />
      </RouteSlot>
      <RouteSlot active={route === "review"} data-hive-route="review">
        <ReviewPage client={desktop.client} />
      </RouteSlot>
      <RouteSlot active={route === "settings"} data-hive-route="settings">
        <SettingsPage
          client={desktop.client}
          models={desktop.models}
          modelsStatus={desktop.modelsStatus}
          modelsError={desktop.modelsError}
          snapshot={desktop.settingsSnapshot}
          actions={desktop.settingsActions}
          saving={desktop.savingSettings}
          resetting={desktop.resettingSettings}
        />
      </RouteSlot>
    </AppShell>
  );
}

function RouteSlot({
  active,
  children,
  ...props
}: React.ComponentPropsWithoutRef<"div"> & { active: boolean }) {
  return (
    <div {...props} className="hive-route-slot" hidden={!active}>
      {children}
    </div>
  );
}

function HiveBrandMark() {
  return (
    <span className="hive-brand-mark" aria-hidden="true">
      <svg width="14" height="14" viewBox="0 0 16 16" fill="none">
        <path
          d="M8 1.5L13.6 4.75V11.25L8 14.5L2.4 11.25V4.75L8 1.5Z"
          stroke="currentColor"
          strokeWidth="1.5"
          strokeLinejoin="round"
        />
        <path
          d="M8 5L10.6 6.5V9.5L8 11L5.4 9.5V6.5L8 5Z"
          fill="currentColor"
          fillOpacity="0.85"
        />
      </svg>
    </span>
  );
}

function LanguageSwitch() {
  const { lang, setLang, t } = useI18n();
  return (
    <div className="hive-lang-switch" role="group" aria-label={t("lang.switchAria")}>
      <button
        type="button"
        className="hive-lang-option"
        aria-pressed={lang === "zh-CN"}
        onClick={() => setLang("zh-CN")}
      >
        {t("lang.zhLabel")}
      </button>
      <button
        type="button"
        className="hive-lang-option"
        aria-pressed={lang === "en-US"}
        onClick={() => setLang("en-US")}
      >
        {t("lang.enLabel")}
      </button>
    </div>
  );
}

function AppHeader({ desktop }: { desktop: DesktopController }) {
  const { t } = useI18n();
  const color =
    desktop.bootState === "error"
      ? "var(--hive-color-danger)"
      : desktop.client
        ? "var(--hive-color-success)"
        : desktop.bootState === "starting"
          ? "var(--hive-color-amber)"
          : "var(--hive-color-neutral)";
  const label =
    desktop.bootState === "error"
      ? t("sidecar.statusError")
      : desktop.client
        ? t("sidecar.statusConnected", { url: desktop.sidecar?.base_url ?? "" })
        : desktop.bootState === "starting"
          ? t("sidecar.statusStarting")
          : t("sidecar.statusDisconnected");

  return (
    <div className="hive-app-header">
      <div className="hive-app-brand">
        <HiveBrandMark />
        <strong>{t("app.title")}</strong>
        <span className="hive-app-subtitle">{t("app.subtitle")}</span>
      </div>
      <div className="hive-app-header-status">
        <LanguageSwitch />
        <StatusDot color={color} label={label} />
        {desktop.sidecar?.token_configured ? (
          <Badge tone="success">{t("sidecar.tokenBadge")}</Badge>
        ) : null}
        <Button
          variant="secondary"
          onClick={() => void desktop.boot()}
          loading={desktop.bootState === "starting"}
        >
          {desktop.client ? t("sidecar.reconnect") : t("sidecar.start")}
        </Button>
      </div>
    </div>
  );
}

function AppSidebar({ desktop, route }: { desktop: DesktopController; route: Route }) {
  const { t } = useI18n();

  return (
    <div className="hive-app-nav">
      <Sidebar
        title={t("app.navTitle")}
        items={ROUTES.map((item) => ({
          id: item,
          href: routeHref(item),
          label: t(ROUTE_KEYS[item]),
          current: route === item,
        }))}
      />

      <section className="hive-app-section">
        <div className="hive-app-section-header">
          <h2 className="hive-sidebar-title">{t("missions.title")}</h2>
          <Button
            variant="ghost"
            onClick={() => void desktop.refreshMissions()}
            disabled={!desktop.client}
          >
            {t("missions.refresh")}
          </Button>
        </div>
        {desktop.missionsError ? (
          <p className="hive-app-error" role="alert">
            {desktop.missionsError}
          </p>
        ) : null}
        {desktop.missions.length ? (
          <ul className="hive-mission-list">
            {desktop.missions.map((mission) => (
              <li key={mission.id}>
                <button
                  type="button"
                  className="hive-mission-item"
                  aria-current={desktop.activeMissionId === mission.id ? "true" : undefined}
                  onClick={() => {
                    void desktop.selectMission(mission.id);
                    navigate("thread");
                  }}
                >
                  <span className="hive-mission-title">{mission.title || mission.id}</span>
                  <MissionStateBadge mission={mission} />
                </button>
              </li>
            ))}
          </ul>
        ) : (
          <p className="hive-app-muted">
            {desktop.client ? t("missions.emptyConnected") : t("missions.emptyWaiting")}
          </p>
        )}
        <MissionComposer
          onCreate={desktop.createMission}
          pending={desktop.creatingMission}
          disabled={!desktop.client}
        />
      </section>

      {desktop.sidecar ? (
        <section className="hive-app-section">
          <h2 className="hive-sidebar-title">{t("sidecar.sectionTitle")}</h2>
          <dl className="hive-app-meta">
            <div>
              <dt>{t("sidecar.metaBaseUrl")}</dt>
              <dd>{desktop.sidecar.base_url ?? "—"}</dd>
            </div>
            <div>
              <dt>{t("sidecar.metaPort")}</dt>
              <dd>{desktop.sidecar.port ?? "—"}</dd>
            </div>
            <div>
              <dt>{t("sidecar.metaToken")}</dt>
              <dd>
                {desktop.sidecar.token_configured
                  ? t("sidecar.tokenConfigured")
                  : t("sidecar.tokenUnconfigured")}
              </dd>
            </div>
            <div>
              <dt>{t("sidecar.metaDataDir")}</dt>
              <dd title={desktop.sidecar.data_dir ?? ""}>{desktop.sidecar.data_dir ?? "—"}</dd>
            </div>
          </dl>
        </section>
      ) : null}
    </div>
  );
}

function MissionStateBadge({ mission }: { mission: Mission }) {
  const tone =
    mission.state === "done"
      ? "success"
      : mission.state === "failed"
        ? "danger"
        : mission.state === "running"
          ? "busy"
          : mission.state === "paused"
            ? "warning"
            : "neutral";
  return <Badge tone={tone}>{mission.state}</Badge>;
}

function MissionComposer({
  onCreate,
  pending,
  disabled,
}: {
  onCreate: (goal: string, title?: string) => Promise<void> | void;
  pending: boolean;
  disabled: boolean;
}) {
  const { t } = useI18n();
  const [open, setOpen] = React.useState(false);
  const [goal, setGoal] = React.useState("");
  const [title, setTitle] = React.useState("");

  if (!open) {
    return (
      <Button
        variant="secondary"
        className="hive-mission-create"
        onClick={() => setOpen(true)}
        disabled={disabled}
      >
        {t("missions.create")}
      </Button>
    );
  }

  return (
    <form
      className="hive-mission-form"
      onSubmit={(event) => {
        event.preventDefault();
        const value = goal.trim();
        if (!value || pending) {
          return;
        }
        void onCreate(value, title.trim() || undefined);
        setGoal("");
        setTitle("");
        setOpen(false);
      }}
    >
      <input
        value={title}
        onChange={(event) => setTitle(event.target.value)}
        placeholder={t("missions.titlePlaceholder")}
        disabled={pending}
      />
      <textarea
        value={goal}
        onChange={(event) => setGoal(event.target.value)}
        rows={4}
        placeholder={t("missions.goalPlaceholder")}
        disabled={pending}
      />
      <div className="hive-mission-form-actions">
        <Button type="submit" variant="primary" loading={pending} disabled={!goal.trim()}>
          {t("missions.submitCreate")}
        </Button>
        <Button type="button" variant="ghost" onClick={() => setOpen(false)} disabled={pending}>
          {t("missions.cancelCreate")}
        </Button>
      </div>
    </form>
  );
}
