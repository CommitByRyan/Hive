# ADR 0011：B04 Review 后端（worktree / diff / merge / approval diff）

- 状态：accepted
- 日期：2026-11-26
- 输入：`docs/desktop/FRONTEND_CONTRACT.md` §4.5/§4.6、Hive Desktop 白板 B04、根 `AGENTS.md`
- 影响：`crates/hive-workspace`（读侧）、`crates/hive-server`（routes/state/lib）、
  `crates/hive-store`（仅追加只读查询）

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
  `node.tool_result`（ok/conflict/error），两者都走 `append_event` 并广播。
- 校验、审批消费、intent、merge、result 全部在同一把进程内互斥锁内完成；执行前用
  `consume_approval` 原子消费审批（同时核对 tool_call_id/request_hash/attempt/lease），
  因此并发审批不会在漂移检查后交错，重放会被 `merge_approval_replayed` 拒绝。若 node
  已有租约，租约或 attempt 与审批不一致时返回 `merge_lease_drift` / `merge_attempt_drift`。
- 响应新增 `merge` 字段：`{"status":"merged","commit":...}`、
  `{"status":"conflicts","paths":[...]}` 或 `{"status":"failed","code":...}`。审批决定本身
  已落地，merge 失败不回滚审批；调用方修复冲突/脏工作区后重新发起 merge 审批。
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
  对工作区根内的目标文件做合成 unified diff（老内容→新内容，行级 LCS 统计
  additions/deletions）。路径越界或参数缺失时 `diff` 为 `null`。
- `git.*`（含 merge approval）：从 arguments 解析 `worktree_id`，用 `WorktreeManager::find`
  定位 handle，`base_revision` 缺省取 `manager.base_revision`，返回该 worktree 相对 base
  的 diff；拿不到 worktree/参数时 `diff` 为 `null`，不用项目根冒充。

## 已知占位（生产接线待 H00 裁决）

- 生产 worktree 根接线已修：`main.rs` 用 `std::env::current_dir()`（与 `Config::load()` 同源）
  设置 `with_workspace_root`，`with_runtime` 不再覆盖显式设置的 worktree 根，也不再以
  `sandbox_dir` 冒充。测试继续用显式临时根。
- git 命令（`list`/`status`/`diff`/`approval_diff`）在 async handler 内同步执行，会阻塞
  axum 工作线程。低并发本地 Review 可接受，但本阶段未引入 `spawn_blocking`，不声称并发
  安全；是否改为阻塞专用线程池待后续阶段处理。

## 后果

- 正面：Review 只读链路可用，路径与 base 注入均有防线，merge 零写盘且幂等去重。
- 代价：`base_revision` 依赖 merge-base，非 fork 场景（无共同祖先）会解析失败并返回 400；
  untracked 不在 diff 内；merge 执行失败后需要重新发起审批，不支持对同一 approval 重试。
