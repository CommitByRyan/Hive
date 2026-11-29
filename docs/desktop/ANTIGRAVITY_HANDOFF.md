# Antigravity / Gemini 4 Hydrogen 交接

> 目标：在 H15 扩展层上继续 UI 升级，只换主题/布局/组件样式，不碰业务逻辑、后端和 H14 安全边界。

## 1. 仓库与基线

- 主仓：`D:\Downloads\24096\Documents\AAA_codex_code\Hive`
- 本轮 worktree：`C:\Users\24096\.codex\worktrees\4ee9\Hive`
- H15 基线：`740229e`，分支 `codex/h15-ui-extension`
- 先读：`AGENTS.md`、`docs/desktop/WHITEBOARD.md`、`docs/desktop/ORCHESTRATION.md`、`docs/desktop/FRONTEND_CONTRACT.md`、`docs/desktop/UI_EXTENSION.md`

## 2. 构建 / 测试

```powershell
cd desktop
npm ci
npm run build
npx vitest run
```

便携 QA：

```powershell
pwsh -NoProfile -File desktop/scripts/qa-portable.ps1 -ZipPath <用当前 worktree 构建出的 portable zip>
```

QA 不得设置 `HIVE_SERVER_EXE` / `HIVE_DATA_DIR`；脚本会用临时 `LOCALAPPDATA` 隔离默认数据目录。
`outputs/desktop/HiveDesktop-0.1.0-win-x64.zip` 是 main 基线旧包，不能作为 H15 改动证据；验证 H15 必须用当前 worktree 构建的 zip。

## 3. 真实模型环境

需要真实模型时由用户提供：

- `HIVE_BASE_URL`
- `HIVE_API_KEY`

密钥只进进程环境，不写入仓库、文档、日志或 URL。

## 4. 可改 / 不可改

可改：

- `desktop/src/design/**`
- `desktop/src/views/**/*.css`
- `desktop/src/app/App.tsx` 的样式挂点（不改路由/状态）
- 主题 CSS 或新主题入口

不可改：

- `crates/**`、`desktop/src-tauri/**`（H14 负责 CSP）
- `desktop/package/**`
- 根 `/desktop` 白板、schema、协议、`FRONTEND_CONTRACT.md`
- `desktop/src/data/**`、`desktop/src/app/useDesktop.ts`、`desktop/src/app/sidecar.ts`
- 四页信息架构、数据绑定与常驻 route slot 逻辑

## 5. 当前遗留

- H15 已收口：Settings token 只读、409 显示 HTTP 状态、sidecar 并发去重、QA 默认数据目录隔离、`data-hive-theme` / `data-hive-shell` / `data-hive-route` 扩展挂点。后续 UI 轮不要回退这些行为。
- Tauri CSP、B05 retry 活跃循环边界、B04H `audit_error` 故障注入、EventKind 旧 snake_case 首下划线歧义，均由 H14 并行修复；合并后以 main 为准，UI 轮不重复改。
- UI：隐藏页仍会在部分全局状态变化时更新；本轮已做 `React.memo` 小步优化，未引入 selector 框架。
- UI：Settings 模型列表区域较宽，窄窗口（约 900px）下需横向查看；本轮未改信息架构。

## 6. 验收标准

- 视觉升级前后四页截图逐页对比，布局不崩、对比度不降低。
- Tab 焦点可见；`prefers-reduced-motion` 生效。
- 409 显示 `HTTP 409 · mission_not_accepting_messages`；普通错误显示 code/message 且不泄露密钥。
- Settings 只读 token 语义保持，不出现可编辑 secret 输入。
- `npm run build` 与 `npx vitest run` 通过；改打包/启动行为时必须跑 portable QA。

