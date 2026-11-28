# ADR 0011：B04 Review 后端（worktree / diff / merge / approval diff）

- 状态：accepted
- 日期：2026-11-26
- 输入：`docs/desktop/FRONTEND_CONTRACT.md` §4.5/§4.6、Hive Desktop 白板 B04、根 `AGENTS.md`
- 影响：`crates/hive-workspace`（读侧）、`crates/hive-server`（routes/state/lib）、
  `crates/hive-store`（追加只读查询 + 审批驱动的 `append_approval_tool_event` 写事务，
  见 D4/D7）

## 背景

Review 模式需要只读查看已注册 worktree 的列表、`git status` 摘要与统一 diff，并把合并请求
落到审批流；审批详情需要注入 diff 上下文。这些端点都不新增 schema/迁移，也不改
`docs/PROTOCOL.md`。

## 决策

### D1 worktree id 语义（列表与详情一致）

- node-owned worktree（分支形如 `refs/heads/hive/<slug>`）的 `id` = `node_id.prefixed()`。
- 非 node worktree 的 `id` = worktree 目录名（`path.file_name()`）。
- `branch` 字段统一返回短名（去掉 `refs/heads/` 前缀）：`/api/worktrees` 的 `branch` 与
  `/api/worktrees/{id}/status` 的 `branch` 都是 `hive/<slug>` / `feature/orphan` 这类短名，
  不再一端带 `refs/heads/`、另一端不带。
- 详情/状态/diff 的 `find_worktree` 遍历 `manager.list()` 并按 `manager.worktree_id(handle) == id`
  做字符串等值匹配，因此列表返回的每个 id 都能用于 `/worktrees/{id}/status` 与
  `/worktrees/{id}/diff`。`id` 只用于等值比较，不作为路径参与文件系统操作，因此无法用于
  路径穿越。
- `POST /worktrees/{id}/merge` 只接受 node-owned worktree；非 node worktree 返回 404
  `worktree_not_owned`。

### D2 base_revision = merge-base

- worktree 的 `base_revision` 取 `git merge-base <worktree HEAD> <project root HEAD>` 的
  40/64 位 hex sha，即 worktree 从项目根分叉的提交点。
- `GET /worktrees/{id}/diff` 的 `base` 参数缺省时使用该 `base_revision`。

### D3 untracked 不纳入 `git diff`

- 统一 diff 使用 `git diff <base> [-- <path>]`（工作树相对 base，含 staged 与 unstaged）。
  untracked 文件不被 `git diff` 输出，这是 git 原生语义；Review 端如需展示 untracked 应
  使用 `/worktrees/{id}/status` 的 `untracked[]`，而非 diff。

### D4 merge 先创建审批、零写盘；approve 后执行

- `POST /worktrees/{id}/merge` 只创建一个 `tool_name = "git.merge"` 的 pending approval，
  `arguments_preview` 记录 `{worktree_id, branch, base_revision, target_ref}`；不调用
  `WorktreeManager::merge`，不写任何文件。
- approval 绑定 worktree 的 owning node（`mission_id`/`run_id`/`node_id`/`attempt_no` 取
  node 记录），`lease_token` 取 node 当前租约，无租约则生成临时值。
- 同一 node/工具/request_hash 的 pending merge 请求去重：重复请求返回 409
  `merge_already_pending`，防止无界堆叠 pending approval。去重查询
  `find_pending_approval_by_hash` 是 `hive-store` 的只读追加方法。
- `POST /api/approvals/{id}` 返回 `approve` 后，后端读取 approval 的完整参数并执行 merge：
  先校验 owning node、branch、worktree 清洁度与 `base_revision` 未漂移，再在进程内串行
  调用 `WorktreeManager::merge`；执行前写 `node.tool_call`（intent），执行后写
  `node.tool_result`（ok/conflict/error），两者不再直接 `append_event`，而是走统一工具
  审计入口（见 D7）并广播。
- 校验、审批消费、intent、merge、result 全部在同一把进程内互斥锁内完成；执行前用
  `consume_approval` 原子消费审批（同时核对 tool_call_id/request_hash/attempt/lease），
  因此并发审批不会在漂移检查后交错，重放会被 `merge_approval_replayed` 拒绝。若 node
  已有租约，租约或 attempt 与审批不一致时返回 `merge_lease_drift` / `merge_attempt_drift`。
- 响应新增 `merge` 字段：`{"status":"merged","commit":...}`、
  `{"status":"conflicts","paths":[...]}` 或 `{"status":"failed","code":...}`。审批决定本身
  已落地，merge 失败不回滚审批；调用方修复冲突/脏工作区后重新发起 merge 审批。
- 审批消费成功后，`GET /api/approvals/{id}` 与 approve 响应的 `approval` 均带
  `consumed_at_ms`，作为消费事实的观察证据。
- `target_ref` 当前只支持 `HEAD`；其他值在审批请求中即视为不支持。base 漂移返回
  `merge_base_drift`，要求重新审批，避免把审批时未覆盖的新提交合入。

### D5 路径与 base 校验

- 所有 worktree/diff/merge 路径必须落在注册工作区根内，不得用字符串前缀判断代替
  canonicalize/句柄校验。
- `hive-workspace::resolve_relative` 在入口拒绝 `Component::Prefix`/`RootDir`/`ParentDir`
  （即绝对路径与 `..`），再 canonicalize 最深存在的祖先并回补缺失尾部，最后做组件级
  包含检查；Windows 下组件比较大小写不敏感。junction/symlink 会因祖先 canonicalize
  解析到真实目标而被拒绝。
- 越界统一返回 400 `path_out_of_scope`。
- `base` 先经 `git rev-parse --verify --end-of-options <base>^{commit}` 解析为 40/64 位
  hex sha 后再传给 `git diff`/`git diff --numstat`，避免 `--output=<path>` 等选项注入造成
  写盘副作用；空值、纯空白、以 `-` 开头的 base 与无法解析的 revision 返回 400
  `invalid_base`。
- 所有 git 调用在 `--` 之后传路径，且不使用 `--no-index` 等可绕过仓库边界的选项。

### D6 approval diff 注入

- `GET /api/approvals/{id}` 的 `diff` 仅对写文件/Git 类工具非空：`fs.write` 或 `git.*`。
- `fs.write`：从完整 arguments（缺省回退 `arguments_preview`）解析 `path`/`content`，
  对**生产实际工具工作区根**（`runtime_config.sandbox_dir`，缺省回退 `workspace_root`）
  内的目标文件做合成 unified diff（老内容→新内容，行级 LCS 统计 additions/deletions）。
  不用项目根冒充沙箱根：当项目根与 sandbox 下存在同名文件时，diff 的旧内容必须来自
  sandbox 目标。路径越界或参数缺失时 `diff` 为 `null`。
- `git.*`（含 merge approval）：从 arguments 解析 `worktree_id`，用 `WorktreeManager::find`
  定位 handle，`base_revision` 缺省取 `manager.base_revision`，返回该 worktree 相对 base
  的 diff；拿不到 worktree/参数时 `diff` 为 `null`，不用项目根冒充。

### D7 merge 执行统一走工具审计 + spawn_blocking（B04H 收口）

- **统一工具审计（approval_id 绑定）**：approve 后执行 merge 不再直接 `append_event`，统一
  走 `Store::append_approval_tool_event(approval_id, event, audit_record, now)`。store 以
  approval 为信任根，在一个 immediate transaction 内：核验 approval `state == approved` 且
  `consumed_at_ms.is_some()`；核验 event 的 mission/run/node/session/attempt 及 payload 的
  `tool_call_id`/`tool_name`/`tool_version`/`request_hash` 与 approval 一致；核验 node 仍存在
  且 attempt 一致、node 有 lease 时 lease 等于 approval.lease_token；然后写 `tool_calls`
  事实行、扣减 `tool_calls` 预算、写事件行、追加 `tool_audit` hash 链，最后才 commit 并 SSE
  广播。`node.tool_result` 更新事实行必须 affected=1，否则回滚。routes 不再向 store 传入
  node/attempt/lease 作为信任输入，因此无租约/终态节点无法用任意 token 伪造事实/预算/事件。
- **result 审计失败不隐瞒 merge**：intent（`node.tool_call`）写失败时 merge 不执行（stale/
  budget 返回 `merge_approval_stale`/`merge_budget_exceeded`）。merge 已执行后 result
  （`node.tool_result`）审计失败不得把 `merged`/`conflicts` 改成 500，而是在响应中保留
  真实状态并附加 `audit_error: {code,message}`。
- **并发与消费**：`execute_merge_approval` 在进程内互斥锁内先 `consume_approval`（原子消费，
  核对 tool_call_id/request_hash/attempt/lease），再执行 merge。并发 approve 只有单赢家，
  其余返回 `approval_not_pending`；消费后重放被拒绝。base/branch/attempt/lease 漂移与脏
  worktree 在执行前被拒绝；冲突由 `preview_merge` 提前探测，不写盘；`tool_calls` 预算超限
  在 intent 写盘时整体回滚，merge 不执行。
  `git merge` 使用 `--no-ff`，因此 `base..HEAD` 会包含 feature commit + 一个 merge commit，
  测试以 `rev-list --count --merges` 断言“恰好一个 merge commit”，而非总提交数。
- **阻塞调用移出 Tokio worker**：`list`/`status`/`diff`/`approval_diff`/`merge` 内的
  `WorktreeManager` 与 git/diff/status 同步逻辑移入 `tokio::task::spawn_blocking`；
  `decide_approval` 中的 `execute_merge_approval` 同样移入 `spawn_blocking`。响应形状与
  错误码保持不变，`JoinError` 统一映射为 500 `store_lock` 形状的 ApiError。
- **fs.write diff 读取校验后的解析路径**：`approval_diff` 的 `fs.write` 分支先
  `resolve_relative` 得到解析后路径，再用该解析路径读取旧内容；不再丢弃解析结果后读
  `root.join(path)` 原始路径。resolve 失败或越界一律 fail-closed 返回 `diff: null`。

## 已知占位（生产接线待 H00 裁决）

- 生产 worktree 根接线已修：`main.rs` 用 `std::env::current_dir()`（与 `Config::load()` 同源）
  设置 `with_workspace_root`，`with_runtime` 不再覆盖显式设置的 worktree 根，也不再以
  `sandbox_dir` 冒充。测试继续用显式临时根。
- git 命令已移入 `spawn_blocking`（见 D7）。但 `spawn_blocking` 使用 Tokio 默认阻塞池，
  未引入有界专用阻塞池；极高并发下阻塞任务仍可能排队，不做硬性并发上限承诺。
- **H00 授权**：`append_approval_tool_event` 已收窄为 `approval_id` 绑定、仅用于审批驱动
  merge 的审计辅助方法，属于 B04H 审计闭环所需，不再视为越界写；未改 V1–V7 schema/迁移，
  也未改 `docs/PROTOCOL.md`。若后续需要扩大 schema/PROTOCOL，必须停下另报 H00。
- `fs.write` approval diff 的 sandbox 根依赖 `state.runtime_config.sandbox_dir`；未配置
  runtime 或 sandbox 时回退 `workspace_root`，此时仍可能退化为项目根语义，属于明确回退
  而非闭环。

## 后果

- 正面：Review 只读链路可用，路径与 base 注入均有防线，merge 零写盘且幂等去重；merge
  执行统一走 approval 绑定的 `tool_calls`/`tool_audit` 审计与 SSE 广播，事件与审计链同事务；
  git/diff 同步调用移出 Tokio worker；并发 approve 单赢家、漂移/脏工作区/冲突/预算超限均在
  写盘前拒绝；`fs.write` diff 读取校验后的解析路径并 fail-closed。
- 代价：`base_revision` 依赖 merge-base，非 fork 场景（无共同祖先）会解析失败并返回 400；
  untracked 不在 diff 内；merge 执行失败后需要重新发起审批，不支持对同一 approval 重试；
  `spawn_blocking` 仍用 Tokio 默认阻塞池，无有界并发上限；result 审计失败以 `audit_error`
  透传而非重试，调用方需据此重发 merge 审批。
