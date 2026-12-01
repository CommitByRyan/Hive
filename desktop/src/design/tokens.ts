export type MissionStatus =
  | "queued"
  | "planning"
  | "running"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export type RunStatus =
  | "created"
  | "planning"
  | "running"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export type NodeStatus =
  | "pending"
  | "ready"
  | "leased"
  | "running"
  | "waiting_approval"
  | "needs_recovery"
  | "succeeded"
  | "failed"
  | "retry_ready"
  | "failed_final"
  | "cancelled"
  | "skipped";

export type ApprovalStatus =
  | "pending"
  | "approved"
  | "rejected"
  | "expired"
  | "cancelled";

export const missionStatuses = [
  "queued",
  "planning",
  "running",
  "paused",
  "done",
  "failed",
  "cancelled",
] as const satisfies readonly MissionStatus[];

export const runStatuses = [
  "created",
  "planning",
  "running",
  "paused",
  "done",
  "failed",
  "cancelled",
] as const satisfies readonly RunStatus[];

export const nodeStatuses = [
  "pending",
  "ready",
  "leased",
  "running",
  "waiting_approval",
  "needs_recovery",
  "succeeded",
  "failed",
  "retry_ready",
  "failed_final",
  "cancelled",
  "skipped",
] as const satisfies readonly NodeStatus[];

export const approvalStatuses = [
  "pending",
  "approved",
  "rejected",
  "expired",
  "cancelled",
] as const satisfies readonly ApprovalStatus[];

const missionStatusColor = {
  queued: "var(--hive-color-neutral)",
  planning: "var(--hive-color-indigo)",
  running: "var(--hive-color-info)",
  paused: "var(--hive-color-amber)",
  done: "var(--hive-color-success)",
  failed: "var(--hive-color-danger)",
  cancelled: "var(--hive-color-neutral-muted)",
} satisfies Record<MissionStatus, string>;

const runStatusColor = {
  created: "var(--hive-color-neutral)",
  planning: "var(--hive-color-indigo)",
  running: "var(--hive-color-info)",
  paused: "var(--hive-color-amber)",
  done: "var(--hive-color-success)",
  failed: "var(--hive-color-danger)",
  cancelled: "var(--hive-color-neutral-muted)",
} satisfies Record<RunStatus, string>;

const nodeStatusColor = {
  pending: "var(--hive-color-neutral)",
  ready: "var(--hive-color-info-soft)",
  leased: "var(--hive-color-purple)",
  running: "var(--hive-color-info)",
  waiting_approval: "var(--hive-color-approval)",
  needs_recovery: "var(--hive-color-rose)",
  succeeded: "var(--hive-color-success)",
  failed: "var(--hive-color-danger)",
  retry_ready: "var(--hive-color-indigo-soft)",
  failed_final: "var(--hive-color-danger-strong)",
  cancelled: "var(--hive-color-neutral-muted)",
  skipped: "var(--hive-color-neutral-muted)",
} satisfies Record<NodeStatus, string>;

const approvalStatusColor = {
  pending: "var(--hive-color-approval)",
  approved: "var(--hive-color-success)",
  rejected: "var(--hive-color-danger)",
  expired: "var(--hive-color-neutral)",
  cancelled: "var(--hive-color-neutral-muted)",
} satisfies Record<ApprovalStatus, string>;

export const statusColor = {
  mission: missionStatusColor,
  run: runStatusColor,
  node: nodeStatusColor,
  approval: approvalStatusColor,
} as const;

export type DesignMode = "thread" | "plan" | "review" | "settings";

export const modeAccent = {
  thread: "var(--hive-color-thread)",
  plan: "var(--hive-color-plan)",
  review: "var(--hive-color-review)",
  settings: "var(--hive-color-settings)",
} as const satisfies Record<DesignMode, string>;

export const semanticColor = {
  approval: "var(--hive-color-approval)",
  danger: "var(--hive-color-danger)",
  success: "var(--hive-color-success)",
  busy: "var(--hive-color-busy)",
} as const;
