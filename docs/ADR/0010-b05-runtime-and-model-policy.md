# ADR 0010：B05 Server 运行时收口与模型策略前置

- 状态：accepted
- 日期：2026-11-25
- 输入：`docs/design/B05-server-runtime.md`、`docs/PROTOCOL.md`、`docs/desktop/WHITEBOARD.md`、H00 裁决
- 影响：新建 `crates/hive-planner`（B06 后由 B05 使用）；`hive-server`；必要时 `hive-runtime` / `hive-llm` / `hive-agent`；`hive-store` 仅追加方法，不改 schema/迁移

## 背景

B05D 设计确认：`hive-server` 目前只提供 HTTP/SSE 边界，不驱动 `ThreadedExecutor`，`delta_tx` 没有服务进程内的生产者；`POST /api/missions` 只创建 Mission 与 `mission.created`，没有 goal→Plan 的规划器。桌面端要得到真实的 Mission 时间线与 DAG，必须补齐执行运行时。

同时实测发现两个必须先处理的前置缺口：

1. `hive-server` 启动时使用 `ModelCatalog::new()`，真实目录为空；`GET /api/models` 与 `/ready` 不能代表 Magpie 目录已就绪。
2. `ChatRequest` / `AgentSpec` / `NodeSpec` 没有 reasoning effort 字段，F07 的模型强度选择无法传到 provider。Magpie 实测 `qoder-cn/hmodel`（HungerG）只有 `low/high/max`，没有 `xhigh`。

因此 B05 不能直接开工，先插入 **B06 Model Policy / reasoning effort**。

## 决策

### D1 批准 B05D 设计作为实现蓝本

接受 `docs/design/B05-server-runtime.md` 的总体方案：`spawn_blocking` 驱动 `ThreadedExecutor` + `WorkerAgentExecutor`；Mission 自动启动；pause 为 node 边界协作式；cancel 使用 `CancellationToken`；重启复用 `run_startup_recovery`；delta 经 `with_delta_sink → publish_delta`；`agent_messages` 写入幂等化。

### D2 新建 `hive-planner`

批准新建 `crates/hive-planner`，负责 goal→Plan 与 planner 输出校验/降级。依赖 `hive-llm` + `hive-runtime`；不得依赖 HTTP、store、SQLite 或 server 状态。角色目录可以放 planner 内部的显式常量，后续再抽配置。

### D3 扩展 Plan 事件 payload，兼容旧字段

`plan.created` / `plan.revised` 保留既有 `{plan_id, nodes:[{node_id,deps[]}]}`，并允许追加：

```json
{
  "steps": [
    {
      "node_id": "n_...",
      "title": "≤80 chars",
      "agent": "scout|builder|scribe|critic|operator",
      "model": "qoder-cn/hmodel",
      "objective": "≤1200 chars",
      "depends_on": ["n_..."],
      "retry_budget": 3,
      "workspace_root": null
    }
  ],
  "usage": {
    "prompt_tokens": 0,
    "completion_tokens": 0,
    "total_tokens": 0,
    "requests": 1
  }
}
```

事件 `schema_version` 不变；新字段全部可选。`plan.degraded` 允许追加：

```json
{"reason": "planner_error|invalid_json|invalid_plan|budget_exceeded", "fallback": "linear4|operator"}
```

`steps[]` 是恢复与 UI 的只读投影，不改变 `nodes` 表的既有字段；旧事件缺 `steps[]` 时不得猜测角色或模型。

### D4 Mission 自动启动与重复启动

`POST /api/missions` 创建 Mission 后立即返回 201，后台按 `queued → planning → running` 推进。`mission.started` 在 Plan 安装成功后、首个 Node 领取前只发一次。已处于 `planning/running/paused` 的 Mission 再次触发启动返回 `409 mission_already_active`；其他非法状态迁移返回 409 `conflict`。

Mission 生命周期状态与事件必须同事务提交。B05 可在 `hive-store` 追加 Mission 生命周期辅助方法，但**不得**新增表、迁移、改已有列或 transcript 读语义。

### D5 Plan 重建优先事件重放，v1 不新增 V8

v1 从同一 Run 的 `plan.created`/`plan.revised` 事件重建 Plan、依赖和 NodeSpec；`plan.revised` 取最新有效版本。非终态 Mission 若缺少可用 `steps[]`，恢复 fail-closed：Mission 置 `failed` 并记录原因，不得重跑未知计划。终态 Mission 可按保留策略归档；非终态 Mission 的事件不得提前清理。

若后续真实负载证明事件重放不足，再另开 ADR 评估 V8 `plans/plan_edges`，不在 B05 先加 schema。

### D6 控制边界

- pause v1 只停在 node 边界：不再启动新 Node，在途 Node 跑完；不做 turn 级抢占。
- cancel 触发 `CancellationToken`，并复用 Mission 级联取消；在途 worker 在 turn 边界返回 `Cancelled`。
- Node 级 retry 不复活终态 Run；重新执行时新建 Agent Session。
- 用户追加 `message.user` 后由新 Run 重新规划，不复用已终态 Run。

### D7 planner 必须计入 Mission 预算

planner 的模型调用不能静默免计量。B05 通过 Mission 级预算扣减记录 requests/tokens，并在 `plan.created/revised` 的 `usage` 中留下审计事实；不得伪造 `turn_usage` 行或建隐藏 Node。无法扣减/记录预算时 planner fail-closed，Mission `failed`（`budget_exceeded`）。

### D8 B06 是 B05 的前置包

B06 必须在 B05 开工前完成并合并：

1. `hive-server` 启动时从 Magpie `/v1/models` 加载真实 `ModelCatalog`；加载失败时不得伪造 ready，`/ready` 返回不可用，模型相关执行 fail-closed。
2. `hive-llm::ChatRequest` 增加可选 `reasoning_effort`；wire 层按 Magpie 实测映射为 provider 支持的 reasoning 参数。
3. `hive-agent::AgentSpec` 与 `hive-runtime::NodeSpec` 增加可选 effort 字段；执行前用 `ModelCatalog::supports_reasoning_level` 校验。HungerG 仅允许 `low/high/max`。
4. 角色策略显式化：planner/关键推理默认 `qoder-cn/hmodel` max；轻量角色可用同一模型的 `high/low`，但不得写 `xhigh`。
5. F07 只展示目录公告的强度；选择持久化在桌面本地，不写 Hive schema。

B06 与 B05 共享 `hive-agent`/`hive-runtime`/`hive-server`，必须串行；B06 合并并验证后再派 B05。

### D9 未来模型派发

自 2026-11-25 起，项目未来派发中的 `deepseek-v4-pro` 曾短暂统一替换为 `qoder-cn/hmodel`（HungerG）；同日晚上撤销该路由，后续新派发恢复 `auto/deepseek-v4-pro` xhigh（Magpie 实测最高档，无 ultra），DeepSeek V4.1 Flash 保留给轻量工具、数据层、打包和 orchestrator 盯盘。历史对话/完成记录中的实际模型不改写。

## 后果

- B05 的 Plan 可恢复、可展示、可计量；不会在空模型目录上假装可执行。
- 新增 `hive-planner` 与可选事件字段，兼容旧 `plan.created` 读取；不迁移 schema。
- pause 仍有在途 Node，属于已知 v1 语义；turn 级抢占不在本 ADR。
- `agent_messages` 幂等化、`delta_tx` 生产者与恢复重驱动仍由 B05 实现并验收。
