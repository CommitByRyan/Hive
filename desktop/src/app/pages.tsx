import React from "react";
import {
  HiveApiClient,
  describeError,
  type ApprovalDetail,
  type ApprovalSummary,
  type DataSnapshot,
  type EventEnvelope,
  type MergeOutcome,
  type ModelCapability,
  type StoreError,
  type Worktree,
  type WorktreeDiff,
  type WorktreeStatus,
} from "../data";
import { Button, EmptyState, Panel } from "../design";
import { useI18n } from "../i18n";
import { PlanView, type PlanControl, type PlanStepMeta } from "../views/plan";
import {
  ReviewView,
  type ReviewAction,
  type ReviewController,
  type ReviewSnapshot,
  type ReviewStatus,
} from "../views/review";
import { SettingsView } from "../views/settings/SettingsView";
import type {
  SettingsActions,
  SettingsSnapshot,
  SettingsStatus,
} from "../views/settings/types";
import { ThreadView, type ThreadActions } from "../views/thread/ThreadView";

export const ThreadPage = React.memo(function ThreadPage({
  snapshot,
  loadingOlder,
  actions,
  actionError,
  onPostMessage,
  posting,
}: {
  snapshot: DataSnapshot;
  loadingOlder: boolean;
  actions: ThreadActions;
  actionError: string | null;
  onPostMessage: (content: string) => void;
  posting: boolean;
}) {
  const { t } = useI18n();
  const mission = snapshot.mission;
  return (
    <div className="hive-thread-page">
      <ThreadView
        mission={mission}
        transcript={snapshot.transcript}
        deltaFrames={snapshot.deltaFrames}
        deltaText={snapshot.deltaText}
        approvals={snapshot.approvals}
        status={snapshot.status}
        connection={snapshot.connection}
        error={snapshot.error}
        hasMore={snapshot.transcript?.has_more ?? false}
        loadingOlder={loadingOlder}
        actions={actions}
      />
      {mission ? (
        <MessageComposer onSubmit={onPostMessage} pending={posting} error={actionError} />
      ) : (
        <Panel
          className="hive-composer-dock"
          title={t("thread.composerTitle")}
          description={t("thread.composerDescNoMission")}
        >
          <p className="hive-app-muted">{t("thread.composerNoMission")}</p>
        </Panel>
      )}
    </div>
  );
});

const MessageComposer = React.memo(function MessageComposer({
  onSubmit,
  pending,
  error,
}: {
  onSubmit: (content: string) => void;
  pending: boolean;
  error: string | null;
}) {
  const { t } = useI18n();
  const [content, setContent] = React.useState("");
  const submit = (event: React.FormEvent) => {
    event.preventDefault();
    const value = content.trim();
    if (!value || pending) {
      return;
    }
    onSubmit(value);
    setContent("");
  };
  return (
    <Panel
      className="hive-composer-dock"
      title={t("thread.composerTitle")}
      description={t("thread.composerDesc")}
    >
      <form className="hive-composer" onSubmit={submit}>
        <textarea
          value={content}
          onChange={(event) => setContent(event.target.value)}
          rows={3}
          placeholder={t("thread.composerPlaceholder")}
          disabled={pending}
        />
        <div className="hive-composer-actions">
          <Button type="submit" variant="primary" loading={pending} disabled={!content.trim()}>
            {t("thread.composerSend")}
          </Button>
        </div>
      </form>
      {error ? (
        <p className="hive-app-error" role="alert">
          {error}
        </p>
      ) : null}
    </Panel>
  );
});

function planStepsFromEvents(events: EventEnvelope[]): PlanStepMeta[] {
  const latest = events
    .filter((event) => event.kind === "plan.created" || event.kind === "plan.revised")
    .sort((left, right) => right.seq - left.seq)[0];
  const raw = latest?.payload?.steps;
  if (!Array.isArray(raw)) {
    return [];
  }
  const steps: PlanStepMeta[] = [];
  for (const item of raw) {
    if (!item || typeof item !== "object") {
      continue;
    }
    const record = item as Record<string, unknown>;
    if (typeof record.node_id !== "string") {
      continue;
    }
    steps.push({
      node_id: record.node_id,
      title: typeof record.title === "string" ? record.title : undefined,
      agent: typeof record.agent === "string" ? record.agent : undefined,
      model: typeof record.model === "string" ? record.model : undefined,
      objective: typeof record.objective === "string" ? record.objective : undefined,
      depends_on: Array.isArray(record.depends_on)
        ? record.depends_on.filter((value): value is string => typeof value === "string")
        : undefined,
    });
  }
  return steps;
}

export const PlanPage = React.memo(function PlanPage({
  snapshot,
  control,
}: {
  snapshot: DataSnapshot;
  control: PlanControl;
}) {
  const steps = React.useMemo(() => planStepsFromEvents(snapshot.events), [snapshot.events]);
  const approvals = React.useMemo(() => {
    const missionId = snapshot.mission?.id;
    return Object.values(snapshot.approvals).filter(
      (approval) => !missionId || approval.mission_id === missionId,
    );
  }, [snapshot.approvals, snapshot.mission]);

  return (
    <PlanView
      mission={snapshot.mission}
      runs={snapshot.runs}
      nodes={snapshot.nodes}
      steps={steps}
      events={snapshot.events}
      approvals={approvals}
      status={snapshot.status}
      error={snapshot.error}
      onControl={control}
    />
  );
});

export function ReviewPage({ client }: { client: HiveApiClient | null }) {
  const { t } = useI18n();
  const [status, setStatus] = React.useState<ReviewStatus>("idle");
  const [error, setError] = React.useState<StoreError | null>(null);
  const [worktrees, setWorktrees] = React.useState<Worktree[]>([]);
  const [selectedWorktreeId, setSelectedWorktreeId] = React.useState<string | null>(null);
  const [worktreeStatus, setWorktreeStatus] = React.useState<WorktreeStatus | null>(null);
  const [statusError, setStatusError] = React.useState<StoreError | null>(null);
  const [diff, setDiff] = React.useState<WorktreeDiff | null>(null);
  const [diffError, setDiffError] = React.useState<StoreError | null>(null);
  const [diffLoading, setDiffLoading] = React.useState(false);
  const [mergeApproval, setMergeApproval] = React.useState<ApprovalSummary | null>(null);
  const [mergeApprovalDetail, setMergeApprovalDetail] = React.useState<ApprovalDetail | null>(null);
  const [mergeError, setMergeError] = React.useState<StoreError | null>(null);
  const [mergeOutcome, setMergeOutcome] = React.useState<MergeOutcome | null>(null);
  const [pendingAction, setPendingAction] = React.useState<ReviewAction | null>(null);

  const refresh = React.useCallback(async () => {
    if (!client) {
      return;
    }
    setPendingAction("refresh");
    setStatus("loading");
    setError(null);
    try {
      const result = await client.listWorktrees();
      setWorktrees(result.worktrees);
      setStatus("ready");
    } catch (caught) {
      setError(describeError(caught));
      setStatus("error");
    } finally {
      setPendingAction(null);
    }
  }, [client]);

  React.useEffect(() => {
    void refresh();
  }, [refresh]);

  const selectWorktree = React.useCallback(
    (worktreeId: string | null) => {
      setSelectedWorktreeId(worktreeId);
      setWorktreeStatus(null);
      setStatusError(null);
      setDiff(null);
      setDiffError(null);
      setMergeApproval(null);
      setMergeApprovalDetail(null);
      setMergeOutcome(null);
      setMergeError(null);
      if (!worktreeId || !client) {
        return;
      }
      setPendingAction("selectWorktree");
      void client
        .worktreeStatus(worktreeId)
        .then((value) => setWorktreeStatus(value))
        .catch((caught: unknown) => setStatusError(describeError(caught)))
        .finally(() => setPendingAction(null));
    },
    [client],
  );

  const loadDiff = React.useCallback(
    (worktreeId: string, path?: string, base?: string) => {
      if (!client) {
        return;
      }
      setDiffLoading(true);
      setDiffError(null);
      void client
        .worktreeDiff(worktreeId, { path, base })
        .then((value) => setDiff(value))
        .catch((caught: unknown) => setDiffError(describeError(caught)))
        .finally(() => setDiffLoading(false));
    },
    [client],
  );

  const merge = React.useCallback(
    (worktree: Worktree) => {
      if (!client) {
        return;
      }
      setPendingAction("merge");
      setMergeError(null);
      setMergeOutcome(null);
      void client
        .mergeWorktree(worktree.id)
        .then(async (result) => {
          setMergeApproval(result.approval);
          setMergeApprovalDetail(await client.getApproval(result.approval.id));
        })
        .catch((caught: unknown) => setMergeError(describeError(caught)))
        .finally(() => setPendingAction(null));
    },
    [client],
  );

  const approve = React.useCallback(
    (approval: ApprovalDetail) => {
      if (!client) {
        return;
      }
      setPendingAction("approve");
      setMergeError(null);
      void client
        .applyMerge(approval.id)
        .then(async (result) => {
          setMergeOutcome(result.merge ?? null);
          setMergeApproval(result.approval);
          setMergeApprovalDetail(await client.getApproval(result.approval.id));
          const updated = await client.listWorktrees();
          setWorktrees(updated.worktrees);
        })
        .catch((caught: unknown) => setMergeError(describeError(caught)))
        .finally(() => setPendingAction(null));
    },
    [client],
  );

  const reject = React.useCallback(
    (approval: ApprovalDetail) => {
      if (!client) {
        return;
      }
      setPendingAction("reject");
      setMergeError(null);
      void client
        .decideApproval(approval.id, "reject")
        .then(async (result) => {
          setMergeApproval(result.approval);
          setMergeApprovalDetail(await client.getApproval(result.approval.id));
        })
        .catch((caught: unknown) => setMergeError(describeError(caught)))
        .finally(() => setPendingAction(null));
    },
    [client],
  );

  if (!client) {
    return (
      <Panel title={t("review.title")} description={t("review.notConnectedDesc")}>
        <EmptyState
          title={t("common.notConnectedTitle")}
          description={t("review.notConnectedBody")}
        />
      </Panel>
    );
  }

  const snapshot: ReviewSnapshot = {
    status,
    error,
    worktrees,
    selectedWorktreeId,
    worktreeStatus,
    statusError,
    diff,
    diffError,
    diffLoading,
    mergeApproval,
    mergeApprovalDetail,
    mergeError,
    mergeOutcome,
    pendingAction,
  };
  const controller: ReviewController = {
    refresh,
    selectWorktree,
    loadDiff,
    merge,
    approve,
    reject,
  };

  return <ReviewView snapshot={snapshot} controller={controller} />;
}

export function SettingsPage({
  client,
  models,
  modelsStatus,
  modelsError,
  snapshot,
  actions,
  saving,
  resetting,
}: {
  client: HiveApiClient | null;
  models: ModelCapability[];
  modelsStatus: SettingsStatus;
  modelsError: string | null;
  snapshot: SettingsSnapshot | undefined;
  actions: SettingsActions;
  saving: boolean;
  resetting: boolean;
}) {
  const { t } = useI18n();
  if (!client) {
    return (
      <Panel title={t("settings.title")} description={t("settings.notConnectedDesc")}>
        <EmptyState
          title={t("common.notConnectedTitle")}
          description={t("settings.notConnectedBody")}
        />
      </Panel>
    );
  }
  return (
    <SettingsView
      models={models}
      status={modelsStatus}
      error={modelsError}
      snapshot={snapshot}
      saving={saving}
      resetting={resetting}
      actions={actions}
    />
  );
}
