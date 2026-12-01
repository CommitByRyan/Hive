import React from "react";
import type {
  AgentDelta,
  ApprovalSummary,
  Mission,
  TranscriptResponse,
  TranscriptTurn,
} from "../../data/types";
import {
  ApprovalCard,
  Badge,
  Button,
  EmptyState,
  Panel,
  StatusDot,
  Toolbar,
  WorkspaceLayout,
  statusColor,
} from "../../design";
import "../../design/design.css";
import { useI18n } from "../../i18n";
import {
  buildTimelineItems,
  missionApprovals,
  toolDisplays,
  type ThreadState,
  type TimelineItem,
} from "./timeline";
import "./thread.css";

const NEAR_BOTTOM_PX = 96;

export type ThreadActions = {
  loadMore: () => void;
  refresh: () => void;
  approve?: (approval: ApprovalSummary) => void;
  reject?: (approval: ApprovalSummary) => void;
};

export type ThreadViewProps = {
  mission: Mission | null;
  transcript: TranscriptResponse | null;
  deltaFrames: Record<string, AgentDelta[]>;
  deltaText: Record<string, string>;
  approvals: Record<string, ApprovalSummary>;
  status: ThreadState["status"];
  connection: ThreadState["connection"];
  error: ThreadState["error"];
  hasMore: boolean;
  loadingOlder: boolean;
  actions: ThreadActions;
};

export function ThreadView({
  mission,
  transcript,
  deltaFrames,
  deltaText,
  approvals,
  status,
  connection,
  error,
  hasMore,
  loadingOlder,
  actions,
}: ThreadViewProps) {
  const { t } = useI18n();
  const scrollRef = React.useRef<HTMLDivElement | null>(null);
  const bottomRef = React.useRef<HTMLDivElement | null>(null);
  const lastItemKeyRef = React.useRef<string | null>(null);
  const [follow, setFollow] = React.useState(true);

  const items = React.useMemo(
    () => buildTimelineItems(transcript, deltaText),
    [transcript, deltaText],
  );
  const missionApprovalList = React.useMemo(
    () => (mission ? missionApprovals(approvals, mission.id) : []),
    [approvals, mission],
  );
  const lastKey = items.at(-1)?.key ?? null;

  const onScroll = React.useCallback(() => {
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const nextNearBottom =
      element.scrollHeight - element.scrollTop - element.clientHeight < NEAR_BOTTOM_PX;
    setFollow(nextNearBottom);
  }, []);

  React.useEffect(() => {
    const element = scrollRef.current;
    if (!element) {
      return;
    }
    const restoreHeight = element.scrollHeight;
    const restoreTop = element.scrollTop;
    return () => {
      const nextHeight = element.scrollHeight;
      element.scrollTop = restoreTop + Math.max(0, nextHeight - restoreHeight);
    };
  }, [hasMore]);

  React.useEffect(() => {
    if (!follow || lastKey === lastItemKeyRef.current) {
      return;
    }
    lastItemKeyRef.current = lastKey;
    bottomRef.current?.scrollIntoView({ block: "end" });
  }, [follow, lastKey]);

  const stateLabel =
    status === "error" || error
      ? t("thread.statusError")
      : connection === "connecting"
        ? t("thread.statusConnecting")
        : connection === "open"
          ? t("thread.statusOpen")
          : connection === "reconnecting"
            ? t("thread.statusReconnecting")
            : t("thread.statusDisconnected");

  return (
    <WorkspaceLayout
      mode="thread"
      title={mission?.title ?? t("thread.defaultTitle")}
      description={mission?.goal ?? t("thread.defaultDesc")}
      toolbar={
        <Toolbar label={t("thread.toolbarAria")}>
          <StatusDot
            color={
              error || status === "error"
                ? "var(--hive-color-danger)"
                : connection === "open"
                  ? "var(--hive-color-success)"
                  : "var(--hive-color-amber)"
            }
            label={stateLabel}
          />
          {mission ? (
            <StatusDot color={statusColor.mission[mission.state]} label={mission.state} />
          ) : null}
          <Button onClick={actions.refresh}>{t("common.refresh")}</Button>
        </Toolbar>
      }
    >
      <div className="hive-thread-layout">
        <div
          ref={scrollRef}
          className="hive-thread-scroll"
          tabIndex={0}
          role="region"
          aria-label={t("thread.regionAria")}
          onScroll={onScroll}
        >
          {status === "loading" && !transcript ? (
            <p role="status" className="hive-thread-muted">
              {t("thread.loading")}
            </p>
          ) : null}
          {error ? (
            <p role="alert" className="hive-thread-error">
              <span>{error.message}</span>
              <Button onClick={actions.refresh}>{t("common.retry")}</Button>
            </p>
          ) : null}
          {!error && !items.length && status !== "loading" ? (
            <EmptyState title={t("thread.emptyTitle")} description={t("thread.emptyDesc")} />
          ) : null}
          <ol className="hive-thread-list">
            {items.map((item) => (
              <TimelineRow
                key={item.key}
                item={item}
                frames={deltaFrames[item.kind === "turn" ? item.turn.turn_id : ""]}
              />
            ))}
          </ol>
          {hasMore ? (
            <div className="hive-thread-more">
              <Button onClick={actions.loadMore} loading={loadingOlder}>
                {t("thread.loadMore")}
              </Button>
            </div>
          ) : null}
          <div ref={bottomRef} aria-hidden="true" />
        </div>
        <aside className="hive-thread-side" aria-label={t("thread.sideAria")}>
          <Panel title={t("thread.liveTitle")} description={t("thread.liveDesc")}>
            <dl className="hive-thread-meta">
              <div>
                <dt>{t("thread.connLabel")}</dt>
                <dd>{stateLabel}</dd>
              </div>
              <div>
                <dt>{t("thread.turnCountLabel")}</dt>
                <dd>{transcript?.turns.length ?? 0}</dd>
              </div>
              <div>
                <dt>{t("thread.pagingLabel")}</dt>
                <dd>{hasMore ? t("thread.pagingHasMore") : t("thread.pagingAtEnd")}</dd>
              </div>
            </dl>
          </Panel>
          {missionApprovalList.length ? (
            missionApprovalList.map((approval) => (
              <ApprovalCard
                key={approval.id}
                id={approval.id}
                toolName={approval.tool_name}
                state={approval.state}
                createdAt={approval.created_at}
                expiresAt={approval.expires_at}
                requestedBy={approval.node_id}
                onApprove={actions.approve?.bind(null, approval)}
                onReject={actions.reject?.bind(null, approval)}
                disabled={approval.state !== "pending"}
              />
            ))
          ) : (
            <Panel
              title={t("thread.approvalPanelTitle")}
              description={t("thread.approvalPanelDesc")}
            >
              <p className="hive-thread-muted">{t("common.none")}</p>
            </Panel>
          )}
        </aside>
      </div>
    </WorkspaceLayout>
  );
}

function TimelineRow({
  item,
  frames,
}: {
  item: TimelineItem;
  frames: AgentDelta[] | undefined;
}) {
  const { t } = useI18n();
  if (item.kind === "user") {
    return (
      <li className="hive-thread-user">
        <header className="hive-thread-turn-header">
          <span className="hive-thread-role">{t("thread.roleUser")}</span>
          <time dateTime={item.message.created_at}>{item.message.created_at}</time>
        </header>
        <p>{item.message.content}</p>
      </li>
    );
  }
  return <AssistantTurn turn={item.turn} ephemeralText={item.ephemeralText} frames={frames} />;
}

function AssistantTurn({
  turn,
  ephemeralText,
  frames,
}: {
  turn: TranscriptTurn;
  ephemeralText: string | null;
  frames: AgentDelta[] | undefined;
}) {
  const { t } = useI18n();
  const text =
    ephemeralText ??
    turn.messages.find((message) => message.kind === "text")?.content ??
    "";
  const tools = toolDisplays(turn, frames);
  const streamError = (frames ?? [])
    .filter((frame) => frame.kind === "error")
    .at(-1);

  return (
    <li className="hive-thread-assistant">
      <header className="hive-thread-turn-header">
        <span className="hive-thread-role">{t("thread.roleAssistant")}</span>
        <span className="hive-thread-model">{turn.model}</span>
        <Badge
          tone={
            turn.state === "completed"
              ? "success"
              : turn.state === "failed"
                ? "danger"
                : "busy"
          }
        >
          {turn.state}
        </Badge>
        <time dateTime={new Date(turn.created_at_ms).toISOString()}>
          {new Date(turn.created_at_ms).toISOString()}
        </time>
      </header>
      {text ? (
        <p className="hive-thread-text">
          {text}
          {ephemeralText !== null && turn.state === "started" ? (
            <span aria-hidden="true" className="hive-thread-caret" />
          ) : null}
        </p>
      ) : (
        <p className="hive-thread-muted">{t("thread.waitingOutput")}</p>
      )}
      {tools.length ? (
        <ul className="hive-thread-tools" aria-label={t("thread.toolsAria")}>
          {tools.map((tool) => (
            <li key={tool.id} className="hive-thread-tool">
              <Badge tone={tool.status === "running" ? "busy" : "info"}>{tool.name}</Badge>
              <span className="hive-thread-tool-status">{tool.status}</span>
              <span className="hive-thread-tool-summary">
                {tool.summary === "参数已脱敏" ? t("thread.toolRedacted") : tool.summary}
              </span>
              {tool.truncated ? <Badge tone="warning">{t("thread.truncated")}</Badge> : null}
            </li>
          ))}
        </ul>
      ) : null}
      {streamError ? (
        <p role="alert" className="hive-thread-error">
          {streamError.message ?? t("thread.streamError")}
        </p>
      ) : null}
    </li>
  );
}
