import React from "react";
import type {
  ApprovalSummary,
  EventEnvelope,
  Mission,
  Node,
  Run,
} from "../../data";
import { AppShell } from "../../design";
import { PlanView } from "./PlanView";
import type {
  PlanControl,
  PlanControlAction,
  PlanErrorView,
  PlanStepMeta,
} from "./types";
import "./plan.css";

const mission: Mission = {
  id: "m_preview",
  state: "running",
  observation: "waiting_approval",
  title: "菱形并发计划",
  goal: "验证 DAG、审批与失败重试的完整状态展示。",
  created_at: "2026-11-26T10:00:00Z",
  updated_at: "2026-11-26T10:05:00Z",
  last_seq: 18,
  pending_approvals: 1,
};

const runs: Run[] = [
  {
    id: "r_preview",
    mission_id: mission.id,
    state: "running",
    created_at: "2026-11-26T10:00:01Z",
    updated_at: "2026-11-26T10:05:00Z",
  },
];

const nodes: Node[] = [
  node("n_scout", "succeeded", 1, 3, []),
  node("n_builder_a", "failed", 2, 3, ["n_scout"]),
  node("n_builder_b", "waiting_approval", 1, 3, ["n_scout"]),
  node("n_critic", "pending", 1, 3, ["n_builder_a", "n_builder_b"]),
  node("n_operator", "pending", 1, 3, ["n_critic"]),
];

const steps: PlanStepMeta[] = [
  step("n_scout", "探索仓库", "scout", "auto/deepseek-v4.1-flash", "high", "读取契约与源码结构。"),
  step("n_builder_a", "实现分支 A", "builder", "auto/deepseek-v4-pro", "xhigh", "实现数据层接入。"),
  step("n_builder_b", "实现分支 B", "builder", "auto/glm-5.3", "high", "实现 UI 组件。"),
  step("n_critic", "审查结果", "critic", "auto/kimi-k3.1-pro", "high", "复核分支输出。"),
  step("n_operator", "落盘交付", "operator", "auto/deepseek-v4.1-flash", "high", "写入最终产物。"),
];

const approvals: ApprovalSummary[] = [
  {
    id: "ap_preview",
    mission_id: mission.id,
    run_id: runs[0].id,
    node_id: "n_builder_b",
    session_id: "a_preview",
    tool_call_id: "tc_preview",
    tool_name: "fs.write",
    tool_version: 1,
    request_hash: "hash-preview",
    request_hash_prefix: "hash-pre",
    arguments_preview: '{"path":"work/patch.txt","mode":"atomic"}',
    policy_version: "v1",
    attempt_no: 1,
    state: "pending",
    expires_at: "2026-11-26T10:10:00Z",
    created_at: "2026-11-26T10:04:00Z",
    decided_at: null,
    decided_by: null,
    decision_note: null,
  },
];

const events: EventEnvelope[] = [
  event(18, "node.approval_requested", "n_builder_b", "fs.write 请求审批"),
  event(16, "node.failed", "n_builder_a", "model timeout"),
  event(15, "node.started", "n_builder_a", "attempt 2"),
  event(13, "node.succeeded", "n_scout", "契约读取完成"),
  event(12, "node.started", "n_scout", "attempt 1"),
  event(2, "mission.started", undefined, "plan installed"),
];

export function PlanPreview() {
  const [view, setView] = React.useState(0);
  const [pendingAction, setPendingAction] = React.useState<PlanControlAction | null>(null);
  const [error, setError] = React.useState<PlanErrorView | null>(null);
  const control = React.useMemo<PlanControl>(() => {
    const invoke = (name: PlanControlAction) => {
      setPendingAction(name);
      setError(null);
      window.setTimeout(() => {
        setPendingAction(null);
        if (name === "pauseMission") {
          setError({
            code: "conflict",
            message: "mission is not running",
            status: 409,
          });
        }
      }, 500);
    };
    return {
      pauseMission: () => invoke("pauseMission"),
      resumeMission: () => invoke("resumeMission"),
      cancelMission: () => invoke("cancelMission"),
      retryNode: () => invoke("retryNode"),
      abortNode: () => invoke("abortNode"),
      approveApproval: () => invoke("approveApproval"),
      rejectApproval: () => invoke("rejectApproval"),
    };
  }, []);

  const items = [
    {
      id: "diamond",
      label: "菱形并发",
      status: "ready" as const,
      props: { mission, runs, nodes, steps, events, approvals },
    },
    {
      id: "linear",
      label: "线性 DAG",
      status: "ready" as const,
      props: {
        mission: { ...mission, state: "paused" as const, observation: "paused" as const },
        runs: [runs[0]],
        nodes: [
          node("n_1", "succeeded", 1, 3, []),
          node("n_2", "running", 1, 3, ["n_1"]),
          node("n_3", "ready", 1, 3, ["n_2"]),
        ],
        steps: [
          step("n_1", "准备", "scout", "auto/glm-5.3", "high", "读取输入。"),
          step("n_2", "执行", "builder", "auto/deepseek-v4-pro", "xhigh", "执行主体。"),
          step("n_3", "收尾", "scribe", "auto/glm-5.3-flash", "low", "整理结果。"),
        ],
        events: [event(8, "node.started", "n_2", "attempt 1")],
        approvals: [],
      },
    },
    {
      id: "retry",
      label: "失败重试",
      status: "ready" as const,
      props: {
        mission: { ...mission, state: "running" as const },
        runs,
        nodes: [
          node("n_a", "succeeded", 1, 3, []),
          node("n_b", "needs_recovery", 2, 3, ["n_a"]),
          node("n_c", "failed_final", 4, 3, ["n_b"]),
          node("n_d", "retry_ready", 2, 3, ["n_c"]),
        ],
        steps: [
          step("n_b", "执行器", "builder", "auto/deepseek-v4-pro", "xhigh", "需要人工裁决。"),
        ],
        events: [event(10, "node.needs_recovery", "n_b", "unknown side effect")],
        approvals: [],
      },
    },
    {
      id: "approval",
      label: "等待审批",
      status: "ready" as const,
      props: { mission, runs, nodes, steps, events, approvals },
    },
    {
      id: "partial",
      label: "部分 DAG",
      status: "ready" as const,
      props: {
        mission,
        runs,
        nodes: [
          node("n_a", "succeeded", 1, 3, []),
          node("n_b", "running", 1, 3, ["n_missing"]),
        ],
        steps: [],
        events: [],
        approvals: [],
      },
    },
    {
      id: "empty",
      label: "空状态",
      status: "ready" as const,
      props: { mission: null, runs: [], nodes: [], steps: [], events: [], approvals: [] },
    },
    {
      id: "error",
      label: "错误状态",
      status: "error" as const,
      props: {
        mission: null,
        runs: [],
        nodes: [],
        steps: [],
        events: [],
        approvals: [],
        error: { code: "network_error", message: "无法连接 Hive API", status: 0 },
      },
    },
  ];

  const active = items[view];

  return (
    <AppShell
      header={
        <div className="hive-plan-preview-header">
          <strong>Plan Preview</strong>
          <nav aria-label="Plan fixtures">
            {items.map((item, index) => (
              <button key={item.id} type="button" onClick={() => setView(index)} aria-pressed={index === view}>
                {item.label}
              </button>
            ))}
          </nav>
        </div>
      }
      sidebar={<div />}
    >
      <PlanView
        {...active.props}
        status={active.status}
        pendingAction={pendingAction}
        error={error}
        onControl={control}
      />
    </AppShell>
  );
}

function node(
  id: string,
  state: Node["state"],
  attempt_no: number,
  retry_budget: number,
  deps: string[],
): Node {
  return {
    id,
    mission_id: mission.id,
    run_id: "r_preview",
    state,
    attempt_no,
    retry_budget,
    lease_owner: null,
    created_at: "2026-11-26T10:00:02Z",
    updated_at: "2026-11-26T10:05:00Z",
    deps,
  };
}

function step(
  node_id: string,
  title: string,
  agent: string,
  model: string,
  effort: string,
  objective: string,
): PlanStepMeta {
  return { node_id, title, agent, model, effort, objective };
}

function event(
  seq: number,
  kind: string,
  node_id: string | undefined,
  text: string,
): EventEnvelope {
  return {
    schema_version: 1,
    event_id: `e_preview_${seq}`,
    seq,
    kind,
    mission_id: mission.id,
    run_id: "r_preview",
    node_id: node_id ?? null,
    session_id: null,
    attempt_no: node_id ? 1 : null,
    created_at: "2026-11-26T10:05:00Z",
    trace_id: null,
    payload: { message: text },
  };
}
