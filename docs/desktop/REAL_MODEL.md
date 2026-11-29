# 真实 Magpie + DeepSeek V4.1 Flash 验收（H14）

- 日期：2026-11-29
- 网关：`http://127.0.0.1:3425/v1`（Magpie，OpenAI 兼容）
- 模型：`auto/deepseek-v4.1-flash`（`/v1/models` 目录公告 `none,low,high,max`）
- 鉴权：`Authorization: Bearer $env:DEEPSEEK_API_KEY`（Key 不在本文、命令输出、日志或仓库中）

## 最小探测

```powershell
$body = @{ model='auto/deepseek-v4.1-flash'; messages=@(@{role='user'; content='Reply with exactly: OK'}); max_tokens=16 } | ConvertTo-Json -Depth 6
Invoke-RestMethod -Uri 'http://127.0.0.1:3425/v1/chat/completions' -Method Post `
  -Headers @{ Authorization = "Bearer $env:DEEPSEEK_API_KEY" } `
  -ContentType 'application/json' -Body $body
```

实测：HTTP 200，返回 `model=group/auto-deepseek-v4-1-flash`（路由别名），
`usage` 17 tokens，内容长度 2。

## 真实 Mission 闭环

用临时数据目录与随机端口启动 `hive-server`：

```powershell
$env:HIVE_BASE_URL='http://127.0.0.1:3425/v1'
$env:HIVE_MODEL='auto/deepseek-v4.1-flash'
$env:HIVE_API_KEY=$env:DEEPSEEK_API_KEY
$env:HIVE_DATA_DIR='<work>/h14-realmodel/data'
$env:HIVE_SANDBOX_DIR='<work>/h14-realmodel/sandbox'
$env:HIVE_PORT='0'
$env:HIVE_HOST='127.0.0.1'
target\debug\hive-server.exe
```

创建并等待一个无工具 Mission（节点无 `tool_allowlist`，因此不暴露 shell/fs/write）：

```powershell
$base = 'http://127.0.0.1:<port>'
$mid = (Invoke-RestMethod -Uri "$base/api/missions" -Method Post -ContentType 'application/json' `
  -Body (@{ goal = '用一句话回答：1 加 1 等于几？不要使用任何工具。' } | ConvertTo-Json -Depth 5)).mission.id
# 轮询 GET /api/missions/$mid 直到 state in done/failed/cancelled
Invoke-RestMethod -Uri "$base/api/missions/$mid/transcript?turn_limit=50"
```

实测结果：

- `HIVE_READY host=127.0.0.1 port=29705`
- Mission `m_e61a4eca-3cc7-4a8e-9910-2aa2c6cc629d` 终态 `done`
- 事件：`mission.created → plan.created → mission.started → node.ready → node.started → node.turn → handoff.created → node.succeeded → mission.done`
- `node.started` / `node.turn` 携带 `model=auto/deepseek-v4.1-flash`，role `scribe`
- transcript 1 turn / 1 assistant 消息，内容 `1 加 1 等于 2。`，真实落库

## 暴露并修复的产品 bug

首次真实流式调用在 `hive-llm` 解析 SSE chunk 时失败：
`invalid stream chunk: invalid type: string "1796042665", expected i64`。
根因是 Magpie 最终流块 `usage.quota.reset_at` 返回数字字符串，而
`QuotaInfo.reset_at` 原为 `Option<i64>`。

修复：`hive-llm` 新增 `de_opt_i64_tolerant`，`reset_at` 对 number / numeric string /
null 均宽容解析；无效形状视为 `None`。回归测试
`wire::tests::stream_chunk_accepts_numeric_string_quota_reset_at` 已覆盖。
