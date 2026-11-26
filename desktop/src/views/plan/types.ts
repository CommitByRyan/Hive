import type {
  ApprovalSummary,
  EventEnvelope,
  Mission,
  Node,
  Run,
} from "../../data";

export type PlanViewStatus = "idle" | "loading" | "ready" | "error";

export type PlanControlAction =
  | "pauseMission"
  | "resumeMission"
  | "cancelMission"
  | "retryNode"
  | "abortNode"
  | "approveApproval"
  | "rejectApproval";

export interface PlanErrorView {
  code: string;
  message: string;
  status: number | null;
}

export interface PlanStepMeta {
  node_id: string;
  title?: string;
  agent?: string;
  model?: string;
  effort?: string;
  objective?: string;
  depends_on?: string[];
}

export interface PlanViewProps {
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
}

export interface PlanControl {
  pauseMission: (missionId: string) => void | Promise<unknown>;
  resumeMission: (missionId: string) => void | Promise<unknown>;
  cancelMission: (missionId: string) => void | Promise<unknown>;
  retryNode: (nodeId: string) => void | Promise<unknown>;
  abortNode: (nodeId: string) => void | Promise<unknown>;
  approveApproval: (approvalId: string) => void | Promise<unknown>;
  rejectApproval: (approvalId: string) => void | Promise<unknown>;
}

export interface PlanNodeMeta {
  title: string | null;
  role: string | null;
  model: string | null;
  effort: string | null;
  objective: string | null;
}

export interface PlanEventSummary {
  seq: number;
  kind: string;
  created_at: string;
  text: string;
}
