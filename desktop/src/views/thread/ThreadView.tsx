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
import {
  buildTimelineItems,
  missionApprovals,
  threadStatusLabel,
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

  const stateLabel = threadStatusLabel({ mission, status, connection, error });

  return (
    <WorkspaceLayout
      mode="thread"
      title={mission?.title ?? "Mission 时间线"}
      description={mission?.goal ?? "等待 Mission 数据"}
      toolbar={
        <Toolbar label="Mission 时间线操作">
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
          <Button onClick={actions.refresh}>刷新</Button>
        </Toolbar>
      }
    >
      <div className="hive-thread-layout">
        <div
          ref={scrollRef}
          className="hive-thread-scroll"
          tabIndex={0}
          role="region"
          aria-label="对话记录"
          onScroll={onScroll}
        >
          {status === "loading" && !transcript ? (
            <p role="status" className="hive-thread-muted">
              正在加载 Mission 时间线…
            </p>
          ) : null}
          {error ? (
            <p role="alert" className="hive-thread-error">
              {error.message}
              <Button onClick={actions.refresh}>重试</Button>
            </p>
          ) : null}
          {!error && !items.length && status !== "loading" ? (
            <EmptyState
              title="暂无对话"
              description="Mission 尚无用户消息或 assistant turn。"
            />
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
                加载更早 turn
              </Button>
            </div>
          ) : null}
          <div ref={bottomRef} aria-hidden="true" />
        </div>
        <aside className="hive-thread-side" aria-label="审批与状态">
          <Panel title="实时状态" description="delta 与 transcript 重拉状态">
            <dl className="hive-thread-meta">
              <div>
                <dt>连接</dt>
                <dd>{stateLabel}</dd>
              </div>
              <div>
                <dt>Turn 数</dt>
                <dd>{transcript?.turns.length ?? 0}</dd>
              </div>
              <div>
                <dt>分页</dt>
                <dd>{hasMore ? "还有更早 turn" : "已到底"}</dd>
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
            <Panel title="审批" description="当前 Mission 暂无审批请求">
              <p className="hive-thread-muted">无</p>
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
  if (item.kind === "user") {
    return (
      <li className="hive-thread-user">
        <span className="hive-thread-role">user</span>
        <p>{item.message.content}</p>
        <time dateTime={item.message.created_at}>{item.message.created_at}</time>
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
        <span className="hive-thread-role">assistant</span>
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
        <p className="hive-thread-muted">等待 assistant 输出…</p>
      )}
      {tools.length ? (
        <ul className="hive-thread-tools" aria-label="工具调用">
          {tools.map((tool) => (
            <li key={tool.id} className="hive-thread-tool">
              <Badge
                tone={tool.status === "running" ? "busy" : "info"}
              >
                {tool.name}
              </Badge>
              <span>{tool.status}</span>
              <span className="hive-thread-tool-summary">{tool.summary}</span>
              {tool.truncated ? <Badge tone="warning">truncated</Badge> : null}
            </li>
          ))}
        </ul>
      ) : null}
      {streamError ? (
        <p role="alert" className="hive-thread-error">
          {streamError.message ?? "实时流错误"}
        </p>
      ) : null}
    </li>
  );
}
