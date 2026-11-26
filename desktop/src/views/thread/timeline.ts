import type {
  AgentDelta,
  ApprovalSummary,
  Mission,
  TranscriptResponse,
  TranscriptTurn,
  UserTranscriptMessage,
} from "../../data/types";
import type { ConnectionStatus, DataStatus, StoreError } from "../../data/store";

export type TimelineItem =
  | { kind: "user"; key: string; message: UserTranscriptMessage }
  | { kind: "turn"; key: string; turn: TranscriptTurn; ephemeralText: string | null };

export interface ToolDisplay {
  id: string;
  name: string;
  status: "running" | "completed" | "result" | "recorded";
  summary: string;
  truncated: boolean;
}

const TOOL_PREVIEW_LIMIT = 160;
const TOOL_TRUNCATION_LIMIT = 512;
const SENSITIVE_KEY_PATTERN =
  /\b(api[_-]?key|token|authorization|cookie|secret|password)\b\s*[:=]\s*([^\s,;&}]+)/gi;

export function redactSensitive(value: string): string {
  return value.replace(SENSITIVE_KEY_PATTERN, (_match, key: string, secret: string) => {
    return `${key}=***`;
  }).replace(secretValueShorthand(), "***");
}

function secretValueShorthand(): RegExp {
  return /(sk-[A-Za-z0-9_-]{8,}|Bearer\s+[A-Za-z0-9._~+/-]+=*)/g;
}

export function toolSummary(source: {
  arguments?: string | null;
  summary?: string | null;
}): string {
  const raw = source.summary ?? source.arguments ?? "";
  const safe = redactSensitive(raw);
  return safe.length > TOOL_PREVIEW_LIMIT
    ? `${safe.slice(0, TOOL_PREVIEW_LIMIT)}…`
    : safe;
}

export function toolTruncated(source: {
  arguments?: string | null;
  summary?: string | null;
}): boolean {
  const raw = source.summary ?? source.arguments ?? "";
  return raw.length > TOOL_PREVIEW_LIMIT || raw.length >= TOOL_TRUNCATION_LIMIT;
}

export function buildTimelineItems(
  transcript: TranscriptResponse | null,
  deltaText: Record<string, string>,
): TimelineItem[] {
  if (!transcript) {
    return [];
  }
  const items: TimelineItem[] = transcript.user_messages.map((message) => ({
    kind: "user",
    key: `user-${message.seq}`,
    message,
  }));
  for (const turn of transcript.turns) {
    const hasPersistedText = turn.messages.some(
      (message) => message.kind === "text" && message.content !== null,
    );
    items.push({
      kind: "turn",
      key: `turn-${turn.turn_id}`,
      turn,
      ephemeralText: hasPersistedText ? null : deltaText[turn.turn_id] ?? null,
    });
  }
  return items.sort((left, right) => {
    const leftTime = timelineTimestamp(left);
    const rightTime = timelineTimestamp(right);
    if (leftTime !== rightTime) {
      return leftTime - rightTime;
    }
    if (left.kind === "user" && right.kind === "turn") {
      return -1;
    }
    if (left.kind === "turn" && right.kind === "user") {
      return 1;
    }
    return 0;
  });
}

function timelineTimestamp(item: TimelineItem): number {
  if (item.kind === "user") {
    return Date.parse(item.message.created_at);
  }
  return item.turn.created_at_ms;
}

export function toolDisplays(
  turn: TranscriptTurn,
  deltaFrames: AgentDelta[] | undefined,
): ToolDisplay[] {
  const persisted = turn.messages
    .filter((message) => message.kind === "tool_call")
    .map<ToolDisplay>((message) => ({
      id: message.tool_call_id ?? `${turn.turn_id}:${message.index}`,
      name: message.tool_name ?? "unknown",
      status: turn.state === "completed" ? "completed" : "recorded",
      summary: message.arguments
        ? toolSummary({ arguments: message.arguments })
        : "参数已脱敏",
      truncated: message.arguments ? toolTruncated({ arguments: message.arguments }) : false,
    }));
  const persistedToolIds = new Set(persisted.map((tool) => tool.id));
  const ephemeral = (deltaFrames ?? [])
    .filter(
      (delta) =>
        delta.kind === "tool_call_start" ||
        delta.kind === "tool_call_end" ||
        delta.kind === "tool_result",
    )
    .filter((delta) => !persistedToolIds.has(delta.tool_call_id ?? ""))
    .map<ToolDisplay>((delta) => ({
      id: delta.tool_call_id ?? `${delta.turn_id}:${delta.index}`,
      name: delta.tool_name ?? "unknown",
      status:
        delta.kind === "tool_call_start"
          ? "running"
          : delta.kind === "tool_call_end"
            ? "completed"
            : "result",
      summary: delta.summary
        ? toolSummary({ summary: delta.summary })
        : delta.arguments
          ? toolSummary({ arguments: delta.arguments })
          : "参数已脱敏",
      truncated: toolTruncated({
        summary: delta.summary ?? delta.arguments ?? "",
      }),
    }));
  return persisted.concat(ephemeral);
}

export interface ThreadState {
  mission: Mission | null;
  status: DataStatus;
  connection: ConnectionStatus;
  error: StoreError | null;
}

export function threadStatusLabel(state: ThreadState): string {
  if (state.status === "error" || state.error) {
    return "错误";
  }
  switch (state.connection) {
    case "connecting":
      return "连接中";
    case "open":
      return "实时";
    case "reconnecting":
      return "重连中";
    default:
      return "未连接";
  }
}

export function missionApprovals(
  approvals: Record<string, ApprovalSummary>,
  missionId: string,
): ApprovalSummary[] {
  return Object.values(approvals)
    .filter((approval) => approval.mission_id === missionId)
    .sort((left, right) => left.created_at.localeCompare(right.created_at));
}
