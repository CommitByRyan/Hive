import type {
  ApprovalDetail,
  ApprovalSummary,
  MergeOutcome,
  StoreError,
  Worktree,
  WorktreeDiff,
  WorktreeStatus,
} from "../../data";

export type ReviewStatus = "idle" | "loading" | "ready" | "error";

export type ReviewAction = "refresh" | "selectWorktree" | "loadDiff" | "merge" | "approve" | "reject";

export interface ReviewController {
  refresh?: () => void | Promise<void>;
  selectWorktree?: (worktreeId: string | null) => void;
  loadDiff?: (worktreeId: string, path?: string, base?: string) => void | Promise<void>;
  merge?: (worktree: Worktree) => void | Promise<void>;
  approve?: (approval: ApprovalDetail) => void | Promise<void>;
  reject?: (approval: ApprovalDetail) => void | Promise<void>;
}

export interface ReviewSnapshot {
  status: ReviewStatus;
  error: StoreError | null;
  worktrees: Worktree[];
  selectedWorktreeId: string | null;
  worktreeStatus: WorktreeStatus | null;
  statusError: StoreError | null;
  diff: WorktreeDiff | null;
  diffError: StoreError | null;
  diffLoading: boolean;
  mergeApproval: ApprovalSummary | null;
  mergeApprovalDetail: ApprovalDetail | null;
  mergeError: StoreError | null;
  mergeOutcome: MergeOutcome | null;
  pendingAction: ReviewAction | null;
}
