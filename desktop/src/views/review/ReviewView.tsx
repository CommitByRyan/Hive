import React from "react";
import type { ApprovalDetail, DiffPayload, Worktree } from "../../data";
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
import { useI18n } from "../../i18n";
import {
  diffFiles,
  formatTimestamp,
  isReviewWorktreeDirty,
  mergePreview,
  redactReviewText,
  reviewErrorMessage,
  statusFileList,
  worktreeLabel,
  worktreeRisk,
  worktreeStatusLabel,
} from "./review";
import type { ReviewController, ReviewSnapshot } from "./types";
import "./review.css";

const riskTone = {
  clean: "success",
  dirty: "warning",
  risk: "danger",
} as const;

type DiffLineKind = "file" | "hunk" | "add" | "del" | "ctx";

interface ParsedDiffLine {
  index: number;
  kind: DiffLineKind;
  oldLine: number | null;
  newLine: number | null;
  text: string;
}

function parseUnifiedDiff(patch: string): ParsedDiffLine[] {
  const rawLines = patch.split(/\r?\n/);
  const result: ParsedDiffLine[] = [];
  let oldLine = 0;
  let newLine = 0;

  for (let index = 0; index < rawLines.length; index++) {
    const line = rawLines[index] ?? "";
    if (
      line.startsWith("diff --git ") ||
      line.startsWith("index ") ||
      line.startsWith("--- ") ||
      line.startsWith("+++ ")
    ) {
      result.push({ index, kind: "file", oldLine: null, newLine: null, text: line });
      continue;
    }
    if (line.startsWith("@@")) {
      const match = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
      if (match) {
        oldLine = Number.parseInt(match[1] ?? "0", 10);
        newLine = Number.parseInt(match[2] ?? "0", 10);
      }
      result.push({ index, kind: "hunk", oldLine: null, newLine: null, text: line });
      continue;
    }
    if (line.startsWith("+")) {
      result.push({ index, kind: "add", oldLine: null, newLine: newLine++, text: line });
      continue;
    }
    if (line.startsWith("-")) {
      result.push({ index, kind: "del", oldLine: oldLine++, newLine: null, text: line });
      continue;
    }
    result.push({
      index,
      kind: "ctx",
      oldLine: oldLine > 0 ? oldLine++ : null,
      newLine: newLine > 0 ? newLine++ : null,
      text: line,
    });
  }
  return result;
}

function DiffViewer({ patch, emptyText, ariaLabel }: { patch: string; emptyText: string; ariaLabel: string }) {
  const lines = React.useMemo(() => (patch ? parseUnifiedDiff(patch) : []), [patch]);

  if (!patch) {
    return (
      <div className="hive-diff-viewer" tabIndex={0} aria-label={ariaLabel}>
        <div className="hive-diff-empty-line">{emptyText}</div>
      </div>
    );
  }

  return (
    <div className="hive-diff-viewer" tabIndex={0} role="region" aria-label={ariaLabel}>
      <table className="hive-diff-table">
        <tbody>
          {lines.map((line) => (
            <tr key={line.index} className={`hive-diff-row hive-diff-row-${line.kind}`}>
              <td className="hive-diff-ln" aria-hidden="true">
                {line.oldLine ?? ""}
              </td>
              <td className="hive-diff-ln" aria-hidden="true">
                {line.newLine ?? ""}
              </td>
              <td className="hive-diff-code">
                <code>{line.text || " "}</code>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

export type ReviewViewProps = {
  snapshot: ReviewSnapshot;
  controller?: ReviewController;
};

export function ReviewView({ snapshot, controller }: ReviewViewProps) {
  const { t } = useI18n();
  const selected =
    snapshot.worktrees.find((item) => item.id === snapshot.selectedWorktreeId) ?? null;
  const selectedDirty = selected ? isReviewWorktreeDirty(selected, snapshot.worktreeStatus) : false;
  const files = diffFiles(snapshot.diff);
  const merge = mergePreview(snapshot.mergeApprovalDetail);
  const actionError = snapshot.statusError ?? snapshot.diffError ?? snapshot.mergeError;

  const formatDiffHeader = (diff: DiffPayload | null): string => {
    if (!diff) return t("review.diffEmptyHeader");
    return `${diff.path || t("review.diffWholeTree")} @ ${diff.base.slice(0, 8)} · +${diff.stats.additions} / -${diff.stats.deletions}`;
  };

  const riskLabel = (worktree: Worktree) => {
    const risk = worktreeRisk(worktree, snapshot.worktreeStatus);
    if (risk === "clean") return t("review.riskClean");
    if (risk === "dirty") return t("review.riskDirty");
    return t("review.riskLocal");
  };

  return (
    <WorkspaceLayout
      mode="review"
      title={t("review.title")}
      description={t("review.desc")}
      toolbar={
        <Toolbar label={t("review.toolbarAria")}>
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
            {t("common.refresh")}
          </Button>
          {selected ? (
            <Button
              variant="primary"
              onClick={controller?.merge?.bind(null, selected)}
              disabled={
                !controller?.merge || selectedDirty || snapshot.pendingAction === "merge"
              }
              loading={snapshot.pendingAction === "merge"}
            >
              {t("review.initiateMerge")}
            </Button>
          ) : null}
        </Toolbar>
      }
    >
      <div className="hive-review-root">
        {actionError ? (
          <output className="hive-review-error" role="alert" aria-live="assertive">
            <strong>{t("review.actionError")}</strong>
            <span>{reviewErrorMessage(actionError, t("common.unknownError"))}</span>
          </output>
        ) : null}

        <div className="hive-review-columns">
          <Panel title={t("review.worktreesTitle")} description={t("review.worktreesDesc")}>
            {snapshot.status === "loading" ? (
              <p className="hive-review-muted">{t("review.loadingWorktrees")}</p>
            ) : null}
            {snapshot.status === "error" && !snapshot.worktrees.length ? (
              <EmptyState
                title={t("review.loadFailedTitle")}
                description={reviewErrorMessage(snapshot.error, t("common.unknownError"))}
              />
            ) : null}
            {snapshot.status !== "loading" && !snapshot.worktrees.length ? (
              <EmptyState
                title={t("review.noWorktreesTitle")}
                description={t("review.noWorktreesDesc")}
              />
            ) : null}
            {snapshot.worktrees.length ? (
              <ul className="hive-review-list" aria-label={t("review.worktreeListAria")}>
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
                          <Badge tone={dirty ? "warning" : "success"}>
                            {dirty ? t("review.dirtyBadge") : t("review.cleanBadge")}
                          </Badge>
                        </span>
                        <span className="hive-review-worktree-id">{worktree.id}</span>
                        <span className="hive-review-worktree-path">
                          {worktree.path || t("review.pathMissing")}
                        </span>
                      </button>
                    </li>
                  );
                })}
              </ul>
            ) : null}
          </Panel>

          <div className="hive-review-main">
            <Panel
              title={
                selected
                  ? t("review.statusTitlePrefix", { label: worktreeLabel(selected) })
                  : t("review.statusDefaultTitle")
              }
              description={
                selected
                  ? worktreeStatusLabel(selected, snapshot.worktreeStatus)
                  : t("review.statusDefaultDesc")
              }
              actions={
                selected ? (
                  <Badge tone={riskTone[worktreeRisk(selected, snapshot.worktreeStatus)]}>
                    {riskLabel(selected)}
                  </Badge>
                ) : null
              }
            >
              {!selected ? (
                <EmptyState
                  title={t("review.noSelectionTitle")}
                  description={t("review.noSelectionDesc")}
                />
              ) : (
                <>
                  <dl className="hive-review-status">
                    <div>
                      <dt>{t("review.branchLabel")}</dt>
                      <dd>{snapshot.worktreeStatus?.branch ?? selected.branch}</dd>
                    </div>
                    <div>
                      <dt>{t("review.baseRevLabel")}</dt>
                      <dd>{selected.base_revision}</dd>
                    </div>
                    <div>
                      <dt>{t("review.ownerLabel")}</dt>
                      <dd>
                        {selected.id.startsWith("n_")
                          ? selected.id
                          : t("review.nonNodeOwner")}
                      </dd>
                    </div>
                    <div>
                      <dt>{t("review.aheadBehindLabel")}</dt>
                      <dd>
                        {snapshot.worktreeStatus
                          ? `${snapshot.worktreeStatus.ahead} / ${snapshot.worktreeStatus.behind}`
                          : t("common.unknown")}
                      </dd>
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
                    <p className="hive-review-muted">{t("review.noLocalChanges")}</p>
                  )}
                  <Toolbar label={t("review.diffToolbarAria")}>
                    <Button
                      onClick={() => void controller?.loadDiff?.(selected.id)}
                      disabled={!controller?.loadDiff || snapshot.diffLoading}
                      loading={snapshot.diffLoading}
                    >
                      {t("review.loadDiff")}
                    </Button>
                  </Toolbar>
                </>
              )}
            </Panel>

            <Panel
              title={t("review.diffTitle")}
              description={formatDiffHeader(snapshot.diff)}
              actions={
                snapshot.diff?.truncated ? (
                  <Badge tone="warning">{t("review.diffTruncatedBadge")}</Badge>
                ) : null
              }
            >
              {snapshot.diffLoading ? (
                <p className="hive-review-muted">{t("review.loadingDiff")}</p>
              ) : null}
              {snapshot.diffError ? (
                <output className="hive-review-error" role="alert">
                  {reviewErrorMessage(snapshot.diffError, t("review.diffLoadFailed"))}
                </output>
              ) : null}
              {snapshot.diff ? (
                <>
                  <div className="hive-review-diff-header">
                    <span>{t("review.diffFileCount", { count: files.length })}</span>
                    <span className="hive-diff-stats">
                      <span className="hive-diff-stat-add">+{snapshot.diff.stats.additions}</span>
                      {" / "}
                      <span className="hive-diff-stat-del">-{snapshot.diff.stats.deletions}</span>
                    </span>
                  </div>
                  <DiffViewer
                    patch={snapshot.diff.patch}
                    emptyText={t("review.diffEmptyPatch")}
                    ariaLabel={t("review.diffAria")}
                  />
                  {snapshot.diff.truncated ? (
                    <p className="hive-review-warning">{t("review.diffTruncatedWarn")}</p>
                  ) : null}
                </>
              ) : !snapshot.diffLoading && !snapshot.diffError ? (
                <EmptyState
                  title={t("review.noDiffTitle")}
                  description={t("review.noDiffDesc")}
                />
              ) : null}
            </Panel>
          </div>
        </div>

        <Panel title={t("review.mergeTitle")} description={t("review.mergeDesc")}>
          {!snapshot.mergeApproval || !snapshot.mergeApprovalDetail ? (
            <EmptyState title={t("review.noMergeTitle")} description={t("review.noMergeDesc")} />
          ) : (
            <div className="hive-review-merge">
              {merge ? (
                <dl className="hive-review-meta">
                  <div>
                    <dt>{t("review.targetRefLabel")}</dt>
                    <dd>{merge.targetRef}</dd>
                  </div>
                  <div>
                    <dt>{t("review.baseRevLabel")}</dt>
                    <dd>{merge.baseRevision}</dd>
                  </div>
                  <div>
                    <dt>{t("review.conflictPathsLabel")}</dt>
                    <dd>
                      {merge.conflictPaths.length
                        ? merge.conflictPaths.join(", ")
                        : t("common.none")}
                    </dd>
                  </div>
                </dl>
              ) : null}
              <div className="hive-review-approval-wrap">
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
                <p className="hive-review-arguments">
                  {snapshot.mergeApprovalDetail.arguments_preview.trim()
                    ? redactReviewText(snapshot.mergeApprovalDetail.arguments_preview)
                    : t("review.argsPreviewEmpty")}
                </p>
              </div>
              {snapshot.mergeApprovalDetail.diff ? (
                <p className="hive-review-muted">
                  {t("review.approvalDiffPrefix", {
                    header: formatDiffHeader(snapshot.mergeApprovalDetail.diff),
                  })}
                </p>
              ) : (
                <p className="hive-review-warning">{t("review.noApprovalDiff")}</p>
              )}
              {snapshot.mergeOutcome ? <MergeOutcomeView outcome={snapshot.mergeOutcome} /> : null}
            </div>
          )}
        </Panel>
      </div>
    </WorkspaceLayout>
  );
}

function MergeOutcomeView({
  outcome,
}: {
  outcome: NonNullable<ReviewSnapshot["mergeOutcome"]>;
}) {
  const { t } = useI18n();
  if (outcome.status === "merged") {
    return (
      <p className="hive-review-muted">
        {t("review.mergedCommit", { commit: outcome.commit })}
      </p>
    );
  }
  if (outcome.status === "conflicts") {
    return (
      <div className="hive-review-error">
        <strong>{t("review.mergeConflicts")}</strong>
        <span>{outcome.paths.join(", ")}</span>
      </div>
    );
  }
  return (
    <div className="hive-review-error">
      <strong>{t("review.mergeFailed")}</strong>
      <span>
        {outcome.code}: {outcome.message}
      </span>
    </div>
  );
}
