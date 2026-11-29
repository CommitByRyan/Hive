# Hive Desktop — 对话编排手册

> 回答三个问题：拆成几个包、分几个对话、每个对话用什么模型。
> 本文件由 H00-D 维护；所有桌面实现对话开工前先读 `docs/desktop/WHITEBOARD.md` 与本文件。
> 模型变更（2026-11-25 晚）：撤销 HungerG 路由，后续新派发深水区统一用 `auto/deepseek-v4-pro` xhigh（Magpie 实测最高档，无 ultra）；历史对话的实际模型以白板记录为准，不追改。

## 1. 为什么拆对话

| 原因 | 后果 |
|---|---|
| 上下文稀缺 | 一个对话同时装后端契约、Tauri 壳、React 状态层、三视图 UI 会前后矛盾 |
| 写冲突 | `hive-server` 的 `lib.rs`/`routes.rs`/`state.rs` 与迁移目录只能单写者 |
| 可审计 | 实现者不能同时当验收者 |
| 模型差异 | 契约推理、工具密集实现、长 UI、打包对模型要求不同 |

结论：按可独立验收的垂直切片拆包，不按文件拆，也不按“前端/后端”一分为二。

## 2. 包卡（工作包）

### F00 前端契约（W0）

- 输入：`docs/PROTOCOL.md`、`docs/ARCHITECTURE.md`、`crates/hive-server/src/routes.rs`、`state.rs`、`lib.rs`、`crates/hive-store/src/schema.rs`。
- 输出：`docs/desktop/FRONTEND_CONTRACT.md`（唯一新增文件）。
- 内容：页面/路由/状态契约、API 契约（含 transcript、models、delta SSE、control、worktree/diff、approval）、Tauri 边界（origin/port/token/sidecar 生命周期）、模型路由 UI、验收标准。
- 禁止：写业务代码、改 schema/迁移/协议、跑 cargo。
- 验收：单文件、页面/状态/API 三张契约表完整、Tauri 边界明确、验收标准可检查。
- 模型：`auto/deepseek-v4-pro` xhigh；在 main 工作区单文件产出。

### B01 transcript + 模型目录（W0）

- 输入：`docs/PROTOCOL.md` §9/§10、`crates/hive-store/src/schema.rs`/`migration.rs`/`records.rs`/`store.rs`、`crates/hive-server/src/routes.rs`/`lib.rs`。
- 输出：V7 迁移 `agent_messages` 表 + transcript 读模型；`GET /api/missions/{id}/transcript`；`GET /api/models`；`docs/ADR/0007-*.md`。
- 范围：只改 `crates/hive-store`、`crates/hive-server`，新增 ADR 0007。不改 V1–V6 迁移。
- 禁止：改 `docs/PROTOCOL.md`（§10 的 V7 行留 H00）、改 V1–V6、push、归档。
- 验收：`pwsh -File scripts/cargo.ps1 test --workspace` 通过；fresh→V7 与 V6→V7 迁移双绿；transcript 分页默认 `turn_limit=50`、上限 200、响应含 `has_more`，禁止默认全量；`agent_messages` 随 mission 级联删除并纳入 retention 清理（ADR 0007 写明）；arguments/tool 内容脱敏、不回传密钥；`/api/models` 暴露 `pricing`、v1 不暴露 `native_endpoints`/`modalities`、示例 `reasoning_levels` 用真实值并标注非权威。
- 模型：`auto/deepseek-v4-pro` xhigh；独立 worktree；`HIVE_TOOLCHAIN_ROOT=<主仓绝对路径>`。

### B02 实时流/控制面（W1，等 B01 合并）

- 输出：ephemeral `agent.delta` SSE（不写 `events` 表）；pause/resume/cancel/retry/abort 控制端点；approval 完整参数（不含 diff，diff 由 B04 生成）；ADR 0008（`mission.paused`/`mission.resumed`）。
- 范围：`hive-llm` 增量发射、`hive-server` 路由/SSE/state、必要时 `hive-runtime` 控制。
- 禁止：与 B01/B03 抢 `lib.rs`/`routes.rs`/`state.rs`；写前端。
- 验收：delta 流 token 级实时、断线用 seq 补齐、cancel/pause/resume/retry 语义符合 PROTOCOL、审批参数完整。
- 模型：`auto/deepseek-v4-pro` xhigh。若实测过宽，允许 W1 中途拆 B02a/B02b，先报 H00。

### B03 Tauri 后端集成（W2，已合并）

- 输出：`origin_allowed` 放行 `tauri://localhost`/`http://tauri.localhost`；`HIVE_TOKEN` Bearer 校验（仅 live/ready 豁免，写端点绝不豁免，token 不入响应/日志/config_json）；`HIVE_PORT=0` 绑定临时端口并在 serve 前 stdout 打印单行 `HIVE_READY host=<host> port=<port>`（不含 token）；服务端响应 ctrl-c/关闭信号；`docs/ADR/0009-*.md`。
- 范围：`hive-config`（仅 `HIVE_PORT=0` 语义，H00 条件批准）、`hive-server`（`lib.rs`/`main.rs`/`state.rs`/`error.rs`/`routes.rs` 中与 origin/token/ready/shutdown 相关部分）。
- 禁止：改 V1–V7 schema/迁移、`docs/PROTOCOL.md`、F00 契约、`desktop/`、B04/B05 范围；不实现 Windows Job Object/sidecar 进程树回收（属 F01，B03 不得声称已验证）。
- 验收：Tauri WebView origin 放行且其余 origin 仍 403；Bearer 校验与无 token 兼容；`HIVE_PORT=0` 返回实际端口且 ready 行格式正确、日志不混入 stdout；ctrl-c 可优雅退出；真实 fmt/clippy/test/verify 通过。
- 模型：`auto/deepseek-v4.1-flash` high。

### B05D Server 运行时设计（W2，已收口）

- 背景：`POST /api/missions` 只创建 Mission/事件，不驱动 executor；没有 goal→Plan 规划器；`ThreadedExecutor::run` 未接到 server；B02 的 `agent.delta` 端点没有生产者。
- 输出：仅新增 `docs/design/B05-server-runtime.md`，≤350 行，中文、结论先行。
- 必须回答：goal→Plan 的 JSON 协议、校验与降级（`plan.degraded`）；Plan/NodeSpec/AgentSpec/角色 DAG 映射；planner 放新 crate 还是 `hive-runtime`/`hive-server`；server 执行循环与 `spawn_blocking`/独立 Store 连接/WAL/SQLite 单写者；pause/resume/cancel/retry 与 scheduler 交互；重启恢复；`with_delta_sink`→`AppState::publish_delta` 与 `agent_messages` 写入；`POST /api/missions` 是否自动启动与 plan 预览/查询；预算/审批/并发上限/安全边界。
- 禁止：写业务代码、跑 cargo、改 schema/迁移/PROTOCOL/F00 契约、改 `docs/desktop/WHITEBOARD.md`、push、归档。
- 验收：给出真实 goal→planner→DAG→executor→transcript/delta 端到端验收矩阵；planner 降级、pause/cancel、重启恢复、并发/无重复事件、失败注入；3–5 个实现 checkpoint、文件所有权、模型建议、风险与 ADR 候选（明确哪些需 H00 裁决）。
- 模型：设计已由 `auto/deepseek-v4-pro` xhigh 生成并收口；后续续写/复核用 `auto/deepseek-v4-pro` xhigh。独立 worktree，基线 `378dce8`。

### B06 模型策略与真实目录（W2 前置，B05 前必须完成）

- 输出：`hive-server` 启动时加载真实 Magpie `/v1/models`；`ChatRequest.reasoning_effort`、`AgentSpec.reasoning_effort`、`NodeSpec.reasoning_effort` 贯通；按 `ModelCatalog::supports_reasoning_level` 校验；HungerG 只允许 `low/high/max`。
- 范围：`hive-llm`、`hive-agent`、`hive-runtime`、`hive-server` 的目录/策略/请求装配；不改 schema、迁移、`docs/PROTOCOL.md`。F07 的本地持久化仍归前端。
- 禁止：把 `ModelCatalog::new()` 空目录当成 ready；给不支持 xhigh 的模型写 xhigh；用硬编码目录替代运行时目录。
- 验收：真实 Magpie 启动后 `/api/models` 返回非空目录且包含 `qoder-cn/hmodel`；`/ready` 只在目录真实可用时为 ready；effort 在 ChatRequest 中可观测且非法强度被拒绝；无 token/网络失败 fail-closed；`scripts/verify.ps1` 通过。
- 模型：`qoder-cn/hmodel` max；独立 worktree。

### B05 Server 执行运行时（W2，等 B06 合并）

- 输出：`hive-server` 驱动 executor/runner、`delta_tx` 生产者接线、`hive-planner`；必要时 `hive-runtime` 调整；`hive-store` 仅追加 Mission 生命周期/预算方法。
- 依赖：B03 已合并；B05D 已收口（ADR 0010）；B06 已合并；B05 与 B04 串行。
- 模型：首发 `qoder-cn/hmodel` max；后续 `auto/deepseek-v4-pro` xhigh。

### B04 Review 后端（W3，等 B03+B05 合并）

- 输出：worktree 列表/状态、diff、merge preview/apply、approval diff 上下文。
- 范围：`hive-workspace` 读侧 + `hive-server` 路由（`/api/worktrees`、`/api/diff`、`/api/merge` 等）。
- 禁止：写前端；与 B02/B03/B05 抢 `lib.rs`/`routes.rs`/`state.rs`。
- 验收：worktree 列表/状态可查；diff 可出；merge preview/apply 与 `hive-workspace` 语义一致；approval 带 diff 上下文。
- 模型：`auto/deepseek-v4-pro` xhigh。

### F01 Tauri 壳（W1）

- 输出：新建 `desktop/`：Tauri 2 + React 19 + TypeScript + IPC 桥 + sidecar 启动。
- 禁止：写业务视图；引入未确认依赖（npm 安装前先问）。
- 验收：`desktop/` 能拉起窗口、IPC 桩可调用、sidecar 骨架存在；不写“IPC 能读 health/state”；Tauri→Hive 真正联调归 F03（B03 合并后验证）。
- 模型：`auto/glm-5.3` high。

### F02 设计系统（blocked-on-user）

- 输出：`desktop/src/design/` 的 token、基础组件、布局。
- 验收：三模式可复用同一套组件；无样式漂移。
- 模型：`auto/glm-5.3` high。

### F03 数据层（W3，需 B05）

- 输出：`desktop/src/data/` 的 API client、SSE 重连、内存状态。
- 验收：transcript 重拉 + SSE 断线重连、状态一致；Tauri→Hive 真实联调在此验证。
- 模型：`auto/deepseek-v4.1-flash` high。

### F04 Mission 时间线 / Thread（W4）

- 输出：`desktop/src/views/thread/`。
- 验收：按 transcript 回放完整对话 + 实时 delta。
- 模型：`auto/glm-5.3` high。

### F05 DAG/Agent / Plan（W4）

- 输出：`desktop/src/views/plan/`。
- 验收：DAG 视图反映 node 状态；可暂停/取消/审批。
- 模型：`auto/glm-5.3` high。

### F06 Review / diff / worktree（W5）

- 输入：F02、F03、B04。
- 输出：`desktop/src/views/review/`。
- 验收：diff 展示、worktree 状态、审批决定闭环。
- 模型：`auto/glm-5.3` high。

### F07 模型/设置（W5）

- 输出：`desktop/src/views/settings/`，依赖 B06 的真实模型目录与强度能力。
- 验收：模型目录展示 + 路由/强度选择落库。
- 模型：`auto/glm-5.3` max。

### F08 Desktop 集成（W6，done）

- 输出：`desktop/src/main.tsx`、`desktop/src/app/**`、`styles.css`、`desktop/src-tauri/**`；真实 sidecar 进程树、随机 token、Mission 列表/新建、Thread/Plan/Review/Settings 四页接线。
- 验收：真实 release exe 拉起 sidecar，token 只留内存，四页常驻且路由切换保留局部状态，错误可操作，关窗无残留。已由独立验收确认。
- 模型：`auto/deepseek-v4-pro` xhigh。

### F09 桌面打包与 QA（W6，done）

- 输出：`desktop/scripts/**`、`desktop/package/**`、`docs/desktop/PACKAGING.md`；portable zip（含 `hive-desktop.exe` + 同目录 `hive-server.exe` + launcher + `SHA256SUMS.txt`）。
- 验收：干净解压即用；不设 `HIVE_SERVER_EXE`/`HIVE_DATA_DIR` 也能拉起 sidecar；四页/键盘/空态/错误态 QA；包内无 token/数据/日志。安装器/签名 blocked-on-user（MSVC/NSIS/WiX/证书缺失），不得声称“可安装”。
- 模型：`auto/deepseek-v4.1-flash` high。
- 合并：main `3ac12db`（feat）+ `e515cd7`（fix，QA 清理）；worktree `C:\Users\24096\.codex\worktrees\6042\Hive`，分支 `codex/f09-packaging`，HEAD `ef69aca`。
- 交付物：`C:\Users\24096\.codex\worktrees\6042\Hive\outputs\desktop\HiveDesktop-0.1.0-win-x64.zip`，7,008,715 B，SHA-256 `8aa6ec56ab61effcd9146943225fa883dd4461c035239365511dc20dfdd811ee`。
- 遗留：真实模型执行未验证；安装器/签名 blocked-on-user；QA 在默认数据目录留下一条 QA Mission；409 仅显示错误码（P3）。

### A01 独立审计（W7）

- F09 已放行 A01；基线为 F09 合并后的 main（含桌面白板与编排文档提交）。
- 输出：`docs/desktop/audits/A01-*.md`（只读）。
- 验收：P0/P1 分级、结论可合并/需修复。
- 模型：`auto/deepseek-v4-pro` xhigh；429 时按序 fallback `auto/kimi-k3.1-pro` high / `auto/mimo-v2.6-pro` high，不在一轮中途换模并记录原因。

## 3. 模型矩阵

| 模型 | 强项 | 适合 | 不适合 |
|---|---|---|---|
| `auto/deepseek-v4-pro` | 长链推理、状态机、并发；1M context；最高档 xhigh | 契约、schema、SSE、控制面、B05/B04 深水区 | 大量机械样板；没有 ultra |
| `auto/deepseek-v4.1-flash` | 工具调用稳、改动快 | 数据层、打包、脚手架 | 深水区并发 |
| `auto/glm-5.3` | 长文组织、UI | 视图、设计系统 | 并发证明 |
| `auto/kimi-k3.1-pro` | 长上下文、独立判断 | 只读审计 | 长跑实现 |
| `auto/gemini-3.8-flash` | 视觉 | 截图评审 | 关键路径 |

切换规则：

1. 只在阶段边界换模型，不在同一轮实现中途换。
2. 工具调用连续失败两次 → 换模型重试一次；仍失败 → H00-D 接管拆小。
3. 审计对话与被审对话不能是同一模型实例。
4. 2026-11-25 晚起不再新派 `qoder-cn/hmodel`（HungerG）；`auto/deepseek-v4-pro` 只有 `none/high/xhigh`，质量档用 `xhigh`，禁止写 `ultra`。

## 4. 创建对话的 prompt 模板

每个实现对话的 prompt 必须包含：

1. 先读 `docs/desktop/WHITEBOARD.md`、`docs/desktop/ORCHESTRATION.md`、根 `AGENTS.md`，再读指定源码。
2. 只改允许范围（明确列出文件），其余不动。
3. Rust 用 `$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'; pwsh -File scripts/cargo.ps1 <args>` / `scripts/verify.ps1`；前端 npm 安装依赖前先问。
4. 测试证据真实、写 handoff。
5. 不 push、不归档、不覆盖用户数据、不装新依赖（除非 H00/用户同意）。

## 5. 白板与文件所有权协议

- 唯一白板：`docs/desktop/WHITEBOARD.md`，只有 H00-D 写；实现对话通过 handoff 汇报。
- 每个对话开工第一件事：读白板 → 读 ORCHESTRATION.md → 读根 AGENTS.md，然后先给 3–5 步计划再动手。
- handoff 固定五段：状态 / 改动文件 / 验证证据 / 遗留风险 / 建议下一步。
- 文件所有权见白板 §5；`hive-server` 的 `lib.rs`/`routes.rs`/`state.rs` 同一时间只允许一个写者。

## 6. 并行与冲突

- 并行前提：稳定基线 commit + 独立 worktree。
- 每轮最多 3 个写对话，且 crate 不重叠、迁移目录不重叠、协议文件不重叠。
- `hive-server` 后端路由类工作默认串行（B01→B02→B03→B06→B05→B04）。
- 集成由 H00-D 做：按依赖顺序合并，合并后重跑 `scripts/verify.ps1`。

## 7. 失败模式与处置

| 失败模式 | 信号 | 处置 |
|---|---|---|
| 上下文漂移 | 违背冻结契约 | 停，回读白板/PROTOCOL，必要时重开 |
| 工具调用格式错误 | 连续两次解析失败 | 换模型；仍失败拆小 |
| 越界改动 | diff 出现范围外文件 | 回滚该对话产物，重派 |
| 只写不验 | 声称完成无命令输出 | 退回补验证 |
| 并行写冲突 | 同一文件两边改 | 停止并行，改单写者 |
