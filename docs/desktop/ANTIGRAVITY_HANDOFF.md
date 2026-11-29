# Antigravity / Gemini 4 Hydrogen 交接

> 结论：main `55fc42e` 已包含 F01–F09、A01 独立审计、H14 后端/真实模型硬化与 H15 UI 扩展层；A01 的 P2/P3 已关闭。Antigravity 只做视觉/交互升级，不改业务逻辑、后端安全边界、数据契约或打包方式。

## 1. 仓库与基线

- 主仓：`D:\Downloads\24096\Documents\AAA_codex_code\Hive`
- main 基线：`55fc42e`（H14 `e5dfd7b` + H15 `55fc42e`；最终打包/白板提交另计，以 `git log -1` 为准）
- 分支：`main`；本地领先 `origin/main`，未 push
- 开工先读：`AGENTS.md`、`WHITEBOARD.md`、`docs/desktop/WHITEBOARD.md`、`docs/desktop/ORCHESTRATION.md`、`docs/desktop/FRONTEND_CONTRACT.md`、`docs/desktop/UI_EXTENSION.md`、`docs/desktop/PACKAGING.md`
- 开工先核对：`git rev-parse HEAD`、`git status`；不干净时不要 reset，先报告

## 2. 构建 / 测试

```powershell
cd desktop
npm ci
npm run build
npx vitest run
```

Rust 全量校验（必须在主仓或设置 `HIVE_TOOLCHAIN_ROOT` 后运行）：

```powershell
$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'
pwsh -NoProfile -File scripts/verify.ps1
```

portable 打包与 QA：

```powershell
$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'
pwsh -NoProfile -File desktop/scripts/package-desktop.ps1
pwsh -NoProfile -File desktop/scripts/qa-portable.ps1 -ZipPath outputs/desktop/HiveDesktop-0.1.0-win-x64.zip
```

QA 不设置 `HIVE_SERVER_EXE` / `HIVE_DATA_DIR`；脚本用临时 `LOCALAPPDATA` 隔离默认数据目录，并断言用户默认目录未被写。

## 3. 真实模型

需要真实模型时由用户提供环境变量，密钥只进进程环境，不写入仓库、文档、日志、事件、transcript 或 URL：

- `HIVE_BASE_URL`（本机 Magpie：`http://127.0.0.1:3425/v1`）
- `HIVE_MODEL`（已验证：`auto/deepseek-v4.1-flash`）
- `HIVE_API_KEY`（从用户环境变量读取，例如 `$env:DEEPSEEK_API_KEY`）
- `HIVE_DATA_DIR`（临时目录）
- `HIVE_PORT=0`、`HIVE_HOST=127.0.0.1`

H14 已验证真实 Mission 闭环：Mission `m_e61a4eca-3cc7-4a8e-9910-2aa2c6cc629d` 终态 `done`，transcript 1 turn / 1 assistant，模型 `auto/deepseek-v4.1-flash` 真实落库。复现命令见 `docs/desktop/REAL_MODEL.md`（不含 Key）。

## 4. 可改 / 不可改

可改：

- `desktop/src/design/**`（token、primitive、AppShell、WorkspaceLayout）
- `desktop/src/views/**/*.css`（视觉层）
- `desktop/src/app/App.tsx` 的样式挂点（不改路由/状态/数据流）
- 新主题 CSS 或新主题入口
- `docs/desktop/UI_EXTENSION.md` 中定义的扩展点

不可改：

- `crates/**`、`desktop/src-tauri/**`（CSP、sidecar、原生壳）
- `desktop/src/data/**`、`desktop/src/app/useDesktop.ts`、`desktop/src/app/sidecar.ts`
- `desktop/package/**`、`desktop/scripts/**`（除非任务明确要求打包变更）
- 四页信息架构、数据绑定、常驻 route slot、`FRONTEND_CONTRACT.md`
- 根/桌面白板、schema、协议；不要新增依赖或安装系统工具

## 5. UI 扩展层

- 根容器已有稳定挂点：`data-hive-theme="hive-dark"`、`data-hive-shell="app-shell"`。
- 四页 route slots 常驻，挂点：`data-hive-route="thread|plan|review|settings"`；不得改为条件渲染。
- 颜色/字体/间距/圆角/阴影/动效集中在 `design.css` 的 `--hive-*` token；新增视觉先落 token，再引用。
- 新主题按同名 token 覆盖 `:root[data-hive-theme="<name>"]`，通过 `AppShell theme="<name>"` 启用。
- 布局升级替换 `AppShell`/`WorkspaceLayout` 结构即可，保留 `header / sidebar / children` 三个插槽。
- 详细 token 清单、组件覆盖点、视觉回归清单见 `docs/desktop/UI_EXTENSION.md`。

## 6. 已验证交付

- H14：生产 CSP（含 Tauri IPC 与 loopback SSE）、B05 retry 活跃循环 fail-closed、merge `audit_error` 故障注入、EventKind 显式 legacy、Magpie `quota.reset_at` 数字字符串兼容、真实 DeepSeek Mission。
- H15：Settings token 只读语义、409 显示 `HTTP 409 · mission_not_accepting_messages`、`sidecar_start` 并发去重、QA 默认数据目录隔离、四页 `React.memo`、theme/shell/route 扩展挂点。
- 证据：Rust `scripts/verify.ps1` → `All checks passed`，470 passed / 1 ignored；桌面 `npm run build` exit 0；main `vitest` 35 passed / 1 skipped；portable zip 7,008,086 B、SHA-256 `f17033f074254abb868db1008ec44587e2a4454457bf260525fce9b2f2c1d959`，正常 QA PASS、故障注入 exit 1 且无残留；四页/409/Tab/920×660 截图齐全。

## 7. 遗留与边界

- 安装器/代码签名仍 `blocked-on-user`：MSVC/Build Tools、NSIS/WiX、签名证书缺失；`bundle.active=false`，portable zip 不等于可安装包。
- B05 retry 仍有极窄 TOCTOU：活跃检查通过到 resume 之间并发启动时，节点可能先转 ready 再被拒收；现有回归覆盖主场景，未大改 `runtime.rs`。
- CSP 通过 release 壳窗口、sidecar 网络可达与 connect-src 白名单验证；未从 WebView JS console 抓取“零 CSP violation”的浏览器侧证据。
- 隐藏页已做 `React.memo` 小步优化，未引入 selector，也未做 profiler 基准。
- Settings UI 走查使用本地模型 stub；真实模型后端闭环已验证，但“真实厂商模型 + UI 全链路”未单独走查。
- 未做完整 WCAG/全键盘路径/高 DPI 多屏遍历；窄窗口（约 900px）Settings 模型区信息密度偏高。
- 不修改用户 `D:\Hive` 数据；真实模型测试只用临时数据目录。

## 8. 验收标准

- 视觉升级前后四页逐页截图对比，布局不崩、对比度不降低。
- 409 文案保持 `HTTP 409 · mission_not_accepting_messages`；普通错误不泄露密钥。
- Settings 不出现可编辑 secret 输入；token 只读说明保持。
- Tab 焦点可见，`prefers-reduced-motion` 生效，900–1400px 窗口无不可用溢出。
- `npm run build`、`npx vitest run` 通过；改打包/启动行为必须跑 portable QA。
- 不新增依赖、不改 `crates/**`/`src-tauri/**`/schema/协议；提交前跑 `git diff --check`，不留 EOF 空行。
