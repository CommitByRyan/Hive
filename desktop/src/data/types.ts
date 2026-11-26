/**
 * Wire types for the Hive HTTP/SSE surface.
 *
 * Field names mirror `docs/desktop/FRONTEND_CONTRACT.md` §3/§4 and the JSON
 * emitted by `crates/hive-server/src/routes.rs`. Optional fields are the ones
 * the server may omit (`null` or absent); no client-only fields are invented.
 */

export type MissionState =
  | "queued"
  | "planning"
  | "running"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export type MissionObservation = MissionState | "waiting_approval";

export type RunState =
  | "created"
  | "planning"
  | "running"
  | "paused"
  | "done"
  | "failed"
  | "cancelled";

export type NodeState =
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

export type ApprovalState =
  | "pending"
  | "approved"
  | "rejected"
  | "expired"
  | "cancelled";

export type TurnState = "started" | "completed" | "failed" | "cancelled";

export interface MetricEntry {
  value: number;
  labels?: Record<string, string>;
  buckets?: Record<string, number>;
}

export interface HealthChecks {
  database: string;
  model_catalog: string;
  approvals: string;
  budget: string;
}

export interface HealthResponse {
  ok: boolean;
  schema_version: number;
  event_schema_version: number;
  mode: string;
  model_catalog_ready: boolean;
  authentication_required: boolean;
  approver_identity: string;
  status: "ready" | "degraded";
  checks: HealthChecks;
  budget: { exceeded_total: Record<string, number> };
  metrics: Record<string, MetricEntry>;
  retained_since_seq: number;
}

export interface HealthLiveResponse {
  status: "live";
  ok: boolean;
}

export interface HealthReadyResponse {
  status: "ready";
  ok: boolean;
  model_catalog: string;
}

export interface ApiConfig {
  mode: string;
  host: string;
  port: number;
  authentication_required: boolean;
  model_catalog_ready: boolean;
  approver_identity: string;
}

export interface Mission {
  id: string;
  state: MissionState;
  observation: MissionObservation;
  title: string;
  goal: string;
  created_at: string;
  updated_at: string;
  last_seq: number | null;
  pending_approvals: number;
}

export interface Run {
  id: string;
  mission_id: string;
  state: RunState;
  created_at: string;
  updated_at: string;
}

export interface Node {
  id: string;
  mission_id: string;
  run_id: string;
  state: NodeState;
  attempt_no: number;
  retry_budget: number;
  lease_owner: string | null;
  created_at: string;
  updated_at: string;
  deps?: string[];
}

export interface EventEnvelope {
  schema_version: number;
  event_id: string;
  seq: number;
  kind: string;
  mission_id: string;
  run_id?: string | null;
  node_id?: string | null;
  session_id?: string | null;
  attempt_no: number | null;
  created_at: string;
  trace_id?: string | null;
  payload: Record<string, unknown>;
}

export interface ApprovalSummary {
  id: string;
  mission_id: string;
  run_id: string | null;
  node_id: string;
  session_id: string | null;
  tool_call_id: string;
  tool_name: string;
  tool_version: number;
  request_hash: string;
  request_hash_prefix: string;
  arguments_preview: string;
  policy_version: string;
  attempt_no: number;
  state: ApprovalState;
  expires_at: string;
  created_at: string;
  decided_at: string | null;
  decided_by: string | null;
  decision_note: string | null;
}

export interface DiffPayload {
  path: string;
  base: string;
  patch: string;
  truncated?: boolean;
  stats: { additions: number; deletions: number };
}

export interface ApprovalDetail extends ApprovalSummary {
  arguments: unknown | null;
  diff: DiffPayload | null;
}

export interface ArtifactMeta {
  id: string;
  mission_id: string;
  node_id: string | null;
  tool_call_id: string | null;
  path: string;
  sha256: string;
  size_bytes: number;
  created_at: string;
}

export interface Stats {
  missions: number;
  runs: number;
  nodes: number;
  events: number;
  pending_approvals: number;
}

export interface StateResponse {
  schema_version: number;
  event_schema_version: number;
  last_seq: number;
  config: ApiConfig;
  missions: Mission[];
  approvals: ApprovalSummary[];
  stats: Stats;
}

export interface MissionsResponse {
  missions: Mission[];
  last_seq: number;
}

export interface CreateMissionRequest {
  title?: string;
  goal: string;
}

export interface CreateMissionResponse {
  mission: Mission;
  last_seq: number;
}

export interface MissionDetailResponse {
  mission: Mission;
  runs: Run[];
  nodes: Node[];
  events: EventEnvelope[];
  artifacts: ArtifactMeta[];
  messages: EventEnvelope[];
  approvals: ApprovalSummary[];
  last_seq: number;
}

export interface PostMessageResponse {
  message: { mission_id: string; content: string; seq: number };
  mission: Mission;
  last_seq: number;
}

export interface TranscriptMessage {
  index: number;
  kind: "text" | "tool_call";
  role: "assistant" | "tool";
  content: string | null;
  arguments: string | null;
  tool_call_id: string | null;
  tool_name: string | null;
  created_at_ms: number;
}

export interface TranscriptTurn {
  turn_id: string;
  session_id: string;
  node_id: string;
  attempt_no: number;
  turn_index: number;
  role: string;
  model: string;
  state: TurnState;
  finish_reason: string | null;
  tool_call_count: number;
  created_at_ms: number;
  messages: TranscriptMessage[];
}

export interface UserTranscriptMessage {
  seq: number;
  mission_id: string;
  created_at: string;
  content: string;
}

export interface TranscriptResponse {
  mission_id: string;
  schema_version: number;
  last_seq: number;
  has_more: boolean;
  next_turn_offset?: number | null;
  turns: TranscriptTurn[];
  user_messages: UserTranscriptMessage[];
}

export interface ModelPricing {
  input?: number;
  output?: number;
  currency?: string;
  [key: string]: unknown;
}

export interface ModelCapability {
  id: string;
  display_name: string | null;
  owned_by: string | null;
  tool_call: boolean;
  reasoning: boolean;
  context_length: number | null;
  max_output_tokens: number | null;
  reasoning_levels: string[];
  supported_parameters: string[];
  pricing: ModelPricing | null;
  kind: string | null;
}

export interface ModelsResponse {
  models: ModelCapability[];
  count: number;
  generated_at_ms: number;
}

export type MergeDecision = "approve" | "reject";

export interface ApprovalDecisionResponse {
  approval: ApprovalSummary;
  node: Node | null;
  last_seq: number;
  merge?: MergeOutcome | null;
}

export type MergeOutcome =
  | { status: "merged"; branch: string; target_ref: string; commit: string }
  | { status: "conflicts"; branch: string; paths: string[] }
  | { status: "failed"; code: string; message: string };

export interface Worktree {
  id: string;
  path: string;
  branch: string;
  base_revision: string;
  status: "dirty" | "clean";
  dirty: boolean;
}

export interface WorktreesResponse {
  worktrees: Worktree[];
}

export interface WorktreeStatus {
  branch: string;
  ahead: number;
  behind: number;
  staged: string[];
  unstaged: string[];
  untracked: string[];
}

export interface WorktreeDiff extends DiffPayload {
  truncated: boolean;
}

export interface MergeRequestResponse {
  approval: ApprovalSummary;
}

export interface ControlMissionResponse {
  mission: Mission;
  last_seq: number;
}

export interface ControlNodeResponse {
  node: Node;
  last_seq: number;
}

export type AgentDeltaKind =
  | "text"
  | "tool_call_start"
  | "tool_call_end"
  | "tool_result"
  | "finish"
  | "error";

export interface AgentDelta {
  mission_id: string;
  node_id: string;
  session_id: string;
  turn_id: string;
  attempt_no: number;
  index: number;
  kind: AgentDeltaKind;
  delta?: string;
  model: string;
  created_at_ms: number;
  tool_call_id?: string;
  tool_name?: string;
  arguments?: string;
  summary?: string;
  finish_reason?: string;
  code?: string;
  message?: string;
}

export interface SseFrame {
  id?: string;
  event: string;
  data: string;
  retry?: number;
}

export interface ApiErrorBody {
  error: {
    code: string;
    message: string;
    details?: unknown;
  };
}
