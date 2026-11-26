import React from "react";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { Panel } from "./Panel";

export type ApprovalCardProps = {
  id: string;
  toolName: string;
  state: string;
  createdAt: string;
  expiresAt: string;
  requestedBy?: string;
  onApprove?: () => void;
  onReject?: () => void;
  disabled?: boolean;
};

export function ApprovalCard({
  id,
  toolName,
  state,
  createdAt,
  expiresAt,
  requestedBy,
  onApprove,
  onReject,
  disabled = false,
}: ApprovalCardProps) {
  return (
    <Panel
      title={`审批：${toolName}`}
      description={`请求 ${id}`}
      actions={<Badge tone={state === "pending" ? "warning" : "neutral"}>{state}</Badge>}
    >
      <dl className="hive-approval-meta">
        <div>
          <dt>创建时间</dt>
          <dd>{createdAt}</dd>
        </div>
        <div>
          <dt>过期时间</dt>
          <dd>{expiresAt}</dd>
        </div>
        {requestedBy ? (
          <div>
            <dt>发起方</dt>
            <dd>{requestedBy}</dd>
          </div>
        ) : null}
      </dl>
      {onApprove || onReject ? (
        <div className="hive-toolbar" role="toolbar" aria-label={`审批操作 ${id}`}>
          {onApprove ? (
            <Button variant="primary" onClick={onApprove} disabled={disabled}>
              批准
            </Button>
          ) : null}
          {onReject ? (
            <Button variant="danger" onClick={onReject} disabled={disabled}>
              拒绝
            </Button>
          ) : null}
        </div>
      ) : null}
    </Panel>
  );
}
