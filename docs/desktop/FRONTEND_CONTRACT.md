# Hive Desktop 前端契约（FRONTEND_CONTRACT）

> 状态：F00 冻结候选（W0 产出）
> 所有者：F00；由 H00-D 收口
> 基线：main `35d2ade`（本文件之上的工作区为只读事实来源）
> 读者：F01–F08、B01–B04、A01
> 包-模型路由（H00 裁决，以 ORCHESTRATION.md 为准）：B02 实际使用 `auto/deepseek-v4-pro` xhigh（历史）；自 2026-11-25 晚起 B04/B05 后续轮次 = `auto/deepseek-v4-pro` xhigh；F01 = `auto/glm-5.3` high。
> 本文件是**接口契约**，不是实现说明。它只声明“桌面端与后端之间、前端各视图之间必须遵守的形状与语义”；不修改 schema / 迁移 / 协议 / 业务代码。

## 0. 范围与事实来源

本契约由以下冻结事实推导（只读，未改动）：

- 状态机与事件封套：`docs/PROTOCOL.md`（§2 状态机、§3 事件封套、§4 事件族、§5 Handoff v1）
- 架构分层：`docs/ARCHITECTURE.md`
- 现有 HTTP 表面：`crates/hive-server/src/routes.rs`、`lib.rs`、`sse.rs`、`state.rs`、`error.rs`
- 持久层：`crates/hive-store/src/schema.rs`（`SCHEMA_VERSION = 6`）、`migration.rs`、`records.rs`
- 模型目录：`crates/hive-llm/src/catalog.rs`
- 配置：`crates/hive-config/src/lib.rs`（`HIVE_HOST`、`HIVE_PORT`、`HIVE_API_KEY`、`HIVE_DATA_DIR`）

已确认的关键常量：

- `EVENT_SCHEMA_VERSION = 1`，`HANDOFF_SCHEMA_VERSION = 1`，DB `SCHEMA_VERSION = 6`。
- 事件外层封套：`{schema_version, seq, event_id, mission_id, run_id, node_id, session_id, agent, attempt_no, created_at, trace_id, kind, payload}`；持久化封套不含 `agent`，`agent` 是读取/SSE 层按 `session_id` 投影的展示字段。
- `seq` 是唯一客户端游标，范围 `1..=2^53-1`；SSE 断线用 `Last-Event-ID` / `after_seq` 补齐。
- 写请求统一要求 `Content-Type: application/json`，`MAX_BODY_BYTES = 64 KiB`，URI 上限 2 KiB。
- 错误响应统一 `{"error":{"code","message","details"}}`；不回传内部堆栈。
- 当前 `HIVE_PORT` 只接受 `1..=65535`，`0` 被拒绝（B03 缺口）；当前 `origin_allowed` 只放行 loopback 的 `http/https`（B03 缺口）；当前无本地 token（B03 缺口）。

## 1. 页面 / 路由 / 状态契约

桌面端是单窗口、三模式 + 一个设置页。三模式共享同一后端内核与同一事件游标，只是投影维度不同。路由由前端自管（不新增后端路由），但每页的状态来源与交互如下。

| 页面 | 前端路由（建议） | 模式 | 状态来源 | 主要交互（写） |
|---|---|---|---|---|
| Mission 时间线 | `/#/thread/:missionId` | Thread | `GET /api/missions/{id}` + `GET /api/missions/{id}/transcript` + `/api/events`（粗粒度）+ `/api/missions/{id}/stream`（`agent.delta`） | `POST /api/missions`、`POST /api/missions/{id}/messages`、控制面 `pause/resume/cancel` |
| DAG / Agent | `/#/plan/:missionId` | Plan | `GET /api/missions/{id}`（`runs`/`nodes`/`approvals`）+ `/api/events` | `POST /api/nodes/{id}/retry|abort`、审批决定 |
| Review（diff/worktree/审批） | `/#/review` | Review | `GET /api/state`（approvals 列表）+ `GET /api/approvals/{id}` + worktree 端点 | `POST /api/approvals/{id}`、merge（走审批） |
| 模型 / 设置 | `/#/settings` | — | `GET /api/models` + `/api/health`（`mode`/`model_catalog_ready`）+ 桌面本地设置存储 | 选择路由组/模型/强度并持久化到**桌面本地**（见 §6） |

通用状态规则：

1. 所有页面以 `GET /api/state` 或 `GET /api/missions/{id}` 的 `last_seq` 建立基线游标；SSE 断线后按 §4.4 用 `seq` 补齐，不得依赖内存旧值永久续命。
2. `waiting_approval` 是 Mission 的**派生观测态**（`observation` 字段），不是持久 `state`；UI 只展示，不把它当作可写状态。
3. 节点终态 `succeeded / failed_final / cancelled / skipped` 与 Mission 终态 `done / failed / cancelled` 均不可逆；UI 不提供对终态的写入口。
4. 所有状态展示字段的字符串取值以 §2 的枚举为准，前端不得自造同义字符串。

## 2. 共享枚举与类型

### 2.1 状态字符串

- Mission：`queued | planning | running | paused | done | failed | cancelled`
- Run：`created | planning | running | paused | done | failed | cancelled`
- Node：`pending | ready | leased | running | waiting_approval | needs_recovery | succeeded | failed | retry_ready | failed_final | cancelled | skipped`
- Approval：`pending | approved | rejected | expired | cancelled`
- Turn：`started | completed | failed | cancelled`（V3 `turns.state`）
- AgentSession：`active | completed | failed | cancelled`

### 2.2 事件封套与事件族

封套见 §0。事件 `kind` 当前冻结全集（`EventKind::as_str`）：

```text
mission.created / mission.started / mission.done / mission.failed / mission.cancelled
plan.created / plan.revised / plan.degraded
node.ready / node.started / node.turn / node.thought
node.tool_call / node.tool_started / node.tool_result
node.approval_requested / node.approval_decided
node.succeeded / node.failed / node.budget_exceeded / node.needs_recovery / node.cancelled / node.skipped
message.user
routine.created / routine.updated / routine.deleted / routine.triggered / routine.error
artifact.saved / handoff.created
model.retry / model.fallback
```

ADR 0008 新增持久事件 `mission.paused` / `mission.resumed`（B02 落地；在 `docs/PROTOCOL.md` 收口前，前端按这两个 `kind` 消费，见 §4.3）。

事件 payload 的精确 JSON schema 以实现冻结为准；本契约不改其语义。`node.tool_call` 仅表示 intent，`node.tool_started` 表示副作用已发生，`node.tool_result` 表示 completed/failed/cancelled 结果——Review 视图必须能区分三者。

### 2.3 错误封套

```json
{"error":{"code":"...","message":"...","details":{}}}
```

已稳定出现的 `code`：`invalid_request`、`unknown_parameter`、`not_found`、`mission_not_found`、`artifact_not_found`、`conflict`、`approval_not_pending`、`approval_expired`、`approval_conflict`、`mission_not_accepting_messages`、`unsupported_media_type`、`payload_too_large`、`origin_forbidden`、`invalid_id`、`invalid_seq`、`sequence_ahead`、`duplicate_event`、`sequence_exhausted`、`invalid_schedule`、`invalid_timezone`、`routine_limit`、`internal_error`。前端对未知 `code` 只降级显示 `message`，不得因新增 code 崩溃。

## 3. 现有 API 契约（冻结，前端必须按此接入）

所有路径挂载在 `/api` 前缀下；另有 `/` 与 `/index.html` 提供现有 Web 控制台（桌面端不依赖它）。

| 方法+路径 | 行为 | 关键响应字段 |
|---|---|---|
| `GET /api/health` | 汇总健康 | `ok, schema_version, event_schema_version, mode, model_catalog_ready, authentication_required, approver_identity, status(ready/degraded), checks.{database,model_catalog,approvals,budget}, budget.exceeded_total, metrics, retained_since_seq` |
| `GET /api/health/live` | 存活探针 | `{status:"live", ok:true}`；失败 503 `unavailable` |
| `GET /api/health/ready` | 就绪探针 | `{status:"ready", ok:true, model_catalog:"ready"}`；`schema_version != SCHEMA_VERSION` 或 `catalog` 为空则 503 |
| `GET /api/state` | 全局快照 | `schema_version, event_schema_version, last_seq, config, missions[], approvals[], stats.{missions,runs,nodes,events,pending_approvals}` |
| `GET /api/missions?limit&offset` | 列表（limit 默认 60，clamp 1..200） | `missions[], last_seq` |
| `POST /api/missions` | 创建 | body `{title?, goal}`（goal trim 后 1..=16 KiB）；201 → `{mission, last_seq}` |
| `GET /api/missions/{id}?events_after_seq&events_limit&runs_limit&nodes_limit` | 详情快照 | `mission, runs[], nodes[], events[], artifacts[], messages[], approvals[], last_seq` |
| `POST /api/missions/{id}/messages` | 追加要求 | body `{content}`（1..=16 KiB）；终态 Mission 返回 409 `mission_not_accepting_messages`；201 → `{message, mission, last_seq}` |
| `GET /api/events?mission_id&after_seq` | SSE 事件流（见 §4.4） | 需 `Accept: text/event-stream` |
| `POST /api/approvals/{id}` | 审批决定 | body `{decision: approve|reject, note?}`（note ≤4 KiB）；非 pending 返回 `approval_not_pending`；过期返回 `approval_expired`；200 → `{approval, node, last_seq}` |
| `GET /api/artifacts/{id}` | 产物元数据；`?download=1|true` 时下载文件 | 元数据 `{id, mission_id, node_id, tool_call_id, path, sha256, size_bytes, created_at}` |
| `GET /api/routines` | 例行任务列表 | `routines[]` |
| `POST /api/routines` | 创建 | body `{name, goal, schedule, timezone?}`；201 → `{routine}` |
| `POST /api/routines/{id}` | 更新 | body `{enabled?, schedule?}`（至少一项）；200 → `{routine, last_seq}` |
| `DELETE /api/routines/{id}` | 删除 | 200 → `{deleted, last_seq}` |

`/api/health`、`/api/state` 返回的 `config` 只含 `mode/host/port/authentication_required/model_catalog_ready/approver_identity`，**不含** API key 或 base_url 明文密钥。

## 4. 新增 API 契约（桌面端必需，由 B01/B02/B03/B04 实现）

### 4.1 `GET /api/models`（B01，模型目录）

返回本地 `ModelCatalog` 的能力投影。**决定（H00 裁决）**：批准暴露 `ModelCapabilities` 现有字段含 `pricing`（公开元数据，不含密钥/凭据）；`native_endpoints` / `modalities` 当前不在 `ModelCapabilities` 中，v1 不暴露。

```json
{
  "models": [
    {
      "id": "auto/deepseek-v4-pro",
      "display_name": "DeepSeek V4 Pro",
      "owned_by": "magpie",
      "tool_call": true,
      "reasoning": true,
      "context_length": 256000,
      "max_output_tokens": 32000,
      "reasoning_levels": ["none","high","xhigh"],
      "supported_parameters": [],
      "pricing": {"input": 0.0, "output": 0.0, "currency": "USD"},
      "kind": null
    }
  ],
  "count": 9,
  "generated_at_ms": 1730000000000
}
```

规则：

- 无 `id` 的条目被忽略；目录为空时 `models: []`、`count: 0`，`/api/health/ready` 仍返回 503。
- `reasoning_levels` 缺失时用 `supported_reasoning_levels` 兜底（catalog 已实现该逻辑，前端无需重复判断，直接读 `reasoning_levels`）。
- `context_length` 由 `context_length` 或 `context_window` 兜底，字段名统一为 `context_length`。
- `pricing` 为可选原样对象，不含密钥、不含 base_url；F07 可显示但不得写入日志。
- 分组（`auto/*`、`workbuddy/*`、`workbuddy-ai/*`、`qoder-cn/*`）由前端按 `id` 前缀 `*/` 推导，后端不额外返回分组字段。
- 上方 JSON 是**示例、非权威**；`reasoning_levels`/`pricing`/`context_length` 等取值以运行时目录为准。

### 4.2 `GET /api/missions/{id}/transcript`（B01，V7 agent_messages 回放）

回放 Mission 下完整 Agent 回答，按 turn 组织。数据来源是 B01 新增的 V7 `agent_messages`（不在本契约内定义表结构，见 ADR 0007；本契约只定义 HTTP 形状）。

```json
{
  "mission_id": "m_...",
  "schema_version": 1,
  "last_seq": 42,
  "has_more": false,
  "turns": [
    {
      "turn_id": "tn_...",
      "session_id": "a_...",
      "node_id": "n_...",
      "attempt_no": 1,
      "turn_index": 0,
      "role": "assistant",
      "model": "auto/deepseek-v4-pro",
      "state": "completed",
      "finish_reason": "stop",
      "tool_call_count": 2,
      "created_at_ms": 1730000000000,
      "messages": [
        {"index": 0, "kind": "text", "role": "assistant", "content": "完整回答文本", "created_at_ms": 1730000000000},
        {"index": 1, "kind": "tool_call", "role": "assistant", "tool_call_id": "tc_...", "tool_name": "fs.write", "arguments": "{...}", "created_at_ms": 1730000000100}
      ]
    }
  ],
  "user_messages": [
    {"seq": 41, "mission_id": "m_...", "created_at": "2026-11-25T00:00:00Z", "content": "用户追加要求"}
  ]
}
```

规则：

- `turns[]` 按 `(created_at_ms, turn_index)` 升序；`messages[]` 按 `index` 升序。`role ∈ {assistant, tool}`、`kind ∈ {text, tool_call}`；完整回答文本落在 `content`（V3 `output_preview` 只是有界摘要，**不得**用它渲染完整回答）。
- `user_messages[]` 是 `message.user` 事件投影，与 Mission 详情的 `messages[]` 同源，`seq` 为事件游标。
- 时间线合并键：前端按 `created_at_ms` 升序合并 `turns` 与 `user_messages`；同毫秒时 `user_messages` 在前。turn 的 `created_at_ms` 取该 turn 首条消息时间。
- `last_seq` 是读取时刻 store 的最新 `seq`，用于与 `/api/events` 游标对齐；`agent_messages` 本身不占用 `events` 表 `seq`。
- 终端/未终端 Mission 均可读；不存在的 Mission 返回 404 `mission_not_found`。
- 分页：`?turn_offset`（默认 0）+ `?turn_limit`（默认 50，clamp 1..=200），禁止默认全量；响应必带 `has_more`。`has_more=true` 时前端用 `turn_offset` 翻页并用 `last_seq` 与 delta 流补齐，而不是丢消息。
- V7 `agent_messages` 生命周期：必须随 Mission 删除级联清理，并纳入 retention 保留策略，不得成为无限期影子存储；ADR 0007 必须写明级联删除与保留策略。
- 脱敏：transcript 返回的 `arguments` / 工具内容必须脱敏，禁止回传密钥、Cookie、token 或未脱敏个人信息。

### 4.3 控制端点（B02）

写请求，`application/json`，返回体统一带 `last_seq`（若有对应事件被追加）或当前 `last_seq`。

| 方法+路径 | 语义 | 前置状态 | 成功后 |
|---|---|---|---|
| `POST /api/missions/{id}/pause` | 暂停 Mission/Run | `running` | `paused` |
| `POST /api/missions/{id}/resume` | 恢复 | `paused` | `running` |
| `POST /api/missions/{id}/cancel` | 取消 Mission，同事务级联取消所有未终态 Node 与 pending 审批 | 非终态 | `cancelled` |
| `POST /api/nodes/{id}/retry` | 人工重试（副作用不可确认时的人工裁决） | `needs_recovery` | `ready` |
| `POST /api/nodes/{id}/abort` | 人工终止（副作用不可确认时的人工裁决） | `needs_recovery` | `failed_final` |

规则：

- 状态不满足时返回 409 `conflict`（或 400），不静默推进。Mission 终态 / Node 终态一律拒绝。
- `cancel` 必须与事件 `mission.cancelled`（及级联 `node.cancelled`）在同一事务落库后再广播，禁止先改状态后补事件。
- **决定（H00 裁决，ADR 0008，B02 落地）**：pause/resume 新增持久事件 `mission.paused` / `mission.resumed`，与状态转移同事务落库并广播；不走“前端重拉快照”规避事件。不改 `docs/PROTOCOL.md`（H00 后续统一收口）；F04/F05 直接按这两个 `kind` 消费（见 §2.2）。
- `retry`/`abort` 是 `needs_recovery` 的二选一人工裁决；不得提供“从 `failed_final` 复活”的入口。

### 4.4 SSE 契约（现有 `/api/events` + 新增 `agent.delta`）

#### 4.4.1 `/api/events`（粗粒度状态事件，现有）

- 请求头 `Accept: text/event-stream`，缺省返回 406。
- 游标：`Last-Event-ID` 或 `?after_seq`，两者同时出现且不一致返回 400 `invalid_cursor`；`?mission_id` 过滤单 Mission。
- 帧格式：`id: <seq>`、`event: <kind>`、`data: <封套 JSON>`；连接首帧 `retry: 2500`；每 20s 心跳 `: heartbeat`；广播队列溢出时 `event: hive.lagged`，`data: {"lagged":n,"last_persisted_seq":s}`。
- 客户端收到 `hive.lagged` 或 `after_seq < retained_since_seq`（返回 409 `snapshot_required`）时必须重拉快照重建游标。

#### 4.4.2 `GET /api/missions/{id}/stream`（`agent.delta` 实时流，B02）

**仅**承载 token 级实时流，**不写入 `events` 表**、不占用 `events.seq`、不参与快照。

帧：`event: agent.delta`，`data`：

```json
{"mission_id":"m_...","node_id":"n_...","session_id":"a_...","turn_id":"tn_...","attempt_no":1,"index":0,"kind":"text","delta":"新增片段","model":"auto/deepseek-v4-pro","created_at_ms":1730000000100}
```

`kind ∈ {text, tool_call_start, tool_call_end, tool_result, finish, error}`：

- `text`：`delta` 为文本增量，按 `index` 追加到当前 turn。
- `tool_call_start` / `tool_call_end` / `tool_result`：携带 `tool_call_id`、`tool_name`，`arguments`/`summary` 可选。
- `finish`：携带 `finish_reason`；`error`：携带 `code`/`message`。

规则：

- delta 流**无 seq 游标**。断线重连策略：重新拉 `GET /api/missions/{id}/transcript` 对齐到完整回答，再订阅新流；不得用 delta 自造持久化游标。
- 广播溢出时 `event: agent.delta.lagged`，`data: {"dropped":n,"turn_id":"...","last_index":k}`；客户端须重拉该 turn 的 transcript。
- `turn_id` 是 delta 挂载到具体 turn 的唯一键；`node.turn` 事件（`/api/events`）负责“开始一个 turn”，delta 负责“填满它”，两者不可混用。

### 4.5 worktree / diff / merge（B04）

Review 模式只读优先；merge 是副作用写操作，必须经过统一 `policy -> approval -> execute -> audit` 路径。

| 方法+路径 | 语义 |
|---|---|
| `GET /api/worktrees` | 列出已注册 worktree（`id, path, branch, base_revision, status, dirty`） |
| `GET /api/worktrees/{id}/status` | `git status` 摘要（`branch, ahead, behind, staged[], unstaged[], untracked[]`） |
| `GET /api/worktrees/{id}/diff?path=&base=` | 统一 diff；`base` 缺省为 `base_revision`；`path` 缺省为整树 |
| `POST /api/worktrees/{id}/merge` | 触发集成/合并；生成对应 approval，不直接改文件 |

规则：

- diff 响应形如 `{"path":"...","base":"...","patch":"...","stats":{"additions":3,"deletions":2}}`，`patch` 有大小上限（≤64 KiB，超限截断并置 `truncated: true`）。
- merge 端点只“创建审批请求”，实际写盘在审批 `approve` 后由后端执行；前端不绕过审批直接写。
- 所有 worktree/diff/merge 路径必须校验路径在注册的工作区根内（Windows 大小写/short path/junction/symlink 变体），越界返回 400。

### 4.6 审批完整参数（B02）

新增只读 `GET /api/approvals/{id}`，补齐现有列表投影（`/api/state`、Mission 详情 `approvals[]`）不带的完整字段：

```json
{
  "id": "ap_...",
  "mission_id": "m_...",
  "run_id": "r_...",
  "node_id": "n_...",
  "session_id": "a_...",
  "tool_call_id": "tc_...",
  "tool_name": "git.apply_patch",
  "tool_version": 1,
  "request_hash": "...",
  "request_hash_prefix": "...",
  "policy_version": "...",
  "attempt_no": 1,
  "state": "pending",
  "expires_at": "2026-11-25T00:10:00Z",
  "created_at": "2026-11-25T00:00:00Z",
  "decided_at": null,
  "decided_by": null,
  "decision_note": null,
  "arguments": {"...": "完整、脱敏后的参数"},
  "arguments_preview": "有界预览",
  "diff": {"path": "...", "base": "...", "patch": "...", "stats": {"additions": 3, "deletions": 2}}
}
```

规则：

- `arguments` 是完整参数但必须脱敏（去掉密钥/凭据）；`arguments_preview` 保持有界。`diff` 仅当工具为写文件/Git 类工具时非空。
- `diff` 字段由 B04（worktree/diff，§4.5）生成并注入；B02 只负责 approval 完整参数中 `arguments`/`arguments_preview` 等其余字段。
- 决定仍走现有 `POST /api/approvals/{id}`（`approve|reject`，见 §3），`approved/rejected/expired/cancelled` 为终态，重复决定返回 `approval_not_pending`。
- 审批默认超时 600s；前端倒计时以 `expires_at` 为准，超时后禁用按钮并显示 `expired`。

## 5. Tauri 边界（B03）

### 5.1 Origin 放行

`origin_allowed` 必须额外放行 Tauri WebView 的 origin：

- `tauri://localhost`（macOS/iOS 风格）
- `http://tauri.localhost`（Windows/Linux 风格，端口检查沿用现有“无显式端口即通过”）

实现要点：现有实现要求 scheme ∈ `http|https` 且 host ∈ loopback 白名单，B03 需扩展为「`tauri` scheme 且 host=localhost」或「`http|https` 且 host ∈ {loopback 白名单 ∪ `tauri.localhost`}」。其余 origin 仍 403 `origin_forbidden`。

### 5.2 本地 token

- 桌面侧在 spawn sidecar 前生成一次性随机 token，通过环境变量（如 `HIVE_TOKEN`）传入；server 在配置了 token 时对全部 `/api/*` 请求校验 `Authorization: Bearer <token>`，失败返回 401 `{"error":{"code":"unauthorized",...}}`。
- token 不出现在响应体、`config_json`、日志、提交信息中；`/api/health` 的 `authentication_required` 在 token 模式下必须为 `true`。
- 健康探针是否豁免由 B03 决定并记录；若豁免，仅限 `live/ready`，不得豁免写端点。

### 5.3 `HIVE_PORT=0` ready 握手

- `hive-config` 的 `parse_port` 必须接受 `0` 语义为「绑定系统分配的临时端口」，实际端口在 listener 绑定成功后回读。
- 握手：server 在 `axum::serve` 前向 stdout 输出**单行、机器可读**的 ready 行，例如 `HIVE_READY host=127.0.0.1 port=<实际端口>`；桌面侧读取该行后构建 `http://127.0.0.1:<实际端口>` 作为 API base。
- `HIVE_PORT=0` 只改变端口；host 仍受配置约束（桌面默认 `127.0.0.1`）。
- ready 行**不得**包含 token 或密钥（token 由父进程持有）。

### 5.4 sidecar 进程回收

- 桌面侧是 sidecar 的进程树 owner：app 退出（含窗口关闭、崩溃兜底）时终止 `hive-server` 及其子进程树（Windows 用 Job Object 或等价机制，禁止只 kill 父进程留下孤儿）。
- server 侧：`AppState::Drop` 已能置位 shutdown 停掉后台 loop；B03 需确认 `axum::serve` 能响应关闭信号（如 stdin 关闭 / `Ctrl-C` / 自定义关闭通道），确保退出不残留线程。
- 不归档、不 push、不写用户 `D:\Hive` 数据；数据目录由 `HIVE_DATA_DIR` 决定（桌面默认应用数据目录，不与主仓 `data/` 混用）。

## 6. 模型路由 UI（F07）

### 6.1 分组与展示

- `auto/*` 组（路由组，9 个，2026-11-25 目录快照）：`auto/hy4flash-free`、`auto/deepseek-v4.1-flash`、`auto/glm-5.3`、`auto/glm-5.3-flash`、`auto/minimax-m3.1-flash`、`auto/kimi-k3.1-pro`、`auto/deepseek-v4-pro`、`auto/mimo-v2.6-pro`、`auto/gemini-3.8-flash`。
- 固定路由备选（按 `id` 前缀分组展示，非路由组）：`workbuddy/*`、`workbuddy-ai/*`、`qoder-cn/*`。
- 2026-11-25 Magpie 新增 `qoder-cn/hmodel`（HungerG，1M context，tools=true，强度仅 `low/high/max`，pricing 0）；深水区默认由项目编排选择，不要求 UI 写死。
- 上述清单只是目录快照，不是白名单；F07 必须按 `GET /api/models` 实际返回渲染，禁止把 `auto/*` 9 个模型硬编码成完整目录。
- 展示字段取 `GET /api/models` 的 `id/display_name/owned_by/tool_call/reasoning/context_length/max_output_tokens`；`reasoning` 为 `false` 的模型隐藏强度选择器。

### 6.2 强度（reasoning effort）选择

- 选择器可选值 = 该模型 `reasoning_levels`（无则隐藏）。已知强度并集为 `none | low | medium | high | xhigh | max | ultra`，但**只展示模型公告的**，禁止给不支持的模型塞 `xhigh/ultra`。
- 默认强度取模型默认（未指定时由后端/网关决定），UI 标注“默认”。
- 选择结果持久化到**桌面本地**设置存储（桌面配置文件或等价），**不得**写入 Hive SQLite schema（V1–V7 冻结）。

## 7. 验收标准（每条可检查）

### B01
- `GET /api/models` 返回 `models[]` 且 `count` 等于 `models.length`；空目录时 `count: 0` 且 `/api/health/ready` 仍 503。
- `GET /api/missions/{id}/transcript` 能按 turn 回放完整 Agent 回答（`messages[].content` 含全文，非 `output_preview` 摘要）。
- `transcript.last_seq` 与 `/api/state.last_seq` 同读事务内一致；`turns`/`user_messages` 排序满足 §4.2 规则。
- 不存在的 Mission 返回 404 `mission_not_found`；fresh→V7 与 V6→V7 迁移双绿（B01 自验，本契约不跑 cargo）。

### B02
- `agent.delta` 帧不写入 `events` 表；`/api/events` 无 `agent.delta` kind；断线重拉 transcript 后流能按 `turn_id` 续上。
- `cancel` 落库后 `/api/state` 的 Mission/所有未终态 Node 同步为 `cancelled` 且 pending 审批为 `cancelled`（同事务）。
- `retry`/`abort` 仅在 `needs_recovery` 成功，其余状态 409。
- `GET /api/approvals/{id}` 返回完整 `arguments`（已脱敏）；`POST` 决定终态幂等，重复决定 400 `approval_not_pending`。
- pause/resume 产生持久 `mission.paused` / `mission.resumed` 事件（ADR 0008），与状态同事务。

### B04
- worktree/diff 路径越界返回 400；merge 只产生审批、不直接写文件。
- `GET /api/approvals/{id}` 的 `diff` 字段由 B04 注入，且仅写文件/Git 类工具非空。

### B03
- `tauri://localhost` 与 `http://tauri.localhost` 的 origin 请求不再 403。
- 配置 token 后，缺 token/错 token 的 `/api/*` 返回 401；token 不出现在任何响应体/日志。
- `HIVE_PORT=0` 能启动并打印单行 `HIVE_READY host=... port=<实际端口>`；实际端口可连接 `/api/health`。
- 桌面退出后 sidecar 进程树无残留（Windows 下用 Job Object 验证）。

### F01–F08（前端，按包逐项）
- F01：`desktop/` 能拉起窗口、IPC 桩可调用、sidecar 骨架存在。
- F02：三模式复用同一设计系统组件，无样式漂移；状态色板与 §2.1 枚举一一对应。
- F03：`/api/events` 断线用 `seq` 补齐、`agent.delta` 断线用 transcript 重拉，两套游标不混用。
- F03：Tauri→Hive 真正联调（IPC 能读 `/api/health` 与 `/api/state`）在 B03 合并后由 F03 验证。
- F04：Thread 时间线按 §4.2 合并 `turns`+`user_messages`，实时 `agent.delta` 追加到正确 `turn_id`。
- F05：Plan 视图能反映 Node 全状态（含 `waiting_approval`/`needs_recovery`），可 pause/cancel/retry/abort/审批。
- F06：diff 展示、worktree 状态、审批决定形成闭环；merge 不绕过审批。
- F07：`auto/*` 9 模型 + 固定路由分组正确展示；强度选择只展示 `reasoning_levels`；选择持久化到桌面本地而非 Hive schema。
- F08：桌面包可安装启动；sidecar 随包分发且满足 B03 生命周期。

## 8. 非目标与边界

- 不改 `docs/PROTOCOL.md` / `docs/ARCHITECTURE.md` / 根 `WHITEBOARD.md` / `AGENTS.md`。
- 不改 V1–V7 迁移（V7 由 B01 新增，属 ADR 0007；本文件只引用其 HTTP 形状）。
- 不定义 React 组件树、CSS token、IPC 通道内部结构；这些由 F01/F02/F03 在各自包内落地，但必须满足本契约的语义与验收项。
- 不承诺旧 Web 控制台不经修改即可运行；桌面端是新客户端。
