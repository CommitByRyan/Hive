# ADR 0012：EventKind 旧 snake_case 仅接受显式已知别名

- 状态：accepted
- 日期：2026-11-29
- 输入：A01 审计 P3（EventKind 旧 snake_case 首下划线歧义）、ADR 0008 D3
- 影响：`hive-types` 的 `EventKind` 反序列化实现与单元测试

## 背景

ADR 0008 D3 规定 `EventKind` JSON 序列化统一为 dotted（`mission.paused`），反序列化兼容
旧 snake_case。当时的兼容实现是：dotted 解析失败后，把**第一个** `_` 替换为 `.` 再解析
（`node_tool_started -> node.tool_started`）。

该启发式在现有事件集合上正确，因为所有 domain 都是单词（`mission`/`node`/`plan`/
`message`/`routine`/`artifact`/`handoff`/`model`）。一旦未来事件 domain 含下划线
（例如 `agent_session.created`），同一个替换规则会产生 `agent.session.created` 这样的
歧义解析，无法区分旧别名的意图。

## 决策

- dotted（`as_str()`）仍是唯一规范 wire 形式；`parse()` 只接受 dotted。
- 新增 `EventKind::parse_legacy()`：只接受显式列出的已知历史 snake_case 别名，每个别名
  精确映射到唯一变体；不在此表中的值一律拒绝。
- `EventKind` 的 `Deserialize` 改为先 `parse()`（dotted），失败后再 `parse_legacy()`；
  未知或歧义值报 `unknown event kind`。
- 今后新增事件时，若需要兼容历史 snake_case，必须同步在 `parse_legacy()` 显式登记；否则
  只新增 dotted 形式。

## 后果

- 当前可接受的 wire 值集合不变（旧 36 个 snake_case 别名仍可读），因此不改
  `docs/PROTOCOL.md`，也无数据迁移。
- 未来含下划线的 domain 不会再被首下划线启发式错误改写。
