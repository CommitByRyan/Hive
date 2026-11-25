# ADR 0009：Tauri 后端桥接（origin、token、端口 0、退出）

- 状态：accepted
- 日期：2026-11-25
- 输入：`docs/desktop/FRONTEND_CONTRACT.md` §5、Hive Desktop 白板 B03、根 `AGENTS.md`
- 影响：`crates/hive-config`（仅 `HIVE_PORT=0` 语义）、`crates/hive-server`
  （`lib.rs`/`main.rs`/`state.rs`）

## 背景

Tauri 2 WebView 的页面 origin 不是 loopback HTTP：

- macOS/iOS 风格为 `tauri://localhost`
- Windows/Linux 风格为 `http://tauri.localhost`

现有 `origin_allowed` 只接受 `http|https` 且 host 为 loopback，因此 Tauri 请求会被
403 `origin_forbidden`。桌面 sidecar 还缺少本地 bearer token、`HIVE_PORT=0` 的机器可读
握手，以及可响应 Ctrl-C 的退出路径。

## 决策

### D1 origin 白名单增加 Tauri 两种形式

`origin_allowed` 的规则扩展为：

- `tauri` scheme 且 host 为 `localhost`；
- `http|https` 且 host ∈ {`127.0.0.1`, `localhost`, `::1`, `[::1]`, `tauri.localhost`}。

其余 origin 仍返回 403 `origin_forbidden`。显式端口继续沿用现有规则：有端口时必须等于
server 实际监听端口；无显式端口直接通过。

### D2 `HIVE_TOKEN` bearer 鉴权

- token 只从进程环境变量 `HIVE_TOKEN` 读取，不写入 `.env`、`config_json`、日志或 ready 行。
  这样既避免把一次性桌面 token 持久化，也不扩展 `hive-config` 的已知键范围。
- 配置非空 token 时，`/api/*` 要求 `Authorization: Bearer <token>`；缺失、格式错误或值不匹配
  返回 401 `{"error":{"code":"unauthorized",...}}`。
- 仅 `/api/health/live` 与 `/api/health/ready` 豁免 token；`/api/health`、`/api/state`、SSE 和
  所有写端点都不豁免。未配置 token 时保持原有本地行为。
- token 比较使用长度检查加逐字节异或，避免普通字符串比较的短路差异。
- `/api/health` 与 `/api/state.config` 的 `authentication_required` 在 token 模式下为 `true`。

### D3 `HIVE_PORT=0` 与 `HIVE_READY`

- `hive-config` 接受 `0`，语义为绑定系统临时端口；`1..=65535` 行为不变。
- server 先绑定 listener，再用 `local_addr()` 回读实际端口，并用实际端口构造 `AppState`
  （origin 端口校验因此以真实端口为准）。
- 在 `axum::serve` 前向 stdout 打印且仅打印一行：

  ```text
  HIVE_READY host=<配置 host> port=<实际端口>
  ```

  普通启动/错误日志继续走 stderr，不混入 stdout；ready 行不含 token。

### D4 有界优雅退出

- `hive-server` 监听 Ctrl-C；收到信号后触发 `axum::serve` 的 graceful shutdown。
- 最多等待 5 秒让在途连接结束；超时则退出进程，避免长连接 SSE 阻塞关闭。
- `AppState::Drop` 的 shutdown 标志继续负责停止 tick/retention/event bridge 后台循环。

### D5 CORS 与 OPTIONS 预检

- 只对 `origin_allowed` 放行的 origin 回显 `Access-Control-Allow-Origin`，禁止 `*`；
  不发送 `Access-Control-Allow-Credentials`。
- 白名单 origin 的 `OPTIONS` 预检在 token 校验之前处理，直接返回 204，不要求
  `Authorization`；非白名单 origin 仍返回 403 `origin_forbidden`。
- 实际 GET/POST/DELETE 与 SSE 响应都要补 CORS 头，包括 401/413/415 等中间件提前返回的
  错误响应，避免 token/体积/内容类型检查把 CORS 头吃掉。
- 固定头值：methods 为 `GET, POST, DELETE, OPTIONS`；headers 为
  `Authorization, Content-Type, Last-Event-ID`；`Access-Control-Max-Age: 600`；
  `Vary: Origin`。
- 边界：CORS 只解决浏览器同源策略，不等于鉴权；预检不执行任何业务，token 仍保护实际 API；
  不使用 credentials，不扩大到未白名单 origin。

## 后果

- Tauri WebView 的 origin 不再被 403，桌面可使用一次性 token 访问 API。
- `HIVE_PORT=0` 适合 sidecar 并发启动；桌面从 stdout 读取实际端口。
- 未验证项：Windows Job Object / sidecar 进程树回收属于 F01；本 ADR 不实现、不声称验证。
- CORS 只回显白名单 origin，不使用 `*` 或 credentials；F03 仍需在真实 WebView 验证
  `fetch`/SSE 通道。
- 原生 `EventSource` 不能设置 `Authorization`；F03 若在 token 模式下使用 SSE，需要走
  `fetch` 流或后续另行约定鉴权方式。
- 不修改 V1–V7 schema、`docs/PROTOCOL.md`、`docs/desktop/FRONTEND_CONTRACT.md` 或 `desktop/`。
