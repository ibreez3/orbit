# Orbit (Hostwren) 架构事实与源码定位参考

> **复核基线**
> - **Git 分支 / Commit**：`feat/testing-workbench-plugin` @ `a8204f0b61445ba55f3ae4b8974c4b8e0d3815ad`
> - **复核时工作区状态**：存在 77 处未提交修改/未追踪文件（含 Orbit → Hostwren 品牌迁移与 `plugins/com.orbit.testing/`）；以下行号基于该工作区实际源码。
> - **使用说明**：当仓库发生结构性改动时，应以最新源码为准同步刷新本文件，勿把过时行号当作免读源码的依据。

## 1. 模块边界、技术栈与外部依赖

| 模块 | 职责 | 技术栈与关键依赖 | 源码证据 |
| :--- | :--- | :--- | :--- |
| `orbit-rs/` | 跨平台核心库 `orbit-core`（`staticlib`/`cdylib`/`rlib`）：SQLite、凭据加密、SSH/SFTP/隧道/监控、数据库引擎、加密同步、插件宿主与策略、Agent 作业与脱敏 | Rust 2021；`tokio`、`ssh2 0.9`（`vendored-openssl`, `openssl-on-win32`）、`openssl-sys 0.9`（`vendored`）、`rusqlite 0.32`（`bundled`）、`mysql 25`、`postgres 0.19`、`aes-gcm 0.10`、`sha2 0.10`、`windows-sys 0.61`、`cbindgen 0.29` | `orbit-rs/Cargo.toml:1-38`, `orbit-rs/build.rs:1-21`, `orbit-rs/cbindgen.toml:1-22`, `orbit-rs/src/lib.rs:1-154` |
| `orbit-app/` | macOS 原生应用 `Hostwren.app` + 静态库 `AgentKit` + 内嵌工具 `orbit-mcp` / `orbit-cli` + `OrbitTests` / `OrbitUITests` | Swift 5.9（SwiftUI + AppKit + `ObservableObject`）、XcodeGen、`SwiftTerm 1.99.3`、`Sparkle 2.9.3`；静态链接 5 个 arm64 `.a`（`liborbit_core/sqlite3/ssh2/ssl/crypto`） | `orbit-app/project.yml:1-200`, `orbit-app/Orbit/OrbitApp.swift:1-274`, `orbit-app/Orbit/AppDelegate.swift:1-53` |
| `orbit-windows/` | Windows 客户端（Tauri v2 + React 19 UI）+ 内嵌 `orbit-cli.exe`（含 `orbit-cli mcp`） | Rust `tauri 2` + `orbit-core` 路径依赖、`portable-pty 0.9`、`reqwest 0.13`（`native-tls`）、`tauri-plugin-updater 2.14.1`、`windows-sys 0.61`；前端 React 19 + Vite 6 + TS 5.7 + `@xterm/xterm 5.5` + Playwright 1.65 | `orbit-windows/src-tauri/Cargo.toml:1-23`, `orbit-windows/package.json:1-31`, `orbit-windows/src-tauri/tauri.conf.json:1-49`, `orbit-windows/src-tauri/bundle.windows.json:1-11`, `orbit-windows/src-tauri/capabilities/default.json:1-16` |
| `plugins/com.orbit.k8s/` | 官方 K8s 插件（`orbit.plugin/v1`，oneshot，12 个 MCP 工具 + 4 层策略） | Python 3（macOS `python3` / Windows `python` 或 `py -3` 回退） | `plugins/com.orbit.k8s/manifest.yaml:1-205`, `plugins/com.orbit.k8s/tests/test_k8s_plugin.py:1-80` |
| `plugins/com.orbit.testing/` | 接口与功能测试工作台（`orbit.plugin/v1.1`，daemon + WebView） | Rust `orbit-testing-engine`（`reqwest 0.12`/`rustls`、`rusqlite`、`mysql`、`postgres`、`tokio`）+ React 19 / `@xyflow/react 12.6` | `plugins/com.orbit.testing/manifest.yaml:1-37`, `plugins/com.orbit.testing/engine/Cargo.toml:1-21`, `plugins/com.orbit.testing/web/package.json:1-23` |
| `scripts/` & `website/` | 构建/验签/发布前检/Appcast/Windows 更新清单脚本；官网静态资源 | Bash、PowerShell、Python 3.12（`unittest`）；`hostwren-web` | `Makefile:1-15`, `scripts/*`, `website/package.json:1-8` |

## 2. 构建入口与测试矩阵

- **macOS 构建**：
  - `make build-rs` → `scripts/build-rust.sh:1-56`（编译 `aarch64-apple-darwin` Release，收集 5 个 `.a` 到 `orbit-rs/target/apple-silicon-apple-darwin/release/`，由 `build.rs` 生成 `orbit-rs/include/orbit.h`）。
  - `make build-app` → `scripts/build-app.sh:1-32`（`xcodegen generate` → `xcodebuild Release arm64` → postBuildScript 嵌入 `orbit-mcp`/`orbit-cli` 于 `orbit-app/project.yml:146-154` → `scripts/verify-app.sh:1-47`）。
  - `make build-dmg` → `scripts/build-dmg.sh:1-81`。
  - `make build-testing-plugin` → `scripts/build-testing-plugin.sh:1-39`。
- **Windows 构建**：`scripts/build-windows.ps1:1-39`（`-Test` / `-Bundle` / `-SkipInstall`，打包需 `TAURI_SIGNING_PRIVATE_KEY`）。
- **测试与 CI 覆盖对照（`.github/workflows/ci.yml` + `scripts/check.py`）**：
  - 本地统一入口：`make check-fast` / `make check`（`python3 scripts/check.py --fast|--all [--with-macos]`），完整规则-检查索引见 `.agents/references/quality-rules.md`。
  - CI 运行：`orbit-rs`（`ORBIT_CHECK_CBINDGEN=1 --lib`、`--tests` 含 L4 模型测试、`clippy::correctness`）、`scripts/check_contracts.py`、`scripts/tests`、`plugins/com.orbit.k8s/tests`、`orbit-windows` 前端构建与 Playwright、`windows-2022` 上 `orbit-windows/src-tauri` `cargo check` + `--bins` + `clippy::correctness`，以及在 `plugins/com.orbit.testing` 存在时条件运行其 Rust 引擎与 Web UI 检查。
  - **需本机/特殊环境按需必跑**：
    - `xcodebuild test -project orbit-app/Orbit.xcodeproj -scheme Orbit -only-testing:OrbitTests`（54 个 Swift 单测文件；或 `python3 scripts/check.py --all --with-macos`）。
    - `scripts/run-ui-tests.sh`（需 `ORBIT_TEST_HOST/USER/PASSWORD`）与 `#[ignore]` 实机/本机 `sshd`/Keychain 测试。

## 3. 核心调用链与子系统实现

### 3.1 前后端通信
- **macOS C ABI**：`OrbitBridge`（`orbit-app/Orbit/OrbitBridge.swift:6-37, 104-131, 1117-1239`）经 `orbit-app/Orbit/Orbit-Bridging-Header.h:1-5` 调用 `orbit-rs/src/ffi.rs`（`orbit_app_new_with_error:37-61`、`orbit_connect_ssh:1043-1085`、`orbit_disconnect_ssh:1340-1359`、`orbit_shutdown_pool:2119-2129`、`orbit_free_string:3525-3529`）。Rust 返回的 `CString` 必须由 `orbit_free_string` 释放；错误存入全局 `OrbitApp.last_error: Mutex<Option<String>>`（`orbit-rs/src/lib.rs:37-71`）。
- **Windows Tauri IPC**：`orbit-windows/src/main.tsx:195-323` 通过 `invoke` 与 `Channel<TerminalEvent>` 调用 `orbit-windows/src-tauri/src/main.rs:65-239`，内部经 `spawn_blocking` 访问 `Arc<DesktopCore>`（`orbit-rs/src/desktop.rs:35-635`）；业务请求收敛于 `DesktopCore::request(action, args)`（`orbit-rs/src/desktop.rs:204-626`），返回前调用 `redact()` 剥离 `password/private_key/key_passphrase/proxy_password`（`orbit-rs/src/desktop.rs:636-640`）。

### 3.2 终端会话生命周期与背压
- **Rust 读取与断连**：`service::connect_server_session`（`orbit-rs/src/service.rs:32-99`）被双端复用；`ssh::spawn_channel_reader` 固定锁序 `session_lock -> channel`（`orbit-rs/src/ssh.rs:243-300`）；断连经 `take_disconnect_work` 在锁外 `DisconnectWork::finish` 执行 `join()` 与 `disconnect()`（`orbit-rs/src/ssh.rs:184-200, 551-600`）。
- **macOS**：`OrbitBridge` 用 `PendingSSHEventBuffer`（32 会话 / 256 事件 / 2 MiB）与 `SSHHandlerGeneration` 处理早到/晚到事件（`orbit-app/Orbit/OrbitBridge.swift:49-62, 292-490`）；`TerminalOutputPump` 按 2 MiB / 8 KiB / 120 Hz 限速喂给 SwiftTerm（`orbit-app/Orbit/Views/TerminalView.swift:5-156`）；关闭时 `AppState` 顺序执行 `removeSSHHandlers` → `removeTerminalView`（重试 `updateUiClosed()`，`OrbitBridge.swift:402-422`）→ `disconnectSSHAsync`（`orbit-app/Orbit/ViewModels/AppState.swift:1987-1990`）。本地 Shell 使用 `posix_openpt` + `posix_spawn` + `DispatchSourceRead`（`orbit-app/Orbit/Models/LocalShell.swift:20-213`）。
- **Windows**：前端 `term.write` 回调调用 `invoke('acknowledge', { token, bytes })`（`orbit-windows/src/main.tsx:195-202`），后端 `Flow` 在 ≥ 256 KiB 时用 `Condvar` 背压，退出或关闭时 `Flow::stop()` 唤醒阻塞线程（`orbit-windows/src-tauri/src/main.rs:22-48, 263-274`）。本地终端基于 `portable-pty`（`orbit-windows/src-tauri/src/local_terminal.rs:13-59`）。

### 3.3 SSH 连接、跳板机、主机指纹与连接池
- `transport::create_session`（`orbit-rs/src/transport.rs:92-100`）支持直连、SOCKS5 / HTTP CONNECT 代理（`transport.rs:356-517`）与跳板机（`channel_direct_tcpip` + `127.0.0.1:0` 本地代理线程 + `ProxyGuard::drop`，`transport.rs:574-893`）。
- `HostKeyVerifier::verify` 在 `direct` / `jump` / `target` 握手后、认证前强制 fail-closed 校验（`transport.rs:685, 726, 791`；`orbit-rs/src/host_key.rs:55-177`），持久化到 `ssh_known_hosts` 并用事务 CAS 防过期确认覆盖。
- 双连接池：`SshManager.idle_pool`（终端，TTL 300s / 每服 2 条 / 总上限 16，`ssh.rs:139-141, 574-591`）与 `transport::SessionPool`（非终端 SFTP/exec/monitor/DB/插件，TTL 300s / 空闲上限 16，`transport.rs:895-1037`）。

### 3.4 凭据存储、同步加密与输出脱敏
- **主密钥**：默认存储于数据库同级 `orbit.key`（`orbit-rs/src/crypto.rs:107-118`，`orbit-rs/src/credential_file.rs:18-98`）。Unix 用 `O_NOFOLLOW` + `uid == geteuid()` + `0o600` + `hard_link`；Windows 用受保护 DACL `D:P(A;;FA;;;OW)(A;;FA;;;SY)`。仅缺钥且存在密文时从旧 macOS Keychain（`com.orbit.terminal.credentials.v2`/`master-key`）或 Windows CredMan（`com.orbit.terminal.credentials.v2/master-key`）单向迁移。
- **静态加密**：`ORB2:<base64(12B-nonce || AES-256-GCM)>`，`CredentialCipher::drop` 用 `write_volatile` 清零密钥（`crypto.rs:10-35`）；启动时单事务迁移明文/`ORB1` 并校验 `credential_vault` 金丝雀（`orbit-rs/src/db.rs:137-155, 285-314`）。
- **加密同步/备份**：`ORBSYNC1` 采用 PBKDF2-HMAC-SHA256（600,000 次）+ AES-256-GCM（带 AAD）（`orbit-rs/src/sync/envelope.rs:10-176`）。
- **脱敏**：`orbit-rs/src/redact.rs:51-72`（全量与流式 `StreamingRedactor`）覆盖 PEM、URL 凭据、Bearer/Basic、常见 API Token 与敏感 KV。

### 3.5 插件生命周期与四层 AI 策略
- 清单解析支持 `orbit.plugin/v1`（oneshot）与 `v1.1`（daemon + `webview`），校验 ID、`runtime.args` 与 `webview` `entry` 路径穿越（`orbit-rs/src/plugins/manifest.rs:315-386`）。**平台实现现状**：macOS（`WKWebView` + `OrbitPluginSchemeHandler`）与 Windows（Tauri `orbit-plugin:` 协议 + `Plugins.tsx`）均已支持 `webview` 面板，`openPath`/`open_local_path` 均在后端收口到插件 `.data` 目录。
- 运行时采用 stdio JSON-RPC 2.0（`orbit-rs/src/plugins/rpc.rs:119-481`），双向回调按 `manifest.permissions` 鉴权（`rpc.rs:645-885`），`panel.action` `openPath` 经 `canonicalize` 限制在 `data_dir` 内（`orbit-rs/src/plugins/mod.rs:514-534`），`host.sftp.download` 限制在 `data_dir/localSubdir`（`rpc.rs:776-826`）。
- 四层插件 AI 边界在 `orbit-rs/src/plugins/policy.rs:15-29, 490-600, 800-1035` 强制执行：目标 opt-in、Namespace 白/黑名单与防集群级越权、`read_only`/`write_with_approval`（会话写 + 高危单次 SHA-256 指纹）、资源黑名单与多文档 YAML/JSON 清单校验 + 256 KiB 截断脱敏。
- 插件市场安装见 `orbit-rs/src/plugins/registry.rs:106, 288-293, 334-439, 593-615`（`curl` 下载 + 可选 SHA-256 + `tar -tf` 路径校验 + `tar -xf` + 递归拒绝符号链接）。

### 3.6 MCP / CLI 工具暴露与双端安全差异
- **macOS**：内嵌 `orbit-mcp`（`orbit-app/OrbitMCP/main.swift:1-57`）与 `orbit-cli`（`orbit-app/OrbitCLI/main.swift:1-44`），经 Unix Socket `~/Library/Application Support/Hostwren/agent/agent.sock`（`0o700`/`0o600`，`AgentSocketServer.swift:41-72`, `AgentPaths.swift:19-28`）连入 `AgentGateway.swift`。服务器暴露为 **opt-out 黑名单**（`AgentExposureStore.swift:26-28`），数据库为 **opt-in**（`AgentExposureStore.swift:13-15`）；命令分类为黑名单+子命令解析（`AgentCommandGuard.swift:9-192`）；暴露 12 个内建工具（含 `orbit_db_list/schema/query`，受 `orbit-rs/src/database/sql.rs:46-52` 与 200 行上限约束）+ 动态插件工具；CLI 会话存 `cli-sessions/*.json`（`0o600`，`AgentSessionFiles.swift:40-107`）。
- **Windows**：内嵌单一 `orbit-cli.exe`（含 `orbit-cli mcp`，`orbit-windows/src-tauri/src/bin/orbit-cli.rs:116-170`），经命名管道 `\\.\pipe\HostwrenAgent-<USER>`（受保护 DACL + `reject_remote_clients(true)`，`agent_transport.rs:2-21`）连入 `gateway.rs`。服务器暴露为 **opt-in 白名单**（`gateway.rs:30-67`）；命令分类为严格 16 命令白名单 + 禁 shell 元字符（`gateway.rs:43-47`）；暴露 9 个内建工具（**不含** `orbit_db_*`）+ 动态插件工具；CLI 凭据存 Windows CredMan（`bin/orbit-cli.rs:31-51`）。

### 3.7 打包、签名、自动更新与已知双端差异
- **macOS**：`Hostwren.app` / `com.orbit.terminal`；ad-hoc 签名（`CODE_SIGN_IDENTITY: "-"`，`project.yml:136`）、未公证（`release.yml:223-267` 注释）、`app-sandbox = false`（`Orbit.entitlements:5`）；Sparkle 2.9.3（`Info.plist:34-45`，Ed25519 验签 `docs/appcast.xml` 与 DMG）；支持 `WKWebView` 插件工作台（`PluginWorkspaceTabView.swift:5-351`）。
- **Windows**：`Hostwren` / `com.orbit.terminal.windows`；NSIS 打包 + Tauri Updater 2.14.1（minisign 验签 `docs/windows-update.json` + `.sig`，`requireSignedVersion: true`，`tauri.conf.json:38-47`）；`Plugins.tsx` 同时支持声明式抽屉（`right_dock`）与经 Tauri `orbit-plugin:` 协议加载的 `webview` 工作台面板，后端 `open_local_path` 经 `canonicalize` 限制在 `plugins/.data` 内（并在启动 `explorer` 前剥离 Windows `\\?\` 前缀）。
- **发布命名**：`scripts/release_preflight.py:157-160` 与 `release.yml:471` 仍生成 `Orbit-vX.Y.Z-AppleSilicon.dmg` 与 `Orbit-vX.Y.Z-Windows-x64-setup.exe`；`Makefile:1-2` 本地默认 `Hostwren-local-AppleSilicon.dmg`。

### 3.8 发布流程（Tag 规则、Appcast 通道与预览版验收）

- **Tag 规则**：稳定 tag 使用 `vX.Y.Z`；预览 tag 使用带后缀的版本，例如 `v0.0.12-pre.1`、`v0.0.12-rc1`。
- **版本同步与工程生成**：
  1. 更新 `orbit-app/project.yml`：`MARKETING_VERSION` 必须等于 tag 的基础版本（不含 `v` 和后缀）；每次发布（含预览版）的 `CURRENT_PROJECT_VERSION` 必须严格大于上一个 tag 的 build。
  2. 同步 Windows 三处版本：`orbit-windows/src-tauri/tauri.conf.json`、`orbit-windows/package.json`、`orbit-windows/src-tauri/Cargo.toml`。
  3. 运行 `cd orbit-app && xcodegen generate && cd ..` 重新生成 Xcode 工程。
- **本地验证与发布步骤**：
  1. 运行本地验证：`make build-app`、相关单元测试、`python3 -m unittest discover -s scripts/tests -v` 与 `scripts/release_preflight.py` 校验。
  2. 提交到 `develop` 并推送分支，发版时合入受保护的 `main`。
  3. 创建并推送 release tag。
  4. 创建 GitHub Release 并标记为 Latest（不要勾选 prerelease，以便仓库首页展示），填写 release notes；稳定版正文必须非空。
  5. 由 `Release` GitHub Action（`.github/workflows/release.yml`）统一执行前置校验，然后并行构建、验证并上传 Apple Silicon DMG 和 Windows NSIS 安装包。稳定版必须配置 `SPARKLE_PRIVATE_KEY` 与 `WINDOWS_UPDATER_PRIVATE_KEY`，工作流会把 Release 正文以 Markdown 嵌入 appcast 并签名。
- **Appcast 通道规则**：只有稳定 tag 会更新默认的 `docs/appcast.xml`；预览 tag 不进入默认稳定通道，而是更新独立的 `docs/appcast-preview.xml`。GitHub Release 的 Latest / Pre-release 标记不影响 Sparkle，通道只由 appcast 文件决定。严禁手工编辑 `docs/appcast.xml`、`docs/appcast-preview.xml` 与 `docs/windows-update.json`。
- **本机验收预览版（临时覆盖 `SUFeedURL`，仅影响本机）**：
  ```bash
  defaults write com.orbit.terminal SUFeedURL "https://raw.githubusercontent.com/ibreez3/orbit/develop/docs/appcast-preview.xml"
  defaults delete com.orbit.terminal SULastCheckTime
  # 重启 Hostwren 后自动检查会收到预览版
  defaults delete com.orbit.terminal SUFeedURL   # 恢复稳定通道
  ```
- **升级与产物约束**：预览版用户需要等下一个 build 更高的稳定版才能自动升级；旧版本（≤ v0.0.8）因公钥轮换仍需一次手动安装，稳定版 release notes 应保留此说明。禁止把本地构建的 DMG 上传到 GitHub Releases（本地 DMG 仅用于冒烟验证）。
