# Hive Desktop UI 扩展层

> 结论：当前视觉基线不变。H15 只把视觉决策集中到 CSS 变量，并给 shell / route slot 增加稳定挂点；未来主题或 Gemini 4 Hydrogen 风格升级应替换样式层，不重写业务组件。

## 1. 分层

- **Design primitives**：`desktop/src/design/`。`AppShell`、`WorkspaceLayout`、`Button`、`Panel`、`Badge`、`List` 等是唯一可复用组件入口；`design.css` 定义全局 token。
- **Business views**：`desktop/src/views/{thread,plan,review,settings}/`。页面信息架构和数据绑定不得因换主题而改变。
- **Route slots**：`desktop/src/app/App.tsx` 中四个 `RouteSlot` 常驻，只切换 `hidden`；`data-hive-route="thread|plan|review|settings"` 是样式扩展挂点。
- **App shell**：根容器默认输出 `data-hive-theme="hive-dark"` 与 `data-hive-shell="app-shell"`。可通过 `AppShell` 的 `theme` / `shell` props 替换，不能移除挂点。

## 2. Token 层

`design.css` 的 `:root` 集中定义：

- surface：`canvas / surface / surface-raised / surface-muted / surface-interactive / surface-input / surface-code / surface-hover`
- text：`text / text-muted / text-code`
- border：`border / border-strong / status-*-border / primary-border / danger-border`
- action：`accent / primary / secondary / ghost-hover / danger-background`
- status：`neutral / info / success / amber / rose / danger / busy / approval`
- mode：`thread / plan / review`
- typography、spacing、radius、shadow、motion：`--hive-font-* / --hive-space-* / --hive-radius-* / --hive-shadow-* / --hive-motion-*`

新增视觉必须先落 token，再在组件或 view CSS 中引用；view CSS 不允许新增十六进制颜色或 rgba 值。

## 3. 主题与布局替换

1. 新建主题 CSS，按同名 token 覆盖 `:root[data-hive-theme="<name>"]`。
2. 通过 `AppShell theme="<name>"` 或外层 wrapper 设置挂点，不改数据层。
3. 布局升级只替换 `AppShell` / `WorkspaceLayout` 的结构和类名，保持 `header / sidebar / children` 三个插槽。
4. 页面级变体使用 `data-hive-route` 或组件级类名，禁止在业务组件中内联颜色。
5. 组件覆盖点遵循现有类名：`hive-button-primary`、`hive-panel`、`hive-badge-*`、`hive-workspace-*` 等。

## 4. 不可破坏契约

- 四页常驻，隐藏页不得卸载；Settings 已选项必须在路由往返后保留。
- 业务逻辑不读取视觉 token，样式不读取 API token。
- route slots 的 `hidden` 语义不能改为条件渲染。
- `FRONTEND_CONTRACT.md` 的页面、路由、状态与 API 语义不变。
- API token 只由宿主/sidecar 注入，不进入 localStorage、sessionStorage、URL 或日志。

## 5. 视觉回归检查

- 构建：`cd desktop && npm run build`
- 单测：`cd desktop && npx vitest run`
- 真实 UI：四页空态/数据态、Tab 焦点环、错误态（含 `HTTP 409 · mission_not_accepting_messages`）、窗口缩放 900–1400px、Settings token 只读说明。
- 便携包：`pwsh -NoProfile -File desktop/scripts/qa-portable.ps1`
- 合并前确认 CSS diff 中未引入 view 级硬编码颜色、未卸载 route slot、未改变四页信息架构。

