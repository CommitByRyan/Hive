import React from "react";
import { describeError } from "../../data";
import type { ApprovalSummary, EventEnvelope, Mission, Node, Run } from "../../data";
import {
  Badge,
  Button,
  EmptyState,
  List,
  Panel,
  StatusDot,
  Toolbar,
  WorkspaceLayout,
  statusColor,
} from "../../design";
import { planLayout } from "./layout";
import { planStyles } from "./styles";
import "./plan.css";
import type {
  PlanControlAction,
  PlanErrorView,
  PlanControl,
  PlanEventSummary,
  PlanNodeMeta,
  PlanStepMeta,
} from "./types";
import type { PlanViewStatus } from "./types";

const RECENT_EVENT_LIMIT = 8;
const INSPECTOR_EVENT_LIMIT = 12;

function redactPreview(value: string): string {
  return value
    .replace(
      /((?:token|api[_-]?key|secret|password|authorization|cookie)\s*[:=]\s*)(["']?)[^"',}\s]+/gi,
      "$1$2[redacted]",
    )
    .replace(/Bearer\s+[A-Za-z0-9._~+/=-]+/gi, "Bearer [redacted]");
}

function metaFromSteps(steps: PlanStepMeta[]): Record<string, PlanNodeMeta> {
  const metadata: Record<string, PlanNodeMeta> = {};
  for (const step of steps) {
    metadata[step.node_id] = {
      title: step.title ?? null,
      role: step.agent ?? null,
      model: step.model ?? null,
      effort: step.effort ?? null,
      objective: step.objective ?? null,
    };
  }
  return metadata;
}

function eventText(event: EventEnvelope): string {
  const payload = event.payload;
  const candidates = ["title", "objective", "reason", "message", "state", "delta"];
  for (const key of candidates) {
    const value = payload[key];
    if (typeof value === "string" && value.trim()) {
      const text = value.length > 160 ? `${value.slice(0, 157)}…` : value;
      return redactPreview(text);
    }
  }
  return event.node_id ? `node ${event.node_id}` : "mission event";
}

function summarizeEvents(
  events: EventEnvelope[] | undefined,
  nodeId?: string,
  limit = RECENT_EVENT_LIMIT,
): PlanEventSummary[] {
  const source = nodeId ? events?.filter((event) => event.node_id === nodeId) : events;
  return (source ?? [])
    .slice()
    .sort((left, right) => right.seq - left.seq)
    .slice(0, limit)
    .map((event) => ({
      seq: event.seq,
      kind: event.kind,
      created_at: event.created_at,
      text: eventText(event),
    }));
}

function formatTime(value: string): string {
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) {
    return value;
  }
  return date.toLocaleString();
}

function ActionError({ error }: { error: { code: string; message: string; status: number | null } | null }) {
  if (!error) {
    return null;
  }
  return (
    <output
      className="hive-plan-action-error"
      role="alert"
      aria-live="assertive"
    >
      <span>控制操作失败</span>
      <span>
        {error.status ? `HTTP ${error.status} ` : ""}
        {error.code}: {error.message}
      </span>
    </output>
  );
}

function MissionControls({
  mission,
  onControl,
  pendingAction,
  runAction,
}: {
  mission: Mission;
  onControl?: PlanControl;
  pendingAction?: string | null;
  runAction: (
    action: PlanControlAction,
    task: (() => void | Promise<unknown>) | undefined,
  ) => void;
}) {
  const running = mission.state === "running";
  const paused = mission.state === "paused";
  const active = mission.state === "queued" || mission.state === "planning" || running || paused;
  return (
    <Toolbar label="Mission 控制操作">
      <Button
        variant="primary"
        onClick={() =>
          runAction(
            "pauseMission",
            onControl ? () => onControl.pauseMission(mission.id) : undefined,
          )
        }
        disabled={!running || !onControl}
        loading={pendingAction === "pauseMission"}
      >
        暂停
      </Button>
      <Button
        variant="primary"
        onClick={() =>
          runAction(
            "resumeMission",
            onControl ? () => onControl.resumeMission(mission.id) : undefined,
          )
        }
        disabled={!paused || !onControl}
        loading={pendingAction === "resumeMission"}
      >
        恢复
      </Button>
      <Button
        variant="danger"
        onClick={() =>
          runAction(
            "cancelMission",
            onControl ? () => onControl.cancelMission(mission.id) : undefined,
          )
        }
        disabled={!active || !onControl}
        loading={pendingAction === "cancelMission"}
      >
        取消
      </Button>
    </Toolbar>
  );
}

function PlanNodeCard({
  layoutNode,
  selected,
  onSelect,
}: {
  layoutNode: ReturnType<typeof planLayout>["nodes"][number];
  selected: boolean;
  onSelect: () => void;
}) {
  const { node, meta } = layoutNode;
  const label = meta.title ?? node.id;
  return (
    <button
      type="button"
      className="hive-plan-node"
      style={{
        left: layoutNode.x,
        top: layoutNode.y,
        borderColor: statusColor.node[node.state],
      }}
      onClick={onSelect}
      aria-pressed={selected}
      aria-label={`${label}，状态 ${node.state}，第 ${node.attempt_no} 次尝试`}
    >
      <span className="hive-plan-node-title">{label}</span>
      <span className="hive-plan-node-state">
        <StatusDot color={statusColor.node[node.state]} label={node.state} />
        <span>#{node.attempt_no}</span>
      </span>
      <span className="hive-plan-node-meta">
        {[meta.role, meta.model, meta.effort].filter(Boolean).join(" · ") || "语义字段未提供"}
      </span>
      {meta.objective ? (
        <span className="hive-plan-node-objective">{meta.objective}</span>
      ) : null}
    </button>
  );
}

function Inspector({
  node,
  meta,
  events,
  approvals,
  onControl,
  pendingAction,
  runAction,
}: {
  node: Node | null;
  meta: PlanNodeMeta | null;
  events?: EventEnvelope[];
  approvals?: ApprovalSummary[];
  onControl?: PlanControl;
  pendingAction?: string | null;
  runAction: (
    action: PlanControlAction,
    task: (() => void | Promise<unknown>) | undefined,
  ) => void;
}) {
  if (!node) {
    return (
      <Panel title="节点详情" description="选择画布中的节点查看状态、依赖与最近事件。">
        <EmptyState title="未选择节点" description="可用 Tab 聚焦节点，按 Enter 选择。" />
      </Panel>
    );
  }

  const nodeApprovals = (approvals ?? []).filter((approval) => approval.node_id === node.id);
  const summaries = summarizeEvents(events, node.id, INSPECTOR_EVENT_LIMIT);
  return (
    <Panel
      title={`节点：${meta?.title ?? node.id}`}
      description={meta?.objective ?? undefined}
      actions={<StatusDot color={statusColor.node[node.state]} label={node.state} />}
    >
      <dl className="hive-plan-definition">
        <div>
          <dt>Node ID</dt>
          <dd>{node.id}</dd>
        </div>
        <div>
          <dt>Run ID</dt>
          <dd>{node.run_id}</dd>
        </div>
        <div>
          <dt>当前 attempt</dt>
          <dd>
            {node.attempt_no} / {1 + node.retry_budget}
          </dd>
        </div>
        {meta?.role ? (
          <div>
            <dt>Role</dt>
            <dd>{meta.role}</dd>
          </div>
        ) : null}
        {meta?.model ? (
          <div>
            <dt>Model</dt>
            <dd>{meta.model}</dd>
          </div>
        ) : null}
        {meta?.effort ? (
          <div>
            <dt>Effort</dt>
            <dd>{meta.effort}</dd>
          </div>
        ) : null}
        <div>
          <dt>依赖</dt>
          <dd>{node.deps?.length ? node.deps.join(", ") : "无"}</dd>
        </div>
      </dl>

      <Toolbar label="Node 人工裁决">
        <Button
          variant="primary"
          onClick={() =>
            runAction("retryNode", onControl ? () => onControl.retryNode(node.id) : undefined)
          }
          disabled={node.state !== "needs_recovery" || !onControl}
          loading={pendingAction === "retryNode"}
        >
          重试
        </Button>
        <Button
          variant="danger"
          onClick={() =>
            runAction("abortNode", onControl ? () => onControl.abortNode(node.id) : undefined)
          }
          disabled={node.state !== "needs_recovery" || !onControl}
          loading={pendingAction === "abortNode"}
        >
          终止
        </Button>
      </Toolbar>

      {nodeApprovals.length ? (
        <div className="hive-plan-approvals">
          {nodeApprovals.map((approval) => (
            <div key={approval.id} className="hive-plan-approval">
              <div>
                <strong>{approval.tool_name}</strong>
                <span>{formatTime(approval.expires_at)} 过期</span>
              </div>
              <span className="hive-plan-approval-preview">
                {approval.arguments_preview
                  ? redactPreview(approval.arguments_preview)
                  : "审批参数预览未提供"}
              </span>
              <Toolbar label={`审批操作 ${approval.id}`}>
                <Button
                  variant="primary"
                  onClick={() =>
                    runAction(
                      "approveApproval",
                      onControl ? () => onControl.approveApproval(approval.id) : undefined,
                    )
                  }
                  disabled={
                    approval.state !== "pending" ||
                    !onControl ||
                    Date.parse(approval.expires_at) <= Date.now()
                  }
                  loading={pendingAction === "approveApproval"}
                >
                  批准
                </Button>
                <Button
                  variant="danger"
                  onClick={() =>
                    runAction(
                      "rejectApproval",
                      onControl ? () => onControl.rejectApproval(approval.id) : undefined,
                    )
                  }
                  disabled={
                    approval.state !== "pending" ||
                    !onControl ||
                    Date.parse(approval.expires_at) <= Date.now()
                  }
                  loading={pendingAction === "rejectApproval"}
                >
                  拒绝
                </Button>
              </Toolbar>
            </div>
          ))}
        </div>
      ) : null}

      <div>
        <h4 className="hive-plan-section-title">最近事件</h4>
        {summaries.length ? (
          <List
            items={summaries.map((event) => ({
              id: `event-${event.seq}`,
              label: `${event.kind} · ${event.text}`,
              trailing: <span>{formatTime(event.created_at)}</span>,
            }))}
          />
        ) : (
          <p className="hive-plan-muted">暂无节点事件。</p>
        )}
      </div>
    </Panel>
  );
}

export function PlanView({
  mission,
  runs,
  nodes,
  steps = [],
  events = [],
  approvals = [],
  status = "ready",
  error = null,
  pendingAction = null,
  onControl,
  onSelectNode,
}: {
  mission: Mission | null;
  runs: Run[];
  nodes: Node[];
  steps?: PlanStepMeta[];
  events?: EventEnvelope[];
  approvals?: ApprovalSummary[];
  status?: PlanViewStatus;
  error?: PlanErrorView | null;
  pendingAction?: PlanControlAction | null;
  onControl?: PlanControl;
  onSelectNode?: (nodeId: string | null) => void;
}) {
  const classes = planStyles();
  const [selectedNodeId, setSelectedNodeId] = React.useState<string | null>(null);
  const [localError, setLocalError] = React.useState<PlanErrorView | null>(null);
  const [localPendingAction, setLocalPendingAction] =
    React.useState<PlanControlAction | null>(null);
  const metadata = React.useMemo(() => metaFromSteps(steps), [steps]);
  const layout = React.useMemo(() => planLayout(nodes, metadata), [nodes, metadata]);
  const selectedNode = nodes.find((node) => node.id === selectedNodeId) ?? null;
  const selectedMeta = selectedNode ? metadata[selectedNode.id] ?? null : null;
  const recentEvents = summarizeEvents(events);
  const effectivePendingAction = pendingAction ?? localPendingAction;
  const runAction = React.useCallback(
    (
      action: PlanControlAction,
      task: (() => void | Promise<unknown>) | undefined,
    ) => {
      if (!task) {
        return;
      }
      setLocalError(null);
      setLocalPendingAction(action);
      void Promise.resolve()
        .then(task)
        .catch((actionError: unknown) => {
          const described = describeError(actionError);
          setLocalError({
            code: described.code,
            message: described.message,
            status: described.status,
          });
        })
        .finally(() => {
          setLocalPendingAction(null);
        });
    },
    [],
  );

  const selectNode = React.useCallback(
    (nodeId: string | null) => {
      setSelectedNodeId(nodeId);
      onSelectNode?.(nodeId);
    },
    [onSelectNode],
  );

  React.useEffect(() => {
    if (selectedNodeId && !nodes.some((node) => node.id === selectedNodeId)) {
      setSelectedNodeId(null);
      onSelectNode?.(null);
    }
  }, [nodes, selectedNodeId, onSelectNode]);

  return (
    <div className={classes.root}>
      <WorkspaceLayout
        mode="plan"
        title={mission?.title ?? "DAG / Plan"}
        description={mission?.goal ?? "Mission 计划视图"}
        toolbar={
          mission ? (
            <div className="hive-plan-toolbar-wrap">
              <StatusDot
                color={statusColor.mission[mission.state]}
                label={mission.observation}
                large
              />
              <MissionControls
                mission={mission}
                onControl={onControl}
                pendingAction={effectivePendingAction}
                runAction={runAction}
              />
            </div>
          ) : null
        }
      >
        <ActionError error={localError ?? error} />
        {status === "loading" ? (
          <EmptyState title="正在加载 Plan" description="正在获取 Mission、节点与事件快照。" />
        ) : null}
        {status === "error" && !mission ? (
          <EmptyState title="Plan 加载失败" description="请稍后重试；错误信息会在下方保留。" />
        ) : null}
        {status !== "loading" && !mission ? (
          <EmptyState title="暂无 Mission" description="创建或选择 Mission 后将在这里展示 DAG。" />
        ) : null}

        {mission ? (
          <div className="hive-plan-content">
            <Panel
              title="执行 DAG"
              description={`${nodes.length} 个节点 / ${layout.edges.length} 条边 / ${runs.length} 个 Run`}
              actions={
                <div className="hive-plan-layout-info">
                  <Badge tone={layout.issues.length ? "warning" : "info"}>
                    分层布局
                  </Badge>
                  <span>滚动查看</span>
                </div>
              }
            >
              {nodes.length ? (
                <>
                  {layout.issues.length ? (
                    <ul className="hive-plan-issues" role="status">
                      {layout.issues.map((issue) => (
                        <li key={issue}>{issue}</li>
                      ))}
                    </ul>
                  ) : null}
                  <div
                    className="hive-plan-canvas"
                    role="group"
                    aria-label="DAG 画布"
                    tabIndex={0}
                  >
                    <svg
                      className="hive-plan-edges"
                      viewBox={`0 0 ${layout.width} ${layout.height}`}
                      style={{ width: layout.width, height: layout.height }}
                      aria-hidden="true"
                    >
                      {layout.edges.map((edge) => (
                        <path
                          key={edge.id}
                          d={edge.path}
                          className="hive-plan-edge"
                          markerEnd="url(#hive-plan-arrow)"
                        />
                      ))}
                      <defs>
                        <marker
                          id="hive-plan-arrow"
                          markerWidth="8"
                          markerHeight="8"
                          refX="7"
                          refY="4"
                          orient="auto"
                        >
                          <path d="M 0 0 L 8 4 L 0 8 Z" className="hive-plan-edge-arrow" />
                        </marker>
                      </defs>
                    </svg>
                    {layout.nodes.map((layoutNode) => (
                      <PlanNodeCard
                        key={layoutNode.node.id}
                        layoutNode={layoutNode}
                        selected={selectedNodeId === layoutNode.node.id}
                        onSelect={() => selectNode(layoutNode.node.id)}
                      />
                    ))}
                  </div>
                </>
              ) : (
                <EmptyState
                  title="Plan 尚未生成"
                  description="Mission 已存在，但当前快照没有节点。等待 planner 事件或刷新快照。"
                />
              )}
            </Panel>

            <Inspector
              node={selectedNode}
              meta={selectedMeta}
              events={events}
              approvals={approvals}
              onControl={onControl}
              pendingAction={effectivePendingAction}
              runAction={runAction}
            />
          </div>
        ) : null}

        {mission ? (
          <Panel title="最近事件" description="按 seq 倒序展示最近事件摘要。">
            {recentEvents.length ? (
              <List
                items={recentEvents.map((event) => ({
                  id: `recent-${event.seq}`,
                  label: `${event.kind} · ${event.text}`,
                  trailing: <span>{formatTime(event.created_at)}</span>,
                }))}
              />
            ) : (
              <EmptyState title="暂无事件" description="事件流建立后将实时补充摘要。" />
            )}
          </Panel>
        ) : null}
      </WorkspaceLayout>
    </div>
  );
}
