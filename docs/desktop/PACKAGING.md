# Hive Desktop 打包与验收（F09）

> 结论先行：`HiveDesktop-0.1.0-win-x64.zip` 是可解压即用的 Windows x64 portable 包，自动 QA 与真实 UI QA 均通过。没有安装器、没有代码签名，这两项仍为 `blocked-on-user`。本页数据已按 H14/H15 合并后的 main 重建（2026-11-29）。

## 1. 交付物

- 路径：`outputs/desktop/HiveDesktop-0.1.0-win-x64.zip`
- 大小：7,008,086 bytes（6.68 MiB）
- SHA-256：`f17033f074254abb868db1008ec44587e2a4454457bf260525fce9b2f2c1d959`
- 同名 `.sha256` 文件：`outputs/desktop/HiveDesktop-0.1.0-win-x64.zip.sha256`

包内文件（全部列入 `SHA256SUMS.txt`）：

| 文件 | 作用 |
|---|---|
| `hive-desktop.exe` | Tauri 桌面壳 |
| `hive-server.exe` | 同目录 sidecar，由桌面壳自动发现并启动 |
| `WebView2Loader.dll` | WebView2 loader；缺它会在启动时硬错误弹出 |
| `start-hive-desktop.cmd` | ASCII 启动器，只启动同目录 exe |
| `README.txt` / `INSTALL.txt` | 解压、启动、数据目录、WebView2、无安装器/无签名说明 |
| `SHA256SUMS.txt` | 包内运行文件逐项 SHA-256 |

当前逐文件哈希：

```text
aa36dd560b95c9ca7fe700cfab16015bfa66eb53ffbdd5d5968797dfdb216897  hive-desktop.exe
df0f234c0a92c02b1922b4f7f5e09130e98d9fd209978def678094251cebd823  hive-server.exe
686107594573edb19766cb35bd89c5d147a7ef02e1e465acf9d53a415660e1d4  INSTALL.txt
3398b7b24f2c17773abc47b0636a545b23ea2f2ba69e400197158dc7051486fe  README.txt
47f71d14611fcb7fe1daf88d5bfa4b8c80470d17c38d2b1ef8e9974f0a116e1f  start-hive-desktop.cmd
86545b66cdb0603bc26b626fb9ad610cb6e71f28d468f5ea66df23b03dda96d5  WebView2Loader.dll
```

## 2. 构建前提与命令

前提：

- Windows 11 x64 + PowerShell 7。
- 本仓隔离 Rust 工具链（`work/`）；在 worktree 中先设 `HIVE_TOOLCHAIN_ROOT` 指向主仓。
- `desktop/node_modules` 已由项目级 `npm ci` 安装；不新增依赖。
- WebView2 Evergreen Runtime 已安装（本机 126.0.2592.56）。

真实构建顺序（前端必须先于桌面 Rust 构建，Tauri 在编译期嵌入 `../dist`）：

```powershell
cd desktop
npm ci
npm run build
cd ..

$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'
pwsh -NoProfile -File scripts/cargo.ps1 build -p hive-server --release
pwsh -NoProfile -File scripts/cargo.ps1 build --manifest-path desktop/src-tauri/Cargo.toml --release
```

本机实测：

- `npm run build`：`tsc --build && vite build`，76 modules，exit 0。
- `hive-server` release：`Finished release profile`，约 2m 21s。
- `hive-desktop` release：`Finished release profile`，约 4m 13s。

`desktop/src-tauri/tauri.conf.json` 保持 `bundle.active=false`，不开启安装器。

## 3. 打包

```powershell
pwsh -NoProfile -File desktop/scripts/package-desktop.ps1
```

常用参数：`-SkipBuild`（复用已构建产物）、`-SkipFrontend`、`-KeepStage`、`-OutputRoot`。

脚本行为：

1. 检查 `hive-desktop.exe`、`hive-server.exe`、`WebView2Loader.dll` 存在且非空；缺任一 fail-closed。
2. 在 `outputs/desktop/stage/HiveDesktop-0.1.0-win-x64/` 创建干净 staging。
3. 复制 exe/DLL/launcher/README/INSTALL，生成 `SHA256SUMS.txt`。
4. 拒绝 `node_modules`、`dist`、`work`、`target`、`data`、`.db`、`.log`、token、`.env` 等路径。
5. 用 .NET `ZipFile` 生成带顶层目录的 zip，并重新打开 zip 校验必需文件、逐项哈希、无未列出文件。

本次产出：`6.68 MiB`，SHA-256 见 §1。

## 4. 启动、sidecar 与数据目录

- 双击 `start-hive-desktop.cmd`，或直接运行 `hive-desktop.exe`。
- 桌面壳按 `HIVE_SERVER_EXE`（可选）→ 已记录路径 → 桌面 exe 同目录 `hive-server.exe` 的顺序发现 sidecar。portable 包不设置环境变量，走同目录 fallback。
- sidecar 绑定 `127.0.0.1` 的临时端口（`HIVE_PORT=0`），启动前通过 stdout 输出 `HIVE_READY host=... port=...`。
- 每次启动生成随机 token，仅通过子进程环境传给 sidecar；不写文件、不写 URL、不写 localStorage。
- 默认数据目录：`%LOCALAPPDATA%\HiveDesktop\data`。包目录内不写数据库、日志或 token。
- 关闭窗口时桌面壳停止 sidecar；Windows Job Object 设置 `KILL_ON_JOB_CLOSE`，防止子进程残留。

## 5. 验收证据

### 5.1 自动 portable QA

```powershell
pwsh -NoProfile -File desktop/scripts/package-desktop.ps1 -SkipBuild
pwsh -NoProfile -File desktop/scripts/qa-portable.ps1
```

真实输出（节选）：

```text
zip sha256: f17033f074254abb868db1008ec44587e2a4454457bf260525fce9b2f2c1d959
zip size:   7008086 bytes
==> launch through the packaged launcher
PASS window title: Hive Desktop
PASS sidecar pid: 28984
PASS loopback port: 59808
PASS /api/health/live -> 200 {"ok":true,"status":"live"}
PASS /api/health without token -> 401
PASS /api/health with bogus token -> 401
PASS package folder has no database/token/log/user data
PASS default data dir: %TEMP%\hive-desktop-qa-data-*\LocalAppData\HiveDesktop\data (hive.db 4096 bytes)
PASS desktop exited after window close
PASS sidecar exited with the desktop
PASS no portable processes left behind
PASS user default data directory untouched: C:\Users\24096\AppData\Local\HiveDesktop\data
PORTABLE QA PASS
```

QA 脚本要求进程环境中没有 `HIVE_SERVER_EXE`/`HIVE_DATA_DIR`，因此上述结果证明包内同目录发现与默认数据目录可用。

### 5.2 真实 UI QA

从同一 zip 干净解压到 `work/qa-ui-1/HiveDesktop-0.1.0-win-x64`，不设 `HIVE_SERVER_EXE`/`HIVE_DATA_DIR`：

- 窗口标题 `Hive Desktop`，header 显示 `已连接 http://127.0.0.1:23249` 与 `token` 徽章。
- Thread：空态“暂无对话 / Mission 尚無用户消息或 assistant turn.”；侧栏显示 Mission 与 `failed` 状态。
- Plan：空态“暂无 Mission / 创建或选择 Mission 后将在这里展示 DAG”。
- Review：`ready`，空态“暂无 worktree”“暂无 diff”“暂无合并审批”。
- Settings：模型目录可用前显示“暂无可用模型 / 请等待目录同步，或检查网关配置后重新加载”。
- 键盘 Tab：焦点环正常移动，截图中 `Review` 链接获得清晰焦点框。
- 409：创建一个立即进入 `failed` 的 Mission 后追加消息，composer 下方真实显示红色 `mission_not_accepting_messages`，说明 409 可见。
- 关闭窗口后 `hive-desktop` 与 `hive-server` 均退出；包目录无 `.db`/日志/token/用户数据。

### 5.3 本次 QA 发现并修复的 P0

第一版包只复制了两个 exe，启动时 Windows 硬错误“找不到 WebView2Loader.dll”。这是打包遗漏，不是前端缺陷。已在包内加入 `desktop/src-tauri/target/release/WebView2Loader.dll`，并纳入必需文件校验与 `SHA256SUMS.txt`；重新打包后自动 QA 全绿。

## 6. 边界与遗留

- **无安装器、无签名**：本机 `cl.exe`/`link.exe`/`makensis.exe`/`candle.exe`/`light.exe`/`signtool.exe` 均缺失，MSVC/Build Tools、NSIS/WiX、签名证书未安装；不要安装这些工具，也不要声称“可安装”。`bundle.active=false` 保持不变，安装器与签名标记 `blocked-on-user`。
- **模型执行已验证（后端）**：H14 用真实 Magpie + `auto/deepseek-v4.1-flash` 跑通 Mission `m_e61a4eca-3cc7-4a8e-9910-2aa2c6cc629d` 至 `done`；详见 `REAL_MODEL.md`。桌面 Settings 的 UI 走查仍使用本地模型 stub，真实厂商模型 + UI 全链路未单独走查。
- **409 展示已收口**：H15 后错误文本显示 `HTTP 409 · mission_not_accepting_messages`；普通错误继续显示 code/message，不泄露密钥。
- **UI 覆盖**：四页、空态、409、Tab 焦点各一轮；未做完整 WCAG/全键盘路径/高 DPI 多屏遍历。
- **环境残留**：测试早期失败实例留下过 `WebView2Loader.dll` 系统错误弹窗；它属于旧实例的 csrss 硬错误窗口，不是当前包的缺陷。干净解压后的新实例与自动 QA 均正常。
- **QA 数据隔离**：H15 后 QA 使用临时 `LOCALAPPDATA`，结束后清理并断言用户默认数据目录未变；F09 时期在默认目录留下的旧 QA Mission 仍可能存在，用户可自行清理。

## 7. 复现清单

```powershell
# 1. 构建（前端先于桌面 Rust）
cd desktop; npm ci; npm run build; cd ..
$env:HIVE_TOOLCHAIN_ROOT='D:\Downloads\24096\Documents\AAA_codex_code\Hive'
pwsh -NoProfile -File scripts/cargo.ps1 build -p hive-server --release
pwsh -NoProfile -File scripts/cargo.ps1 build --manifest-path desktop/src-tauri/Cargo.toml --release

# 2. 打包 + 自动 QA
pwsh -NoProfile -File desktop/scripts/package-desktop.ps1 -SkipBuild
pwsh -NoProfile -File desktop/scripts/qa-portable.ps1

# 3. 手动启动
Expand-Archive outputs/desktop/HiveDesktop-0.1.0-win-x64.zip -DestinationPath work/manual
work/manual/HiveDesktop-0.1.0-win-x64/start-hive-desktop.cmd
```
