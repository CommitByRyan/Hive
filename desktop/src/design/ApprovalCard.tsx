import React from "react";
import { useI18n } from "../i18n";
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
  const { t } = useI18n();
  return (
    <Panel
      title={t("approval.title", { tool: toolName })}
      description={t("approval.requestDesc", { id })}
      actions={<Badge tone={state === "pending" ? "warning" : "neutral"}>{state}</Badge>}
    >
      <dl className="hive-approval-meta">
        <div>
          <dt>{t("approval.createdAt")}</dt>
          <dd>{createdAt}</dd>
        </div>
        <div>
          <dt>{t("approval.expiresAt")}</dt>
          <dd>{expiresAt}</dd>
        </div>
        {requestedBy ? (
          <div>
            <dt>{t("approval.requestedBy")}</dt>
            <dd>{requestedBy}</dd>
          </div>
        ) : null}
      </dl>
      {onApprove || onReject ? (
        <div
          className="hive-toolbar"
          role="toolbar"
          aria-label={t("approval.toolbarAria", { id })}
        >
          {onApprove ? (
            <Button variant="primary" onClick={onApprove} disabled={disabled}>
              {t("common.approve")}
            </Button>
          ) : null}
          {onReject ? (
            <Button variant="danger" onClick={onReject} disabled={disabled}>
              {t("common.reject")}
            </Button>
          ) : null}
        </div>
      ) : null}
    </Panel>
  );
}
