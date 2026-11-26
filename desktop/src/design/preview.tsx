import React from "react";
import "./design.css";
import { ApprovalCard } from "./ApprovalCard";
import { AppShell } from "./AppShell";
import { Badge } from "./Badge";
import { Button } from "./Button";
import { EmptyState } from "./EmptyState";
import { IconButton } from "./IconButton";
import { List } from "./List";
import { Panel } from "./Panel";
import { Sidebar } from "./Sidebar";
import { StatusDot } from "./StatusDot";
import { Tabs } from "./Tabs";
import { Toolbar } from "./Toolbar";
import { WorkspaceLayout } from "./WorkspaceLayout";
import {
  approvalStatuses,
  missionStatuses,
  nodeStatuses,
  runStatuses,
  statusColor,
} from "./tokens";

function StatusStrip() {
  return (
    <div className="hive-preview-grid">
      <Panel title="Mission 状态" description="与契约 §2.1 枚举一一对应">
        <List
          items={missionStatuses.map((status) => ({
            id: `mission-${status}`,
            label: status,
            leading: <StatusDot color={statusColor.mission[status]} label={status} />,
          }))}
        />
      </Panel>
      <Panel title="Node 状态" description="覆盖 waiting_approval 与 needs_recovery">
        <List
          items={nodeStatuses.map((status) => ({
            id: `node-${status}`,
            label: status,
            leading: <StatusDot color={statusColor.node[status]} label={status} />,
          }))}
        />
      </Panel>
      <Panel title="Run 状态">
        <List
          items={runStatuses.map((status) => ({
            id: `run-${status}`,
            label: status,
            leading: <StatusDot color={statusColor.run[status]} label={status} />,
          }))}
        />
      </Panel>
      <Panel title="Approval 状态">
        <List
          items={approvalStatuses.map((status) => ({
            id: `approval-${status}`,
            label: status,
            leading: <StatusDot color={statusColor.approval[status]} label={status} />,
          }))}
        />
      </Panel>
    </div>
  );
}

export function DesignPreview() {
  const [selectedMode, setSelectedMode] = React.useState<"thread" | "plan" | "review">("thread");
  const modeItems = [
    { id: "thread", label: "Thread", description: "Mission 时间线骨架" },
    { id: "plan", label: "Plan", description: "DAG / Agent 骨架" },
    { id: "review", label: "Review", description: "diff / worktree / 审批骨架" },
  ] as const;

  return (
    <AppShell
      header={
        <Toolbar label="设计系统预览导航">
          <Button
            variant="primary"
            onClick={() => setSelectedMode("thread")}
            selected={selectedMode === "thread"}
          >
            Thread
          </Button>
          <Button onClick={() => setSelectedMode("plan")} selected={selectedMode === "plan"}>
            Plan
          </Button>
          <Button onClick={() => setSelectedMode("review")} selected={selectedMode === "review"}>
            Review
          </Button>
          <Badge tone="info">F02 design tokens</Badge>
        </Toolbar>
      }
      sidebar={
        <Sidebar
          title="设计系统"
          items={modeItems.map((item) => ({
            id: item.id,
            href: `#/preview/${item.id}`,
            label: item.label,
            current: item.id === selectedMode,
          }))}
        />
      }
    >
      <WorkspaceLayout
        mode={selectedMode}
        title={modeItems.find((item) => item.id === selectedMode)?.label ?? "Thread"}
        description={
          modeItems.find((item) => item.id === selectedMode)?.description ?? "设计系统骨架"
        }
        toolbar={
          <Toolbar label="示例操作">
            <Button variant="primary" onClick={() => undefined}>
              主操作
            </Button>
            <Button disabled>禁用</Button>
            <Button loading>加载中</Button>
            <IconButton aria-label="刷新" onClick={() => undefined}>
              R
            </IconButton>
          </Toolbar>
        }
      >
        <StatusStrip />
        <div className="hive-preview-grid">
          <Panel
            title="组件状态"
            description="按钮、图标按钮、徽标、空状态与焦点可见"
            actions={<Badge tone="busy">busy</Badge>}
          >
            <Tabs
              items={[
                {
                  id: "states",
                  label: "状态",
                  content: (
                    <div className="hive-preview-grid">
                      <div className="hive-toolbar" role="toolbar" aria-label="按钮状态">
                        <Button selected>选中</Button>
                        <Button variant="ghost">幽灵</Button>
                        <Button variant="danger">危险</Button>
                        <IconButton aria-label="加载中示例" loading>
                          …
                        </IconButton>
                      </div>
                      <EmptyState
                        title="暂无数据"
                        description="这是设计系统空状态示例，不读取业务数据。"
                      />
                    </div>
                  ),
                },
                {
                  id: "approval",
                  label: "审批",
                  content: (
                    <ApprovalCard
                      id="ap_preview"
                      toolName="fs.write"
                      state="pending"
                      createdAt="2026-11-26 10:00:00"
                      expiresAt="2026-11-26 10:10:00"
                      requestedBy="node preview"
                      onApprove={() => undefined}
                      onReject={() => undefined}
                    />
                  ),
                },
              ]}
            />
          </Panel>
          <Panel title="Token 参考" description="颜色、字号、间距、圆角、阴影与动效">
            <List
              items={[
                { id: "color", label: "颜色：canvas / surface / semantic status" },
                { id: "type", label: "字号：xs / sm / md / lg / xl" },
                { id: "space", label: "间距：2 / 4 / 8 / 12 / 16 / 24 / 32 px" },
                { id: "radius", label: "圆角：4 / 6 / 10 / pill" },
                { id: "shadow", label: "阴影：flat / raised / overlay" },
                { id: "motion", label: "动效：80 / 160ms，支持 reduced motion" },
              ]}
            />
          </Panel>
        </div>
      </WorkspaceLayout>
    </AppShell>
  );
}
