import React from "react";
import type {
  ApprovalDetail,
  ApprovalSummary,
  MergeOutcome,
  Worktree,
  WorktreeDiff,
  WorktreeStatus,
} from "../../data";
import { AppShell } from "../../design";
import { ReviewView } from "./ReviewView";
import type { ReviewAction, ReviewSnapshot } from "./types";
import "./review.css";

const worktree: Worktree = {
  id: "n_f06_review",
  path: "C:/hive/worktrees/f06",
  branch: "hive/f06-review",
  base_revision: "d49997312bbc6113c2ce06fcab434304395420e4",
  status: "clean",
  dirty: false,
};

const dirtyWorktree: Worktree = {
  ...worktree,
  id: "n_f06_dirty",
  branch: "hive/f06-dirty",
  status: "dirty",
  dirty: true,
};

const status: WorktreeStatus = {
  branch: "hive/f06-review",
  ahead: 2,
  behind: 0,
  staged: ["desktop/src/views/review/ReviewView.tsx"],
  unstaged: ["desktop/src/views/review/review.css"],
  untracked: [],
};

const cleanStatus: WorktreeStatus = {
  ...status,
  staged: [],
  unstaged: [],
  ahead: 0,
};

const patch = `diff --git a/desktop/src/views/review/ReviewView.tsx b/desktop/src/views/review/ReviewView.tsx
new file mode 100644
--- /dev/null
+++ b/desktop/src/views/review/ReviewView.tsx
@@ -0,0 +1,2 @@
+export function ReviewView() {}
+// f06
diff --git a/desktop/src/views/review/review.css b/desktop/src/views/review/review.css
new file mode 100644
--- /dev/null
+++ b/desktop/src/views/review/review.css
@@ -0,0 +1,2 @@
+.hive-review-root {}
+/* f06 */`;

const diff: WorktreeDiff = {
  path: "",
  base: worktree.base_revision,
  patch,
  stats: { additions: 4, deletions: 0 },
  truncated: false,
};

const truncatedDiff: WorktreeDiff = {
  ...diff,
  patch: `${patch}\n+${"a".repeat(70_000)}`,
  stats: { additions: 9001, deletions: 12 },
  truncated: true,
};

const approvalSummary: ApprovalSummary = {
  id: "ap_merge_f06",
  mission_id: "m_f06",
  run_id: "r_f06",
  node_id: "n_f06_review",
  session_id: "a_f06",
  tool_call_id: "tc_merge_f06",
  tool_name: "git.merge",
  tool_version: 1,
  request_hash: "request-hash-f06",
  request_hash_prefix: "request-h",
  arguments_preview: '{"worktree_id":"n_f06_review","branch":"hive/f06-review","target_ref":"branch"}',
  policy_version: "v1",
  attempt_no: 1,
  state: "pending",
  expires_at: "2026-11-28T12:00:00Z",
  created_at: "2026-11-28T11:00:00Z",
  decided_at: null,
  decided_by: null,
  decision_note: null,
};

function approvalDetail(state: ApprovalSummary["state"], withDiff = true): ApprovalDetail {
  return {
    ...approvalSummary,
    ...stateOverrides(state),
    arguments: {
      worktree_id: "n_f06_review",
      branch: "hive/f06-review",
      base_revision: worktree.base_revision,
      target_ref: "branch",
    },
    diff: withDiff ? diff : null,
  };
}

function stateOverrides(state: ApprovalSummary["state"]): Partial<ApprovalSummary> {
  if (state === "pending") return {};
  return {
    state,
    decided_at: "2026-11-28T11:10:00Z",
    decided_by: "local",
    decision_note: null,
  };
}

const emptySnapshot: ReviewSnapshot = {
  status: "ready",
  error: null,
  worktrees: [],
  selectedWorktreeId: null,
  worktreeStatus: null,
  statusError: null,
  diff: null,
  diffError: null,
  diffLoading: false,
  mergeApproval: null,
  mergeApprovalDetail: null,
  mergeError: null,
  mergeOutcome: null,
  pendingAction: null,
};

type Scenario =
  | "clean"
  | "dirty"
  | "largeDiff"
  | "conflict"
  | "pending"
  | "approved"
  | "rejected"
  | "diffNull"
  | "empty"
  | "error";

const scenarioLabels: Record<Scenario, string> = {
  clean: "干净 worktree",
  dirty: "脏 worktree",
  largeDiff: "大 diff 截断",
  conflict: "冲突",
  pending: "审批 pending",
  approved: "审批 approved",
  rejected: "审批 rejected",
  diffNull: "diff null",
  empty: "空状态",
  error: "错误状态",
};

function snapshotFor(scenario: Scenario): ReviewSnapshot {
  if (scenario === "empty") return emptySnapshot;
  if (scenario === "error") {
    return {
      ...emptySnapshot,
      status: "error",
      error: { code: "path_out_of_scope", message: "diff path escapes the registered worktree", status: 400 },
    };
  }
  if (scenario === "dirty") {
    return {
      ...emptySnapshot,
      worktrees: [dirtyWorktree],
      selectedWorktreeId: dirtyWorktree.id,
      worktreeStatus: status,
    };
  }

  const selectedStatus = scenario === "clean" ? cleanStatus : status;
  const detailState = scenario === "approved" ? "approved" : scenario === "rejected" ? "rejected" : "pending";
  const withDiff = scenario !== "diffNull";
  return {
    ...emptySnapshot,
    worktrees: [worktree],
    selectedWorktreeId: worktree.id,
    worktreeStatus: selectedStatus,
    diff: scenario === "largeDiff" ? truncatedDiff : scenario === "diffNull" ? null : diff,
    diffLoading: scenario === "largeDiff" ? false : false,
    mergeApproval: approvalSummary,
    mergeApprovalDetail: approvalDetail(detailState, withDiff),
    mergeOutcome: conflictOutcome(scenario),
  };
}

function conflictOutcome(scenario: Scenario): MergeOutcome | null {
  if (scenario === "conflict") {
    return { status: "conflicts", branch: "hive/f06-review", paths: ["desktop/src/views/review/review.css"] };
  }
  if (scenario === "approved") {
    return { status: "merged", branch: "hive/f06-review", target_ref: "branch", commit: "f06commit" };
  }
  return null;
}

export function ReviewPreview() {
  const [scenario, setScenario] = React.useState<Scenario>("clean");
  const [pendingAction, setPendingAction] = React.useState<ReviewAction | null>(null);
  const snapshot = React.useMemo(() => snapshotFor(scenario), [scenario]);
  const controller = React.useMemo(
    () => ({
      refresh: () => undefined,
      selectWorktree: () => undefined,
      loadDiff: () => undefined,
      merge: () => undefined,
      approve: () => simulate("approve"),
      reject: () => simulate("reject"),
    }),
    [],
  );

  function simulate(action: ReviewAction) {
    setPendingAction(action);
    window.setTimeout(() => setPendingAction(null), 500);
  }

  return (
    <AppShell
      header={
        <div className="hive-review-preview-header">
          <strong>Review Preview</strong>
          <nav aria-label="Review fixtures">
            {(Object.keys(scenarioLabels) as Scenario[]).map((key) => (
              <button key={key} type="button" onClick={() => setScenario(key)} aria-pressed={key === scenario}>
                {scenarioLabels[key]}
              </button>
            ))}
          </nav>
        </div>
      }
      sidebar={<div />}
    >
      <ReviewView snapshot={{ ...snapshot, pendingAction }} controller={controller} />
    </AppShell>
  );
}
