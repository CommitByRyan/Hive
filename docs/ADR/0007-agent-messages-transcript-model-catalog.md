# ADR 0007：Agent 消息持久化、Transcript 回放与模型目录只读端点

- 状态：accepted
- 日期：2026-11-25
- 输入：Hive Desktop 白板 §2、B01 工作包、`FRONTEND_CONTRACT.md` §4.1/§4.2、
  `PROTOCOL.md` §9/§10 冻结契约、H00 裁决
- 影响：`hive-store`（V7）、`hive-server`（两个只读路由）、`PROTOCOL.md` §10（由 H00 收口）

## 背景

当前只有 `message.user` 事件被持久化；`turns.output_preview` 是有界摘要，Agent 的完整回答无法按
turn 回放。桌面的 Mission 时间线（F04）需要一份可滚动的 transcript：用户消息 + Agent 完整回答 +
工具消息。同时 `hive-llm::ModelCatalog` 已存在但未通过 HTTP 暴露，设置页（F07）需要只读的模型能力
目录。

## 决策

### D1 追加 V7 `agent_messages` 表

新增只追加迁移 V7，不改 V1–V6 的 SQL。表结构：

```text
message_seq   INTEGER PRIMARY KEY AUTOINCREMENT  -- 全局单调排序键
message_id    TEXT NOT NULL UNIQUE               -- 内部 UUID，用于幂等/去重
mission_id    TEXT NOT NULL REFERENCES missions ON DELETE CASCADE
node_id       TEXT NOT NULL REFERENCES nodes ON DELETE CASCADE
session_id    TEXT NOT NULL REFERENCES agent_sessions ON DELETE CASCADE
turn_id       TEXT NOT NULL REFERENCES turns ON DELETE CASCADE
turn_index    INTEGER NOT NULL
ordinal       INTEGER NOT NULL                   -- turn 内消息顺序
kind          TEXT NOT NULL CHECK (kind IN ('text','tool_call'))
role          TEXT NOT NULL CHECK (role IN ('assistant','tool'))
content       TEXT                               -- kind=text 时的完整回答/工具输出
arguments     TEXT                               -- kind=tool_call 时的工具参数 JSON
tool_call_id  TEXT
tool_name     TEXT
created_at_ms INTEGER NOT NULL
UNIQUE (turn_id, ordinal)
CHECK ((kind = 'text' AND content IS NOT NULL AND arguments IS NULL)
    OR (kind = 'tool_call' AND arguments IS NOT NULL AND content IS NULL))
CHECK (kind = 'text' OR (tool_call_id IS NOT NULL AND tool_name IS NOT NULL))
```

`agent_messages` 只持久化 Agent 会话内的 `assistant`/`tool` 消息；用户消息不写这张表，仍由
`message.user` 事件权威投影，避免两条来源都可写导致的顺序与去重歧义。`message_seq` 是表内自增键，
与 `events.seq` 无关，`agent_messages` 不占用 `events` 表的序列空间。`message_id` 不引入新的公开
ID 前缀：`hive-types` 的 `ID_PREFIXES` 是冻结契约，B01 不改它。

### D2 transcript 读模型按 turn 分页，用户消息单独投影

`read_transcript(mission_id, turn_offset, turn_limit)` 返回 `TranscriptPage`：

- `turns`：按 `(created_at_ms, turn_index)` 升序，`created_at_ms` 取该 turn 首条消息时间；每个 turn
  内 `messages` 按 `ordinal`（HTTP 层映射为 `index`）升序。
- `user_messages`：由 `message.user` 事件投影，与 Mission 详情的 `messages[]` 同源，`seq` 为事件游标，
  按事件 `seq` 升序。
- `turn_offset` 按 turn 分页，不是按消息条数；`has_more` 由“多取一条”判定，确保准确。
- `last_seq` 取同一读取事务内 store 的最新 `seq`，供前端与 `/api/events` 游标对齐。

HTTP 形状由 `FRONTEND_CONTRACT.md` §4.2 冻结；本 ADR 只负责存储投影，不改变其字段形状。

### D3 模型目录端点暴露公开能力字段

`GET /api/models` 返回 `models[]`、`count`、`generated_at_ms`；每个模型项含 `id`、`display_name`、
`owned_by`、`tool_call`、`reasoning`、`context_length`、`max_output_tokens`、`reasoning_levels`、
`supported_parameters`、`pricing`、`kind`。

- `pricing` 属于公开模型定价元数据（H00 裁决批准），直接序列化 `ModelCapabilities.pricing`。
- v1 不返回 `native_endpoints`/`modalities`：两者未进入 `ModelCapabilities`，属于网关内部路由细节，
  桌面设置页当前不需要。
- `ModelCapabilities` 本身不含 `api_key`/`base_url`，端点不会泄漏凭据与网关地址。

### D4 写路径边界

`insert_agent_message` 只按 `turn_id` 定位，并从 `turns` 派生 `session_id`/`node_id`/`turn_index`，
避免调用方在多个字段间制造不一致。写入前校验：`kind=text` 必须有 `content`、`kind=tool_call` 必须有
`arguments` 且带 `tool_call_id`/`tool_name`；turn 所属 node 的 mission 必须与入参一致。
实际产生 Agent 消息的执行器接入（hive-runtime/网关写入）由后续 B02 完成，本 ADR 只交付存储与读模型。

### D5 transcript 分页与工具内容脱敏

- 请求参数 `turn_offset`（默认 0）+ `turn_limit`（默认 50，clamp 1..=200），禁止默认全量；响应必带
  `has_more`，可加 `next_turn_offset` 作为下一页偏移。
- 工具内容在 HTTP 层做有界脱敏：先对常见 `api_key`/`token`/`authorization`/`cookie`/`secret`/
  `password` 键做遮盖，再截断到 512 字符。`tool` 角色消息的 `content` 与 `tool_call` 的 `arguments`
  均按此处理；`assistant` 的完整回答 `content` 保留全文，不截断、不脱敏。

### D6 级联与保留

- `agent_messages` 的 `mission_id`/`node_id`/`session_id`/`turn_id` 全部沿用 `ON DELETE CASCADE`，
  随父行删除。
- retention 归档（`archive_mission`）在删除 `events`/`tool_audit`/`snapshots` 的同一事务里删除该
  Mission 的 `agent_messages`，不把 transcript 投影留成无限期影子存储。归档文件保留权威的
  `events`/`tool_audit` 审计链，`agent_messages` 是读取投影，随保留窗口清理。

## 后果

- 不修改 V1–V6 SQL，不修改 `docs/PROTOCOL.md`；§10 需由 H00 追加 V7 行（见下）。
- 完整 Agent 回答落到 `agent_messages`，事件流仍只承载通知，不膨胀。
- retention 归档会同时删除 `agent_messages`，历史 transcript 不可无限期在线回放，但归档审计链保留。
- `PROTOCOL.md` §10 待补：数据表归属加 `| agent_messages | B01 | 表（V7） |`，迁移链加
  `| V7 | B01 | AgentMessage（transcript 回放） |`。
