import React from "react";
import type { ApprovalDetail, StoreError, Worktree } from "../../data";
import {
  ApprovalCard,
  Badge,
  Button,
  EmptyState,
  List,
  Panel,
  StatusDot,
  Toolbar,
  WorkspaceLayout,
} from "../../design";
import {
  diffFiles,
  diffHeader,
  formatArgumentsPreview,
  formatTimestamp,
  isReviewWorktreeDirty,
  mergePreview,
  reviewErrorMessage,
  statusFileList,
  worktreeLabel,
  worktreeOwnerLabel,
  worktreePathLabel,
  worktreeRisk,
  worktreeStatusLabel,
} from "./review";
import type { ReviewAction, ReviewController, ReviewSnapshot } from "./types";
import "./review.css";

const riskTone = {
  clean: "success",
  dirty: "warning",
  risk: "danger",
} as const;

const riskText = {
  clean: "干净",
  dirty: "脏 worktree",
  risk: "有本地变更",
} as const;

export type ReviewViewProps = {
  snapshot: ReviewSnapshot;
  controller?: ReviewController;
};

export function ReviewView({ snapshot, controller }: ReviewViewProps) {
  const selected = snapshot.worktrees.find((item) => item.id === snapshot.selectedWorktreeId) ?? null;
  const selectedDirty = selected ? isReviewWorktreeDirty(selected, snapshot.worktreeStatus) : false;
  const files = diffFiles(snapshot.diff);
  const merge = mergePreview(snapshot.mergeApprovalDetail);
  const actionError = snapshot.statusError ?? snapshot.diffError ?? snapshot.mergeError;

  return (
    <WorkspaceLayout
      mode="review"
      title="Review"
      description="Worktree 状态、diff 与审批合并闭环"
      toolbar={
        <Toolbar label="Review 操作">
          <StatusDot
            color={
              snapshot.status === "error"
                ? "var(--hive-color-danger)"
                : snapshot.status === "loading"
                  ? "var(--hive-color-amber)"
                  : "var(--hive-color-success)"
            }
            label={snapshot.status}
          />
          <Button
            onClick={controller?.refresh}
            disabled={!controller?.refresh || snapshot.status === "loading"}
            loading={snapshot.pendingAction === "refresh"}
          >
            刷新
          </Button>
          {selected ? (
            <Button
              variant="primary"
              onClick={controller?.merge?.bind(null, selected)}
              disabled={!controller?.merge || selectedDirty || snapshot.pendingAction === "merge"}
              loading={snapshot.pendingAction === "merge"}
            >
              发起合并
            </Button>
          ) : null}
        </Toolbar>
      }
    >
      <div className="hive-review-root">
        {actionError ? (
          <output className="hive-review-error" role="alert" aria-live="assertive">
            <strong>Review 操作失败</strong>
            <span>{reviewErrorMessage(actionError, "未知错误")}</span>
          </output>
        ) : null}

        <div className="hive-review-columns">
          <Panel title="Worktrees" description="分支、状态与 node 归属">
            {snapshot.status === "loading" ? <p className="hive-review-muted">正在加载 worktrees…</p> : null}
            {snapshot.status === "error" && !snapshot.worktrees.length ? (
              <EmptyState title="加载失败" description={reviewErrorMessage(snapshot.error, "未知错误")} />
            ) : null}
            {snapshot.status !== "loading" && !snapshot.worktrees.length ? (
              <EmptyState title="暂无 worktree" description="当前没有已注册的 worktree。" />
            ) : null}
            {snapshot.worktrees.length ? (
              <ul className="hive-review-list" aria-label="Worktree 列表">
                {snapshot.worktrees.map((worktree) => {
                  const dirty = isReviewWorktreeDirty(
                    worktree,
                    worktree.id === snapshot.selectedWorktreeId ? snapshot.worktreeStatus : null,
                  );
                  return (
                    <li key={worktree.id}>
                      <button
                        type="button"
                        className="hive-review-worktree"
                        aria-pressed={worktree.id === snapshot.selectedWorktreeId}
                        onClick={() => controller?.selectWorktree?.(worktree.id)}
                      >
                        <span className="hive-review-worktree-title">
                          <span>{worktreeLabel(worktree)}</span>
                          <Badge tone={dirty ? "warning" : "success"}>{dirty ? "dirty" : "clean"}</Badge>
                        </span>
                        <span className="hive-review-worktree-id">{worktree.id}</span>
                        <span className="hive-review-worktree-path">{worktreePathLabel(worktree)}</span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            ) : null}
          </Panel>

          <div className="hive-review-root">
            <Panel
              title={selected ? `状态：${worktreeLabel(selected)}` : "Worktree 状态"}
              description={selected ? worktreeStatusLabel(selected, snapshot.worktreeStatus) : "选择一个 worktree"}
              actions={
                selected ? (
                  <Badge tone={riskTone[worktreeRisk(selected, snapshot.worktreeStatus)]}>
                    {riskText[worktreeRisk(selected, snapshot.worktreeStatus)]}
                  </Badge>
                ) : null
              }
            >
              {!selected ? (
                <EmptyState title="未选择 worktree" description="左侧选择 worktree 后展示状态、diff 与合并审批。" />
              ) : (
                <>
                  <dl className="hive-review-status">
                    <div>
                      <dt>Branch</dt>
                      <dd>{snapshot.worktreeStatus?.branch ?? selected.branch}</dd>
                    </div>
                    <div>
                      <dt>Base revision</dt>
                      <dd>{selected.base_revision}</dd>
                    </div>
                    <div>
                      <dt>Node 归属</dt>
                      <dd>{worktreeOwnerLabel(selected)}</dd>
                    </div>
                    <div>
                      <dt>Ahead / Behind</dt>
                      <dd>{snapshot.worktreeStatus ? `${snapshot.worktreeStatus.ahead} / ${snapshot.worktreeStatus.behind}` : "未知"}</dd>
                    </div>
                  </dl>
                  {statusFileList(snapshot.worktreeStatus).length ? (
                    <List
                      items={statusFileList(snapshot.worktreeStatus).map((path) => ({
                        id: `status-${path}`,
                        label: path,
                      }))}
                    />
                  ) : (
                    <p className="hive-review-muted">git status 无本地变更。</p>
                  )}
                  <Toolbar label="Diff 操作">
                    <Button
                      onClick={() => void controller?.loadDiff?.(selected.id)}
                      disabled={!controller?.loadDiff || snapshot.diffLoading}
                      loading={snapshot.diffLoading}
                    >
                      加载 diff
                    </Button>
                  </Toolbar>
                </>
              )}
            </Panel>

            <Panel
              title="Diff"
              description={diffHeader(snapshot.diff)}
              actions={snapshot.diff?.truncated ? <Badge tone="warning">截断</Badge> : null}
            >
              {snapshot.diffLoading ? <p className="hive-review-muted">正在加载 diff…</p> : null}
              {snapshot.diffError ? (
                <output className="hive-review-error" role="alert">
                  {reviewErrorMessage(snapshot.diffError, "diff 加载失败")}
                </output>
              ) : null}
              {snapshot.diff ? (
                <>
                  <div className="hive-review-diff-header">
                    <span>文件数 {files.length}</span>
                    <span>
                      +{snapshot.diff.stats.additions} / -{snapshot.diff.stats.deletions}
                    </span>
                  </div>
                  <pre className="hive-review-diff" tabIndex={0} aria-label="Unified diff">
                    {snapshot.diff.patch || "补丁为空"}
                  </pre>
                  {snapshot.diff.truncated ? (
                    <p className="hive-review-warning">服务端 diff 超过 64 KiB，已按上限截断，非完整补丁。</p>
                  ) : null}
                </>
              ) : !snapshot.diffLoading && !snapshot.diffError ? (
                <EmptyState title="暂无 diff" description="无 diff 或由服务端未提供；请选择 worktree 后加载。" />
              ) : null}
            </Panel>
          </div>
        </div>

        <Panel title="Merge preview / approval" description="target_ref=branch；apply 必须经过审批">
          {!snapshot.mergeApproval || !snapshot.mergeApprovalDetail ? (
            <EmptyState title="暂无合并审批" description="发起合并后，这里展示审批与 diff 风险。" />
          ) : (
            <div className="hive-review-merge">
              {merge ? (
                <dl className="hive-review-meta">
                  <div>
                    <dt>target_ref</dt>
                    <dd>{merge.targetRef}</dd>
                  </div>
                  <div>
                    <dt>base_revision</dt>
                    <dd>{merge.baseRevision}</dd>
                  </div>
                  <div>
                    <dt>Conflict paths</dt>
                    <dd>{merge.conflictPaths.length ? merge.conflictPaths.join(", ") : "无"}</dd>
                  </div>
                </dl>
              ) : null}
              <div>
                <ApprovalCard
                  id={snapshot.mergeApproval.id}
                  toolName={snapshot.mergeApproval.tool_name}
                  state={snapshot.mergeApproval.state}
                  createdAt={formatTimestamp(snapshot.mergeApproval.created_at)}
                  expiresAt={formatTimestamp(snapshot.mergeApproval.expires_at)}
                  requestedBy={snapshot.mergeApproval.node_id}
                  onApprove={controller?.approve?.bind(null, snapshot.mergeApprovalDetail)}
                  onReject={controller?.reject?.bind(null, snapshot.mergeApprovalDetail)}
                  disabled={
                    snapshot.mergeApproval.state !== "pending" ||
                    Date.parse(snapshot.mergeApproval.expires_at) <= Date.now() ||
                    snapshot.pendingAction === "approve" ||
                    snapshot.pendingAction === "reject"
                  }
                />
                <p className="hive-review-arguments">{formatArgumentsPreview(snapshot.mergeApprovalDetail)}</p>
              </div>
              {snapshot.mergeApprovalDetail.diff ? (
                <p className="hive-review-muted">
                  审批 diff：{diffHeader(snapshot.mergeApprovalDetail.diff)}
                </p>
              ) : (
                <p className="hive-review-warning">无 diff 或由服务端未提供。</p>
              )}
              {snapshot.mergeOutcome ? <MergeOutcomeView outcome={snapshot.mergeOutcome} /> : null}
            </div>
          )}
        </Panel>
      </div>
    </WorkspaceLayout>
  );
}

function MergeOutcomeView({ outcome }: { outcome: NonNullable<ReviewSnapshot["mergeOutcome"]> }) {
  if (outcome.status === "merged") {
    return <p className="hive-review-muted">已合并：{outcome.commit}</p>;
  }
  if (outcome.status === "conflicts") {
    return (
      <div className="hive-review-error">
        <strong>合并冲突</strong>
        <span>{outcome.paths.join(", ")}</span>
      </div>
    );
  }
  return (
    <div className="hive-review-error">
      <strong>合并失败</strong>
      <span>
        {outcome.code}: {outcome.message}
      </span>
    </div>
  );
}
