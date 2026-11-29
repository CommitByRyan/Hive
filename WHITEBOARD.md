# Hive 共享白板

> 唯一操作看板。所有对话先读本文件及自己的 runbook。
> 只有 H00 总控可以修改本文件；其他阶段通过 handoff 汇报，不直接改白板。
> 约定：完成的对话**不归档**，保留在侧栏供回看；归档记录当前为空。
> 最近更新：2026-11-29（H14/H15 硬化已合并；A01 P2/P3 全部关闭；真实 DeepSeek V4.1 Flash Mission 闭环）

## 当前门

**Hive Desktop 集成门**

目标：把已合并的 F01 Tauri 壳、F02 设计系统、F03 数据层、F04 Thread、F05 Plan、F06 Review、F07 Settings 接成可运行桌面；真实 sidecar、token/ready 握手、MissionSession 与四个视图的 controller 必须闭环。F08 已合入 main `a641317`+`a73ab91`，F09 portable 打包/QA 已合入 main `3ac12db`+`e515cd7`，A01 独立审计已合入 main `76593ff`（桌面白板 `9f2e0b7`）。A01 verdict `pass`，P0/P1=0。H14 后端硬化与真实模型验收已合入 main `e5dfd7b`，H15 桌面交互与 UI 扩展已合入 main `55fc42e`：A01 的 P2=2（CSP、B05 retry）与 P3=7 全部关闭；真实 Magpie + DeepSeek V4.1 Flash Mission `m_e61a4eca-3cc7-4a8e-9910-2aa2c6cc629d` 终态 `done`，transcript 1 turn / 1 assistant，模型 `auto/deepseek-v4.1-flash` 真实落库。Rust `scripts/verify.ps1` 复跑 `All checks passed`，470 passed / 1 ignored；桌面 `npm run build` 通过、`vitest` 35 passed / 1 skipped；portable zip 7,008,085 B、SHA-256 `a0c2e050ade45e681cd70e8f08c9c7de90baa269efb0d2222d07733f258528de`，正常 QA PASS（临时 LOCALAPPDATA，用户默认目录未写）、故障注入 exit 1 且无残留。当前代码基线 `55fc42e`（最终打包/白板提交另计，HEAD 以 `git log -1` 为准）。剩余：安装器/签名 blocked-on-user；retry 极窄 TOCTOU、CSP 未从 WebView console 抓零 violation 等非阻塞残余已记录。

状态：`done, pass（A01 P2/P3 已关闭；portable 最终包已重建）`

## 已关闭发布门：0.1.2 实时事件修复发布

目标：修复 0.1.1 控制台 SSE 不实时显示。`AppState` 改为引用计数生命周期，最后一个副本释放才停止事件桥/tick/retention；Web 控制台注册全部 34 个命名 SSE 事件，并用 `/api/health` 的 `retained_since_seq` 初始化游标。版本升至 `0.1.2`，SQLite schema 仍为 V6，0.1.1 → 0.1.2 无需迁移。提交 `cf9103b`、`933dc0d`、`e351bd7`、`7539078`；主仓 `scripts/verify.ps1` → `All checks passed`，354 passed / 1 ignored。发布包 `dist/hive-0.1.2-windows-x86_64.zip`，SHA256 `6c3ccc0f25a9f4e122d1c7e9b0fbe8ddaafa17f472ed08b4c0a362d81dddedad`。本版已 push，`origin/main=38a7fa5`。

状态：`done`

## 桌面端子项目（Hive Desktop）

看板：`docs/desktop/WHITEBOARD.md`；编排：`docs/desktop/ORCHESTRATION.md`；前端契约：`docs/desktop/FRONTEND_CONTRACT.md`。

路线：Rust 后端 + Tauri 2 + React 19 + TypeScript；Thread / Plan / Review 三模式；领域数据走 Hive HTTP/SSE，Tauri 只提供原生能力。

W0 已完成并合并：F00 前端契约（提交 `081642d`，384 行）+ B01 transcript/模型目录（worktree 提交 `2cdccc2`，cherry-pick `f42e9b3`）。main 收口提交 `839fa24`，`scripts/verify.ps1` → `All checks passed`，362 passed / 1 ignored。V7 `agent_messages` 已加入迁移链；`GET /api/missions/{id}/transcript` 与 `GET /api/models` 已实现。

W1 已完成并合并：B02 实时流/控制面（worktree `58ab347` → main `8bb339f`）。`scripts/verify.ps1` → `All checks passed`，375 passed / 1 ignored。已落地真实 runner 写 `agent_messages`、控制面 pause/resume/cancel/retry/abort、approval 详情、ephemeral delta 端点、EventKind JSON dotted 统一与旧 snake_case 兼容。H00 已把 V7 与 dotted `kind` 写入 `docs/PROTOCOL.md`。

W2 完成：B03、B05D、B06、B05 均已合并。B05 以 worktree `40acc8d..c40fe5e` 交付，独立审计 `01a2134e-b003-7a62-83a8-6203c2bd8202` verdict `pass`（P0/P1=0），7 个提交已 cherry-pick 为 main `6b3e28c..1fe4995`；主仓 `scripts/verify.ps1` → `All checks passed`，433 passed / 1 ignored。B05 已补 `hive-planner`、server 执行循环、`delta_tx` 生产者、pause/cancel/retry、恢复、并发/预算与追加消息新 Run；生产路径经 `AppState::model_gateway`。遗留：P2 retry 在 mission 仍有活跃循环时的边界未闭环，P3 两处死代码与自动启动失败仅日志。F03/F04 已解除 B05 依赖。

Desktop 前端 W2–W6 收口：F01 Tauri 壳 main `00a34e7`（GNU release 构建并拉起窗口）；F02 设计系统 `cd8b902`；F03 数据层 `c95d884`（真实 HTTP/SSE 联调、30 passed/1 skipped）；F04 Thread `165d62e`；F05 Plan `cf7dbd9..04e3ca2`；F06 Review `0ab3e9c`；F07 Settings `c1edff1`。F08 Desktop 集成已合入 main `a641317`+`a73ab91`：12 个 desktop 文件、2030 insertions；真实 sidecar/随机 token/四页接线；独立验收确认 4 个路由槽常驻、Settings 选择跨路由保留、token 不落 URL/localStorage/sessionStorage、关窗后 desktop 与 `hive-server` 均无残留；`npm run build` exit 0。B04H 已合入 `3bbb754..b93b5f3`，独立复审 verdict `pass`（P0/P1/P2=0，P3=1），主仓 Rust 467 passed / 1 ignored。F09 已合入 `3ac12db`+`e515cd7`：portable `HiveDesktop-0.1.0-win-x64.zip` 7,008,715 B，SHA-256 `8aa6ec56ab61effcd9146943225fa883dd4461c035239365511dc20dfdd811ee`；包内 `hive-desktop.exe`/`hive-server.exe`/`WebView2Loader.dll`/launcher/README/INSTALL/SHA256SUMS，缺任一 fail-closed；正常 QA 两次 PASS，故障注入 exit 1 且只清理本次实例、不误杀既有实例。A01 独立审计已合入 `76593ff`：verdict `pass`，P0/P1=0，P2=2（`tauri.conf.json` `security.csp:null`；B05 retry 活跃循环边界），P3=7（Settings token 输入静默忽略、409 仅错误码、B04H audit_error 未故障注入、EventKind snake_case 歧义、隐藏页重渲染、sidecar_start 并发、默认数据目录 QA Mission）。真实模型执行未验证（默认目录为空），安装器/签名仍 blocked-on-user；MSVC/Build Tools 仍未安装，当前 GNU 壳构建可用。

W3 / D03 完成：B04 Review 后端以 worktree `427013f..1c6c2fa` 交付 6 个提交，独立只读审计（`auto/kimi-k3.1-pro` high，两轮）最终 verdict `pass`，P0/P1=0；已 cherry-pick 为 main `fff2966..8fc3be6`。主仓 `scripts/verify.ps1` → `All checks passed`，454 passed / 1 ignored（按全部 `test result` 行累计；审计报告记 451）。已落地 worktree 列表/status/diff、merge preview→pending approval、approval diff，以及 approve 后真实 merge 闭环：全临界区互斥、node attempt/lease 复查、`consume_approval` 防重放、base/branch 漂移拒绝、conflict/error 如实返回并写 `node.tool_call`/`node.tool_result`。遗留 P2：merge 工具事件仍走 `append_event`，未写 `tool_calls`/`tool_audit`；`fs.write` approval diff 仍按项目根而非生产 sandbox；Git/diff 同步执行未接 `spawn_blocking`。P3：并发、租约漂移、消费后响应尚无直接回归测试。

对话（不归档）：F00 `01a210fe-7f5d-7a93-9a35-687ac9ac584d`；B01 `01a210fe-b417-78f3-89c8-3bcdf43e4509`；B02 `01a21121-8c26-7991-9e9e-f2248fad439e`；B03 `01a211cd-9df8-7dc3-84ff-e482c6651c6a`；B05D `01a211e1-0d30-7f71-ba2e-3d525c1b2ae0`；B06 `01a21292-01dc-7a10-9460-545f221ad338`；B05 `01a212ba-6539-7ec2-89b8-fb6d1f1e9f3b`；B05 审计 `01a2134e-b003-7a62-83a8-6203c2bd8202`；B04 `01a21358-91c1-73e3-bfd3-6ad8218ad7a2`；F08 `01a22142-42b2-7b10-9939-421979f5c915`；F09 `01a226a8-582c-7913-b392-c5327b35cd43`；A01 `01a226c7-b326-7193-8b70-2a67ef27b172`；总编排副对话 `01a210fa-769d-7e70-b233-01f7a7e21336`。

## 阶段状态

| 阶段 | 对话职责 | 状态 | 依赖 |
|---|---|---|---|
| H00 | 总控、契约、集成、发布门 | active | 无 |
| H01 | 契约与工程骨架 | done, verified | H00 |
| H02 | 持久化、事件日志、恢复 | done, verified | H01 |
| H03 | 工具、审批、工作区安全 | done, verified（shell/Win32 留 H03b） | H02 |
| H04 | 单 Agent 垂直闭环 | done, verified | H02、H03、H07 |
| H05 | 并行 DAG 调度（状态机） | done, verified | H04 |
| H05b | 线程化执行器 + 语义收紧 | done, verified | H05 |
| H06 | 多 Agent 协作与 worktree | done, merged, verified | H05b |
| H06b | 调度器租约注入 NodeExecutor | done, merged, verified | H06 |
| H06c | 真实 Agent 工作线程与 ThreadedExecutor 联调 | done, merged, verified（190/3） | H06b |
| H07 | 模型网关与路由 | done, verified（无真实 HTTP 适配器） | H01 |
| H08 | 服务协议与 Web 控制台 | done, merged, verified | H05、H06、H07 |
| H03b-1 | 真实 Shell：argv 直启、进程树、有界输出 | done, merged, verified（207/3） | H03 |
| H03b-2 | Win32 句柄路径与连接级 IP | done, merged, verified（236/1） | H03b-1 |
| H03b-3 | 出网固定与 Shell 退出语义 | done, merged, verified（297/1） | H03b-2 |
| H03b-4 | fs.* 句柄级读写与安全原子替换 | done, merged, verified（304/1） | H03b-3 |
| H09a | 预算账本 + 启动恢复 | done, merged, verified（217/3 + 主仓全绿） | H02、H08、H06c |
| H09b | Routine 定时与 API | done, merged, verified（286/1） | H09a |
| H09c | 可观测与保留 | done, merged, verified（314/1） | H09b |
| H09d | 恢复入口、租约事件与生命周期 tick | done, merged, verified（291/1） | H09b、R08 |
| H06d-1 | worktree 集成器与回收 | done, merged, verified（232/3） | H06 |
| H06d-2 | Handoff 真实基线 | done, merged, verified（264/1） | H09a、H06d-1 |
| R08 | 安全与并发独立审计 | done, merged（no P0 / 4 P1） | H09a、H03b-2 |
| H10 | 评估、故障注入、性能 | done, verified（release 6 场景 × 6 次，36/36 ok） | H06 |
| H11 | 发布与迁移 | done, merged, verified（334/1；独立审计 P0/P1 清零） | H10 |
| H12 | 保留水位持久化与自动归档 | done, merged, verified（351/1） | H11、H09c |
| H13 | worktree 回收的脏数据安全 | done, merged, verified（337/1） | H11、H06d-1 |
| 0.1.2 | 实时事件与控制台回归修复 | done, verified（354/1） | 0.1.1 |
| D00 | Desktop 前端契约 + transcript/模型目录 | done, merged, verified（362/1） | 0.1.2 |
| D01 | Desktop 实时流 / 控制面 | done, merged, verified（375/1） | D00 |
| D02a | Desktop 模型策略 / 真实目录 / effort | done, merged `c156b32`, verified 408/1 | D01 |
| D02b | Desktop Server 执行运行时 | done, merged `1fe4995`, verified 433/1（B05） | D02a |
| D03 | Desktop Review 后端 | done, merged `8fc3be6`, verified 454/1（B04） | D02b |
| D04 | Desktop Review 审计闭环 | done, merged `3bbb754..b93b5f3`, verified 467/1；B04H | D03 |
| D05 | Desktop F01/F02/F03 壳/设计/数据 | done, merged `00a34e7`/`cd8b902`/`c95d884` | 0.1.2 |
| D06 | Desktop F04/F05/F06/F07 四视图 | done, merged `165d62e`/`cf7dbd9..04e3ca2`/`0ab3e9c`/`c1edff1` | D05 |
| D07 | Desktop F08 主入口与 sidecar 集成 | done, merged `a641317`+`a73ab91`; independent pass | D06 |
| D08 | Desktop F09 打包、安装与 QA | done, merged `3ac12db`+`e515cd7`; portable QA pass; 安装器/签名 blocked-on-user | D07 |
| D09 | Desktop A01 独立审计 | done, merged `76593ff`; verdict pass, P0/P1=0; P2/P3 backlog | D08 |
| H14 | Desktop 后端硬化与真实模型 | done, merged `e5dfd7b`; CSP/retry/audit_error/EventKind + 真实 Mission; verified 470/1 | D09 |
| H15 | Desktop 交互收口与 UI 扩展 | done, merged `55fc42e`; token 只读/409/sidecar 并发/QA 隔离/UI 扩展层; build + 32/4 | D09 |

## 活跃工作

| 任务 | 所有者 | 允许范围 | 基线 | 状态 |
|---|---|---|---|---|
| H01 | H00 | `crates/hive-types`、`crates/hive-config`、`crates/hive-cli`、工程根配置、H01 runbook | 契约修正后工作区 | done |
| H02 | H02 实施对话（pro → 429，切 `auto/deepseek-v4.1-flash` 完成） | `crates/hive-store`、`crates/hive-events`、迁移与测试 | H01 verified 工作区 | done |
| H03 | H03 实施对话（pro 429，改 `auto/deepseek-v4.1-flash`） | `crates/hive-policy`、`crates/hive-tools`、migration V2 | `work/wt-h03`，`codex/h03-tools` | done, merged |
| H07 | H07 实施对话（`auto/deepseek-v4.1-flash`） | 新建 `crates/hive-llm` | `work/wt-h07`，`codex/h07-gateway` | done, merged |
| H03b-1 | 可见对话 `01a20875-6db0-7561-ad50-2053e7832da2`（pro high） | `crates/hive-tools` 的 `shell.run`、`hive-policy` 程序/参数策略、测试 | `.codex/worktrees/ed04/Hive`，基线 `e720968` | done, merged `d116166`, verified 207/3 |
| H09a | 可见对话 `01a20877-15e5-7ad0-a650-eb3df9f9e3b3`（pro high） | V5 budgets、原子扣减、budget_exceeded、启动恢复扫描 | `.codex/worktrees/b2fb/Hive`，基线 `46d381d` | done, merged `5f3769c`, verified 217/3 |
| H09b | 可见对话 `01a2089f-87cc-7281-8cfb-1a9c348b865b`（flash high） | V6 routines、表达式、幂等触发、tick、`/api/routines` | `.codex/worktrees/2b99/Hive`，基线 `5f3769c` | done, merged `5bcee31`, verified 286/1 |
| H09d | 可见对话 `01a208fb-add5-7ce1-8792-dc2079d9bc55`（`auto/deepseek-v4-pro` high） | 启动恢复接线、reclaim 同事务事件、可停止生命周期 tick | `.codex/worktrees/dec6/Hive`，基线 `5bcee31` | done, merged `da60c17`, verified 291/1 |
| H09c | 可见对话 `01a2090a-116c-7091-bde6-9ffc5d43bce8`（pro/glm 429 后切 `auto/deepseek-v4.1-flash` high） | JSONL 日志、trace、指标、健康分级、终态 Mission 归档与分段审计 | `.codex/worktrees/21ad/Hive`，基线 `da60c17` | done, merged `ae93876`, verified 314/1 |
| H11 | 可见对话 `01a20c32-929a-7951-9b5c-ce54e12557ef`（`auto/deepseek-v4.1-flash` high） | H11a `.env`/config migrate/db migrate dry-run/备份/doctor；H11b 打包、安装、干净演练与发布文档；H11c 安装闭环修复 | `.codex/worktrees/7086/Hive`，分支 `codex/h11-release`，基线 `20bd9a5` | done, merged `ac325a2`, verified 334/1 |
| H11 审计 | 可见对话 `01a20c4d-bef8-7140-b53f-3c77b9c22d3d`（`auto/glm-5.3` max） | 只读复核三提交、dist zip、安装/回滚与演练证据 | main 只读 | done，可合并，P0/P1 清零 |
| H12 | 可见对话 `01a20c75-6996-7702-b690-990c8c3568c2`（`auto/deepseek-v4.1-flash` high） | 保留水位 sidecar、写入顺序、重启语义、启动/周期归档、配置与健康暴露、shutdown 回归 | `.codex/worktrees/6bc9/Hive`，分支 `codex/h12-retention`，基线 `1ad0d27` | done, merged `9fec1c8`, verified 351/1 |
| H13 | 可见对话 `01a20c75-8b6b-7980-9b34-2628b2be8a2b`（`auto/deepseek-v4.1-flash` high） | `RecyclePolicy` 默认保留 dirty、显式强删、测试与 H06d 文档 | `.codex/worktrees/6576/Hive`，分支 `codex/h13-recycle`，基线 `1ad0d27` | done, merged `92c2487`, verified 337/1 |
| H03b-4 | 可见对话 `01a2090b-b745-7ab3-9d02-1a58c4bce038`（pro high → 429，切 `auto/kimi-k3.1-pro` high） | `PathHandle` IO/枚举/替换、fs.* 接线、能力声明 | `.codex/worktrees/93a9/Hive`，基线 `0303089` | done, merged `6dd9dbc`, verified 304/1 |
| H03b-2 | 可见对话 `01a2088d-81b1-7200-b025-66eea2c704b3`（mimo high） | `crates/hive-platform`、Win32 句柄路径、连接级 IP 策略 | `.codex/worktrees/2d29/Hive`，基线 `096edb1` | done, merged `8f3e5f6`, verified 236/1 |
| H03b-3 | 可见对话 `01a208f5-bfc6-7771-91e9-0fd085ecdff4`（`workbuddy/deepseek-v4-pro` high） | `hive-llm` pinned egress、`hive-policy` 精确 endpoint、Shell 非零退出 | `.codex/worktrees/6e0f/Hive`，基线 `822cd9c` | done, merged `0303089`, verified 297/1 |
| H10 | 可见对话 `01a20878-248d-73f3-8924-0dc64342445a`（flash high） | `crates/hive-eval`、s5 预算场景、故障注入 | `.codex/worktrees/ca7e/Hive` | done, merged `f9708e3`, 249/3 + s5 |
| H06d-2 | 可见对话 `01a208ad-955d-7d31-a49a-035e146ec718`（pro high） | `AgentSpec.workspace_root`、`NodeSpec` 可选字段、handoff `base_revision` | `.codex/worktrees/c1ee/Hive`，基线 `f9708e3` | done, merged `b7ee6b6`, verified 264/1 |
| H06d-1 | 可见对话 `01a20896-12bf-70c2-af65-97624eb3eb49`（flash high） | `crates/hive-workspace`、merge preview/merge、recycle | `.codex/worktrees/9744/Hive`，基线 `d116166` | done, merged `b1a108c`, verified 232/3 |
| R08 | 可见对话 `01a208a9-6475-7ce1-997c-5b7fedcd7d36`（kimi high） | 只读审计预算/恢复/Shell/平台安全，只写 `docs/audits/R08-security-concurrency.md` | `.codex/worktrees/d707/Hive`，基线 `8f3e5f6` | done, merged `944e961`, no P0 / 4 P1 |
| H04 | H04 实施对话（`auto/deepseek-v4.1-flash`） | `crates/hive-agent`、`hive-llm` ureq transport、migration V3、审批门 | `work/wt-h04`，`codex/h04-agent` | done, merged |
| H05 | H05 实施对话（`auto/deepseek-v4-pro`） | 新建 `crates/hive-runtime`、`CancellationToken` 上移 `hive-types` | `work/wt-h05`，`codex/h05-scheduler` | done, merged |
| H05b | 可见对话 `01a207e0-8bd5-7ff1-8247-78c2156c82f3`（pro） | `ThreadedExecutor`、`AgentRunner: NodeExecutor`、语义收紧 | `.codex/worktrees/36e0/Hive` | done, merged |
| H06 | 可见对话 `01a2080c-0533-7513-81c2-80f64f285384`（pro → flash 收尾） | `crates/hive-workspace`、Handoff V4、租约复用 | `.codex/worktrees/3d26/Hive` | done, merged, verified; 对话已收尾未归档 |
| H06b | 可见对话 `01a2084e-3999-7702-8969-bf62cade3a40`（pro high） | `NodeExecutor` 租约注入、`ThreadedExecutor` 传 guard、失败不二次结算 | `.codex/worktrees/cff0/Hive` | done, merged, verified（187/3） |
| H06c | 可见对话 `01a20868-96e2-7791-9ccd-609a4d37eb7e`（pro high） | 自持有 `WorkerAgentExecutor`、真实 `ThreadedExecutor` 联调 | `.codex/worktrees/3f45/Hive` | done, merged `46d381d`, verified 190/3 |
| H08 | 可见对话 `01a2084e-56e9-75e2-88e3-07327a218ac6`（glm-5.3 max → pro high） | `crates/hive-server`、11 路由、SSE、最小控制台 | `.codex/worktrees/aa44/Hive` | done, merged `e720968` |
| H09 设计 | 可见对话 `01a20812-2ebb-7e32-b375-a703c9313edc`（pro high） | 只写 `docs/design/H09-recovery-observability.md` | main `f5ef9b4` | done, ADR 0005 accepted |
| B06 | 可见对话 `01a21292-01dc-7a10-9460-545f221ad338`（`qoder-cn/hmodel` max） | `hive-llm` 真实目录、`ChatRequest/AgentSpec/NodeSpec` effort、执行前 fail-closed 校验；不改 schema | `.codex/worktrees/37c6/Hive`，基线 `83a0068` | done, merged `c156b32`, verified 408/1 |
| B05 | 可见对话 `01a212ba-6539-7ec2-89b8-fb6d1f1e9f3b`（首发 `qoder-cn/hmodel` max；后续 `auto/deepseek-v4-pro` xhigh） | 新建 `hive-planner`；server 驱动 `ThreadedExecutor`；`delta_tx` 生产者；pause/cancel/retry；必须走 `AppState::model_gateway` | `.codex/worktrees/b05a/Hive`，`40acc8d..c40fe5e` | done, merged `6b3e28c..1fe4995`, verified 433/1; audit pass P0/P1=0 |
| B04 | 可见对话 `01a21358-91c1-73e3-bfd3-6ad8218ad7a2`（`auto/deepseek-v4-pro` xhigh）；修复与复审由 H00 + 独立审计 `auto/kimi-k3.1-pro` high | worktree/status/diff/merge preview→approval/approval diff；approve 后真实 merge（互斥/消费/漂移校验/工具事件）；`hive-workspace` 读侧 + `hive-server` 路由；不改 schema | `C:\Users\24096\.codex\worktrees\b04a\Hive`，`427013f..1c6c2fa` | done, merged `fff2966..8fc3be6`, verified 454/1; audit pass P0/P1=0 |
| H14 | 可见对话 `01a22741-2c5c-77e2-974c-1ae4ba77f612`（`auto/deepseek-v4-pro` xhigh） | `hive-server`/`hive-store`/`hive-types`/`hive-llm`（仅必要）、`desktop/src-tauri/tauri.conf.json`、ADR、`REAL_MODEL.md`；CSP、retry fail-closed、audit_error 故障注入、EventKind 显式 legacy、真实 Magpie Mission | `C:\Users\24096\.codex\worktrees\ed5d\Hive`，分支 `codex/h14-hardening`，基线 `740229e` | done, merged `e5dfd7b`; verify 470/1; 真实 Mission done |
| H15 | 可见对话 `01a22741-5e39-75a3-87e3-c2cf73ac46af`（首发 `auto/glm-5.3` max，WorkBuddy 429 后 `auto/deepseek-v4.1-flash` high 收尾） | `desktop/src/**`、`desktop/scripts/qa-portable.ps1`、`UI_EXTENSION.md`、`ANTIGRAVITY_HANDOFF.md`；Settings token 只读、409 展示、memo、sidecar 并发、QA 隔离、主题/壳挂点 | `C:\Users\24096\.codex\worktrees\4ee9\Hive`，分支 `codex/h15-ui-extension`，基线 `740229e` | done, merged `55fc42e`; build + 32/4; portable QA PASS |

合并基线：`7539078`（0.1.2 发布证据提交；主仓复验 `All checks passed`，354 passed / 1 ignored）。H08、H06b、H06c、H10、H03b-1、H09a、H03b-2、H06d-2、H09b、H09d、H03b-3、H03b-4、H09c、H11、H13 的测试均作为不退化门槛；V6 已由 H09b 落地并冻结，H11/H12/0.1.1/0.1.2 未改迁移 SQL。

平台安全现状：`hive-llm` 的 ureq 已接 `NetworkPolicy` 单次解析 + 显式 `TcpConnector + RustlsConnector`，并禁用环境代理与重定向；通用网络工具仍关闭。`fs.read/write/list` 已走授权父目录句柄相对 IO，原子替换用 `ReplaceFileW`/`MoveFileEx` 并复核父目录身份，但 `atomic_replace_handle_relative=false`，仍有已记录的路径级残余窗口；非 Windows 回退不是句柄级隔离。Shell 非零退出已改为结构化 `status:"error"` + `exit_code`。

R08 审计结论：无 P0。P1-1/P1-2 已由 H09d 修复（启动恢复接线、reclaim 同事务事件）；P1-3/P1-4 已由 H03b-3 修复（pinned egress、Shell 非零退出）；P2-2 已由 H03b-4 关闭（fs.* 句柄级，残余窗口已记录）。H09c 额外暴露的保留风险：`retained_since_seq` 仅存在进程内，重启后回到 0；归档尚未接入 tick，需要调用方触发；快照随终态 Mission 删除且未写入归档。P2-1（预算预估下限）、P2-4（approval_expired 与 owner_lost 合并）与 P3 项仍待排期。P2-3 已被 H10 s5 覆盖。

仓库卫生：`1453238` 因 `core.autocrlf=true` 把全仓重写成 CRLF；`f5ef9b4` 已加 `.gitattributes`（`* text=auto eol=lf`）并规范化，当前相对 `18f8d80` 只剩 3 个文件 7 行差异。

远端状态（2026-11-28）：`origin=https://github.com/CommitByRyan/Hive.git`；0.1.2 已推送，`origin/main=38a7fa5`。F07 合并后本地 `main` 已领先 73 个提交（白板记录提交另计），尚未 push；后续桌面提交继续等待用户明确授权。

契约同步：`PROTOCOL.md` 已加入 ADR 0005 与 ADR 0006；`routine.*` 非触发事件使用系统作用域 `m_00000000-0000-4000-8000-000000000000`，合法但不是 `missions` 行。H09b 已按 ADR 0006 收口并合并：`SYSTEM_SCOPE_MISSION_ID` 为单一常量，`routine.triggered` 使用真实 Mission，`list_missions` 不含系统作用域。

## 冻结契约

- 单进程、多 Tokio task；HTTP/UI 不是核心状态所有者。
- Mission → Run → Node → Agent Session 是统一执行层级。
- DAG 节点必须支持租约、重试、取消、预算和恢复。
- 事件流是客户端增量状态的权威来源；状态转移与事件必须同事务提交。
- 多 Agent 协作以结构化 handoff 为主，不倾倒完整对话历史。
- 代码写入 Agent 默认使用独立 worktree；集成者负责最终合并。
- 外部工具统一经过参数校验、权限策略、审批、执行、登记。
- 未授权的路径、网络、Shell 和子进程访问必须拒绝或进入审批。
- 不把 Python 原型的串行任务模型照搬到 Rust。
- 事件以 `seq` 为唯一游标，`event_id` 只作为稳定身份；重试 attempt 与租约 token 分离。
- Node 必须有重试耗尽终态、恢复态和完整 Run 状态机。
- 单个 Node 审批不得阻塞其他并行分支。

## 模型路由

原则：契约与深水区用推理强的模型，实现用工具调用稳的模型，UI 与协议整合用长文模型；同一对话可在阶段边界换模型，但**不要在一轮实现中途换**。

2026-11-25 晚些时候撤销 HungerG 路由：后续新派发深水区统一用 `auto/deepseek-v4-pro` xhigh（Magpie 实测最高档为 xhigh，没有 ultra）；轻量任务仍用 `auto/deepseek-v4.1-flash` high。历史完成记录中的实际模型不改写，B05 当前轮不打断、下一轮起切换。

| 阶段 | 初始模型 | 换模时机 |
|---|---|---|
| H00 总控/契约/集成 | `auto/deepseek-v4-pro` xhigh | 需要独立复审时另开 kimi 对话 |
| R0x 独立审计 | `workbuddy/kimi-k3.1-pro` | 只读，不写代码 |
| H01/H02 实现主体 | `workbuddy/deepseek-v4.1-flash` | schema/恢复设计段落切 `auto/deepseek-v4-pro` xhigh |
| H03 工具与安全 | `auto/deepseek-v4-pro` xhigh | 平台细节审查可交 mimo |
| H04/H05 执行内核 | `auto/deepseek-v4-pro` xhigh | 样板代码段落可切 flash |
| H06 多 Agent/worktree | `auto/deepseek-v4-pro` xhigh | 文档与 runbook 段落可切 flash |
| H07 模型网关 | `workbuddy/deepseek-v4.1-flash` | 流式/重试语义切 `auto/deepseek-v4-pro` xhigh |
| H08 Web/API | `workbuddy/glm-5.3` | SSE 并发段落切 `auto/deepseek-v4-pro` xhigh |
| H09 定时/可观测 | `workbuddy/deepseek-v4.1-flash` | — |
| H10 测试/基准 | `workbuddy/deepseek-v4.1-flash` | 故障注入设计切 `auto/deepseek-v4-pro` xhigh |
| H11 发布/迁移 | `auto/deepseek-v4-pro` xhigh | 发布前另开独立审计对话 |

禁止：`mimo-v2.6-pro` 不单独承担大批量 apply_patch（H01b 已出现多次工具调用格式错误），只用于平台/安全审查。2026-11-25 起不再新派 HungerG；`auto/deepseek-v4-pro` 实测只支持 `none/high/xhigh`，质量档用 `xhigh`，禁止写 `ultra`。

## 执行波次

| 波次 | 对话 | 并行方式 |
|---|---|---|
| W1 | H02 实现 | 单写者 |
| W2 | H03 实现 + H07 实现 | 各自 worktree，无共享文件 |
| W3 | H04 单 Agent 闭环 | 单写者（依赖 H02+H03） |
| W4 | H05 调度 | 单写者 |
| W5 | H06 协作 + H08 控制台 | 双 worktree |
| W6 | H09 + H10 | 双 worktree |
| W7 | H11 + 独立审计 | 审计只读 |

进入 W2 之前必须有一次基线 commit，否则 worktree 不可用，只能顺序执行。

## 阻塞与决策

| 项 | 影响 | 需要谁处理 |
|---|---|---|
| 本机没有 `rustc`、`cargo`、`rustup` | 无法编译、格式检查、单测 | 用户确认安装后由 H00 执行 |
| 尚无 Git 基线提交 | 无法创建稳定 worktree，H02 仍须单写者 | H00/用户决定是否 commit |
| H01 实施对话出现工具调用异常 | 已归档，由 H00 收敛并验证 | 已完成 |
| 误建全局 `C:\Users\24096\.rustup`（约 104 MB，未完成） | 不阻塞，但与项目工具链无关 | 等用户确认是否删除 |
| H02 首轮 26 分钟后遇 magpie 429 | 已换模型续做，不丢已落盘代码 | 已完成切换 |
| H09c/H03b-4 首轮同时遇 magpie 429 | 两对话均未落代码，worktree 干净 | 已分别切 `auto/glm-5.3` max 与 `auto/kimi-k3.1-pro` high 续跑 |

## 交接收件箱

| 来源 | 交接文件 | 状态 |
|---|---|---|
| R01 | `docs/audits/R01-contract-review.md` | conditional-pass |
| H01 | `docs/runbooks/H01.md` | done, verified |
| R03 | `docs/design/H03-tool-security.md` | design ready（181 行，18 条验收） |
| R07 | `docs/design/H07-model-gateway.md` | recon done（5 次真实探测） |
| R02 | `docs/audits/R02-contract-consistency.md` | fail → 12 项已裁决，见下 |
| H08 | `docs/design/H08-http-console.md` | design ready（186 行，16 条测试断言） |

## R02 裁决（已写入 PROTOCOL）

| 编号 | 裁决 |
|---|---|
| B01 | `AttemptNo` 唯一公共类型，非零 `u32`；事件里 Node 级必填、Mission 级为 `null`；`next` 溢出受检 |
| B02 | `retry_budget` = 首次之后的额外次数，默认 3（最多 4 attempts）；失败时 `attempt_no <= retry_budget` 才 `retry_ready`；递增发生在下次领取 |
| B03 | Mission 删除 `WaitingApproval` 持久态，改为读取层 `MissionObservation` |
| B04 | `seq` 限 `1..=2^53-1`，越界报 `sequence_exhausted` |
| B05 | 快照 = 按 `last_seq` 的物化缓存，非权威、不做事件压缩 |
| B06 | 表归属：V1 H02 / V2 H03 / V3 H04 / V4 H05 / V5 H06 / V6 H09 |
| B07 | `lease_owner` 仅诊断，授权只认 `lease_token`；重启换 instance id |
| B08 | Mission/Run 取消级联未终态 Node 与 pending 审批；提交需 token 与状态双校验 |
| B09 | 预算单位与所有权归 H05，usage 标 estimated/authoritative，超限是失败原因非新状态 |
| B10 | 新增 `node.tool_started`、`node.budget_exceeded`、`model.retry`、`model.fallback` |
| B11 | H02 runbook 改为 `seq` 单调，`event_id` 仅幂等 |
| B12 | 迁移链只追加，V1 冻结，`SCHEMA_VERSION` 唯一来源是 `hive-store` |

## 完成记录

| 时间 | 阶段 | 结果 | 验证 |
|---|---|---|---|
| 2026-11-23 | 初始化 | 创建空 Git 仓库，确认 Rust 工具链缺失 | `git status`、工具链排查 |
| 2026-11-23 | R01 | 契约预审 conditional-pass | `docs/audits/R01-contract-review.md` |
| 2026-11-23 | H00 | 修正事件 ID、状态机、审批、安全与迁移契约 | `docs/PROTOCOL.md`、ADR 0002/0003/0004 |
| 2026-11-23 | H01 | 三个基础 crate、16 个测试、doctor 通过 | fmt、clippy、test、doctor、build |
| 2026-11-23 | H00 | 新增 `docs/ORCHESTRATION.md`、模型路由、执行波次、`scripts/cargo.ps1`、`scripts/verify.ps1` | `cargo --version` 经封装脚本通过 |
| 2026-11-23 | R03 | H03 安全设计：12 类攻击面、18 条验收测试、Windows 句柄级策略 | 只读产出，未改代码 |
| 2026-11-23 | R07 | Magpie 实测：models 扩展字段、stream 末块 usage、tool_calls 字符串参数、400 错误体 | 5 次本机探测，未验证项已标注 |
| 2026-11-23 | R02 | 契约一致性审计 fail，12 项阻塞已全部裁决并写入 PROTOCOL | 审计报告 + 白板裁决表 |
| 2026-11-23 | H02 | V1 schema（含 approvals）、逐步迁移、事务事件、CAS、快照、租约回收、EventBus | 独立复验：fmt/clippy 干净，59 tests 全过 |
| 2026-11-23 | H00 | 新增 `docs/PYTHON_TO_RUST.md`、`scripts/` 封装、基线提交 | `git log`、`scripts/verify.ps1` |
| 2026-11-23 | H03 | `hive-policy`（路径/网络/注册表/hash）+ `hive-tools`（dispatcher、fs.*、shell 拒绝）+ migration V2 + 审批消费 CAS | 分支自验 90 passed / 2 ignored；合并后复验通过 |
| 2026-11-23 | H07 | `hive-llm`：wire 类型、SSE 增量解析、tool_call 累积、模型目录、重试策略、MockTransport | 35 条测试；合并后全量 125 passed |
| 2026-11-23 | H00 | W2 合并：`Cargo.toml`/`Cargo.lock` 冲突已解，main 全绿 | `scripts/verify.ps1`、`cargo test --workspace` |
| 2026-11-23 | H04 | V3 迁移（sessions/turns/usage）、`UreqTransport`、`AgentRunner` 闭环、取消、`StoreApprovalGate` | 独立复验 138 passed / 3 ignored；V3 列已冻结进 PROTOCOL §10 |
| 2026-11-23 | H08 | HTTP/SSE 与控制台设计（186 行，16 条测试断言） | 只读产出，未改代码 |
| 2026-11-23 | H05 | `hive-runtime`：DAG 校验、就绪队列、`max_parallel`、取消、重试、事件序列；`CancellationToken` 上移 | 独立复验 156 passed / 3 ignored |
| 2026-11-23 | H05b | `ThreadedExecutor`（每 worker 独立 Store）、`AgentRunner: NodeExecutor`、attempt 领取时递增、重试同事务、Clock 注入、取消级联 pending | 独立复验 166 passed / 3 ignored |
| 2026-11-23 | H00 | 冻结 `hd_` 前缀、`handoff.created` 事件、V5 handoffs 列契约 | `docs/PROTOCOL.md` |
| 2026-11-23 | H06b | 调度器租约注入 `NodeExecutor`；执行器已置 failed 后不再二次结算 | 分支自验 187 passed / 3 ignored；合并后独立复验 `All checks passed` |
| 2026-11-23 | H08 | `hive-server` 11 端点、SSE 持久补偿与 lag、审批、最小控制台 | 合并后独立复验 `All checks passed`；`api.rs` 8、`sse.rs` 2 |
| 2026-11-23 | H06c | `WorkerAgentExecutor<T>` 自持 Store、工厂 helper、真实 `ThreadedExecutor` 三条集成测试 | 分支与合并后均 `All checks passed`，190 passed / 3 ignored（+3） |
| 2026-11-23 | H10 | `hive-eval` 确定性 fake、5 场景、故障注入与安全回归；s5 待 H09a | 分支与合并后均 `All checks passed`，217 passed / 3 ignored |
| 2026-11-23 | H03b-1 | `ShellPolicy`、argv 直启、Job Object/进程组、有界输出、assign 失败清理 | 分支 207 passed / 3 ignored；合并后 `All checks passed` |
| 2026-11-23 | H09a | V5 budgets、原子扣减、`node.budget_exceeded`、启动恢复五步、孤儿审批 fail-closed、AgentRunner 双路径接线 | 分支 217 passed / 3 ignored；合并后 `All checks passed`，迁移 fresh/V1–V4→V5 全绿 |
| 2026-11-23 | H06d-1 | `head_revision`/`status`/`preview_merge`/`merge`/`recycle`，5 条真实 Git 仓库测试 | 分支与合并后均 `All checks passed`，hive-workspace 10 passed |
| 2026-11-23 | H03b-2 | 新建 `hive-platform`：Win32 句柄遍历、junction 拒绝、`PinnedEndpoint`/`resolve_and_validate`/`connect_validated` | 分支 236 passed / 1 ignored；合并后 `All checks passed`；网络未接 ureq，已声明 |
| 2026-11-23 | H10 s5 | `hive-eval` s5-budget：token 硬上限→`node.budget_exceeded`+`failed_final`+下游 skip | 分支 249 passed / 3 ignored；合并后 `All checks passed`；`s5-budget` ok:true |
| 2026-11-23 | H06d-2 | `AgentSpec.workspace_root`、`NodeSpec` 可选字段、handoff 真实 `base_revision`，失败 fail-open 记风险 | rebase 后分支与主仓均 `All checks passed`，264 passed / 1 ignored；新增 6 条测试 |
| 2026-11-23 | R08 | 安全与并发只读审计：no P0、4 P1、4 P2、5 P3 | 审计档 `docs/audits/R08-security-concurrency.md` 已并入 `944e961` |
| 2026-11-23 | H09b | V6 `routines`/`routine_fires`、`rt_` ID、表达式与时区、幂等 fire、tick、`/api/routines`、ADR 0006 系统作用域收口 | 分支与主仓均 `All checks passed`，286 passed / 1 ignored；迁移 fresh/V1–V5→V6 |
| 2026-11-23 | H09d | `run_startup`（恢复→预算重建）、`tick_once`（routine→lease 回收）、server 启动门与可停止 tick、reclaim 同事务事件 | 分支与主仓均 `All checks passed`，291 passed / 1 ignored；新增 5 条测试 |
| 2026-11-23 | H03b-3 | ureq 自定义 `PinnedResolver` + 显式 connector、精确 endpoint、禁代理/重定向、Shell 非零退出结构化 | 分支 270/1；主仓合并后 `All checks passed`，297 passed / 1 ignored |
| 2026-11-24 | H03b-4 | `hive-platform::PathHandle` 句柄持有/相对读写/目录枚举/原子替换，`fs.read/list/write` 接线，junction 父目录拒绝，能力声明 | 分支 304 passed / 1 ignored（NTFS junction 用例真跑）；主仓合并后 `All checks passed`；残余替换窗口已记录 |
| 2026-11-24 | H09c | JSONL 日志与 trace、Atomic 指标注册表、health 分级、终态 Mission 整段归档、Mission 段审计链校验、`retained_since_seq` 快照提示 | 分支 301 passed / 1 ignored；主仓合并后 `All checks passed`，314 passed / 1 ignored；归档 fsync 后同事务删除，`latest_seq` 不降 |
| 2026-11-24 | H10 基准 | H00 在空闲机器用 release harness 采集 6 场景 ×（1 预热 + 5 样本），写入 p50/p95、events/sec、db_bytes 与机器元数据 | 36/36 `ok:true`；报告 `docs/audits/H10-benchmark-report.md` §9，原始 JSONL `docs/audits/data/` |
| 2026-11-24 | H11 | `.env` 解析与严格未知键、`config migrate`/`db migrate --dry-run`（VACUUM INTO 副本）、启动前备份、安装包 doctor 语义、打包/安装脚本、RELEASE/CHANGELOG、18765 干净演练 | `3e08bf5` + `0a3d9c8` + `66d1d5c`；主仓合并后 `All checks passed`，334 passed / 1 ignored；zip SHA256 `9b32c8d2…aa8734` |
| 2026-11-24 | H11 审计 | 独立只读审计三提交、包体 8 项、安装/回滚/迁移证据，复核修复轮 | 结论可合并；P0/P1 清零；P2 迁移失败副本测试已补；P3 无 |
| 2026-11-24 | H13 | `RecyclePolicy` 默认 `keep_dirty=true`；显式 `false` 才强删；3 条回收测试与 H06d/H13 runbook | 分支 `1951fe0`；worktree 337 passed / 1 ignored；主仓合并 `92c2487` |
| 2026-11-24 | H12 | `retention.json` 保留水位 sidecar（先持久化再删行）、重启 409/health 语义、`HIVE_RETENTION_DAYS`/`HIVE_ARCHIVE_DIR`、启动/小时级归档、`RetentionPolicy` | `25748e9` + `3000572` + `421de8d`；主仓合并 `9fec1c8`，351 passed / 1 ignored；sidecar 第二次归档替换用例真跑 |
| 2026-11-24 | H12c | 修复 `AppState` clone Drop 误置 shutdown（H09d tick 循环会在请求后停摆）；补 clone/owner Drop 两条回归 | 同 `421de8d`；`hive-server --lib` 2 passed |
| 2026-11-24 | 0.1.1 发布 | 版本 0.1.1、CHANGELOG/RELEASE/README/包内样例；保留水位与脏 worktree 限制；最终包与 18766–18769 干净演练 | `693acfd`；`scripts/verify.ps1` 351/1；zip SHA256 `128f09b4…07c5`；启动归档 floor=2、重启 409 保持、最终包二进制与候选包一致 |
| 2026-11-24 | 0.1.1 审计 | 独立只读复核发布提交、包体 8 项与逐文件 SHA、版本一致性、sidecar 归档顺序、重启 409、`HIVE_ARCHIVE_DIR` 空值语义与脏 worktree 默认 | 对话 `01a20c8b-7865-7b41-a812-655f2173c4c4`（glm-5.3 max）；P0/P1/P2 = 0，结论可发布；仓库跟踪文件未改 |
| 2026-11-25 | 0.1.2 修复 | `AppState` 引用计数生命周期；Console 注册 34 个命名 SSE 事件并用 health 保留水位初始化游标 | `cf9103b`；指导对话 `01a20df1-48db-7263-a781-9b20522713ec` |
| 2026-11-25 | 0.1.2 测试 | Router → EventBus → 后台桥 → `/api/events` 的 `message.user` 实时链路；控制台静态回归覆盖全部事件名 | `933dc0d`；`scripts/verify.ps1` 354 passed / 1 ignored |
| 2026-11-25 | 0.1.2 发布 | 版本 0.1.2、CHANGELOG/RELEASE/README/packaging；候选包与最终包、二进制一致性、18770/18771 干净演练 | `e351bd7` + `7539078`；zip SHA256 `6c3ccc0f…ddedad`；未 push |
| 2026-11-25 | B06 | 真实 Magpie 目录、`reasoning_effort` 贯通、未配置目录默认拒绝、HungerG low/high/max | worktree `310aeea` → main `c156b32`；`scripts/verify.ps1` 408 passed / 1 ignored；独立审计 P0/P1/P2 清零 |
| 2026-11-25 | B05 | `hive-planner`、server 执行循环、`delta_tx`、pause/cancel/retry、恢复、并发/预算、追加消息新 Run | worktree `c40fe5e` → main `6b3e28c..1fe4995`；`scripts/verify.ps1` 433 passed / 1 ignored；独立审计 `pass`，P0/P1=0；P2 retry 活跃循环边界、P3 死代码待后续 |
| 2026-11-26 | B04 | worktree 列表/status/diff、merge preview→approval、approval diff；approve 后真实 merge（全临界区互斥、`consume_approval` 防重放、base/branch/lease 漂移校验、tool 事件审计） | worktree `1c6c2fa` → main `fff2966..8fc3be6`；`scripts/verify.ps1` 454 passed / 1 ignored；独立审计两轮后 `pass`，P0/P1=0；P2 统一 tool_calls/tool_audit、fs.write diff 根、spawn_blocking 待后续 |
| 2026-11-29 | H14 | CSP 生产白名单、B05 retry 活跃循环 fail-closed、merge audit_error 故障注入、EventKind 显式 legacy、Magpie `quota.reset_at` 数字字符串兼容、真实 DeepSeek V4.1 Flash Mission | worktree `26b013b` → main `e5dfd7b`；`scripts/verify.ps1` 470 passed / 1 ignored；Mission `m_e61a4eca…629d` 终态 done，transcript 1 turn / 1 assistant；CSP release 壳窗口/sidecar/SSE 验证通过 |
| 2026-11-29 | H15 | Settings token 只读、409 显示 HTTP 状态、sidecar_start 并发去重、QA 临时 LOCALAPPDATA 隔离、四页 memo、主题/壳/route 扩展挂点、UI_EXTENSION/ANTIGRAVITY_HANDOFF | worktree `bf00733` → main `55fc42e`；`npm run build` exit 0；`vitest` 32 passed / 4 skipped；portable QA PASS，用户默认数据目录未写；四页/409/Tab/920×660 截图 |
| 2026-11-29 | H00 收口 | H14/H15 合并后重建 portable zip、main 复验、PACKAGING/ANTIGRAVITY 交接收口 | zip 7,008,085 B、SHA-256 `a0c2e050…528de`（与磁盘 `.sha256` 一致）；QA PASS + `-FailAfterLaunch` exit 1 无残留；main `verify.ps1` 470/1；`vitest` 35 passed / 1 skipped |

