# A01 Desktop 独立审计（F01–F09）

> 结论先行：verdict = pass（可放行）。P0/P1 = 0；P2 = 2（不阻塞）；P3 = 7（已知遗留/低风险）。portable zip 经真实端到端 QA 复跑通过；安装器/签名仍为 blocked-on-user，真实模型执行未验证。

## 基线

- worktree HEAD `0f00027`（detached），`git status` 干净，与派发基线一致；只读审计，唯一写入本文件。

## 验证证据（真实命令）

- `git log --oneline 0f00027 -- desktop`：12 commits，F01 `00a34e7` … F09 `3ac12db`+`e515cd7`，与白板/编排记录一致。
- `npm ci`（desktop，90 packages / 0 vulnerabilities）→ `npm run build` exit 0（76 modules，tsc + vite）。
- `$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'; scripts/verify.ps1` → `All checks passed`；按 test result 行累加 467 passed / 1 ignored（唯一 ignored 为 hive-llm Magpie smoke）。
- zip `HiveDesktop-0.1.0-win-x64.zip`：7,008,715 B，SHA-256 `8aa6ec56ab61effcd9146943225fa883dd4461c035239365511dc20dfdd811ee` 与 `.sha256`/白板一致；包内 7 文件（desktop/server/WebView2Loader.dll/launcher/README/INSTALL/SHA256SUMS），无 db/token/log/data。
- `qa-portable.ps1 -ZipPath <canonical>`：PORTABLE QA PASS（窗口标题、sidecar pid、loopback port、live 200、无 token 401、伪 token 401、包目录无数据、默认 data dir、关窗后 desktop+sidecar 退出、无 portable 进程残留）。
- `qa-portable.ps1 -FailAfterLaunch`：EXIT=1，cleanup 仅关闭本次 tracked 实例、未误杀既有实例；结束后无 hive-desktop/hive-server 残留。

## 安全边界（通过）

- token：`HiveApiClient.#token` 私有、`toJSON` 剔除、只走 Authorization 头；`useDesktop` 的 localStorage 仅存 defaultModel/defaultEffort，不含 token；SSE 用 fetch+header，不放 URL。
- origin/CORS：`api_guard` 仅放行 tauri://localhost 与 loopback/tauri.localhost（端口须等于绑定端口），其余 403；OPTIONS 预检先于 token。
- 写端点：豁免仅 `/api/health/live|ready`（GET 探针），写端点绝不豁免 token；Bearer 常量时间比较；错误响应不含 token/密钥。

## sidecar / 四页 / 打包（通过）

- sidecar：`HIVE_PORT=0`、`HIVE_TOKEN` 环境传递、stdout 解析 `HIVE_READY host= port=`、Job Object KILL_ON_JOB_CLOSE、`RunEvent::Exit` stop；QA 实测无残留。
- 四页：`RouteSlot hidden` 常驻四页，路由切换保留局部状态；Review 走真实 `/api/worktrees`（无 worktree 显示空态，不伪造）；空态/错误态/409 均被 QA 覆盖。
- 打包：canonical zip 内容与哈希复核通过；安装器/签名 `bundle.active=false`、blocked-on-user，portable 未宣称为可安装。

## 分级

- P0：无。
- P1：无。
- P2：`tauri.conf.json` `security.csp:null` 未设 CSP（加固缺口）；B05 retry 活跃循环边界（`resume_mission_after_retry` 409 后节点可能停 ready，白板已记）。
- P3：Settings 的 API Token 输入在 `saveSettings` 被静默忽略（UI 仍提示“已保存”）；409 只显示错误码；B04H `audit_error` 故障注入未覆盖；EventKind 旧 snake_case 首下划线歧义；F08 隐藏页仍随 store 重渲染；`sidecar_start` 并发竞态（前端 bootingRef 已串行）；QA 在 `%LOCALAPPDATA%\HiveDesktop\data` 留下默认库。

## 未验证

- 真实模型执行（默认无 HIVE_BASE_URL/HIVE_API_KEY，catalog 为空）未验证；安装器/签名 blocked-on-user。
