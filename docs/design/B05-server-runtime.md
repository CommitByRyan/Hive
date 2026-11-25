# B05 Server 执行运行时设计

> 状态：H00 已收口（ADR 0010）；实现蓝本，未写业务代码。基线 `378dce8`（B03 合并后）。
> 结论先行：B05 在 `hive-server` 用 `spawn_blocking` 驱动 `ThreadedExecutor` + `WorkerAgentExecutor`，新增 `hive-planner` 承担 goal→Plan；`POST /api/missions` 自动启动；pause 用协作式 node 边界、cancel 触发租约令牌；重启复用 `run_startup_recovery` 后自动重驱动未终态 Mission；`delta_tx` 经 `with_delta_sink`→`publish_delta` 接通，`agent_messages` 写入需幂等化。实现前先完成 B06（真实模型目录 + `reasoning_effort`），深水实现使用 `qoder-cn/hmodel` max。

## 1. 规划器协议（goal→Plan）

### 1.1 输入/输出 JSON

输入（服务端构造，模型不可见实现细节）：

```json
{ "goal": "...", "conversation": ["...最多6条"], "prior": ["...最多6条已完成节点输出"] }
```

模型只输出（`json_mode=true`，`temperature=0.2`，`max_tokens=4000`）：

```json
{ "follow_up": false,
  "steps": [
    { "title": "...≤80", "agent": "scout", "instruction": "...≤1200", "depends_on": [0] }
  ] }
```

- `depends_on` 用**步骤下标**引用，不用 NodeId：外部不得拼造内部 ID（PROTOCOL §1），服务端再映射为 `NodeId`。
- `steps` 非空且 ≤5（对齐 `HIVE_BUILD_SPEC.md` §7.2/§7.3 上限）。
- 角色目录由 planner 注入，模型只能从合法角色名集合取值。

### 1.2 校验、失败与降级

逐层校验，任一失败即降级：

1. `steps` 非空、每个 step 为 object、`agent` ∈ 角色目录、`title`/`instruction` 非空并做长度裁剪。
2. `depends_on` 全部引用已出现的下标，禁止自环；映射成 `NodeId` 后再过 `hive_runtime::plan::validate_plan`（空/重复/缺失/环）。
3. 全部非法或模型报错（429/5xx/截断/JSON 解析失败）→ 发 `plan.degraded`，payload 为降级原因（≤500 字）。
4. 降级计划：有历史追加（`follow_up` 或存在 `message.user`）→ 单步 `operator`；全新 goal → `scout→builder→scribe→critic` 线性四步。
5. 降级计划本身也无法过 `validate_plan` → Mission 置 `failed`（fail-closed），**不**静默置 done。

### 1.3 幂等与重试

- 一次 Run 只调用一次 planner；`plan.created` 落库即视为已规划。
- 重启时：Mission 处于 `planning` 且已有 `plan.created` → 不重规划，直接恢复调度；处于 `planning` 且无 `plan.created` → 重跑 planner（幂等键 = plan.created 是否存在）。
- 追加要求走新 Run + `plan.revised`，不复用已终态 Run（PROTOCOL §2）。

### 1.4 冻结 vs 内部

- 冻结：事件 `kind`（`plan.created`/`plan.revised`/`plan.degraded`）与事件封套；`install_plan` 已把 `plan.created` payload 的既有 `{plan_id, nodes:[{node_id,deps[]}]}` 定为兼容基线。
- 内部（实现可改，不冻结）：planner prompt、输出 JSON 的 `steps[].depends_on` 形状、`NodeSpec{role,model,objective,workspace_root}`、角色目录内容。
- H00 已收口：`plan.created`/`plan.revised` 追加**可选** `steps[]` 与 planner `usage`，既有 `plan_id`/`nodes` 不变；`plan.degraded` 追加可选降级原因。用于 UI 展示、恢复与预算审计，见 ADR 0010。

## 2. 映射与校验

```text
goal ─planner→ steps[] ─server→ Plan → validate_plan → install_plan → Scheduler
step[i] ─→ PlanNode{ node_id: NodeId::new(),
                     deps: depends_on 映射为前置 node_id,
                     spec: NodeSpec{ role, model, objective=instruction,
                                     workspace_root: 项目根或 None },
                     retry_budget: 3 }
```

- `Plan.plan_id`：无 `PlanId` 前缀，用 `run_id` 字符串派生（如 `run_id.to_string()`）并保证同一 Run 唯一。
- role→`AgentSpec`：由角色目录补 `system_prompt` + `tool_allowlist`（显式白名单，空=无工具）+ `max_turns/max_tokens` 默认值；`hive-agent::NodeExecutor` 适配器在 `run_for` 里把 `NodeSpec` 转 `AgentSpec` 的现有代码只取 `role/model/objective/workspace_root`，工具与轮次上限需 B05 在角色目录映射后注入，或扩 `AgentSpec` 装配点。
- 与 `hive_runtime::plan` 校验器关系：`validate_plan` 只做图结构校验（空/重复/自环/缺失/环），**不**解释角色/工具/预算；角色与预算校验属于 planner 层（前置），执行期由 `AgentRunner` 的预算/审批路径兜底。

## 3. planner 归属

**推荐：新建 `hive-planner`**，放在 `hive-agent` 与 `hive-runtime` 之间。

- 依赖方向：`hive-llm` + `hive-runtime`（读 `Plan/NodeSpec/validate_plan`）+ 角色目录（`hive-config` 或 planner 内常量），不引入 HTTP。`hive-runtime` 保持不依赖 `hive-llm`，确定性调度核心可无模型测试。
- server 与未来 CLI/eval 都能复用，不把领域逻辑塞进 HTTP 层。
- 代价：新增 crate 的 workspace 与编译时间；角色目录归属需定。

**替代：放 `hive-agent`**。代价：不新增 crate、编译增量最小，但把“单 Agent 垂直循环”的 crate 混入“多 Agent 规划”，边界模糊；`hive-agent` 已依赖 `hive-llm`+`hive-runtime`，方向成立但职责耦合。契约冻结风险低于放进 `hive-runtime`（后者若引入 `hive-llm` 会破坏其无模型可测性）。

**否定：放 `hive-server`**。代价：planner 被绑死在 HTTP 生命周期，CLI/eval 无法复用，且 `hive-server` 只应做边界。

结论与代价写进 §12 ADR-1，新 crate 属 H00 级决策。

## 4. server 执行循环

### 4.1 线程与 SQLite 模型

- `AppState` 保留 `Arc<Mutex<Store>>` 做单写者（事件提交/控制面），并新增只读的 `db_path`、`Config`（model/max_parallel/sandbox_dir）、`ToolDispatcher`、`Gateway` 句柄供执行循环使用。
- 每个 Mission 用 `tokio::task::spawn_blocking` 启动；内部跑 `ThreadedExecutor::run(db_path, &plan, max_parallel, cancel, WorkerAgentExecutor::factory(...))`。同步 `Gateway::complete/stream` 与 `std::thread::scope` 只在阻塞线程上运行，绝不占 axum runtime 线程。
- 每个 worker 由 `ThreadedExecutor` 用 `Store::open(db_path)` 开独立连接；WAL + `busy_timeout=5000` 已由 `hive-store` 的 `schema.rs` 设定，无需新增。主调度 Store 是唯一 node 状态写者，worker 只经 `transition_node_cas(guard)` 写自身节点，避免 SQLite 单写者冲突。

### 4.2 自动启动 vs 显式启动

- **自动启动**：`POST /api/missions` 创建 Mission（`queued`）+ `mission.created` 后立即返回 201，随后 `spawn_blocking` 启动执行循环，Mission 依次 `queued→planning→running`。`mission.started` 在 plan 安装成功后、首个 node 领取前只发一次。对齐参考实现 `MissionRunner.start` 与桌面“创建即运行”预期。
- 双重启动防护：内存注册表 `HashMap<MissionId, Arc<MissionHandle>>`（含 `CancellationToken` 与 pause 标志）+ 持久状态守卫；对已 `planning/running/paused` 的 Mission 再触发启动返回 `409 mission_already_active`。
- 执行循环终止条件：Mission 到终态（`done/failed/cancelled`）、`cancel` token 触发、或进程 shutdown。

### 4.3 生命周期、关闭、恢复

- shutdown：`AppState::Drop` 已置全局 shutdown 标志；B05 在 shutdown 时对每个活跃 handle `cancel()`，再 `spawn_blocking` 等待有界（5s）join；超时放弃（与 B03 优雅退出一致），持久状态留给下次恢复。
- 恢复：见 §6。

## 5. 控制面交互

- **pause**：协作式 **node 边界**。执行循环在每批 `next_actions()` 前读 Mission 持久状态（或 handle 的 pause 原子标志）；`paused` 时不再 start 新 node，在途 node 跑完。`mission.paused` 事件已由 B02 store 方法同事务落库。**不**在 turn 中间抢占模型调用。
- **resume**：清除 pause 标志，执行循环继续 `next_actions`。`mission.resumed` 已落库。
- **cancel**：`cancel_mission_cascade_and_emit`（已级联 Node/审批/租约）之外，handle `CancellationToken.cancel()`；在途 worker 在 turn 边界检查 `cancel` 返回 `ExecOutcome::Cancelled`，`ThreadedExecutor` 不再 start 新 node。两者同事务/同信号，语义一致。
- **retry/abort**：`retry_needs_recovery_and_emit`/`abort_node` 已复用；`retry` 把 `needs_recovery→ready` 后，若该 Mission 当前无活跃执行循环（已停/已失败），B05 用恢复驱动重新跑剩余 DAG。
- 需 H00 裁决：pause 是否要 turn 级抢占（当前 `AgentRunner` 只有 cancel 级停止，turn 级软暂停需扩展）；retry 是否允许跨 Run 重建 session（PROTOCOL 规定续跑新建 session）。

## 6. 重启恢复

- 复用 `run_startup_with_retention`：先 `run_startup_recovery`（撤销租约→过期审批→副作用分类→孤儿审批 fail-closed→retry_ready 归一化）再 `rebuild_budget_counters`；任何恢复失败则拒绝服务（fail-closed）。
- B05 新增：恢复后扫描所有非终态 Mission（`queued/planning/running/paused`）：
  - `planning` 且已有 `plan.created` → 从 `plan.created` payload 重建 `Plan`，恢复调度（跳过重规划）。
  - `planning` 且无 `plan.created` → 重跑 planner。
  - `running/paused` → 从 `plan.created` 重建 Plan，对 `ready/retry_ready` 的 node 继续调度；`needs_recovery` 保持不动，等人工 retry。
- **必须新增**：`Plan` 重建读模型（从 `plan.created`/`plan.revised` payload 的 `steps[]` 反序列化节点、依赖与角色/模型），供恢复与 F05 渲染 DAG 边。当前 `install_plan` 只写事件、`nodes` 表不存 deps 或 spec，缺只读重建。
- H00 已裁决（ADR-4）：v1 **不新增 V8**；优先从事件重放并把 `steps[]` 作为只读投影。旧 `plan.created` 若缺 `steps[]` 且 Mission 非终态，恢复 fail-closed（Mission 置 failed 并记录原因），不得猜测角色或重跑未知计划；`plan.revised` 以同一 Run 最新有效版本为准。
- 重复启动防护：注册表 + 持久状态守卫（§4.2）；恢复驱动是幂等的（节点终态不重复 start，`on_started` 只 claim 非终态）。

## 7. 流与持久化接线

- `with_delta_sink`：`WorkerAgentExecutor` 目前不携带 sink。B05 为其增 `delta_sink` 字段，在 `execute` 内对 `AgentRunner` 调 `.with_delta_sink(|d| state.publish_delta(&d))`；`publish_delta` 是 `broadcast::Sender::send`（非阻塞），不占 seq、不写 events。
- `agent_messages` 幂等：现 `insert_agent_message` 是普通 INSERT，同一 `(turn_id, ordinal)` 重放会报唯一约束错误（白板 §10 已登记）。B05 必须幂等化：写路径改为 `INSERT OR IGNORE` 或按 `(turn_id, ordinal)` 先查再插，`message_id` 稳定生成（由 turn_id+ordinal 派生，不随重试重铸）。
- transcript vs delta 分工：V7 `agent_messages`（transcript 读模型）是权威回放；`agent.delta` 是 ephemeral 实时投影；断线由 transcript 重拉补齐（ADR 0007/0008 已定），delta 永不落库。

## 8. API 与 F03 最小契约

- `POST /api/missions`：**自动启动**（§4.2）。响应保持 201 + `{mission,last_seq}`，`observation` 由 `queued` 派生为 `queued`；执行在后台推进，客户端经 SSE 观察。
- plan 预览/查询：**不加新端点**。DAG 边从 `GET /api/missions/{id}` 的 `nodes[]` 派生，但 `node_json` 目前不暴露 `deps`，B05 需在 node 投影补 `deps`（只读，不改 schema）。可选 `GET /api/missions/{id}/plan` 仅在有明确 F05 需求时再加。
- F03 最小契约：`nodes[]` 每项含 `id/state/attempt_no/retry_budget/deps`；`GET /api/missions/{id}/stream`（delta，无 seq）；`/api/events`（seq 游标）；控制面四端点。F03 无需手工 insert。
- 错误码/409：`409 mission_already_active`（重复启动）、`409 conflict`（非法状态迁移：pause 非 running、resume 非 paused、cancel 终态、retry 非 needs_recovery）。`mission_conflict` 保留给 create 冲突。

## 9. 安全与预算

- 并发上限：per-mission `max_parallel`（config，默认 2）+ 全局 node 并发上限（运行时注册表共享信号量，默认 4），两者取小；防模型请求打爆本机网关。
- 预算/工具审批：复用 `AgentRunner` 的 node/turn token 预算、`StoreApprovalGate`、`ApprovalPolicy`、`hive-tools` 统一 `policy→approval→execute→audit`。H00 已裁决（ADR-6）：planner 调用计入 Mission 预算，不得静默不计量。
- planner 预算落法：通过 Mission 级预算扣减方法记录 planner 的 requests/tokens（不新增 schema）；`plan.created/revised` payload 带 `usage` 供审计。预算超限则 Mission `failed`（`budget_exceeded`），不启动执行；若无法记录预算事实，planner 也 fail-closed。
- 网络/路径：`hive-policy` 的 SSRF/路径沙箱已冻结；planner 只发一次无工具模型请求。sandbox 根用 `config.sandbox_dir`。
- planner fail-closed：模型不可用或降级计划仍非法 → `mission.failed`，绝不伪造空 Plan 或 done。

## 10. 端到端验收矩阵

全部走真实 executor/Agent 路径，禁止手工 insert 冒充：

| 场景 | 步骤 | 断言 |
|---|---|---|
| 真 goal→planner→DAG→executor | POST goal → 自动启动 | 依次见 `mission.created/stated/plan.created`、`node.*`、`mission.done`；`GET /api/missions/{id}` nodes 状态终态且 `deps` 正确；transcript 有 assistant/tool 消息 |
| planner 降级 | 注入 429/坏 JSON | 见 `plan.degraded` + 通用四步仍跑完 |
| pause/cancel | 长 node 中途 pause/cancel | pause 后无新 `node.started`、在途 node 正常终态；cancel 后在途 node 转 `cancelled`、下游 `cancelled`，无重复 `node.started` |
| 重启恢复 | 跑到一半 kill -9 再启 | `run_startup_recovery` 撤销租约，`running` 无副作用→`ready`、有副作用→`needs_recovery`；未终态 Mission 自动续跑 |
| 并发/无重复 | 同 node 并发启动/同 turn 重放 | `on_started` 只 claim 一次，`agent_messages` 同 `(turn_id,ordinal)` 不重复、不报唯一约束错误 |
| 失败注入 | 模型 429/5xx、工具失败、DB busy | 429/5xx 网关内重试后 node 级重试（budget 内）；工具失败按重试预算；DB busy 因 busy_timeout=5s 等待后成功或明确报错 |

## 11. 实现 checkpoint（`qoder-cn/hmodel` max；B06 完成后再开）

- CP1 planner crate + 协议：新建 `hive-planner`，goal→`Plan`、`plan.degraded` 降级、校验；单测覆盖 429/坏 JSON/环/空 steps。产物：planner 单测绿 + `validate_plan` 边界。
- CP2 执行循环接线：`AppState` 增 db_path/config/dispatcher/gateway，`spawn_blocking`+`ThreadedExecutor`+`WorkerAgentExecutor`；`POST /api/missions` 自动启动 + 409 防护。产物：真 goal 一条龙到 `mission.done`。
- CP3 delta/transcript：`WorkerAgentExecutor` 增 delta sink → `publish_delta`；`agent_messages` 幂等化；`stream` 有真实 token 流。产物：SSE 收到 `agent.delta` + transcript 重拉一致。
- CP4 控制面+恢复：pause/cancel 与 scheduler/token 实际交互；重启恢复重驱动。产物：pause/cancel/重启三场景验收绿。
- CP5 边界+验收：并发上限、DB busy/失败注入、`deps` 投影、错误码 409 全绿；`scripts/verify.ps1` 通过。

文件所有权：`hive-server` 的 `lib.rs/routes.rs/state.rs/main.rs`（B05，与 B03/B04 串行）；`hive-runtime`（必要时 `WorkerAgentExecutor` sink 与 Plan 重建读模型）；新建 `crates/hive-planner/**`。不碰 `hive-store` schema/迁移（幂等化若需改 INSERT 语义，先报 H00）。

## 12. H00 裁决与风险

- ADR-1（accepted）：新建 `hive-planner`；只依赖 `hive-llm` + `hive-runtime`（及 planner 内部角色常量），不依赖 HTTP/store/schema。
- ADR-2（accepted）：`plan.created`/`plan.revised` 可追加 `steps[]`（`node_id/title/agent/model/objective/depends_on/retry_budget/workspace_root`）与 `usage`；既有字段不变，事件 `schema_version` 不变；`plan.degraded` 可带 `reason`/`fallback`。
- ADR-3（accepted）：`POST /api/missions` 自动启动并立即返回 201；重复启动 409 `mission_already_active`；`mission.started` 在 plan 安装后、首个 node 领取前发一次。
- ADR-4（accepted）：v1 不新增 V8，使用 `plan.created/revised` 事件重放重建 Plan；缺 `steps[]` 的非终态 Mission 恢复 fail-closed。事件保留策略只归档终态 Mission，非终态恢复安全。
- ADR-5（accepted）：pause 只到 node 边界，在途 node 跑完；cancel 用 token；节点级 retry 不复活终态 Run，执行时新建 Agent Session；用户追加要求才新建 Run。
- ADR-6（accepted）：planner usage 计入 Mission 预算；并发上限为 per-mission `max_parallel` 与全局上限取小；planner 无法计量时 fail-closed。
- **B06 前置（H00 新增）**：当前 `ModelCatalog::new()` 在 server 主进程为空，`/api/models` 与 `/ready` 不能依赖它；`ChatRequest`/`AgentSpec` 也没有 `reasoning_effort`。B06 必须先完成真实目录加载、effort 贯通与策略校验（HungerG 仅 `low/high/max`），B05 不得把固定模型名当成模型目录已就绪。
- 可在实现对话内决定：pipeline 内部命名、`plan_id` 派生、全局并发默认值、`deps` 只读投影字段名。

## Handoff

**状态**：H00 已收口，设计冻结；未实现。B06 是 B05 的前置包，B05 尚未创建。
**改动文件**：仅新增 `docs/design/B05-server-runtime.md`（H00 收口补裁决，见 ADR 0010）。
**验证证据**：只读检查了 `docs/ARCHITECTURE.md`、`docs/PROTOCOL.md`、`docs/design/H08-http-console.md`、`docs/reference/HIVE_BUILD_SPEC.md` §7/§8、`crates/hive-runtime/src/{threaded,scheduler,plan,recovery,lifecycle,delta,lib}.rs`、`crates/hive-server/src/{main,state,routes,lib,sse}.rs`、`crates/hive-agent/src/{runner,node_executor,worker_executor,spec,lib}.rs`、`crates/hive-llm/src/{gateway,transport,delta,catalog,wire}.rs`、`crates/hive-cli/src/main.rs`、`docs/ADR/0007|0008|0009`、`docs/desktop/{WHITEBOARD,ORCHESTRATION}.md`；确认 WAL+busy_timeout=5000 在 `hive-store/schema.rs`、`SCHEMA_VERSION=7`；实测 Magpie `qoder-cn/hmodel` 仅有 `low/high/max`。未运行 cargo。
**遗留风险**：B06 未完成前 `hive-server` 模型目录为空且 effort 不能生效；`Plan` spec 依赖新增 `steps[]`；`WorkerAgentExecutor` 无 delta sink（§7）；`agent_messages` 幂等缺失（§7）；pause 只到 node 边界（§5）。
**建议下一步**：先派 B06（模型目录 + effort），合并并验证后再派 B05；B05 按 CP1–CP5 执行，验收真实 goal→planner→DAG→executor→transcript/delta。
