import React from "react";
import { Badge, Button, Toolbar } from "../../design";
import type {
  AgentDelta,
  ApprovalSummary,
  Mission,
  TranscriptResponse,
} from "../../data/types";
import type { ConnectionStatus, DataStatus, StoreError } from "../../data/store";
import { ThreadView, type ThreadActions } from "./ThreadView";

const mission: Mission = {
  id: "m_preview",
  state: "running",
  observation: "running",
  title: "预览 Mission",
  goal: "展示 Thread 时间线各状态。",
  created_at: "2026-11-26T10:00:00Z",
  updated_at: "2026-11-26T10:03:00Z",
  last_seq: 42,
  pending_approvals: 1,
};

const userMessages = [
  {
    seq: 41,
    mission_id: mission.id,
    created_at: "2026-11-26T10:00:00Z",
    content: "请整理当前仓库状态。",
  },
  {
    seq: 43,
    mission_id: mission.id,
    created_at: "2026-11-26T10:01:00Z",
    content: "补充说明：只读，不写文件。",
  },
];

const completedTurn = {
  turn_id: "tn_completed",
  session_id: "a_preview",
  node_id: "n_preview",
  attempt_no: 1,
  turn_index: 0,
  role: "assistant" as const,
  model: "auto/deepseek-v4-pro",
  state: "completed" as const,
  finish_reason: "stop",
  tool_call_count: 1,
  created_at_ms: Date.parse("2026-11-26T10:00:30Z"),
  messages: [
    {
      index: 0,
      kind: "text" as const,
      role: "assistant" as const,
      content: "仓库当前干净，最近提交为 75c5131。",
      arguments: null,
      tool_call_id: null,
      tool_name: null,
      created_at_ms: Date.parse("2026-11-26T10:00:30Z"),
    },
    {
      index: 1,
      kind: "tool_call" as const,
      role: "assistant" as const,
      content: null,
      arguments: '{"path":"src/main.rs","api_key":"***"}',
      tool_call_id: "tc_preview",
      tool_name: "fs.read",
      created_at_ms: Date.parse("2026-11-26T10:00:31Z"),
    },
  ],
} satisfies TranscriptResponse["turns"][number];

const startedTurn = {
  ...completedTurn,
  turn_id: "tn_delta",
  turn_index: 2,
  state: "started" as const,
  finish_reason: null,
  tool_call_count: 0,
  created_at_ms: Date.parse("2026-11-26T10:01:20Z"),
  messages: [],
};

const transcript: TranscriptResponse = {
  mission_id: mission.id,
  schema_version: 1,
  last_seq: 43,
  has_more: true,
  next_turn_offset: 1,
  turns: [completedTurn, startedTurn],
  user_messages: userMessages,
};

const deltaFrames: Record<string, AgentDelta[]> = {
  tn_delta: [
    {
      mission_id: mission.id,
      node_id: "n_preview",
      session_id: "a_preview",
      turn_id: "tn_delta",
      attempt_no: 1,
      index: 0,
      kind: "text",
      delta: "正在检查 transcript 分页与 delta 合并。",
      model: "auto/deepseek-v4-pro",
      created_at_ms: Date.parse("2026-11-26T10:01:21Z"),
    },
  ],
};

const deltaText = {
  tn_delta: "正在检查 transcript 分页与 delta 合并。",
};

const approval: ApprovalSummary = {
  id: "ap_preview",
  mission_id: mission.id,
  run_id: "r_preview",
  node_id: "n_preview",
  session_id: "a_preview",
  tool_call_id: "tc_preview",
  tool_name: "git.apply_patch",
  tool_version: 1,
  request_hash: "preview_hash",
  request_hash_prefix: "preview",
  arguments_preview: "patch preview",
  policy_version: "preview-policy",
  attempt_no: 1,
  state: "pending",
  expires_at: "2026-11-26T10:10:00Z",
  created_at: "2026-11-26T10:02:00Z",
  decided_at: null,
  decided_by: null,
  decision_note: null,
};

const scenarioLabels = {
  empty: "空",
  loading: "加载中",
  replay: "回放中",
  delta: "delta 中",
  reconnecting: "重连",
  error: "错误",
  pagination: "分页",
} as const;

type Scenario = keyof typeof scenarioLabels;

export function ThreadPreview() {
  const [scenario, setScenario] = React.useState<Scenario>("delta");
  const [loadingOlder, setLoadingOlder] = React.useState(false);

  const actions = React.useMemo<ThreadActions>(
    () => ({
      loadMore: () => {
        setLoadingOlder(true);
        setTimeout(() => setLoadingOlder(false), 600);
      },
      refresh: () => undefined,
      approve: () => undefined,
      reject: () => undefined,
    }),
    [],
  );

  const viewProps = {
    mission,
    transcript,
    deltaFrames,
    deltaText,
    approvals: { [approval.id]: approval },
    status: "ready" as DataStatus,
    connection: "open" as ConnectionStatus,
    error: null,
    hasMore: true,
    loadingOlder,
    actions,
  };

  return (
    <section>
      <Toolbar label="Thread 预览场景">
        {(Object.keys(scenarioLabels) as Scenario[]).map((key) => (
          <Button
            key={key}
            selected={scenario === key}
            onClick={() => setScenario(key)}
          >
            {scenarioLabels[key]}
          </Button>
        ))}
        <Badge tone="info">fixtures</Badge>
      </Toolbar>
      <ThreadView
        {...viewProps}
        mission={
          scenario === "empty" || scenario === "loading" ? null : mission
        }
        transcript={
          scenario === "empty" || scenario === "loading" ? null : transcript
        }
        deltaFrames={scenario === "delta" ? deltaFrames : {}}
        deltaText={scenario === "delta" ? deltaText : {}}
        approvals={
          scenario === "empty" || scenario === "loading"
            ? {}
            : viewProps.approvals
        }
        status={
          scenario === "loading" || scenario === "reconnecting"
            ? ("loading" as DataStatus)
            : scenario === "error"
              ? ("error" as DataStatus)
              : ("ready" as DataStatus)
        }
        connection={
          scenario === "loading"
            ? ("connecting" as ConnectionStatus)
            : scenario === "reconnecting"
              ? ("reconnecting" as ConnectionStatus)
              : scenario === "error"
                ? ("idle" as ConnectionStatus)
                : ("open" as ConnectionStatus)
        }
        error={
          scenario === "error"
            ? ({
                code: "network_error",
                message: "transcript 拉取失败；等待重试。",
                status: 503,
              } satisfies StoreError)
            : null
        }
        hasMore={scenario === "pagination" || scenario === "delta"}
      />
    </section>
  );
}
