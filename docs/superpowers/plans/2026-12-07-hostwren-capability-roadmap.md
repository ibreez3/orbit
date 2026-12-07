# Hostwren 核心能力演进分阶段实施计划（v0.1.7 – v0.2.0）

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan phase-by-phase and task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** 在保持 Hostwren 轻量原生定位的前提下，分五个阶段落地「AI/Agent 敏感信息自动脱敏」「`~/.ssh/config` 主机与跳板机一键导入」「终端 OSC 7 目录联动与原生 SFTP 安全编辑器」「SOCKS5 / 远程端口转发与会话级隧道工作台」以及「加密备份包与 WebDAV/S3 跨设备资产同步」，核心逻辑统一下沉至 `orbit-rs` 并覆盖 macOS 与 Windows 双端。

**Architecture:** 所有跨端协议、解析器、密码学信封与状态机均在 `orbit-rs` 实现，向上同时通过 `ffi.rs`（C ABI JSON/指针桥接 → `OrbitBridge.swift`）和 `desktop.rs`（`DesktopCore` → Windows Tauri `commands.rs`）暴露。macOS UI 层遵循 `ObservableObject` 状态拆分；Windows UI 层基于 React 19 + xterm.js 对称接入。

**Tech Stack:** Rust 2021 (`ssh2`, `rusqlite`, `aes-gcm`, `sha2`, `base64`, `serde_json`, `openssl-sys`), `cbindgen`; Swift 5.9, SwiftUI, AppKit, SwiftTerm 1.99.3, XCTest, XcodeGen; TypeScript 5.7, React 19, Tauri v2, Playwright.

**Spec:** `docs/superpowers/specs/2026-12-07-hostwren-capability-roadmap-design.md`

---

## Global Constraints & Verification Commands

- **Spec 对齐**：严格按上述设计规范实现，不引入 VNC/RDP、串口等不在范围内的协议，不新增非必要第三方依赖。
- **工程红线**：
  - macOS 部署目标 `13.0`，Swift `5.9`，统一使用 `ObservableObject`（禁用 `@Observable`）。
  - 严禁手动编辑 `orbit-app/Orbit.xcodeproj/project.pbxproj`；任何源文件增删必须同步 `orbit-app/project.yml` 并执行 `cd orbit-app && xcodegen generate && cd ..`。
  - 修改 `orbit-rs` 后必须执行 `./scripts/build-rust.sh` 重新生成 `orbit-rs/include/orbit.h` 与 Apple Silicon 静态库（`arm64`）。
  - 严禁提交 `.a`、`.dylib`、`DerivedData`、`.idea/` 或临时草稿产物。
- **标准验证命令**：
  - **Rust 单元测试**：`cargo test --manifest-path orbit-rs/Cargo.toml --target aarch64-apple-darwin`
  - **macOS 静态库与工程重生成**：`./scripts/build-rust.sh && (cd orbit-app && xcodegen generate)`
  - **macOS 单元测试**：`xcodebuild test -project orbit-app/Orbit.xcodeproj -scheme Orbit -destination 'platform=macOS' -derivedDataPath /tmp/orbit-dd`
  - **Windows 前端与桌面检查**：`(cd orbit-windows && npm run build && npm test)` 與 `cargo check --manifest-path orbit-windows/src-tauri/Cargo.toml`

---

## Phase 0：当前工作区基线收敛（前置准备）

**目标**：在启动新特性开发前，先清理并验证当前 `agent/database-agent-v016` 分支的未提交改动（数据库只读 Agent 网关与 Hostwren 品牌更新），确保测试全绿、工作区干净，再切出独立功能分支。

- [ ] **Task 0.1：审计与清理未跟踪临时文件**
  - 检查 `.idea/`、`deploy.sh`、`k8s/`、`docs/database-*.png|html`、`orbit-rs/examples/` 等未跟踪项，将不应入库的本地配置加入 `.gitignore` 或移出仓库。
- [ ] **Task 0.2：全量验证 `v0.1.6` 数据库 Agent 改动**
  - 运行 `cargo test --manifest-path orbit-rs/Cargo.toml --target aarch64-apple-darwin` 验证 `database::sql` / `mysql` / `postgres` / `sqlite_remote` 新增测试。
  - 运行 `./scripts/build-rust.sh` 与 `xcodebuild test` 验证 `AgentCLITests`、`AgentMCPTests`、`AgentGatewayTests` 全部通过。
- [ ] **Task 0.3：提交并合入基线，切出阶段分支**
  - 按功能提交 `v0.1.6` 变更，后续阶段分别使用独立分支（如 `feat/ai-secret-redaction`、`feat/ssh-config-import` 等）。

---

## Phase 1：AI / Agent 敏感信息自动脱敏层（目标 `v0.1.7`）

### 涉及文件清单

- **Rust 核心**：
  - 新建：`orbit-rs/src/redact.rs` — 确定性敏感文本扫描器、规则状态机与流式行缓冲脱敏器 `StreamingRedactor`。
  - 修改：`orbit-rs/src/lib.rs` — 导出 `pub mod redact;`。
  - 修改：`orbit-rs/src/agent/mod.rs` — 在 `exec_agent_command` 与 `AgentJob` 输出缓冲中集成脱敏开关与 `redaction_count` 统计。
  - 修改：`orbit-rs/src/database/mod.rs` — 在 Agent 数据库只读查询返回的字符串单元格上按开关执行脱敏并汇总计数。
  - 修改：`orbit-rs/src/ffi.rs` — 新增 `orbit_redact_text` C ABI 导出，并在 `orbit_agent_exec` / `orbit_database_agent_query` 参数或配置中传入 `redact_secrets: bool`。
  - 修改：`orbit-rs/src/desktop.rs` — 暴露 `redact.text` 与 Agent/AI 脱敏配置给 Windows 端。
- **macOS 客户端 & AgentKit**：
  - 修改：`orbit-app/Orbit/OrbitBridge.swift` — 封装 `redactText(_:)` 与 Agent 执行脱敏参数。
  - 修改：`orbit-app/Orbit/Models/OrbitConfig.swift` — 新增 `agentRedactSecrets: Bool = true` 与 `aiChatRedactSecrets: Bool = true`。
  - 修改：`orbit-app/AgentKit/AgentModels.swift` — 在 `AgentExecResult`、`AgentShellExecResult`、`AgentDatabaseQueryResult` 及 `AgentAuditEvent` 中新增可选 `redactionCount: Int?`。
  - 修改：`orbit-app/Orbit/Agent/AgentShellManager.swift` — 在持久 Shell 命令完成提取输出后调用脱敏器。
  - 修改：`orbit-app/Orbit/Models/OpenAIService.swift` / `orbit-app/Orbit/Views/AIChatView.swift` — 发送终端输出或报错上下文至外部模型前按 `aiChatRedactSecrets` 执行脱敏。
  - 修改：`orbit-app/Orbit/Views/SettingsView.swift` & `orbit-app/Orbit/Agent/AgentActivityView.swift` — 增加脱敏开关（关闭时弹风险确认）与审计条目「已脱敏 N 处」徽标。
- **Windows 客户端**：
  - 修改：`orbit-windows/src-tauri/src/ai.rs`、`gateway.rs`、`agent_shell.rs` & `orbit-windows/src/Settings.tsx`、`Agent.tsx` — 对称接入 `orbit_core::redact::redact_text` 与开关展示。
- **测试文件**：
  - 新建/内联：`orbit-rs/src/redact.rs` (`#[cfg(test)]`)
  - 新建：`orbit-app/OrbitTests/AgentRedactionTests.swift`

### 关键接口契约

```rust
// orbit-rs/src/redact.rs
pub fn redact_text(input: &str) -> RedactOutput;

pub struct StreamingRedactor { /* 维护跨 chunk 行尾与 PEM 块状态 */ }
impl StreamingRedactor {
    pub fn new() -> Self;
    pub fn push(&mut self, chunk: &str) -> (String, RedactSummary);
    pub fn finish(&mut self) -> (String, RedactSummary);
}
```

### 执行任务

- [ ] **Task 1.1：实现 `orbit-rs/src/redact.rs` 与单元测试**
  - 按优先级实现 `PemPrivateKey`、`UrlCredentials`、`BearerAuth`、`KnownApiToken`、`SensitiveKv` 五类扫描逻辑（零回溯正则或手写扫描器）。
  - 实现 `StreamingRedactor` 处理跨 chunk 边界的 PEM 块与长行。
  - 编写 >=15 组单测：覆盖多行 RSA/Ed25519 私钥、带密码 PostgreSQL/MySQL/Redis URL、`sk-`/`ghp_`/`AKIA` Token、`.env` 引号/注释/占位符边界，以及普通 `ls -la`/`docker ps`/JSON 日志零误伤测试。
- [ ] **Task 1.2：打通 Rust Agent 执行、异步 Job 与 DB Agent 查询脱敏**
  - 在 `agent/mod.rs` 和 `database/mod.rs` 接入脱敏控制参数，确保 `AgentExecOutput` 与 `AgentJob` 轮询结果包含 `redaction_count`。
  - 导出 `orbit_redact_text` FFI 并运行 `./scripts/build-rust.sh`。
- [ ] **Task 1.3：接入 macOS `AgentGateway`、持久 Shell 与内置 AI 面板**
  - 更新 `OrbitConfig`、`OrbitBridge`、`AgentShellManager`、`OpenAIService`；在 `AgentAuditStore` 记录 `redactionCount` 并在 `AgentActivityView` 渲染提示。
  - 编写 `AgentRedactionTests.swift` 验证启用/禁用开关时的端到端脱敏行为。
- [ ] **Task 1.4：对齐 Windows Tauri AI 与 Agent 网关脱敏**
  - 在 `orbit-windows/src-tauri` 接入 `orbit_core::redact`，补充前端设置开关与回归验证。

---

## Phase 2：`~/.ssh/config` 主机与跳板机一键导入（目标 `v0.1.7`）

### 涉及文件清单

- **Rust 核心**：
  - 新建：`orbit-rs/src/ssh_import.rs` — OpenSSH config 词法/语法解析、`Include` 安全展开、通配符继承求值、`ProxyJump` 拓扑排序与两步式导入事务。
  - 修改：`orbit-rs/src/lib.rs`、`orbit-rs/src/ffi.rs`、`orbit-rs/src/desktop.rs` — 暴露 `preview_ssh_config` 与 `apply_ssh_import`。
- **macOS 客户端**：
  - 新建：`orbit-app/Orbit/Views/SshConfigImportSheet.swift` — 导入预览弹窗（展示新增/冲突/不支持条目、跳板链路标签、冲突处理策略选择、目标文件夹选择）。
  - 修改：`orbit-app/Orbit/Models/Models.swift`、`orbit-app/Orbit/OrbitBridge.swift`、`orbit-app/Orbit/ViewModels/AppState.swift` — 增加导入预览与应用方法。
  - 修改：`orbit-app/Orbit/Views/HomeView.swift`、`AssetTreeView.swift`、`SettingsView.swift`、`SpotlightView.swift` — 提供「从 SSH Config 导入…」入口。
  - 修改：`orbit-app/project.yml` — 确保新视图纳入构建并重生成工程。
- **Windows 客户端**：
  - 修改：`orbit-windows/src-tauri/src/commands.rs`、`orbit-windows/src/Inventory.tsx`、`Settings.tsx` — 增加 SSH Config 预览与导入对话框。
- **测试文件**：
  - 新建：`orbit-rs/tests/ssh_import_tests.rs`
  - 新建：`orbit-app/OrbitTests/SshConfigImportTests.swift`

### 关键接口契约

```rust
// orbit-rs/src/ssh_import.rs
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SshImportCandidate {
    pub candidate_key: String,
    pub alias: String,
    pub host: String,
    pub port: u16,
    pub username: String,
    pub auth_type: String,           // "key" | "password"
    pub key_file_path: Option<String>,
    pub proxy_jump_key: Option<String>, // 指向另一 candidate_key 或 existing server_id
    pub status: SshCandidateStatus,  // New | ConflictExisting | Unsupported
    pub warnings: Vec<String>,
}

pub fn preview_ssh_config(db: &Database, config_path: Option<&Path>) -> Result<SshImportPreview>;
pub fn apply_ssh_import(db: &Database, req: &SshImportApplyRequest) -> Result<SshImportApplyResult>;
```

### 执行任务

- [ ] **Task 2.1：实现 OpenSSH Config 解析器与 `Include` / 通配规则求值**
  - 实现 First-Match-Wins 属性求值，支持 `Host`（多别名、`*`/`?` 通配、`!pattern` 排除）、`HostName`（含 `%h`）、`User`、`Port`、`IdentityFile`（含 `~/` 展开与存在性探测）、`ProxyJump`（单跳、多跳链、`user@host:port` 内联简写）。
  - 安全处理 `Include`（最大深度 4、防符号链接环路），对 `Match` 与 `ProxyCommand` 生成明确 `warnings`。
- [ ] **Task 2.2：实现数据库冲突检测与拓扑事务写入**
  - 实现 `preview_ssh_config` 对照现有 `servers` 表识别重复主机；实现 `apply_ssh_import` 先按 DAG 拓扑顺序写入跳板机、拒绝环路，再回填 `jump_server_id` 并可选归入指定文件夹。
  - 在 `orbit-rs/tests/ssh_import_tests.rs` 编写完整 fixture 测试（含三跳 `ProxyJump`、冲突保留原加密密码不丢失测试）。
- [ ] **Task 2.3：实现 macOS `SshConfigImportSheet` 与命令面板入口**
  - 支持默认读取 `~/.ssh/config` 或通过 `NSOpenPanel` 选择自定义文件；列表支持全选/反选、查看警告原因、选择目标目录并一键导入刷新侧栏。
- [ ] **Task 2.4：对齐 Windows 端导入预览对话框**
  - 在 `Inventory.tsx` / `Settings.tsx` 接入 `ssh_config.preview` 与 `ssh_config.apply`，补充 Playwright 用例。

---

## Phase 3：终端 OSC 7 目录联动 + 远程文本编辑器升级（目标 `v0.1.8`）

### 涉及文件清单

- **Rust 核心**：
  - 修改：`orbit-rs/src/sftp.rs` — 新增原生 SFTP `read_text_document`（校验大小与非二进制 UTF-8、计算 SHA-256、读取权限与 mtime）与 `save_text_document`（校验 `expected_sha256`、写入同目录 `.hostwren-tmp-<uuid>`、对齐原权限、原子重命名覆盖）；保留或重定向旧接口兼容。
  - 修改：`orbit-rs/src/ffi.rs`、`orbit-rs/src/desktop.rs` — 导出 `orbit_sftp_read_document` 与 `orbit_sftp_save_document`。
- **macOS 客户端**：
  - 新建：`orbit-app/Orbit/Models/Osc7DirectoryParser.swift` — 解析与校验 `file://` URI 为远端绝对路径。
  - 修改：`orbit-app/Orbit/Views/TerminalView.swift` — 实现 `hostCurrentDirectoryUpdate(source:directory:)`（第 801 行），仅在 SSH 会话且当前 pane 拥有焦点时通知 `AppState` / `SftpDrawerState`。
  - 修改：`orbit-app/Orbit/ViewModels/SftpDrawerState.swift` & `orbit-app/Orbit/Views/SftpDrawerView.swift` — 新增 `followTerminalDirectory` 开关、`250ms` 防抖跳转与顶栏联动指示按钮。
  - 修改：`orbit-app/Orbit/Views/TextEditorView.swift` — 重构 `TextEditorWindowController` 为按 `(serverId, filePath)` 索引的多窗口字典；移除保存后自动关窗；支持未保存关闭拦截、远端哈希冲突三选一弹窗、`⌘S` 保存、`⌘F` 搜索与 `⌘L` 跳转行、状态栏显示文件权限与行列号。
- **Windows 客户端**：
  - 修改：`orbit-windows/src/main.tsx` / `Tools.tsx` — 注册 `xterm.parser.registerOscHandler(7, ...)` 联动 SFTP 面板，并接入带冲突检测的远程文本编辑接口。
- **测试文件**：
  - 新建：`orbit-app/OrbitTests/Osc7DirectoryParserTests.swift`
  - 新建：`orbit-app/OrbitTests/TextEditorConflictTests.swift`
  - 修改：`orbit-rs/src/sftp.rs` 测试模块（含回环 SFTP 冲突与权限保持集成测试）

### 执行任务

- [ ] **Task 3.1：在 `orbit-rs/src/sftp.rs` 实现原生 SFTP 文档快照读写与冲突检测**
  - 彻底摆脱文本编辑路径上的 `printf` / `head` shell 命令拼接；实现 SHA-256 校验、二进制 NUL 字节拦截、临时文件写入、POSIX 权限继承与原子替换，补充单测与回环集成测试。
- [ ] **Task 3.2：实现 OSC 7 解析与 SFTP 抽屉防抖目录跟随**
  - 实现 `Osc7DirectoryParser`（处理中文/空格百分号解码、拒绝相对路径与控制字符、隔离本地终端与非焦点分屏），打通 `TerminalView` → `SftpDrawerState`。
- [ ] **Task 3.3：升级 macOS 多窗口远程编辑器与冲突交互**
  - 重构 `TextEditorWindowController` 支持多文件并排编辑，实现 `NSWindowDelegate.windowShouldClose` 未保存提醒、远端冲突处理弹窗、行号显示与页内查找/跳行。
- [ ] **Task 3.4：对齐 Windows 端 `xterm.js` OSC 7 监听与编辑器冲突保护**
  - 接入新 `sftp.read_document` / `sftp.save_document` IPC 与前端冲突提示。

---

## Phase 4：SOCKS5 动态代理 / 远程转发与会话级隧道面板（目标 `v0.1.9`）

### 涉及文件清单

- **Rust 核心**：
  - 新建：`orbit-rs/src/tunnel.rs` — 隧道规则 CRUD、RFC 1928 SOCKS5 握手状态机（IPv4 / Domain / IPv6 `CONNECT`）、远程转发 `-R`（`channel_forward_listen`）、本地转发 `-L`、`TunnelRegistry` 运行态统计（活跃连接数、上下行字节、最近错误）与会话级自动回收。
  - 修改：`orbit-rs/src/db.rs` — 新增 `tunnel_rules` 表与幂等迁移。
  - 修改：`orbit-rs/src/ssh.rs`、`orbit-rs/src/service.rs`、`orbit-rs/src/ffi.rs`、`orbit-rs/src/desktop.rs` — 将旧 `port_forwards` 统一收敛至 `TunnelRegistry`，在最后一个会话断开时自动停止 `FollowSession` 隧道。
- **macOS 客户端**：
  - 新建：`orbit-app/Orbit/Views/SessionTunnelView.swift` — 会话右侧工具坞中的隧道抽屉（当前服务器规则列表、新建/启停、一键复制 `socks5h://127.0.0.1:<port>`、实时连接数与流量展示）。
  - 修改：`orbit-app/Orbit/ViewModels/ToolState.swift` / `InventoryState.swift` / `AppState.swift` — 首次启动将旧 `OrbitConfig.portForwardings` 迁移入库，对接 Rust 隧道运行态查询。
  - 修改：`orbit-app/Orbit/Views/SessionToolDockView.swift`、`SessionToolOverlayView.swift`、`SettingsView.swift` — 挂载会话级隧道入口与全局隧道管理页。
- **Windows 客户端**：
  - 修改：`orbit-windows/src-tauri/src/commands.rs`、`orbit-windows/src/Tools.tsx`、`Settings.tsx` — 增加会话级隧道卡片与 `-L` / `-R` / `-D` 表单。
- **测试文件**：
  - 新建：`orbit-rs/tests/tunnel_socks5_tests.rs`
  - 新建：`orbit-app/OrbitTests/TunnelMigrationAndStateTests.swift`

### 执行任务

- [ ] **Task 4.1：实现 `tunnel_rules` SQLite 存储与 SOCKS5 / `-R` / `-L` 核心协议栈**
  - 实现纯 Rust 无认证 SOCKS5 服务端握手解析（严格限制默认绑定 `127.0.0.1`、5 秒握手超时、域名直传远端 `channel_direct_tcpip`）。
  - 实现 `-R` 远程监听转发与运行态统计结构，编写本地回环 SOCKS5 协议单元测试（验证 IPv4、域名、IPv6、非法协议版本拒绝、并发连接计数与停止回收）。
- [ ] **Task 4.2：绑定会话生命周期与旧配置无损迁移**
  - 在 `SshManager::disconnect` / Tab 关闭链路触发 `FollowSession` 隧道回收；在 macOS 启动时一次性迁移旧 `OrbitConfig.portForwardings` 至 `tunnel_rules` 表并标记已迁移。
- [ ] **Task 4.3：构建 macOS `SessionTunnelView` 与全局设置页升级**
  - 在会话右侧工具坞新增隧道图标与面板，支持快速创建 `-L` / `-R` / `-D (SOCKS5)`、实时刷新连接与流量状态、一键复制代理环境变量命令（如 `export ALL_PROXY=socks5h://127.0.0.1:1080`）。
- [ ] **Task 4.4：对齐 Windows 会话工具栏隧道面板**
  - 对接 `tunnel.*` IPC，通过前端构建与 Playwright 测试。

---

## Phase 5：加密备份包与 WebDAV / S3 跨设备资产同步（目标 `v0.2.0`）

### 涉及文件清单

- **Rust 核心**：
  - 新建：`orbit-rs/src/sync/mod.rs` — 同步引擎编排、状态摘要与 `SyncTransport` trait。
  - 新建：`orbit-rs/src/sync/envelope.rs` — `ORBSYNC1` 端到端加密容器（`PBKDF2-HMAC-SHA256` 600,000 次派生 + `AES-256-GCM` + AAD 版本绑定）及离线 `.hostwrenbak` 导入导出。
  - 新建：`orbit-rs/src/sync/merge.rs` — 记录级单调时间戳 + `sync_tombstones` 墓碑合并引擎（覆盖 `servers`、`credential_groups`、`server_folders`、`server_tags`、`database_connections`、`tunnel_rules`、`snippets`）及 90 天墓碑清理。
  - 新建：`orbit-rs/src/sync/providers.rs` — WebDAV 请求构造（ETag / `If-Match` 并发保护、HTTPS 默认强制、跨站重定向凭据剥离）与 S3 SigV4 签名构造器。
  - 修改：`orbit-rs/src/db.rs` — 新增 `sync_tombstones` 表，并在资产删除事务中记录墓碑；确保 `snippets` 可持久化纳入同步快照。
  - 修改：`orbit-rs/src/ffi.rs`、`orbit-rs/src/desktop.rs` — 导出加密备份包导入导出与远端同步接口。
- **macOS & Windows 客户端**：
  - 新建：`orbit-app/Orbit/Views/SyncSettingsView.swift` — 同步与加密备份设置页（导出/恢复 `.hostwrenbak`、配置 WebDAV / S3 端点与独立同步口令、手动「立即同步」、上次同步状态与冲突摘要）。
  - 修改：`orbit-app/Orbit/OrbitBridge.swift`（提供基于 `URLSession` 的轻量 HTTP 回调或桥接）与 `orbit-windows/src-tauri/src/commands.rs`（复用已有 `reqwest` 实现 `SyncTransport`）——实现零新 Rust HTTP 重型依赖的双端传输。
- **测试文件**：
  - 新建：`orbit-rs/tests/sync_merge_and_envelope_tests.rs`
  - 新建：`orbit-app/OrbitTests/SyncSettingsTests.swift`

### 执行任务

- [ ] **Task 5.1：实现 `ORBSYNC1` 端到端加密信封与 `.hostwrenbak` 离线加密备份**
  - 实现 `PBKDF2-HMAC-SHA256` + `AES-256-GCM` 封装，编写正确口令解密、错误口令拒绝、密文/AAD 篡改拒绝与跨平台字节一致性单测。
- [ ] **Task 5.2：实现 `sync_tombstones` 墓碑记录与双向增量合并引擎**
  - 在 `db.rs` 各资产删除路径写入墓碑；实现双设备并发新增、字段修改（LWW 单调时钟）、一端删除另一端修改、目录树父子依赖与跳板机引用的无损事务合并，并用内存双库模拟测试验证收敛性。
- [ ] **Task 5.3：实现 WebDAV / S3 SigV4 协议层与 `ETag` 乐观锁重试**
  - 实现 S3 AWS SigV4 纯函数签名与 WebDAV `GET`/`PUT`/`HEAD` + `If-Match` 并发冲突自动重拉合并逻辑；默认拦截非 HTTPS 地址（除非显式开启局域网 HTTP 选项）。
- [ ] **Task 5.4：落地 macOS `SyncSettingsView` 与 Windows 同步设置页**
  - 接入 `.hostwrenbak` 导入导出、WebDAV/S3 连通性测试、手动同步与状态展示，验证本机窗口布局、Agent 会话和远端存储密钥绝不外泄进同步包。
