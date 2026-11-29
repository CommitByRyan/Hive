# Hive Desktop 子项目共享白板

> 桌面子项目唯一看板。由 H00-D 维护；H00-D 只改本文件与 `docs/desktop/ORCHESTRATION.md`，不改根 `WHITEBOARD.md`。
> 所有桌面实现对话开工前先读本文件、`docs/desktop/ORCHESTRATION.md` 与根 `AGENTS.md`。
> 最近更新：2026-11-29（F01–F09/A01 完成；H14/H15 硬化已合并；基线 `55fc42e`；仅剩安装器/签名 blocked-on-user 与 4 项残余）

## 0. 结论先行

Hive Desktop = Rust 后端（复用现有 `hive-server`/执行内核）+ Tauri 2 + React 19 + TypeScript。不是 Electron，不是浏览器套壳。
前端定位：Codex 式本地多 Agent 操作台，三模式 Thread（Mission 对话）/ Plan（DAG/Agent）/ Review（diff/worktree/审批）。
W0（F00 契约 + B01 transcript/模型目录）、W1（B02 + F01）、W2 后端（B03/B05D/B06/B05）均已合并。B06 已交付真实 Magpie 目录、`reasoning_effort` 贯通和默认 fail-closed 校验（`c156b32`，408 passed / 1 ignored）。B05 已交付 `40acc8d..c40fe5e`（7 个提交），独立审计 verdict `pass`（P0/P1=0），已合入 main `6b3e28c..1fe4995`，主仓复验 433 passed / 1 ignored。F01 已合入 main `00a34e7`（Tauri 壳、IPC 桩、sidecar 骨架；GNU 构建通过并真实拉起窗口），F02 已合入 main `cd8b902`（设计系统 17 files；`npm run build` exit 0），F03 已合入 main `c95d884`（数据层 14 files；`vitest` 30 passed / 1 skipped，真实 server HTTP+SSE 联调通过），F04 已合入 main `165d62e`（Thread 时间线 4 files；`npm run build` exit 0），F05 已合入 main `04e3ca2`（Plan DAG 7 files；`npm run build` exit 0；429 后切 ds4.1-flash 收尾）。B04H 已合入 main `3bbb754..b93b5f3`（独立复审 pass，P0/P1/P2=0、P3=1；467 passed / 1 ignored），F06 已合入 main `0ab3e9c`（Review 6 files/864 insertions；`npm run build` exit 0），F07 已合入 main `c1edff1`（Settings 6 files/940 insertions；`npm run build` exit 0）。F08 已合入 main `a641317`+`a73ab91`（Desktop 集成 12 files/2030 insertions；真实 sidecar/token/四页接线；独立验收确认 4 个 `.hive-route-slot` 常驻、Settings 选择跨路由保留、token 不落 URL/storage、关窗无残留）。F09 已合入 main `3ac12db`+`e515cd7`（portable zip 7,008,715 B、SHA-256 `8aa6ec…`；QA 两次 PASS、清理故障注入 exit 1、干净解压四页/键盘 QA 通过；`.gitignore` 追加 `/outputs/` 为 H00 批准的入库卫生例外）。W1–W7 完成；A01 独立审计已合入 main `76593ff`（worktree `7565f88`；verdict pass，P0/P1=0，P2=2，P3=7；审计复跑 467 passed / 1 ignored、zip/QA 证据一致）。H14 已合入 main `e5dfd7b`（CSP、retry 主场景、`audit_error` 注入、EventKind 显式别名、真实模型），H15 已合入 main `55fc42e`（Settings token 只读、HTTP 409 文案、sidecar 去重、QA 数据隔离、UI 扩展层）。A01 P2/P3 见 §10 收口表：除 retry 窄 TOCTOU、CSP 未抓 WebView console、隐藏页未做 profiler、Settings 窄窗信息密度外均已关闭或转为可接受遗留。安装器/签名 blocked-on-user（MSVC/NSIS/WiX/证书缺失）；真实模型已由 H14 验证（Mission `m_e61a4eca…` 终态 `done`，transcript 1 turn / 1 assistant）。前端使用项目内 npm（仅 `desktop/`），无需 MSVC。

## 1. 当前基线

- 仓库：`D:\Downloads\24096\Documents\AAA_codex_code\Hive`
- 代码基线：`55fc42e`（H14/H15 合并后）；最终 packaging 提交与白板/编排文档提交另计，以 `git log -1` 为准。
- Rust workspace + HTTP/SSE + 极简 Web 控制台；SQLite schema V7（B01 已加 `agent_messages`），事件 schema V1，Handoff schema V1。
- 远端 `origin=https://github.com/CommitByRyan/Hive.git`；`origin/main=38a7fa5`（0.1.2 已推送）。
- main 领先 `origin/main` 93 个提交（截至 H14/H15 合并与本次白板记录；W0/W1/W2 实现、`docs/desktop/` 编排、PROTOCOL 收口、B05D/ADR、B06、B05、B04/B04H、F01–F09、A01、H14/H15），未 push。
- 本机 Magpie 网关 `http://127.0.0.1:3425/v1`；`auto/*` 组 9 个模型，`workbuddy/*`/`workbuddy-ai/*`/`qoder-cn/*` 为固定路由备选。

## 2. 后端缺口（桌面必须补齐，不假设已有）

1. ~~只有 `message.user` 被持久化~~ → B01 已补 V7 `agent_messages` + transcript（`f42e9b3`）；B05 已补生产写入与幂等路径（已合并 `6b3e28c..1fe4995`）。
2. ~~没有 token 级实时流~~ → B02 已补 ephemeral `agent.delta` SSE（`8bb339f`）；B05 已接 `delta_tx` 生产者（已合并 `6b3e28c..1fe4995`）。
3. ~~没有 `GET /api/models`~~ → B01 已暴露（含 pricing，不含 native_endpoints/modalities）。
4. ~~没有 cancel/pause/resume/retry、approval 完整参数~~ → B02 已补（`8bb339f`）；worktree/diff/merge 待 B04。
5. `origin_allowed` 只允许 loopback 的 `http/https`；Tauri WebView 的 `tauri://localhost`/`http://tauri.localhost` 会 403；无本地 token、无 `HIVE_PORT=0` ready 握手、无 sidecar 进程回收 → B03 处理前三项，sidecar 回收属 F01。

## 3. 工作包总览

| 包 | 职责 | 主要文件 | 模型/强度 | 依赖 | 波次 |
|---|---|---|---|---|---|
| F00 | 前端契约（只写文档） | `docs/desktop/FRONTEND_CONTRACT.md` | `auto/deepseek-v4-pro` xhigh | 读 PROTOCOL/ARCHITECTURE/state | W0 |
| B01 | transcript + 模型目录 | `crates/hive-store`、`crates/hive-server`、ADR 0007 | `auto/deepseek-v4-pro` xhigh | 无（独立 worktree） | W0 |
| B02 | 实时流/控制面（不含 diff） | `hive-llm` 增量、`hive-server` 路由/SSE/state、`hive-runtime` 控制；H00 条件批准追加 `hive-store`（pause/resume/cancel 事务 + 审批参数查询，不改 schema/迁移/transcript 读语义）与 `hive-types`（`mission.paused`/`mission.resumed` EventKind）、老 Web 控制台命名事件；agent.delta、pause/resume/cancel/retry/abort、approval 完整参数；ADR 0008 + 事务测试；EventKind JSON `kind` 统一 dotted、反序列化兼容旧 snake_case、加回归测试 | `auto/deepseek-v4-pro` xhigh | B01 合并后 | W1 |
| B03 | Tauri 后端集成（已合并） | `hive-server`（origin/CORS/token/port0/ready/shutdown）、`hive-config`（仅 port 0）、ADR 0009 | `auto/deepseek-v4.1-flash` high | B02 合并后 | W2 done |
| B06 | 模型策略与真实目录（前置） | `hive-llm`（`ChatRequest.reasoning_effort`）、`hive-agent`（`AgentSpec`/runner）、`hive-runtime`（`NodeSpec`）、`hive-server`（启动加载 Magpie 目录）；不写 schema | `qoder-cn/hmodel` max | B03 合并后 | W2 前置 |
| B05 | Server 执行运行时（必须项） | `hive-server`（驱动 executor/runner、`delta_tx` 生产者接线；必要时 `hive-runtime`）、新建 `hive-planner`；`hive-store` 仅追加 Mission 生命周期方法，不改 schema | 首发 `qoder-cn/hmodel` max；后续 `auto/deepseek-v4-pro` xhigh | B06 合并后（与 B03/B04 串行，共享 hive-server） | W2 已交付，审计中 |
| B05D | Server 运行时设计（只写文档） | `docs/design/B05-server-runtime.md`（planner 协议、执行循环、恢复/取消、delta 接线、验收） | `auto/deepseek-v4-pro` xhigh | B03 合并后 | W2 设计 |
| B04 | Review 后端 | worktree 列表/状态、diff、merge preview/apply、approval diff 上下文 | `auto/deepseek-v4-pro` xhigh | B03 与 B05 合并后（共享 hive-server） | W3 |
| F01 | Tauri 壳（已合并） | 新建 `desktop/`（Tauri 2 + React 19 + TS + IPC） | `auto/glm-5.3` high | F00（契约）；Tauri↔Hive 联调归 F03 | W1 done |
| F02 | 设计系统（已合并） | `desktop/src/design/`（token、组件、布局） | `auto/glm-5.3` high | F00 | W2 done |
| F03 | 数据层（已合并） | `desktop/src/data/`（API client、SSE 重连、状态） | `auto/deepseek-v4.1-flash` high | F00、B02、B05（delta 生产者） | W2 done |
| F04 | Mission 时间线（Thread，已合并） | `desktop/src/views/thread/` | `auto/glm-5.3` high | F02、F03 | W4 done |
| F05 | DAG/Agent（Plan，已合并） | `desktop/src/views/plan/` | 首发 `auto/glm-5.3` high；429 后 `auto/deepseek-v4.1-flash` high 收尾 | F02、F03 | W4 done |
| F06 | Review（diff/worktree/审批，已合并） | `desktop/src/views/review/` | `auto/glm-5.3` high | F02、F03、B04 | W5 done |
| F07 | 模型/设置（已合并） | `desktop/src/views/settings/` | `auto/glm-5.3` max | F02、B01、B06 | W5 done |
| F08 | Desktop 集成（已合并） | `desktop/src/main.tsx`、`desktop/src/app/**`、`styles.css`、`src-tauri/**`；真实 sidecar + 四页 | `auto/deepseek-v4-pro` xhigh | F01–F07、B03/B04/B05 | W6 done |
| F09 | 打包/QA（已合并） | `desktop/scripts/**`、`desktop/package/**`、`docs/desktop/PACKAGING.md`；portable zip + launcher + SHA256 + 四页/键盘 QA | `auto/deepseek-v4.1-flash` high | F08 | W6 done |
| A01 | 独立审计（已完成） | 只读，`docs/desktop/audits/A01-*.md` | `auto/deepseek-v4-pro` xhigh（429 fallback kimi-k3.1-pro high / mimo-v2.6-pro high） | F08、F09、B01–B05 | W7 done/pass |
| H14 | 后端硬化与真实模型验收 | CSP（`tauri.conf`）、B05 retry 活跃循环边界、B04H `audit_error` 故障注入、EventKind legacy 歧义、真实 Magpie Mission 闭环 | `auto/deepseek-v4-pro` xhigh | A01；H15 不碰 `tauri.conf` | H 硬化 done/merged `e5dfd7b` |
| H15 | 桌面交互收口与 UI 扩展 | Settings token 误导、409 展示、隐藏页重渲染、`sidecar_start` 并发、QA 数据隔离、`UI_EXTENSION.md`、`ANTIGRAVITY_HANDOFF.md` | `auto/glm-5.3` max（429 后 ds4.1-flash high 收尾） | A01；不碰 `crates`/`desktop/src-tauri` | H 硬化 done/merged `55fc42e` |

## 4. 依赖图

```text
F00 ─┬─> B02 ──> F03 ─┬─> F04
     │                ├─> F05
     │                └─> F06
     ├─> B03 ──> F01 ─┘
     ├─> F02 ──> F04/F05/F06/F07
     └─> F07
B01 ──> B02（路由合并后再开）
B01 ──> B02 ──> B03 ──> B06 ──> B05 ──> B04（共享 hive-server lib.rs/routes.rs/state.rs，串行）
B05 ──> F03（delta 真正有生产者）
B05 ──> F04（时间线实时流）
B04 ──> F06（Review 后端）
B01+B06 ──> F07（模型目录 + 强度选择）
B01+B02+B03+B06+B05+B04 ──> A01
```

- `hive-server` 的 `lib.rs`/`routes.rs`/`state.rs` 是共享文件，B01→B02→B03→B06→B05→B04 默认串行。
- B05 是必须项：B02 的 `stream` 端点只是预留入口，`delta_tx` 在 server 进程内无生产者；F03/F04 依赖 B05 才拿到真实 token 流。
- F00 与 B01 并行：F00 只写文档，B01 只改 `hive-store`/`hive-server` + ADR，无文件重叠。
- F02/F03 可并行；F04/F05 依赖 F02+F03；F06/F07 在 F02/F03 之后。

## 5. 文件所有权（同一时间一个写者）

| 文件/目录 | 唯一写者 |
|---|---|
| `crates/hive-store/**` | B01（V7 读模型）；B02 仅条件追加 pause/resume/cancel 事务与审批参数查询；B05 仅追加 Mission 生命周期/预算辅助方法（均不改 schema/迁移/transcript 读语义） |
| `crates/hive-server/src/lib.rs`、`routes.rs`、`state.rs`、`sse.rs` | B01 → B02 → B03 → B06 → B05 → B04 串行 |
| `crates/hive-server/src/main.rs`（catalog/runner 接线）、`state.rs`（delta 生产者） | B06 → B05（与 B03/B04 串行） |
| `crates/hive-config/src/lib.rs` | B03 仅 `HIVE_PORT=0` 语义（H00 条件批准） |
| `crates/hive-llm/src/**` | B02（增量流，已完成）；B06 追加 `ChatRequest.reasoning_effort` 与目录加载适配 |
| `crates/hive-runtime/src/**` | B02（控制面，已完成）；B06 追加 `NodeSpec.reasoning_effort`；B05 追加执行所需类型/适配 |
| `crates/hive-agent/src/**` | B06 追加 `AgentSpec.reasoning_effort` 与请求注入；B05 接 delta sink |
| `crates/hive-planner/**` | B05（新建唯一写者） |
| `crates/hive-types/src/lib.rs` | B02 仅追加 `mission.paused`/`mission.resumed` EventKind（H00 条件批准）；B06 如需 effort 公共类型另行报 H00 |
| `crates/hive-workspace/src/**` | B04（worktree 列表/状态、diff、merge preview/apply） |
| `docs/ADR/0007-*.md` | B01 |
| `docs/desktop/FRONTEND_CONTRACT.md` | F00 |
| `docs/desktop/WHITEBOARD.md`、`ORCHESTRATION.md` | H00-D |
| `desktop/**` | F01 → F02/F03 → F04/F05/F06/F07 → F08 → F09（打包脚本/包模板；按目录细分） |

## 6. 执行波次

| 波次 | 对话 | 并行方式 |
|---|---|---|
| W0 | F00 + B01 | F00 main 单文件产出；B01 独立 worktree |
| W1 | B02 + F01 | 均已合并；F01 `00a34e7` |
| W2 | B03 done → B05D done → B06 done → B05 done + F02/F03 | 全部已合并；W2 完成 |
| W3 | B04 done + B04H done | 均已合并；B04H 审计闭环完成（467 passed / 1 ignored） |
| W4 | F04 + F05 | 均已合并 |
| W5 | F06 + F07 均 done | 均已合并 |
| W6 | F08 done → F09 done | F08 已合并；F09 已合并 `3ac12db`+`e515cd7`；W6 完成 |
| W7 | A01 done/pass | 已合并；P0/P1=0，P2=2，P3=7 |
| H | H14 + H15 done | 均已合并；H14 `e5dfd7b`、H15 `55fc42e` |

每轮最多 3 个写对话；W1 起按依赖合并结果逐个放行。H00 已批准 `desktop/` 内项目级 npm；未批准安装 MSVC 等系统工具。F01 已证明 GNU 工具链可构建并拉起壳。F08、F09、A01 均已合并；portable zip 可交付；安装器/签名 blocked-on-user（MSVC/NSIS/WiX/证书缺失）。W7/A01 已完成（pass）。

## 7. 模型路由

- 总编排副对话（H00-D）自 2026-11-25 起改用 `auto/deepseek-v4.1-flash` high 做轻量盯盘；B02 已完成，实际模型保留历史记录。
- 契约/深水区（自 2026-11-25 晚）：`auto/deepseek-v4-pro` xhigh（实测最高档）；不再新派 HungerG
- 历史完成记录中的实际模型不改写；B05 当前轮由 HungerG 启动、后续轮次已切 V4 Pro xhigh
- 工具型实现/壳/打包：`auto/deepseek-v4.1-flash` high
- 长 UI/设计系统：`auto/glm-5.3` high；复杂策略用 max
- 独立审计：`auto/kimi-k3.1-pro` high；可选 `workbuddy-ai/gpt-6.2-sol` ultra 只做一次深审
- 视觉/截图评审：`auto/gemini-3.8-flash` high
- 低风险脚手架/文档：`auto/glm-5.3-flash` high；`auto/hy4flash-free` high 仅限非关键内容
- 不要在一轮实现中途换模型；429 时按 `auto/*` 路由或 fallback 链切换，并在 handoff 记录。

- 2026-11-26 F05：首发 `auto/glm-5.3` high，Magpie 429 后由 H00 切 `auto/deepseek-v4.1-flash` high 续跑收尾；两个提交均在 `codex/f05-plan`。

## 8. 冻结契约与治理

- 根 `WHITEBOARD.md` 只有 H00 能改；H00-D 维护 `docs/desktop/WHITEBOARD.md`。
- `docs/PROTOCOL.md`、`docs/ARCHITECTURE.md`、`docs/ROADMAP.md`、根 `AGENTS.md` 是冻结契约；变更必须先 ADR，由 H00 收口。
- B01 只追加 V7 迁移，不改 V1–V6；写 ADR 0007，不直接改 `docs/PROTOCOL.md`（§10 的 V7 行由 H00 裁决后落笔）。
- 每个实现对话独立 Git worktree；`HIVE_TOOLCHAIN_ROOT=<主仓绝对路径>` + `scripts/cargo.ps1`/`scripts/verify.ps1`（Rust），npm 安装依赖前先问。
- 不 push、不归档、不建 tag/Release、不碰 `D:\Hive` 用户数据、不装新依赖/工具链（除非 H00 或用户明确同意）。

## 9. 活跃工作

| 对话 | threadId | 模型 | 范围 | commit | 状态 |
|---|---|---|---|---|---|
| F00 前端契约 | `01a210fe-7f5d-7a93-9a35-687ac9ac584d` | `auto/deepseek-v4-pro` xhigh | 只写 `docs/desktop/FRONTEND_CONTRACT.md`（main 工作区） | `081642d` | done, merged |
| B01 transcript/模型目录 | `01a210fe-b417-78f3-89c8-3bcdf43e4509` | `auto/deepseek-v4-pro` xhigh | `hive-store` V7 `agent_messages` + transcript 读模型；`hive-server` `GET /api/missions/{id}/transcript` + `GET /api/models`；ADR 0007 | worktree `2cdccc2` → main `f42e9b3` | done, merged |
| B02 实时流/控制面 | `01a21121-8c26-7991-9e9e-f2248fad439e` | `auto/deepseek-v4-pro` xhigh | `hive-llm`/`hive-agent`/`hive-runtime`/`hive-server`；agent.delta + pause/resume/cancel/retry/abort + approval 完整参数；ADR 0008 | worktree `58ab347` → main `8bb339f` | done, merged |
| B03 Tauri 后端集成 | `01a211cd-9df8-7dc3-84ff-e482c6651c6a` | `auto/deepseek-v4.1-flash` high | `hive-config`（仅 `HIVE_PORT=0`）、`hive-server`（origin/CORS/token/ready/shutdown）、ADR 0009 | worktree `91bf16e`+`5ed7dfe` → main `21f3679`/`378dce8` | done, merged |
| B05D Server 运行时设计 | `01a211e1-0d30-7f71-ba2e-3d525c1b2ae0` | `auto/deepseek-v4-pro` xhigh（生成）；H00 收口用 HungerG max | 只写 `docs/design/B05-server-runtime.md`；不写代码、不跑 cargo | worktree `a25d` `f6b9f1a` → main `3527692`；H00 `09800eb`；ADR 0010 | done, design accepted |
| B06 模型策略与真实目录 | `01a21292-01dc-7a10-9460-545f221ad338` | `qoder-cn/hmodel` max | `ModelCatalog` 真实加载、`ChatRequest/AgentSpec/NodeSpec` effort、执行前 fail-closed 校验；不改 schema | worktree `310aeea` → main `c156b32` | done, merged, verified 408/1 |
| B05 Server 执行运行时 | `01a212ba-6539-7ec2-89b8-fb6d1f1e9f3b` | 首发 `qoder-cn/hmodel` max；后续 `auto/deepseek-v4-pro` xhigh | `hive-server` 驱动 executor/runner、planner、`delta_tx` 生产者；必须走 `AppState::model_gateway` | `.codex/worktrees/b05a/Hive`，`40acc8d..c40fe5e` | done, merged `6b3e28c..1fe4995`, verified 433/1; audit pass P0/P1=0 |
| B04 Review 后端 | `01a21358-91c1-73e3-bfd3-6ad8218ad7a2` | `auto/deepseek-v4-pro` xhigh；修复/复审 H00 + `auto/kimi-k3.1-pro` high | worktree/status/diff/merge preview→approval/approval diff；approve 后真实 merge（互斥/消费/漂移校验/工具事件）；`hive-workspace` 读侧 + `hive-server` 路由；不改 schema | `C:\Users\24096\.codex\worktrees\b04a\Hive`，`427013f..1c6c2fa` | done, merged `fff2966..8fc3be6`, verified 454/1; audit pass P0/P1=0 |
| B04H 审计闭环 | `01a21551-def3-76c1-8029-3f9f3037d4cf` | `auto/deepseek-v4-pro` xhigh | `hive-server`（routes/state/lib）、必要时 `hive-workspace`、`hive-store` 审计辅助、ADR 0011；merge 审计链、`fs.write` 生产根、git/diff `spawn_blocking`、并发/漂移测试 | `C:\Users\24096\.codex\worktrees\e0ef\Hive`，分支 `codex/b04h-audit-hardening`，基线 `8964850` | done, merged `3bbb754..b93b5f3`; audit pass P0/P1/P2=0, P3=1; verified 467/1 |
| F01 Tauri 壳（W1） | `01a21551-a162-7051-8f8c-c9691bea2b0a` | `auto/glm-5.3` high | 新建 `desktop/`（Tauri 2 + React 19 + TS + Vite）、IPC 桩、sidecar 骨架；不接 health/state | worktree `c46d7ab` → main `00a34e7` | done, merged; npm build exit 0（Vite 30 modules）；GNU cargo build release exit 0；release exe 拉起 `Hive Desktop` 窗口 Responding=True；sidecar 仍占位 |
| F02 设计系统（W2） | `01a21570-fd25-73d1-ad53-91c298f5bf7f` | `auto/glm-5.3` high | `desktop/src/design/**` + `desktop/src/design.css`；token、基础组件、AppShell/Sidebar/WorkspaceLayout、preview；不接业务数据 | worktree `46d682d` → main `cd8b902` | done, merged; npm build exit 0（tsc + Vite 30 modules）；tsc --build exit 0；17 files/1325 insertions；preview 未挂载、未做视觉走查 |
| F03 数据层（W2） | `01a21571-136c-70c2-86bf-f49dda65a7ca` | `auto/deepseek-v4.1-flash` high | `desktop/src/data/**`；typed API client、SSE 重连、内存 store、错误/超时/abort；Vitest + 真实 server 联调 | worktree `f159c2e` → main `c95d884` | done, merged; `npm run build` exit 0；`vitest` 30 passed / 1 skipped；真实 server 4 条 HTTP+SSE 通过；token 不落 URL/storage |
| F04 Mission 时间线（W4） | `01a2157e-d5a9-7c23-8da1-5377636b32c0` | `auto/glm-5.3` high | `desktop/src/views/thread/**`；transcript 回放、delta、分页、重连、tool/approval 展示；只 import design/data | worktree `7b8a4d9` → main `165d62e` | done, merged; 4 files/889 insertions；npm build exit 0；未挂载 main.tsx |
| F05 DAG/Plan（W4） | `01a2157e-ecaf-7f71-88aa-00901be84f86` | 首发 `auto/glm-5.3` high；429 后 `auto/deepseek-v4.1-flash` high | `desktop/src/views/plan/**`；DAG 状态/依赖边、节点 inspector、pause/resume/cancel/retry/abort、approve/reject；只 import design/data | worktree `8bb3d72`（`54464e4`+`8bb3d72`）→ main `04e3ca2` | done, merged; 7 files/1359 insertions；npm build exit 0；未挂载 main.tsx |
| F06 Review（W5） | `01a2159e-c7fe-79a3-a651-a092f0f4e4b1` | `auto/glm-5.3` high | `desktop/src/views/review/**`；worktree 列表/状态、diff、merge preview/apply、approval approve/reject；只 import design/data | `C:\Users\24096\.codex\worktrees\17d1\Hive`，分支 `codex/f06-review`，基线 `d499973` | done, merged `0ab3e9c`; 6 files/864 insertions; npm build exit 0; 未挂载 main.tsx |
| F07 模型/设置（W5） | `01a2159e-e0ef-7a83-a6e8-cee9ba3e1f03` | `auto/glm-5.3` max | `desktop/src/views/settings/**`；模型目录/pricing/reasoning_levels、模型与 effort 选择、设置表单与校验；只 import design/data | `C:\Users\24096\.codex\worktrees\a8f9\Hive`，分支 `codex/f07-settings`，基线 `d499973` | done, merged `c1edff1`; 6 files/940 insertions; npm build exit 0; 未挂载 main.tsx |
| F08 Desktop 集成（W6） | `01a22142-42b2-7b10-9939-421979f5c915` | `auto/deepseek-v4-pro` xhigh | `main.tsx`/`app/**`/`styles.css`/`src-tauri/**`；真实 sidecar 进程树 + base_url/token、Mission 列表/新建、四页接线、错误态；只读复用 design/data/views | `C:\Users\24096\.codex\worktrees\b55f\Hive`，分支 `codex/f08-integration`，基线 `1a7c537` | done, merged main `a641317`+`a73ab91`; worktree `a809594`; independent pass |
| F09 桌面打包与 QA（W6） | `01a226a8-582c-7913-b392-c5327b35cd43` | `auto/deepseek-v4.1-flash` high | `desktop/scripts/**`、`desktop/package/**`、`docs/desktop/PACKAGING.md`；portable zip、launcher、SHA256、四页/键盘/错误态 QA；安装器/签名 blocked-on-user | `C:\Users\24096\.codex\worktrees\6042\Hive`，分支 `codex/f09-packaging`，基线 `a73ab91` | done, merged main `3ac12db`+`e515cd7`; worktree `ef69aca`; independent QA pass |
| A01 桌面独立审计（W7） | `01a226c7-b326-7193-8b70-2a67ef27b172` | `auto/deepseek-v4-pro` xhigh | 只读审计 F01–F09 全链、token/CORS、sidecar 生命周期、四页交互/键盘/错误态、portable zip/哈希、文档与证据一致性 | `C:\Users\24096\.codex\worktrees\2742\Hive`，分支 `codex/a01-desktop-audit`，基线 `0f00027`，HEAD `7565f88` | done, merged `76593ff`; verdict pass; P0/P1=0, P2=2, P3=7 |
| H14 后端硬化与真实模型验收 | `01a22741-2c5c-77e2-974c-1ae4ba77f612` | `auto/deepseek-v4-pro` xhigh | CSP（`tauri.conf`）、B05 retry 活跃循环边界、B04H `audit_error` 故障注入、EventKind legacy 歧义、真实 Magpie `auto/deepseek-v4.1-flash` Mission 闭环；不改 `desktop/src`、白板、schema | `C:\Users\24096\.codex\worktrees\ed5d\Hive`，分支 `codex/h14-hardening`，基线 `740229e`，HEAD `26b013b` | done, merged `e5dfd7b`; verify 470/1; real model pass; retry narrow TOCTOU residual |
| H15 桌面交互收口与 UI 扩展层 | `01a22741-5e39-75a3-87e3-c2cf73ac46af` | `auto/glm-5.3` max；WorkBuddy 429 后 `auto/deepseek-v4.1-flash` high 收尾 | Settings token 只读、HTTP 409 文案、隐藏页 memo、`sidecar_start` 去重、QA 临时 LOCALAPPDATA 隔离、UI token/theme 扩展层、`UI_EXTENSION.md`、`ANTIGRAVITY_HANDOFF.md`；不改 `crates`、`desktop/src-tauri`、白板 | `C:\Users\24096\.codex\worktrees\4ee9\Hive`，分支 `codex/h15-ui-extension`（worktree detached HEAD `740229e`），基线 `740229e`，HEAD `bf00733` | done, merged `55fc42e`; build/vitest/QA pass; memo profiler residual |

- B01 worktree：`C:\Users\24096\.codex\worktrees\dbfe\Hive`（detached HEAD，基线 `5efd2bd`）。
- B02 worktree：`C:\Users\24096\.codex\worktrees\7492\Hive`（detached HEAD，基线 `67cf970`）。
- B03 worktree：`C:\Users\24096\.codex\worktrees\7a68\Hive`（detached HEAD，基线 `26c9b86`，已交付）。
- B05D worktree：`C:\Users\24096\.codex\worktrees\a25d\Hive`（detached HEAD，基线 `9df0944`；只写设计文档）。
- B06 worktree：`C:\Users\24096\.codex\worktrees\37c6\Hive`（detached HEAD `310aeea`，基线 `83a0068`，已交付）。
- B05 worktree：`C:\Users\24096\.codex\worktrees\b05a\Hive`（分支 `codex/b05-server-runtime`，基线 `40acc8d`，HEAD `c40fe5e`，已合并）。
- B04 worktree：`C:\Users\24096\.codex\worktrees\b04a\Hive`（分支 `codex/b04-review-backend`，基线 `427013f`，HEAD `1c6c2fa`，已合并）。
- F01 worktree：`C:\Users\24096\.codex\worktrees\eb5e\Hive`（分支 `codex/f01-tauri-shell`，基线 `8964850`，HEAD `c46d7ab`，已合并）。
- B04H worktree：`C:\Users\24096\.codex\worktrees\e0ef\Hive`（分支 `codex/b04h-audit-hardening`，基线 `8964850`，HEAD `92f47fb`，已合并）。
- F02 worktree：`C:\Users\24096\.codex\worktrees\f850\Hive`（分支 `codex/f02-design-system`，基线 `f73b0c8`，HEAD `46d682d`，已合并）。
- F03 worktree：`C:\Users\24096\.codex\worktrees\28ef\Hive`（分支 `codex/f03-data-layer`，基线 `f73b0c8`，HEAD `f159c2e`，已合并）。
- F04 worktree：`C:\Users\24096\.codex\worktrees\eb27\Hive`（分支 `codex/f04-thread`，基线 `75c5131`，HEAD `7b8a4d9`，已合并）。
- F05 worktree：`C:\Users\24096\.codex\worktrees\1ca5\Hive`（分支 `codex/f05-plan`，基线 `75c5131`，HEAD `8bb3d72`，已合并）。
- F06 worktree：`C:\Users\24096\.codex\worktrees\17d1\Hive`（分支 `codex/f06-review`，基线 `d499973`，HEAD `a38ff71`，已合并）。
- F07 worktree：`C:\Users\24096\.codex\worktrees\a8f9\Hive`（分支 `codex/f07-settings`，基线 `d499973`，HEAD `36db179`，已合并）。
- F08 worktree：`C:\Users\24096\.codex\worktrees\b55f\Hive`（分支 `codex/f08-integration`，基线 `1a7c537`，HEAD `a809594`，已合并）。
- F09 worktree：`C:\Users\24096\.codex\worktrees\6042\Hive`（分支 `codex/f09-packaging`，基线 `a73ab91`，HEAD `ef69aca`，已合并）。
- A01 worktree：`C:\Users\24096\.codex\worktrees\2742\Hive`（分支 `codex/a01-desktop-audit`，基线 `0f00027`，HEAD `7565f88`，已合并）。
- H14 worktree：`C:\Users\24096\.codex\worktrees\ed5d\Hive`（分支 `codex/h14-hardening`，基线 `740229e`，HEAD `26b013b`，clean，已合并）。
- H15 worktree：`C:\Users\24096\.codex\worktrees\4ee9\Hive`（分支 `codex/h15-ui-extension` 指针在 `bf00733`；worktree detached HEAD `bf00733`，clean，已合并）。
- W0 派发基线 commit：`5efd2bd`（docs/desktop 白板与编排手册）。
- W0 合并后 main：`f42e9b3`；`scripts/verify.ps1` → `All checks passed`，362 passed / 1 ignored（hive-llm Magpie smoke）。
- B02 合并后 main：`8bb339f`；`scripts/verify.ps1` → `All checks passed`，375 passed / 1 ignored。
- B02 收口后 main：`26c9b86`；PROTOCOL §3/§10 已补 `mission.paused`/`mission.resumed` 与 dotted `kind` 规则。
- B03 合并后 main：`378dce8`；worktree 独立 `test --workspace` 与 `verify.ps1` 均通过（393 passed / 1 ignored），main 合并后 `verify.ps1` 复跑通过；真实进程验证 port=35297、live=200、无 token=401、有 token=200、Tauri Origin 放行、写端点无 token=401、Ctrl-C 退出。
- B06 合并后 main：`c156b32`；worktree `310aeea`；`scripts/verify.ps1` → `All checks passed`，408 passed / 1 ignored；独立审计 P0/P1/P2 清零。
- B05 合并后 main：`1fe4995`；worktree `c40fe5e`；独立审计 `pass`（P0/P1=0）；`scripts/verify.ps1` → `All checks passed`，433 passed / 1 ignored。
- B04 合并后 main：`8fc3be6`；worktree `1c6c2fa`；两轮独立审计后 `pass`（P0/P1=0）；`scripts/verify.ps1` → `All checks passed`，454 passed / 1 ignored（审计报告记 451）。
- B04H 合并后 main：`b93b5f3`；worktree `92f47fb`；5 个提交按序 cherry-pick（`c5f176a`/`3e6e9c0`/`8590240`/`f61037b`/`92f47fb`）；独立复审 `pass`（P0/P1/P2=0、P3=1）；467 passed / 1 ignored；定向 `hive-server --test api` 57 passed、`hive-store` 89 passed。
- F08 合并后 main：`a73ab91`（`a641317` feat + `a73ab91` fix）；worktree `a809594`；12 个 desktop 文件、2030 insertions；`npm run build` exit 0（76 modules）；GNU release 重建 exit 0；独立验收确认 4 个 `.hive-route-slot` 常驻、Settings 选择跨路由保留、token 不落 URL/localStorage/sessionStorage、关窗后 desktop 与 hive-server 均无残留。
- F09 合并后 main：`3ac12db`（`478c604` feat）+ `e515cd7`（`ef69aca` fix，QA 清理）；worktree 基线 `a73ab91`；portable zip `C:\Users\24096\.codex\worktrees\6042\Hive\outputs\desktop\HiveDesktop-0.1.0-win-x64.zip` 7,008,715 B，SHA-256 `8aa6ec56ab61effcd9146943225fa883dd4461c035239365511dc20dfdd811ee`；独立验收 npm build exit 0、server/desktop release 重建 exit 0、`qa-portable.ps1` 正常两次 PASS（端口 5619/5638）、`-FailAfterLaunch` exit 1 且清理本次实例、既有实例未被误杀；zip 含 7 文件（desktop/server/WebView2Loader/launcher/README/INSTALL/SHA256SUMS），无 db/token/log/data；干净解压默认发现启动（端口 27502）、live 200、无 token 401、伪 token 401、UI 已连接、四页常驻/空态/Tab 焦点/409 错误码/900×650 与 1200×800 无横向溢出通过，关窗无残留；QA 在默认数据目录 `%LOCALAPPDATA%\HiveDesktop\data` 创建一条 QA Mission（未删除用户数据）。真实模型执行未验证；409 仅显示错误码未同时显示 HTTP 状态（P3）。
- A01 合并后 main：`76593ff`（`7565f88`）；worktree `2742`；仅新增 `docs/desktop/audits/A01-desktop-audit.md` 39 行；verdict `pass`，P0/P1=0，P2=2（CSP null、B05 retry 活跃循环边界），P3=7；独立复核确认 CSP、Settings token、B05 retry、zip 哈希/包内 7 文件与文档一致；A01 自跑 npm build exit 0、`verify.ps1` 467 passed / 1 ignored、portable QA PASS + `-FailAfterLaunch` exit 1。
- H14 合并后 main：`e5dfd7b`（`26b013b`）；9 文件 +437/−13；`verify.ps1` fmt/clippy/test 全绿，470 passed / 0 failed / 1 ignored；定向 retry/audit_error/EventKind/numeric-string 测试均 ok；CSP release 包由 main 重构建后窗口/sidecar/live 200 通过；真实 Magpie Mission `m_e61a4eca-3cc7-4a8e-9910-2aa2c6cc629d` 终态 `done`，模型 `auto/deepseek-v4.1-flash`，transcript 1 turn / 1 assistant（`1 加 1 等于 2。`），事件到 `mission.done`；无 Key 入库。
- H15 合并后 main：`55fc42e`（`bf00733`）；19 文件 +399/−99；`npm run build` exit 0（76 modules，CSS 25.81 kB、JS 294.54 kB）；`vitest` 7 files、35 passed / 1 skipped（live-server 4 条集成测试已运行通过，唯一 skip 为“binary missing”包装测试）；H15 自报旧 zip sha 不采用，最终 zip 由 H00 在 H14/H15 合并后重建为 `HiveDesktop-0.1.0-win-x64.zip` 7,008,085 B、SHA-256 `a0c2e050ade45e681cd70e8f08c9c7de90baa269efb0d2222d07733f258528de`（与磁盘 `.sha256` 一致，见 `PACKAGING.md`），`qa-portable.ps1` PASS：窗口/sidecar/live 200/无 token 401/伪 token 401/关窗无残留/用户默认数据目录未变；截图 `thread-409.png`、`settings-token-readonly.png`、`route-state-retained.png` 已复核。
- F01 合并后 main：`00a34e7`；worktree `c46d7ab`；`desktop/` 32 files / 7069 insertions；`npm run build` → exit 0（Vite 30 modules）；GNU `cargo build --release` → exit 0；release exe 真实拉起 `Hive Desktop` 窗口 Responding=True；无 `/api/health`、`/api/state` 调用；token 仅 `token_configured` 布尔。
- F02 合并后 main：`cd8b902`；worktree `46d682d`；`desktop/src/design/` 17 files / 1325 insertions；`npm run build` → exit 0（tsc + Vite 30 modules）；`npx tsc --build` → exit 0；token 覆盖 Mission/Run/Node/Approval 契约枚举；preview 未挂载、未做视觉走查。
- F03 合并后 main：`c95d884`；worktree `f159c2e`；`desktop/src/data/` 12 files + package/lock，3201 insertions；`npm run build` → exit 0；`vitest` → 30 passed / 1 skipped（5 files）；真实 server `HIVE_READY port=17999`：无 token 401、health 200 schema 7、state 200、models 200、transcript 200、SSE `mission.created seq=2`、delta 200 握手；无残留进程/临时目录。
- F04 合并后 main：`165d62e`；worktree `7b8a4d9`；`desktop/src/views/thread/` 4 files / 889 insertions；`npm run build` → exit 0（tsc + Vite 30 modules）；无 fetch/invoke/API 调用；timeline 分页/delta 清理/重连状态/tool 脱敏有实现。
- F05 合并后 main：`04e3ca2`（`cf7dbd9`+`04e3ca2`）；worktree `8bb3d72`；`desktop/src/views/plan/` 7 files / 1359 insertions；`npm run build` → exit 0（tsc + Vite 30 modules）；无真实 fetch；preview 的 invoke 为本地 mock。
- F06 合并后 main：`0ab3e9c`；worktree `a38ff71`；`desktop/src/views/review/` 6 files / 864 insertions；`npm run build` → exit 0（tsc + Vite 30 modules）；无 fetch/invoke/API 调用；merge/approval 走注入回调。
- F07 合并后 main：`c1edff1`；worktree `36db179`；`desktop/src/views/settings/` 6 files / 940 insertions；`npm run build` → exit 0（tsc + Vite 30 modules）；无 fetch/Authorization/localStorage/sessionStorage；base URL 校验 loopback+显式端口；effort 只从目录 `reasoning_levels` 选择。

## 10. 阻塞与决策

| 项 | 影响 | 需谁处理 |
|---|---|---|
| B01 依赖 `HIVE_TOOLCHAIN_ROOT` 才找得到被忽略的 `work/` 工具链 | worktree 无 `work/`，裸 cargo 会误用全局工具链 | B01 按 prompt 设置环境变量 |
| `docs/PROTOCOL.md` §10 需补 V7 `agent_messages` 行 | 契约冻结文件，B01 不写 | H00 在 B01 ADR 后收口 |
| F00 与 B01 并行时的接口形状 | B01 按本白板 §2 已指定的最小端点实现；F00 补全契约；偏差由 H00-D 收敛 | H00-D |
| `GET /api/models` 是否暴露 pricing/native_endpoints | F00 只给推荐与风险，不替 H00 决定 | H00 收口 |
| B02 若实测过宽 | 允许 W1 中途拆 B02a/B02b，但先报 H00 | H00-D |
| B02 与 B03 都改 `hive-server` 的 `lib.rs`/`state.rs` | 原拆分把 B02/B03 同波并行会写冲突，已改为 B02→B03 串行 | H00-D |
| B02 条件扩展 `hive-store`/`hive-types` | H00 条件批准：仅追加事务/查询与 EventKind，不改 schema/迁移/transcript 读语义；需 ADR 0008 + 事务测试 | H00 已批，B02 执行 |
| EventKind JSON `kind` 现状 snake_case（如 `mission_paused`），而 SSE event 行/DB kind 列/前端契约要求 dotted（`mission.paused`） | H00 批准 B02 修：序列化统一 dotted、反序列化兼容旧 snake_case、加回归测试、ADR 0008 记录 | H00 已批，B02 执行 |
| B03 条件扩展 `hive-config` | H00 条件批准：仅 `HIVE_PORT=0` 语义，不改其他配置契约 | H00 已批，B03 执行 |
| B03 合并后先 B06 再 B05 | `hive-server` 共享文件串行；B05D 已收口；B06 已合并，B05 现在开始 | H00-D 守门 |
| `hive-server` 主进程用 `ModelCatalog::new()`，真实 `/api/models` 为空 | 已由 B06 修复：启动加载真实目录，目录不可用则 `/ready` fail-closed | B06 已完成 |
| `ChatRequest`/`AgentSpec`/`NodeSpec` 没有 `reasoning_effort` | 已由 B06 贯通；B05 必须继续使用 `state.model_gateway` | B06 已完成 |
| `plan.created` 既有 payload 只有 node_id/deps，没有 role/model/objective | 重启无法重建可执行的 Plan，F05 也无法显示节点语义 | B05（ADR 0010 追加可选 `steps[]`） |
| B05 需要 Mission `queued→planning→running` 与预算扣减的同事务方法 | 不改 schema 就无法复用现有状态+事件原子性 | B05 仅追加 store 方法，H00 已条件批准 |
| Tauri Windows 原生构建缺 MSVC（只有 stable-x86_64-pc-windows-gnu，cl.exe/link.exe 未找到） | F01 已证明 GNU 可构建壳/窗口；安装包、签名、Windows 安装器等后续阶段仍需 MSVC/工具授权 | H00/用户 |
| npm install 需先报批 | 已批准 `desktop/` 内项目级 npm；全局包仍禁止 | H00 已批 |
| F01 已创建并合并（`00a34e7`） | H00 批准 `desktop/` 内项目级 npm；MSVC 未安装，GNU 工具链已证明可构建并拉起壳 | H00/用户 |
| F02 preview 未挂载到应用，未做浏览器视觉走查/WCAG 实测 | 仅 tsc 类型检查与构建通过；视觉/键盘验收留给 F04+ 或 F08 QA | 后续阶段 |
| F03 SSE 仅 Node fetch 联调，未在真实 Tauri WebView/CORS 预检复测 | token 走 Authorization 头，不落 URL/storage；WebView 下的 fetch 流与 CORS 需 F08 或后续复测 | 后续阶段 |
| F03 真实模型/B05 delta 未触发，delta 仅 200 握手；`/api/models` 目录不可达为空 | transcript/approval/worktree merge 的真实数据联调需等 B04H/B05 目录可用；token 级 delta 帧未验证 | 后续阶段 |
| F04 未挂载 main.tsx，未做 Tauri WebView/键盘/WCAG 走查 | 仅 tsc + Vite 构建与 fixtures；前端二次脱敏仅是展示层兜底，权威脱敏仍在服务端 | 后续阶段 |
| F05 未挂载 main.tsx/路由，未做真实浏览器视觉/键盘走查；控制回调未接真实 ApiClient/MissionSession | DAG 为简单分层布局，复杂环/超深图边线可能重叠，仅滚动无缩放；steps 元数据需调用方从 plan.created/plan.revised 提取 | 后续阶段 |
| F06 未挂载 main.tsx，未接真实 worktree/审批联调；diff null 边界与键盘路径待 F08 | merge preview 冲突路径为启发式解析；真实 diff/approval 联调留给 F08/A01 | 后续阶段 |
| F07 未挂载 main.tsx，未接真实目录/保存；token 生命周期归宿主；未做浏览器视觉/键盘走查 | 设置表单只在 fixtures 上验证；真实保存与 token 注入由 F08/宿主接线 | 后续阶段 |
| `docs/PROTOCOL.md` §10 需补 V7 行（B01 已写 ADR 0007，未碰 PROTOCOL） | 仍待 H00 收口 | H00 |
| transcript 响应多一个 `next_turn_offset` 附加字段（§4.2 未列，F03 可忽略或使用） | 良性附加，是否要求移除由 H00 定 | H00 |
| EventKind 反序列化用“首个 `_` → `.`”兼容旧 snake_case | 未来若事件 domain 名含下划线会歧义 | 已由 H14 关闭：`EventKind::parse_legacy()` 显式别名表，未知/歧义拒绝；ADR 0012 |
| `insert_agent_message` 是普通 INSERT，靠 `UNIQUE(turn_id, ordinal)` 拦重复 | 已由 B05 解决：`ON CONFLICT DO NOTHING` + 稳定 `am_{turn_id}_{ordinal}`，同 turn 重放幂等测试通过 | done |
| pause 只改 mission/run 状态，不停止在途 Node | 已由 B05 验证：node 边界暂停，在途节点跑完后停在循环轮询，resume 续跑 | done |
| B05 retry 在 mission 仍有活跃循环时的边界 | 主场景已由 H14 关闭：活跃检查先于状态变更，409 不产生孤儿 ready；仍有一个窄 TOCTOU 窗口 | 已关闭主场景；窄 TOCTOU 保留为残余 |
| B05 两处死代码与自动启动失败仅日志 | `DegradeReason::BudgetExceeded`、`finish_mission_and_emit` 无调用方；`create_mission` 启动失败只 eprintln | 遗留 P3，不阻塞 |
| B04 merge 工具事件未走统一 tool_calls/tool_audit | approve 执行的 merge 用 `append_event` 写 `node.tool_call`/`node.tool_result`，未落 `tool_calls` 事实行与 `tool_audit` 链 | 已由 B04H 修复：approve merge 走 `append_approval_tool_event`，同事务落 tool_calls/budget/tool_audit | done |
| B04 `fs.write` approval diff 按项目根计算 | 生产工具写入根是 `sandbox_dir`，同名文件可能产生误导性 diff | 已由 B04H 修复：按 `resolve_relative` 结果与实际工具工作区根计算；未配 sandbox 时仍回退 workspace_root | done（残余风险已记录） |
| B04 Git/diff 在 async handler 同步执行 | 高并发会阻塞 Tokio 工作线程；ADR 0011 已披露 | 已由 B04H 修复：git/diff 移入 `spawn_blocking`；仍用 Tokio 默认池，无独立硬上限 | done（残余风险已记录） |
| B04H result 审计失败 `audit_error` 故障注入未覆盖 | 代码保留 merged/conflicts + audit_error | 已由 H14 关闭：测试 seam + 端到端回归 |
| B04H `spawn_blocking` 无独立有界池 | 高并发 diff/merge 与运行时共享 Tokio 默认池 | 遗留风险，后续按负载观测再定 |
| B04H 未配 sandbox 时 `fs.write` diff 回退 workspace_root | 仅影响未配置工具 sandbox 的部署形态 | 遗留风险，F08/部署时校验 |
| F08 四页常驻会提前请求 Review worktrees | 页面启动即挂载，client 就绪时 Review 做一次 `/api/worktrees`，即使当前在 Thread；单次请求、无轮询 | 可接受；F09/A01 复核 |
| F08 隐藏页仍随 store 重渲染 | 只切换 `hidden`，未做虚拟化 | H15 已加 memo/稳定回调；未做 profiler 基准，保留为残余 |
| F08 `desktop/src-tauri/Cargo.lock` 锁定 hyper 1.12.0 | 本机离线缓存无 1.13.0 crate；仅 desktop 子 workspace，主 workspace 未变 | 记录，不阻塞 |
| F09 安装器/签名不可交付 | MSVC/Build Tools、NSIS/WiX、代码签名证书均缺失；Tauri `bundle.active=false` | blocked-on-user；portable zip 已合入 main，不声称可安装 |
| F09 打包提交含 `.gitignore` 追加 `/outputs/` | 超出 prompt 明列的 desktop/scripts、desktop/package、PACKAGING.md 范围；用途是阻止 zip 入库 | H00 已批准为例外，不移除 |
| F09 真实模型执行未验证；409 仅显示错误码 | 真实模型已由 H14 验证；H15 已显示 `HTTP 409 · code` | done |
| F09 QA 在默认数据目录留下一条 QA Mission | F09 历史 Mission 仍在 `%LOCALAPPDATA%\HiveDesktop\data`；H15 起 QA 使用临时 LOCALAPPDATA 并快照校验用户目录未变 | 新 QA 已隔离；历史数据不删除 |
| A01 P2：Tauri `security.csp:null` | WebView 无 CSP 纵深防御 | 已由 H14 关闭：生产 CSP + `devCsp`；release 启动验证通过 |
| A01 P3：Settings token 输入被 `saveSettings` 静默忽略 | 仅保存 model/effort，但 UI 提示“已保存” | 已由 H15 关闭：移除输入，改为只读说明 |
| A01 P3：`sidecar_start` 并发竞态 | Rust 命令无互斥 | H15 已在前端加 start coordinator + 去重/失败重试测试；Rust 命令本身仍未加锁 |
| H14 残余：retry 窄 TOCTOU | 活跃检查通过到 `resume_mission_after_retry` 之间 mission 并发启动时，节点可能转 ready 后被拒收 | 残余，暂不做 spawn 预留/大改 runtime |
| H14 残余：CSP 未抓 WebView console | 通过窗口启动 + sidecar 可达 + `connect-src` 白名单验证；未从 JS console 证明零 violation | 残余，后续可用 WebView 调试验证 |
| H15 残余：隐藏页未做 profiler | 仅 React.memo/稳定回调；未引入 selector/基准 | 残余，低风险 |
| H15 残余：Settings 窄窗信息密度 | 单列滚动可用，未做视觉重设计 | 残余，低风险 |

### A01 审计结果（2026-11-29，pass）

- verdict `pass`；P0/P1=0；P2=2、P3=7，均不阻塞。
- 收口表：

| A01 项 | 状态 | 证据 |
|---|---|---|
| P2 CSP `security.csp:null` | closed | H14 `e5dfd7b`：生产 CSP + `devCsp`；main 重建 release + portable QA 窗口/sidecar/live 通过 |
| P2 B05 retry 活跃循环边界 | closed（主场景）+ residual（窄 TOCTOU） | H14 定向测试 `retry_node_with_active_loop_returns_409_without_orphan_ready`；并发启动窗口仍存 |
| P3 Settings token 静默忽略 | closed | H15 移除输入，改为宿主注入只读说明 |
| P3 409 仅错误码 | closed | H15 `describeActionError` + 测试/截图显示 `HTTP 409 · mission_not_accepting_messages` |
| P3 `audit_error` 未故障注入 | closed | H14 `merge_result_audit_failure_preserves_merge_and_reports_audit_error` 通过 |
| P3 EventKind legacy 歧义 | closed | H14 `parse_legacy()` 显式别名 + ADR 0012 + 回归测试 |
| P3 隐藏页重渲染 | partial | H15 memo/稳定回调；未做 profiler，保留残余 |
| P3 `sidecar_start` 并发 | closed（UI 层） | H15 start coordinator + 去重/失败重试测试；Rust 命令未加锁 |
| P3 QA 默认数据目录 | closed（新 QA） | H15 临时 LOCALAPPDATA + 用户目录快照；历史 F09 Mission 保留不删 |

- 剩余 only：安装器/签名 blocked-on-user；H14 retry 窄 TOCTOU；CSP 未从 WebView console 抓零 violation；H15 隐藏页 memo 未做 profiler；Settings 窄窗信息密度。其余 A01 P2/P3 已关闭。

## 11. H00 裁决（2026-11-25，已生效）

1. `GET /api/models` 暴露 `pricing`；`native_endpoints`/`modalities` v1 不暴露。示例 `reasoning_levels` 用真实值（2026-11-25 实测：`qoder-cn/hmodel` 为 low/high/max，`auto/deepseek-v4-pro` 为 none/high/xhigh），并标注示例非权威、运行时以目录为准。
2. transcript 分页：默认 `turn_limit=50`、上限 200、响应含 `has_more`，禁止默认全量。V7 `agent_messages` 随 mission 级联删除并纳入 retention 清理，不得成为无限期影子存储；ADR 0007 写明级联/保留策略。API 返回的 arguments/tool 内容脱敏，禁止回传密钥。
3. worktree/diff/merge 端点归 B04；approval 的 diff 由 B04 生成。B02 只保留 agent.delta、pause/resume/cancel/retry/abort、approval 完整参数。
4. pause/resume 新增持久事件 `mission.paused`/`mission.resumed`，写 ADR 0008（B02 负责）；不走“前端重拉快照”规避事件。不改 `docs/PROTOCOL.md`，H00 后续统一收口。
5. F01 验收：`desktop/` 能拉起窗口、IPC 桩可调用、sidecar 骨架存在；不写“IPC 能读 health/state”。Tauri→Hive 真正联调归 F03（B03 合并后验证）。
6. B02 已完成，实际使用 `auto/deepseek-v4-pro` xhigh；2026-11-25 曾短暂切到 HungerG，当晚撤销。后续 B05 下一轮起、B04 及新对话统一用 `auto/deepseek-v4-pro` xhigh。F01 用 `auto/glm-5.3` high。
7. B05D 设计接受，ADR 0010 生效；`hive-planner` 新建，Plan 事件追加可选 `steps[]`/`usage`，v1 不新增 V8。
8. B06 已合并（`c156b32`）：真实 Magpie 目录、`reasoning_effort` 贯通、默认 fail-closed 目录校验、HungerG low/high/max。B05 必须通过 `AppState::model_gateway` 注入目录，不得裸用 `Gateway::new` 后直接发请求。
9. B05 允许在 `hive-store` 追加 Mission 生命周期与预算辅助方法，但不得改 V1–V7 schema/迁移/transcript 读语义；需事务测试。
10. 未来派发统一：深水区 `auto/deepseek-v4-pro` xhigh（质量优先，实测最高档）；轻量工具/数据/打包 `auto/deepseek-v4.1-flash` high；不在同一轮实现中途换模型，B05 当前轮完成后切换。
11. B05 的 goal→Plan、executor 驱动、pause/cancel/retry、transcript/delta 与恢复验收，以 ADR 0010 + `docs/design/B05-server-runtime.md` §11 CP1–CP5 为准。
12. B04 merge 语义按 `FRONTEND_CONTRACT.md` §4.5 闭环：`POST /worktrees/{id}/merge` 只建 pending approval；`approve` 后由后端在单临界区内复查 node attempt/lease、worktree/branch/clean/base，`consume_approval` 防重放，再执行 `git merge`。冲突/失败必须显式返回，不得冒充 merged；失败后重新发起审批。统一 `tool_calls`/`tool_audit`、sandbox diff 根与 `spawn_blocking` 列为 P2 后续。
