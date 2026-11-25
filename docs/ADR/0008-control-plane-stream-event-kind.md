# ADR 0008：控制面、agent.delta 实时流与 EventKind 序列化统一

- 状态：accepted
- 日期：2026-11-25
- 输入：Hive Desktop 白板 §2、B02 工作包、`FRONTEND_CONTRACT.md` §2.2/§4.3/§4.4/§4.6、H00 裁决
- 影响：`hive-store`（只追加辅助事务/查询方法，不改 schema）、`hive-types`（`EventKind` 两个变体 +
  自定义 Serialize/Deserialize）、`hive-agent`（V7 写入路径 + delta sink）、`hive-llm`（流式 delta）、
  `hive-runtime`（`AgentDelta` 类型）、`hive-server`（控制面路由 + `agent.delta` SSE）

## 背景

桌面 Mission 时间线 / DAG / Review 三个视图需要可写的控制面（pause/resume/cancel/retry/abort）与
token 级实时流；审批 Review 需要一份带完整（脱敏）参数的单条查询。同时 B01 只做了 transcript 的读
模型，真实 Agent turn 的 assistant/tool 消息尚未写入 `agent_messages`。此外发现 `EventKind` 在
SSE `event:` 行与 DB `events.kind` 列走 dotted（`mission.paused`），JSON 封套却走 serde snake_case
（`mission_paused`），与前端契约要求的 dotted 不一致。

## 决策

### D1 控制面写入路径落在 `hive-store`，状态与事件同事务

新增只追加辅助方法（不改 V1–V7 schema/迁移，不触碰 B01 的 transcript 读模型语义）：

- `pause_mission_and_emit`：`running -> paused`，同事务把未终态 `running` Run 置 `paused`，并写
  `mission.paused` 事件；非 `running` 返回 `StoreError::Conflict`。
- `resume_mission_and_emit`：`paused -> running`，同事务把 `paused` Run 置 `running`，并写
  `mission.resumed` 事件；非 `paused` 返回 `Conflict`。
- `cancel_mission_cascade_and_emit`：非终态 Mission `-> cancelled`，同事务级联取消所有未终态 Run、
  可取消的未终态 Node（含 lease 清理）与 pending Approval；写 `mission.cancelled` 及每个被取消 Node
  的 `node.cancelled` 事件；终态返回 `Conflict`。
- `find_agent_message_arguments`：按 `tool_call_id` 从 V7 `agent_messages` 读完整参数，供审批 GET
  使用；查询不到返回 `None`。

`retry`/`abort` 复用现有 `retry_needs_recovery_and_emit` / `abort_node`，仅 `needs_recovery` 可裁决，
其余状态 409；不提供“从终态复活”入口。HTTP 层把 `StoreError::Conflict` 映射为 409 `conflict`。

### D2 `EventKind` 新增 `mission.paused` / `mission.resumed`

`EventKind` 增加 `MissionPaused` / `MissionResumed`，`as_str()` 与 `parse()` 映射
`mission.paused` / `mission.resumed`。本 ADR 不改 `docs/PROTOCOL.md`（H00 后续统一收口），F04/F05
按这两个 `kind` 消费。老 Web 控制台的命名事件监听列表补这两个 kind（测试兼容，非产品前端）。

### D3 `EventKind` JSON 序列化统一 dotted，反序列化兼容旧 snake_case

自定义 `Serialize` 输出 `as_str()`（dotted），保证 `events.kind` 列、`events.envelope_json`、SSE
`event:` 行三处一致。自定义 `Deserialize` 先按 dotted 解析，失败后把**第一个**下划线替换为点再解析
（`node_tool_started -> node.tool_started`），从而兼容旧数据里 snake_case 的 `envelope_json`。不改
`events` 表结构，不迁移旧数据。

### D4 `agent.delta` 是 ephemeral 流，不落库、不占 seq

`GET /api/missions/{id}/stream` 只承载 token 级实时流：帧 `event: agent.delta`，`data` 为
`AgentDelta` JSON（`mission_id/node_id/session_id/turn_id/attempt_no/index/kind/...`）。规则：

- 不写 `events` 表、不占用 `events.seq`、不参与快照；无 seq 游标。
- 断线重连由 transcript 重拉补齐，不做 delta 游标；广播溢出时发 `event: agent.delta.lagged`。
- provider 支持流式（`supports_streaming()`）才发 token 级 `text` 增量；不支持时只发**整段粗粒度**
  text delta 与 `tool_call_start/end`，不得伪造 token 级。
- EventSource 无法带 `Authorization`；鉴权由 B03 契约预留，本包只预留入口，不在本包实现。

SSE 帧无 `id`，与 `GET /api/events` 的 `id: <seq>` 区分。

### D5 审批完整参数 GET

新增只读 `GET /api/approvals/{id}`，补齐列表投影不带的完整字段：完整（脱敏）`arguments`、有界
`arguments_preview`、`request_hash`/`request_hash_prefix` 等。`arguments` 用现有 `mask_secrets`
脱敏；`diff` 字段先返回 `null`，由 B04（worktree/diff）后续注入。决定仍走 `POST /api/approvals/{id}`。

## 后果

- 控制面 409 语义、cancel 级联、pause/resume 持久事件与前端契约 §2.2/§4.3 对齐。
- `EventKind` JSON 与 DB/SSE 三处统一 dotted，旧 snake_case 数据可读，新写数据一致。
- `agent.delta` 生产已接入 `AgentRunner::with_delta_sink`；当前 `hive-server` 的 HTTP 生命周期不驱动
  executor/runner，`delta_tx` 在服务进程内尚无生产者，作为预留入口（见 B02 handoff 遗留风险）。
