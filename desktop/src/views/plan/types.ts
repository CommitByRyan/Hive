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
  pauseMission: (missionId: string) => void;
  resumeMission: (missionId: string) => void;
  cancelMission: (missionId: string) => void;
  retryNode: (nodeId: string) => void;
  abortNode: (nodeId: string) => void;
  approveApproval: (approvalId: string) => void;
  rejectApproval: (approvalId: string) => void;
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
