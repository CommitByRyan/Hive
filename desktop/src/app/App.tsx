import React from "react";
import type { Mission } from "../data";
import { AppShell, Badge, Button, Panel, Sidebar, StatusDot } from "../design";
import { PlanPage, ReviewPage, SettingsPage, ThreadPage } from "./pages";
import { navigate, routeHref, useRoute, type Route } from "./router";
import type { DesktopController } from "./useDesktop";
import { useDesktop } from "./useDesktop";

const ROUTES: Route[] = ["thread", "plan", "review", "settings"];

const ROUTE_LABELS: Record<Route, string> = {
  thread: "Thread",
  plan: "Plan",
  review: "Review",
  settings: "Settings",
};

export function App() {
  const desktop = useDesktop();
  const route = useRoute();

  return (
    <AppShell
      header={<AppHeader desktop={desktop} />}
      sidebar={<AppSidebar desktop={desktop} route={route} />}
    >
      {desktop.bootError ? (
        <Panel title="Hive sidecar 未就绪" description="错误可操作，不会白屏。">
          <p className="hive-app-error" role="alert">
            {desktop.bootError}
          </p>
          <p className="hive-app-muted">
            请确认 `HIVE_SERVER_EXE` 指向已构建的 `hive-server.exe`，或把它放在桌面程序同目录后重试。
          </p>
          <Button variant="primary" onClick={() => void desktop.boot()} loading={desktop.bootState === "starting"}>
            重试启动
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

function AppHeader({ desktop }: { desktop: DesktopController }) {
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
      ? "sidecar 错误"
      : desktop.client
        ? `已连接 ${desktop.sidecar?.base_url ?? ""}`
        : desktop.bootState === "starting"
          ? "正在启动 sidecar…"
          : "未连接";

  return (
    <div className="hive-app-header">
      <div className="hive-app-brand">
        <strong>Hive Desktop</strong>
        <span className="hive-app-subtitle">Mission 操作台</span>
      </div>
      <div className="hive-app-header-status">
        <StatusDot color={color} label={label} />
        {desktop.sidecar?.token_configured ? <Badge tone="success">token</Badge> : null}
        <Button variant="secondary" onClick={() => void desktop.boot()} loading={desktop.bootState === "starting"}>
          {desktop.client ? "重连" : "启动"}
        </Button>
      </div>
    </div>
  );
}

function AppSidebar({ desktop, route }: { desktop: DesktopController; route: Route }) {
  return (
    <div className="hive-app-nav">
      <Sidebar
        title="模式"
        items={ROUTES.map((item) => ({
          id: item,
          href: routeHref(item),
          label: ROUTE_LABELS[item],
          current: route === item,
        }))}
      />

      <section className="hive-app-section">
        <div className="hive-app-section-header">
          <h2 className="hive-sidebar-title">Missions</h2>
          <Button
            variant="ghost"
            onClick={() => void desktop.refreshMissions()}
            disabled={!desktop.client}
          >
            刷新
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
          <p className="hive-app-muted">{desktop.client ? "暂无 Mission" : "等待 sidecar 连接"}</p>
        )}
        <MissionComposer
          onCreate={desktop.createMission}
          pending={desktop.creatingMission}
          disabled={!desktop.client}
        />
      </section>

      {desktop.sidecar ? (
        <section className="hive-app-section">
          <h2 className="hive-sidebar-title">Sidecar</h2>
          <dl className="hive-app-meta">
            <div>
              <dt>base_url</dt>
              <dd>{desktop.sidecar.base_url ?? "—"}</dd>
            </div>
            <div>
              <dt>port</dt>
              <dd>{desktop.sidecar.port ?? "—"}</dd>
            </div>
            <div>
              <dt>token</dt>
              <dd>{desktop.sidecar.token_configured ? "已配置" : "未配置"}</dd>
            </div>
            <div>
              <dt>data</dt>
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
        新建 Mission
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
        placeholder="标题（可选）"
        disabled={pending}
      />
      <textarea
        value={goal}
        onChange={(event) => setGoal(event.target.value)}
        rows={4}
        placeholder="Goal（必填，≤16 KiB）"
        disabled={pending}
      />
      <div className="hive-mission-form-actions">
        <Button type="submit" variant="primary" loading={pending} disabled={!goal.trim()}>
          创建
        </Button>
        <Button type="button" variant="ghost" onClick={() => setOpen(false)} disabled={pending}>
          取消
        </Button>
      </div>
    </form>
  );
}
