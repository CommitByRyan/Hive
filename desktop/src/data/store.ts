import { ApiError } from "./errors";
import type {
  AgentDelta,
  ApiConfig,
  ApprovalDetail,
  ApprovalSummary,
  EventEnvelope,
  Mission,
  MissionDetailResponse,
  MissionState,
  Node,
  NodeState,
  Run,
  StateResponse,
  TranscriptResponse,
  Worktree,
  WorktreeDiff,
  WorktreeStatus,
} from "./types";

export type DataStatus = "idle" | "loading" | "ready" | "error";
export type ConnectionStatus = "idle" | "connecting" | "open" | "reconnecting";

export interface StoreError {
  code: string;
  message: string;
  status: number | null;
}

export interface DataSnapshot {
  status: DataStatus;
  connection: ConnectionStatus;
  error: StoreError | null;
  config: ApiConfig | null;
  missions: Mission[];
  activeMissionId: string | null;
  mission: Mission | null;
  runs: Run[];
  nodes: Node[];
  transcript: TranscriptResponse | null;
  events: EventEnvelope[];
  approvals: Record<string, ApprovalSummary>;
  approvalDetails: Record<string, ApprovalDetail>;
  worktrees: Worktree[];
  worktreeStatus: Record<string, WorktreeStatus>;
  worktreeDiffs: Record<string, WorktreeDiff>;
  lastSeq: number;
  deltaFrames: Record<string, AgentDelta[]>;
  deltaText: Record<string, string>;
}

const MAX_EVENTS = 5_000;
const MAX_DELTA_KEYS = 4_000;
const MAX_DELTA_FRAMES_PER_TURN = 2_000;

export function describeError(error: unknown): StoreError {
  if (error instanceof ApiError) {
    return { code: error.code, message: error.message, status: error.status };
  }
  if (error instanceof Error) {
    return { code: "error", message: error.message, status: null };
  }
  return { code: "error", message: "unknown error", status: null };
}

function emptySnapshot(): DataSnapshot {
  return {
    status: "idle",
    connection: "idle",
    error: null,
    config: null,
    missions: [],
    activeMissionId: null,
    mission: null,
    runs: [],
    nodes: [],
    transcript: null,
    events: [],
    approvals: {},
    approvalDetails: {},
    worktrees: [],
    worktreeStatus: {},
    worktreeDiffs: {},
    lastSeq: 0,
    deltaFrames: {},
    deltaText: {},
  };
}

const MISSION_EVENT_STATES: Record<string, MissionState> = {
  "mission.created": "queued",
  "mission.started": "running",
  "mission.paused": "paused",
  "mission.resumed": "running",
  "mission.done": "done",
  "mission.failed": "failed",
  "mission.cancelled": "cancelled",
};

const NODE_EVENT_STATES: Record<string, NodeState> = {
  "node.ready": "ready",
  "node.started": "running",
  "node.approval_requested": "waiting_approval",
  "node.succeeded": "succeeded",
  "node.failed": "failed",
  "node.budget_exceeded": "failed",
  "node.needs_recovery": "needs_recovery",
  "node.cancelled": "cancelled",
  "node.skipped": "skipped",
};

export class InMemoryStore {
  #snapshot: DataSnapshot = emptySnapshot();
  #listeners = new Set<() => void>();
  #seenEventIds = new Set<string>();
  #deltaKeys = new Set<string>();
  #deltaKeyOrder: string[] = [];

  subscribe = (listener: () => void): (() => void) => {
    this.#listeners.add(listener);
    return () => {
      this.#listeners.delete(listener);
    };
  };

  getSnapshot = (): DataSnapshot => this.#snapshot;

  #commit(patch: Partial<DataSnapshot>): void {
    this.#snapshot = { ...this.#snapshot, ...patch };
    for (const listener of this.#listeners) {
      listener();
    }
  }

  setStatus(status: DataStatus): void {
    this.#commit({ status });
  }

  setConnection(connection: ConnectionStatus): void {
    this.#commit({ connection });
  }

  setError(error: unknown): void {
    this.#commit({ error: describeError(error), status: "error" });
  }

  clearError(): void {
    if (this.#snapshot.error) {
      this.#commit({ error: null });
    }
  }

  setActiveMission(missionId: string | null): void {
    const current = this.#snapshot;
    if (current.activeMissionId === missionId) {
      return;
    }
    this.#commit({
      activeMissionId: missionId,
      mission: missionId && current.mission?.id === missionId ? current.mission : null,
      runs: [],
      nodes: [],
      transcript: null,
      events:
        missionId === null
          ? []
          : current.events.filter((event) => event.mission_id === missionId),
      deltaFrames: {},
      deltaText: {},
    });
  }

  setMissions(missions: Mission[]): void {
    this.#commit({ missions });
  }

  upsertMission(mission: Mission): void {
    const missions = this.#snapshot.missions.slice();
    const index = missions.findIndex((item) => item.id === mission.id);
    if (index >= 0) {
      missions[index] = mission;
    } else {
      missions.unshift(mission);
    }
    this.#commit({
      missions,
      mission: this.#snapshot.mission?.id === mission.id ? mission : this.#snapshot.mission,
    });
  }

  applyState(state: StateResponse): void {
    const approvals = { ...this.#snapshot.approvals };
    for (const approval of state.approvals) {
      approvals[approval.id] = approval;
    }
    const active = this.#snapshot.activeMissionId
      ? state.missions.find((mission) => mission.id === this.#snapshot.activeMissionId)
      : undefined;
    this.#commit({
      config: state.config,
      missions: state.missions,
      mission: active ?? this.#snapshot.mission,
      approvals,
      lastSeq: Math.max(this.#snapshot.lastSeq, state.last_seq),
      status: this.#snapshot.status === "idle" ? "ready" : this.#snapshot.status,
    });
  }

  applyMissionDetail(detail: MissionDetailResponse): void {
    const approvals = { ...this.#snapshot.approvals };
    for (const approval of detail.approvals) {
      approvals[approval.id] = approval;
    }
    const merged = this.#mergeEvents(this.#snapshot.events, detail.events);
    const missions = this.#snapshot.missions.slice();
    const index = missions.findIndex((item) => item.id === detail.mission.id);
    if (index >= 0) {
      missions[index] = detail.mission;
    } else {
      missions.unshift(detail.mission);
    }
    this.#commit({
      mission: detail.mission,
      missions,
      runs: detail.runs,
      nodes: detail.nodes,
      approvals,
      events: merged,
      lastSeq: Math.max(this.#snapshot.lastSeq, detail.last_seq),
      error: null,
    });
  }

  setTranscript(transcript: TranscriptResponse): void {
    this.#commit({
      transcript,
      lastSeq: Math.max(this.#snapshot.lastSeq, transcript.last_seq),
      deltaFrames: {},
      deltaText: {},
    });
  }

  appendTranscriptPage(page: TranscriptResponse): void {
    const current = this.#snapshot.transcript;
    if (!current || current.mission_id !== page.mission_id) {
      this.setTranscript(page);
      return;
    }
    const seenTurns = new Set(current.turns.map((turn) => turn.turn_id));
    const turns = current.turns.concat(
      page.turns.filter((turn) => !seenTurns.has(turn.turn_id)),
    );
    const seenMessages = new Set(current.user_messages.map((message) => message.seq));
    const userMessages = current.user_messages.concat(
      page.user_messages.filter((message) => !seenMessages.has(message.seq)),
    );
    this.#commit({
      transcript: {
        ...page,
        turns,
        user_messages: userMessages,
      },
      lastSeq: Math.max(this.#snapshot.lastSeq, page.last_seq),
    });
  }

  setApprovals(approvals: ApprovalSummary[]): void {
    const next: Record<string, ApprovalSummary> = {};
    for (const approval of approvals) {
      next[approval.id] = approval;
    }
    this.#commit({ approvals: next });
  }

  upsertApproval(approval: ApprovalSummary): void {
    this.#commit({
      approvals: { ...this.#snapshot.approvals, [approval.id]: approval },
    });
  }

  setApprovalDetail(detail: ApprovalDetail): void {
    this.#commit({
      approvals: { ...this.#snapshot.approvals, [detail.id]: detail },
      approvalDetails: { ...this.#snapshot.approvalDetails, [detail.id]: detail },
    });
  }

  setWorktrees(worktrees: Worktree[]): void {
    this.#commit({ worktrees });
  }

  setWorktreeStatus(worktreeId: string, status: WorktreeStatus): void {
    this.#commit({
      worktreeStatus: { ...this.#snapshot.worktreeStatus, [worktreeId]: status },
    });
  }

  setWorktreeDiff(worktreeId: string, diff: WorktreeDiff): void {
    this.#commit({
      worktreeDiffs: { ...this.#snapshot.worktreeDiffs, [worktreeId]: diff },
    });
  }

  /**
   * Applies one persisted event exactly once. `seq` is the cursor; `event_id`
   * guards resync/backlog replays that arrive with the same seq.
   */
  applyEvent(envelope: EventEnvelope): boolean {
    const seq = envelope.seq;
    if (!Number.isSafeInteger(seq) || seq < 1) {
      return false;
    }
    if (this.#seenEventIds.has(envelope.event_id) || seq <= this.#snapshot.lastSeq) {
      return false;
    }
    this.#seenEventIds.add(envelope.event_id);
    const events = this.#snapshot.events
      .concat(envelope)
      .sort((left, right) => left.seq - right.seq)
      .slice(-MAX_EVENTS);

    const missionState = MISSION_EVENT_STATES[envelope.kind];
    const mission =
      missionState && this.#snapshot.mission?.id === envelope.mission_id
        ? { ...this.#snapshot.mission, state: missionState, last_seq: seq }
        : this.#snapshot.mission?.id === envelope.mission_id
          ? { ...this.#snapshot.mission, last_seq: seq }
          : this.#snapshot.mission;

    let nodes = this.#snapshot.nodes;
    const nodeState = NODE_EVENT_STATES[envelope.kind];
    if (nodeState && envelope.node_id) {
      let changed = false;
      nodes = nodes.map((node) => {
        if (node.id !== envelope.node_id) {
          return node;
        }
        changed = true;
        return { ...node, state: nodeState };
      });
      if (!changed) {
        nodes = this.#snapshot.nodes;
      }
    }

    this.#commit({
      events,
      lastSeq: seq,
      mission,
      nodes,
      missions: mission
        ? this.#snapshot.missions.map((item) =>
            item.id === mission.id ? mission : item,
          )
        : this.#snapshot.missions,
    });
    return true;
  }

  /** Applies one ephemeral delta, dropping exact duplicate frames. */
  applyDelta(delta: AgentDelta): boolean {
    const active = this.#snapshot.activeMissionId;
    if (active && delta.mission_id !== active) {
      return false;
    }
    const key = [
      delta.turn_id,
      delta.index,
      delta.kind,
      delta.created_at_ms,
      delta.tool_call_id ?? "",
      delta.delta ?? "",
      delta.finish_reason ?? "",
      delta.code ?? "",
    ].join("|");
    if (this.#deltaKeys.has(key)) {
      return false;
    }
    this.#deltaKeys.add(key);
    this.#deltaKeyOrder.push(key);
    while (this.#deltaKeyOrder.length > MAX_DELTA_KEYS) {
      const oldest = this.#deltaKeyOrder.shift();
      if (oldest !== undefined) {
        this.#deltaKeys.delete(oldest);
      }
    }

    const frames = (this.#snapshot.deltaFrames[delta.turn_id] ?? [])
      .concat(delta)
      .slice(-MAX_DELTA_FRAMES_PER_TURN);
    const text =
      delta.kind === "text" && delta.delta
        ? (this.#snapshot.deltaText[delta.turn_id] ?? "") + delta.delta
        : this.#snapshot.deltaText[delta.turn_id] ?? "";
    this.#commit({
      deltaFrames: { ...this.#snapshot.deltaFrames, [delta.turn_id]: frames },
      deltaText: { ...this.#snapshot.deltaText, [delta.turn_id]: text },
    });
    return true;
  }

  reset(): void {
    this.#seenEventIds.clear();
    this.#deltaKeys.clear();
    this.#deltaKeyOrder = [];
    this.#snapshot = emptySnapshot();
    for (const listener of this.#listeners) {
      listener();
    }
  }

  #mergeEvents(current: EventEnvelope[], incoming: EventEnvelope[]): EventEnvelope[] {
    const bySeq = new Map<number, EventEnvelope>();
    for (const event of current) {
      bySeq.set(event.seq, event);
    }
    for (const event of incoming) {
      if (!bySeq.has(event.seq) && !this.#seenEventIds.has(event.event_id)) {
        bySeq.set(event.seq, event);
      }
    }
    return Array.from(bySeq.values())
      .sort((left, right) => left.seq - right.seq)
      .slice(-MAX_EVENTS);
  }
}
