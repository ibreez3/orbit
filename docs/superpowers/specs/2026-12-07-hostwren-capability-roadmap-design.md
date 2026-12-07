# Hostwren 核心能力演进设计（v0.1.7 – v0.2.0）

## 1. 背景与目标

Hostwren（内部包名与兼容标识保留 `Orbit`）已完成「原生 SSH/SFTP + 资源监控 + 数据库工作区 + AI Agent（MCP/CLI）网关 + macOS/Windows 双端共用 Rust 核心」的骨架建设，当前 `agent/database-agent-v016` 分支正在收敛数据库只读 Agent 网关（`v0.1.6`）。

对照同类现代原生运维工作台（如 Motty）的优秀实践与 Hostwren 自身架构现状，我们在保持产品克制（**不引入 VNC/RDP、串口、ADB 等偏离定位的重型协议**）的前提下，围绕**安全护栏、零门槛迁移、高频日常联动、会话级隧道与多端资产同步**五个维度补齐关键能力，并最大化下沉至 `orbit-rs` 供 macOS（SwiftUI/AppKit）与 Windows（Tauri/React）双端复用。

### 1.1 五大演进模块与推荐里程碑

| 阶段 | 目标版本 | 模块名称 | 核心价值 |
| --- | --- | --- | --- |
| **Phase 1** | `v0.1.7` | **AI / Agent 敏感信息自动脱敏层** | 堵住远端 `.env`、私钥、数据库敏感字段与 Token 经内置 AI 或 MCP/CLI 进入外部大模型上下文的泄露路径 |
| **Phase 2** | `v0.1.7` | **`~/.ssh/config` 主机与跳板机一键导入** | 解决新用户冷启动痛点，支持 `Include`、通配继承、`ProxyJump` 自动拓扑建链与两步式预览导入 |
| **Phase 3** | `v0.1.8` | **终端 OSC 7 目录联动 + 远程编辑器升级** | SFTP 抽屉自动跟随终端工作目录；远程文本读写脱离 shell 拼接，改为原生 SFTP + SHA256 冲突检测 + 保留权限原子写入 + 多窗口编辑 |
| **Phase 4** | `v0.1.9` | **SOCKS5 动态代理 / 远程转发与会话级隧道面板** | 从单一设置页静态 `-L` 升级为支持 `-L` / `-R` / `-D (SOCKS5)`、落库共享且可绑定会话生命周期的隧道工作台 |
| **Phase 5** | `v0.2.0` | **加密备份包与 WebDAV / S3 跨设备资产同步** | 基于独立同步口令（AES-256-GCM）与墓碑合并机制，在 macOS 与 Windows 间安全同步服务器、目录标签、代码片段与数据库连接 |

---

## 2. 全局设计原则与约束

1. **前置基线**：在启动 Phase 1 编码前，先完成当前 `agent/database-agent-v016` 分支的收尾与合入，每个阶段基于最新 `develop` / `main` 拉取独立功能分支开发。
2. **Rust 核心优先（Dual-Platform First）**：解析器、脱敏扫描器、SFTP 原子读写、SOCKS5/远程隧道协议栈、加密同步合并引擎全部在 `orbit-rs` 实现，同时暴露 C ABI（`ffi.rs` → `OrbitBridge.swift`）与 `DesktopCore`（`desktop.rs` → Windows Tauri）。
3. **克制依赖**：遵循仓库规范，优先使用现有依赖（`ssh2`、`rusqlite`、`aes-gcm`、`sha2`、`base64`、`serde_json`、`openssl-sys`），不引入重型第三方运行时或非必要 Swift Package。
4. **工程与兼容性不变量**：
   - macOS 最低部署目标保持 `13.0`，Swift `5.9`，状态管理统一使用 `ObservableObject`（严禁 `@Observable`）。
   - 严禁手动修改 `orbit-app/Orbit.xcodeproj/project.pbxproj`，增删 Swift 文件统一修改 `orbit-app/project.yml` 并执行 `xcodegen generate`。
   - SQLite 新增表与字段均通过 `db.rs` 幂等迁移（`CREATE TABLE IF NOT EXISTS` / `ALTER TABLE ... ADD COLUMN`）完成，旧版 `orbit.db` 无损升级。

---

## 3. 模块一：AI / Agent 敏感信息自动脱敏层（Phase 1）

### 3.1 现状与风险边界

当前 Hostwren 已隔离本身保存的服务器密码与私钥，但当内置 AI 助手发送终端上下文，或外部 Agent 调用 `orbit_exec`、`orbit_job_output`、`orbit_shell_exec`、`orbit_db_query` 读取远端 `.env`、K8s Secret、应用日志或数据库表记录时，远端明文凭据会原样进入大模型上下文与本地审计摘要。

### 3.2 架构与拦截点

在 `orbit-rs/src/redact.rs` 实现确定性、零回溯风险（避免正则 ReDoS）的敏感文本扫描器，并在以下四条出站链路统一挂载：

```
远端 SSH stdout/stderr ──┐
持久 Shell 增量输出 ─────┼──▶ orbit_rs::redact::redact_text() ──▶ MCP / CLI / 内置 AI 上下文
数据库只读查询文本列 ────┤                                     └─▶ 审计记录附加 redactionCount
终端选中文本发往内置 AI ─┘
```

### 3.3 脱敏规则集（内置规则，按优先级顺序扫描）

| 类别标识 (`RedactKind`) | 匹配特征 | 替换占位格式 |
| --- | --- | --- |
| `pem_private_key` | `-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----` 至对应 `-----END ...-----`（含跨行块） | `[REDACTED:PRIVATE_KEY]` |
| `url_credentials` | `(postgres\|postgresql\|mysql\|redis\|mongodb\|amqp\|http\|https)://[^/\s:@]+:([^@\s/]+)@` | 保留协议、用户名与主机，密码段替换为 `[REDACTED:URL_SECRET]` |
| `bearer_auth` | `Authorization:\s*(Bearer\|Basic)\s+[A-Za-z0-9._~+/=-]{12,}`（大小写不敏感） | 保留头前缀，凭据段替换为 `[REDACTED:AUTH_TOKEN]` |
| `known_api_token` | 明确高置信前缀：`sk-[A-Za-z0-9_-]{20,}`、`gh[pousr]_[A-Za-z0-9]{20,}`、`github_pat_[A-Za-z0-9_]{22,}`、`AKIA[0-9A-Z]{16}`、`AIza[0-9A-Za-z_-]{35}`、`xox[baprs]-[0-9A-Za-z-]{16,}` | `[REDACTED:API_TOKEN]` |
| `sensitive_kv` | 环境变量 / 配置行 / CLI 参数中键名匹配 `(PASSWORD\|PASSWD\|SECRET\|API_KEY\|ACCESS_KEY\|PRIVATE_KEY\|AUTH_TOKEN\|CLIENT_SECRET\|DB_PASS)`（支持 `KEY=val`、`KEY: val`、`--password=val`，保留引号结构，排除空值与已有占位符如 `<password>` / `${VAR}` / `***`） | `KEY=[REDACTED:SECRET]` |

### 3.4 流式分块与截断边界处理

- **单次执行与 DB 查询**：在 UTF-8 转换后、结果返回前直接对 `stdout`、`stderr` 及 `DatabaseQueryResult` 中的字符串单元格调用 `redact_text`。
- **Job 增量轮询与持久 Shell**：`AgentJob` 按字节流追加输出；若在 `job_output(cursor)` 读取切片时直接脱敏，跨 chunk 边界的 PEM 私钥或长 Token 可能被截断漏检。因此：
  - **持久 Shell（`orbit_shell_exec`）**：在命令结束 sentinel 截断后对本轮完整输出一次性执行脱敏。
  - **异步 Job（`orbit_job_output`）**：在 `AgentJob` 内部维护「已脱敏缓冲文本」，写入时保留尾部最多 `256` 字节行缓冲（直到遇到换行符 `\n` 或命令 EOF 再刷入可读区；PEM `-----BEGIN ... PRIVATE KEY-----` 块一旦打开，直至匹配 `-----END` 或超过 `16 KiB` 上限才刷入并整体替换为 `[REDACTED:PRIVATE_KEY]`），确保按 `cursor` 增量拉取时绝不半截泄露私钥。

### 3.5 核心数据结构与接口

```rust
// orbit-rs/src/redact.rs
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RedactKind {
    PemPrivateKey,
    UrlCredentials,
    BearerAuth,
    KnownApiToken,
    SensitiveKv,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct RedactSummary {
    pub redacted: bool,
    pub count: usize,
    pub kinds: Vec<RedactKind>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RedactOutput {
    pub text: String,
    pub summary: RedactSummary,
}

pub fn redact_text(input: &str) -> RedactOutput;
```

- **配置开关**：`OrbitConfig.agentRedactSecrets: Bool`（默认 `true`）与 `OrbitConfig.aiChatRedactSecrets: Bool`（默认 `true`），在「设置 → AI Agent」与「设置 → AI 助手」展示。关闭开关需二次确认风险提示。
- **可观测性**：`AgentExecResult`、`AgentShellExecResult`、`DatabaseAgentQueryResult` 与审计日志条目新增可选字段 `redactionCount: Int`，在「AI 活动」面板标记「已自动脱敏 N 处敏感凭据」。

---

## 4. 模块二：`~/.ssh/config` 主机与跳板机一键导入（Phase 2）

### 4.1 目标与范围

一期聚焦开发者覆盖率最高、格式标准化的 **OpenSSH 客户端配置（`~/.ssh/config` 或用户自选 `.ssh/config` 文件）**，并在解析层预留统一的 `ImportedHostCandidate` 中间结构，便于后续无感扩展 FinalShell / Xshell / WindTerm 导入器。

### 4.2 OpenSSH Config 解析语义

在 `orbit-rs/src/ssh_import.rs` 实现符合 OpenSSH 匹配优先级的解析器（**First-Match Wins**：同一配置项首次出现的值生效，靠后的 `Host *` 块补充未显式指定的默认值）：

1. **支持的指令**：
   - `Host`：支持单行多模式（如 `Host web-1 web-2`）与否定模式（`!bastion`）。含 `*` 或 `?` 的模式仅作为规则模板参与属性继承，不生成独立服务器条目；纯具体别名生成候选服务器。
   - `Match`：不支持动态运行态条件（如 `Match exec`），遇到 `Match` 块时跳过该块并在导入报告中产生一条可读 `warning`（不中断整体导入）。
   - `Include`：支持相对路径（相对于 `~/.ssh/`）与 `~/` 展开及单层 `*` 通配，限制最大递归深度 `4` 且跟踪规范化路径（`canonicalize`）防止循环引用与目录越界。
   - `HostName`：支持 `%h` 替换为当前 `Host` 别名；未指定时默认取 `Host` 别名。
   - `User`：未指定时回退至本机当前用户名（`whoami` / `USER` 环境变量）。
   - `Port`：默认 `22`。
   - `IdentityFile`：展开 `~/` 与 `%d`；若同一主机存在多个 `IdentityFile`，优先选取首个本机实际存在且非 `.pub` 的私钥路径，映射为 `auth_type = "key"`、`key_source = "file"`、`key_file_path = <path>`；若未配置或文件不存在，默认设为 `auth_type = "password"`（密码留空待用户首次连接或编辑补全）并在报告提示。
   - `ProxyJump`：支持单跳（`ProxyJump bastion` 或 `user@10.0.0.1:2222`）及多跳逗号链（`ProxyJump hop1,hop2`）。解析器自动在候选集或已保存服务器中查找匹配项；若引用了 `user@host:port` 内联跳板且不存在对应主机，自动生成跳板服务器候选并按拓扑顺序建立 `jump_server_id` 关联。
   - `ProxyCommand`：Hostwren 当前不支持任意本地命令传输，若主机配置了 `ProxyCommand`（且无 `ProxyJump`），标记为 `unsupported_proxy_command` 警告并在预览中默认取消勾选。

### 4.3 两步式「预览 → 导入」工作流与去重策略

为防止误导入数百条废弃条目或破坏已有配置，严禁一键盲写数据库：

1. **`preview_ssh_config(path: Option<&str>) -> SshImportPreview`**：
   - 只读解析，对照当前 `db.list_servers()` 计算每条候选状态：
     - `New`：`(host, port, username)` 与别名均未命中现有服务器，默认勾选导入。
     - `ConflictExisting { existing_id, existing_name }`：`(host, port, username)` 已存在，默认动作为 `Skip`（用户在预览界面可单选切换为 `ImportAsCopy` 或 `UpdateNonSecretFields`；即使选更新，也绝不清空已保存的密码/私钥密文）。
     - `SkippedUnsupported { reason }`：如含 `ProxyCommand` 或缺少有效主机名。
2. **`apply_ssh_import(selection: SshImportApplyRequest) -> SshImportResult`**：
   - 在单个 SQLite 事务中先创建跳板机节点（拓扑排序，拒绝环路），再创建目标服务器并回填 `jump_server_id`，可选统一归入新建或指定的文件夹（如 `SSH Config 导入`）或打上 `ssh-config` 标签。

---

## 5. 模块三：终端 OSC 7 目录联动 + 远程文本编辑器升级（Phase 3）

### 5.1 终端 ↔ SFTP 目录联动（OSC 7）

#### 5.1.1 协议与安全边界
现代 Bash / Zsh / Fish 在提示符刷新时通过 `OSC 7`（`\x1b]7;file://<hostname>/<percent-encoded-path>\x07`）上报当前工作目录。SwiftTerm `1.99.3` 已内置解析并在 `TerminalViewDelegate` 触发 `hostCurrentDirectoryUpdate(source:directory:)`（位于 `orbit-app/Orbit/Views/TerminalView.swift:801`，当前为空实现）；Windows 端 `xterm.js` 可通过 `term.parser.registerOscHandler(7, ...)` 对称接入。

安全与体验规则：
1. **URI 规范化解析**：提取 `file://` URI 的 path 部分并执行百分号解码；仅接受以 `/` 开头的规范绝对路径，丢弃含 `\0` 或控制字符的异常序列（忽略其中的 `<hostname>` 比对，因为远端机器内网 hostname 往往与连接 IP/别名不同）。
2. **仅 SSH 会话联动远程 SFTP**：本地 Shell 的 OSC 7 不触发远程 SFTP 抽屉跳转；分屏模式下仅当触发 OSC 7 的 pane 为当前 Tab 的焦点 pane（`focusedChannelId`）时才更新该 Tab 绑定的联动目录。
3. **防抖与用户主导权**：
   - `SftpDrawerState` 新增持久化偏好 `followTerminalDirectory: Bool`（默认 `true`，在 SFTP 抽屉顶栏提供联动图标按钮）。
   - 对连续高频目录变更施加 `250ms` 防抖，且路径与当前 SFTP `currentPath` 相同时不重复请求。
   - 当 SFTP 正在执行目录加载或用户在路径输入框编辑时不打断；用户手动点击目录跳转不影响后续终端执行新的 `cd` 时继续跟随（除非用户点击顶栏图标关闭跟随）。

### 5.2 远程文本编辑器安全与体验升级

#### 5.2.1 现有实现缺陷
`orbit-rs/src/sftp.rs` 当前的 `read_text_file` 与 `write_text_file` 使用 `stat` + `head` 和 `printf '%s' '...' > '...'` 经 shell 执行：
- 目标机器登录 shell 为受限 shell、`nologin` 或含特殊环境变量时会失败或污染输出；
- 直接 `>` 重定向会截断原文件（写入中断会导致远端文件清空损坏），且无法校验保存前远端文件是否已被其他进程修改；
- `TextEditorWindowController` 为单窗口单例，无法同时对比编辑两个配置文件，且保存成功后 `0.5s` 强制自动关闭窗口。

#### 5.2.2 原生 SFTP 快照读写与冲突检测协议

在 `orbit-rs/src/sftp.rs` 新增基于 `ssh2::Sftp` 原生通道的读写接口（保留最大大小限制默认 `2 MiB`，拒绝包含二进制 NUL 字节的非 UTF-8 文件）：

```rust
// orbit-rs/src/sftp.rs
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteTextDocument {
    pub path: String,
    pub content: String,
    pub sha256: String,         // 读取时文件内容的 SHA-256 hex
    pub size: u64,
    pub permissions: Option<u32>, // 原始 POSIX mode (如 0o644 / 0o600)
    pub mtime: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveRemoteTextRequest {
    pub path: String,
    pub content: String,
    pub expected_sha256: Option<String>, // None 表示用户已确认强制覆盖
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum SaveRemoteTextOutcome {
    Saved {
        sha256: String,
        size: u64,
        mtime: Option<u64>,
    },
    Conflict {
        remote_sha256: String,
        remote_size: u64,
        remote_mtime: Option<u64>,
    },
}
```

**原子保存流程（`save_text_document`）**：
1. 打开 SFTP 会话，执行 `sftp.stat(path)`：
   - 若文件已存在，记录其 `perm`；若 `expected_sha256` 非空，流式读取当前远端文件计算 SHA-256（若文件已超过上限则直接判定大小变化冲突），一旦与 `expected_sha256` 不一致，立即中止写入并返回 `SaveRemoteTextOutcome::Conflict`，远端与本地草稿均完好无损。
2. 构造同目录隐藏临时文件 `<parent>/.hostwren-tmp-<uuid>`，通过 `sftp.open_mode(..., WRITE | CREATE | TRUNCATE, perm.unwrap_or(0o644))` 完整写入字节并 `flush`/`close`。
3. 若原文件存在特定权限位（如 `0600` 私钥配置），对临时文件执行 `sftp.setstat` 对齐权限。
4. 调用 POSIX SFTP 原子替换（优先使用 OpenSSH `posix-rename@openssh.com` 或回退安全替换流程；若临时文件创建因目录只读无写权限失败，而目标文件本身可写，则明确提示用户确认是否降级为原地写入，不在后台静默截断）。
5. 返回最新 `Saved { sha256, size, mtime }`。

#### 5.2.3 编辑器 UI 升级（macOS & Windows）
- **多文档窗口管理**：`TextEditorWindowController` 改为按 `EditorDocumentKey(serverId, filePath)` 维护窗口字典；重复打开同一远端文件时聚焦已有窗口，不同文件独立开窗。
- **保存交互正常化**：`⌘S` 原地保存并更新窗口标题未保存指示点（dirty indicator）与基准 `sha256`，**不再自动关闭窗口**；关闭含未保存修改的窗口时弹出「保存 / 不保存 / 取消」标准确认。
- **冲突处理弹窗**：遇到 `Conflict` 时提示「远端文件已被其他进程修改」，提供 **「重新加载远端内容」**、**「另存副本到本地」** 与 **「强制覆盖远端」** 三个选项。
- **基础编辑增强**：等宽字体行号栏、`⌘F` 页内查找替换、`⌘L` 跳转到行、编码/行列/文件权限状态栏显示。

---

## 6. 模块四：SOCKS5 动态代理 / 远程转发与会话级隧道面板（Phase 4）

### 6.1 现状痛点

1. 目前仅支持本地静态转发（`-L`），不支持运维常用的 **SOCKS5 动态代理（`-D`）**（浏览器/调试工具一键接入内网网段）与 **远程端口转发（`-R`）**（将本机开发服务暴露给远端测试机回连）。
2. 转发规则目前仅保存在 macOS 本地 `OrbitConfig` JSON 中，未落入 `orbit.db`，Windows 端与后续多端同步无法共享，且缺少在当前服务器会话旁一键启停和跟随会话自动销毁的能力。

### 6.2 存储模型升级（`orbit.db`）

在 `db.rs` 新增 `tunnel_rules` 表（首次启动时支持将 macOS 旧 `OrbitConfig.portForwardings` 平滑导入迁入）：

```sql
CREATE TABLE IF NOT EXISTS tunnel_rules (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    server_id TEXT NOT NULL REFERENCES servers(id) ON DELETE CASCADE,
    kind TEXT NOT NULL CHECK(kind IN ('local', 'remote', 'dynamic_socks5')),
    bind_host TEXT NOT NULL DEFAULT '127.0.0.1',
    bind_port INTEGER NOT NULL,
    target_host TEXT NOT NULL DEFAULT '',
    target_port INTEGER NOT NULL DEFAULT 0,
    lifecycle TEXT NOT NULL DEFAULT 'manual' CHECK(lifecycle IN ('manual', 'FollowSession')),
    created_at TEXT NOT NULL,
    updated_at TEXT NOT NULL
);
```
> 安全默认约束：`local` 与 `dynamic_socks5` 的本地监听地址默认且推荐强制为回环地址 `127.0.0.1`（避免在公共 Wi-Fi 下把内网隧道暴露到局域网 `0.0.0.0`）；`remote` 转发默认请求远端 `127.0.0.1` 绑定。

### 6.3 三类隧道协议栈（`orbit-rs/src/tunnel.rs`）

统一建立 `TunnelRegistry`（替代原 `SshManager::port_forwards: HashMap<String, Arc<AtomicBool>>`），维护每条运行态隧道的 `TunnelRuntime { id, server_id, owner_tab_or_session: Option<String>, kind, actual_bind_port, active_connections: AtomicUsize, bytes_in: AtomicU64, bytes_out: AtomicU64, last_error: Mutex<Option<String>>, stop_flag: Arc<AtomicBool> }`：

1. **Local (`-L`)**：沿用并收敛现有 `TcpListener::bind(("127.0.0.1", bind_port))` + `session.channel_direct_tcpip(target_host, target_port, None)` 双向流代理。
2. **Dynamic SOCKS5 (`-D`)**：
   - 本地 `TcpListener::bind(("127.0.0.1", bind_port))` 接收客户端连接；
   - 在独立工作线程（带 `5s` 握手超时）解析 RFC 1928 无认证握手（`VER = 0x05`，返回 `[0x05, 0x00]`）与 `CONNECT (0x01)` 请求（支持 `ATYP = 0x01 IPv4`、`0x03 DOMAINNAME`、`0x04 IPv6`，域名交由远端 SSH `channel_direct_tcpip` 解析，天然防本地 DNS 污染/泄露）；
   - 打开 `channel_direct_tcpip(dst_host, dst_port, None)` 成功后回写 SOCKS5 成功响应 `[0x05, 0x00, 0x00, 0x01, 0,0,0,0, 0,0]`，随后直接进入通用双向字节泵。
3. **Remote (`-R`)**：
   - 建立独立受管 `SessionGuard`，调用 `session.channel_forward_listen(bind_port, Some("127.0.0.1"), None)` 获取 `(ssh2::Listener, bound_port)`；
   - 非阻塞轮询 `listener.accept()`，每次收到远端入站 `Channel` 后，本地建立 `TcpStream::connect((target_host, target_port))`（带连接超时），进入同一双向字节泵；
   - 若远端 `sshd_config` 未开启 `AllowTcpForwarding` 导致失败，捕获并返回可读诊断错误。
4. **生命周期联动**：
   - `lifecycle == "FollowSession"` 的隧道在启动时记录关联会话/Tab 标识；当该服务器最后一个关联终端 Tab 关闭（或 `SshManager` 断开对应会话）时，自动触发 `stop_tunnel` 释放本地监听端口与远端监听。

### 6.4 会话级隧道工作台 UI
- 在右侧会话工具坞（`SessionToolDockView` / Windows `Tools.tsx`）新增「隧道（Tunnels）」抽屉卡片，自动过滤展示当前连接服务器的隧道规则，支持一键启停、复制 `socks5h://127.0.0.1:<port>` 代理地址、实时查看活跃连接数与流量计数；设置页保留全局所有服务器隧道总览。

---

## 7. 模块五：加密备份包与 WebDAV / S3 跨设备资产同步（Phase 5）

### 7.1 同步边界（什么同步，什么留在本机）

跨 macOS 与 Windows 同步时，严格区分「可移植资产」与「设备专属状态」：

- **纳入同步的实体（Syncable Entities）**：
  - `servers`（含密码、内联私钥与口令；注意：若 `key_source == "file"`，同步 `key_file_path` 元数据，但另一台设备路径不存在时在 UI 提示重新指定本机私钥文件，不静默拷贝裸磁盘私钥）
  - `credential_groups`
  - `server_folders`、`server_tags`、`server_tag_links`
  - `database_connections`（含加密数据库密码）
  - `tunnel_rules`（Phase 4 新增）
  - `snippets`（从客户端配置迁入或映射为统一同步实体）
- **仅留本机的状态（Local-Only，绝不上传）**：
  - 窗口尺寸、分屏布局、最近打开标签页
  - `ssh_known_hosts`（每台设备首次连接独立确认或保留本机信任，防止同步被篡改后静默绕过主机指纹校验——可选作为只增不覆盖辅助项，默认本机独立）
  - AI Agent 准入会话、写授权、本机审计日志（`audit.log`）
  - WebDAV / S3 远端存储自身的访问凭据与本机同步主口令

### 7.2 端到端加密信封（`ORBSYNC1`）

由于 macOS Keychain 与 Windows DPAPI/ACL 的平台主密钥不可跨设备导出，跨设备同步与离线加密备份包统一采用**用户设定的独立同步主口令（Sync Passphrase）**：

1. **密钥派生**：使用 `PBKDF2-HMAC-SHA256`（迭代次数 `600,000`，随机 `32` 字节 `salt`；利用已有 `sha2` / `openssl-sys` 实现，无需新增密码学 crate）派生 `256-bit` 同步主密钥。
2. **认证加密**：生成随机 `12` 字节 `nonce`，使用现有 `aes-gcm`（`Aes256Gcm`）对序列化后的同步负载 JSON 加密，并在 AAD（Associated Authenticated Data）中绑定协议头版本 `"ORBSYNC1"` 与 `schema_version`，防降级篡改。
3. **离线导出文件后缀**：`.hostwrenbak`（支持替代或兼容现有设置页明文/脱敏 JSON 导出）。

### 7.3 记录级增量合并与删除墓碑（Tombstone Merge）

避免整库粗暴覆盖导致多设备编辑互相冲掉：

1. **实体级 `uuid` + `updated_at`（UTC RFC3339 毫秒精度）**：每条同步实体拥有全局稳定 UUID 与最后修改时间；若两台设备时钟存在轻微偏差，更新时取 `max(now_utc, previous_updated_at + 1ms)` 保证单调递增。
2. **删除墓碑表（`sync_tombstones`）**：
   ```sql
   CREATE TABLE IF NOT EXISTS sync_tombstones (
       entity_type TEXT NOT NULL,
       entity_id TEXT NOT NULL,
       deleted_at TEXT NOT NULL,
       PRIMARY KEY (entity_type, entity_id)
   );
   ```
   删除服务器、目录、凭据组、数据库连接、隧道或片段时，在同一事务内写入 `sync_tombstones`；合并时若 `tombstone.deleted_at > record.updated_at` 则执行本地删除，否则保留较新的修改记录。超过 `90` 天的墓碑自动清理。
3. **并发写保护（ETag / If-Match）**：
   - 拉取远端 `sync-vault.orbsync` 时记录响应 `ETag`；
   - 本地解密、与本机 SQLite 执行双向三路/LWW+墓碑合并后，若存在需要回推的变更，上传时携带 `If-Match: <ETag>`（首次创建带 `If-None-Match: *`）；若返回 `412 Precondition Failed`，自动重新拉取合并一次再提交，杜绝并发覆盖。

### 7.4 存储传输抽象（WebDAV & S3 兼容）

- 在 `orbit-rs/src/sync/mod.rs` 定义纯数据结构与协议签名生成（AWS SigV4 预签名/请求头计算与 WebDAV `GET` / `PUT` / `HEAD` 请求描述），定义 `SyncTransport` trait：
  - 测试环境使用内存 `MockSyncTransport` 完整验证并发冲突、断网重试、口令错误、损坏密文与 90 天墓碑清理；
  - 生产环境默认强制要求 `https://`（局域网自建 NAS 使用 `http://` 需显式勾选「允许不安全的局域网 HTTP（数据仍在本机端到端加密后传输）」）。

---

## 8. 测试与验收策略

1. **Rust 核心单元测试（`cargo test`）**：
   - `redact`：覆盖跨行 PEM 私钥、URL 密码、各类 API Key、`KEY=VALUE` 边界、普通业务日志零误伤、异步流分块边界不漏检。
   - `ssh_import`：覆盖通配符继承、否定模式、嵌套 `Include` 与环路拦截、多级 `ProxyJump` 自动拓扑建链、冲突跳过与非破坏性合并。
   - `sftp`：本地回环 SSH/SFTP 集成测试验证 `read_text_document`、`save_text_document` 的哈希冲突拦截、权限保留与临时文件清理。
   - `tunnel`：本地 TCP 回环测试验证 `-L`、`-D`（SOCKS5 IPv4/域名握手与转发）及会话关闭自动回收。
   - `sync`：`ORBSYNC1` 加解密篡改检测、双端增删改墓碑收敛、ETag 冲突重试。
2. **macOS 测试（`OrbitTests` & `OrbitUITests`）**：
   - 验证 Agent 网关与内置 AI 的脱敏开关及审计计数展示；
   - 验证 SSH Config 导入预览 Sheet、OSC 7 路径解析防抖与多窗口远程编辑器冲突弹窗。
3. **Windows 对齐验证（`orbit-windows`）**：
   - TypeScript 编译、Vite 构建与 Playwright WebView 回归测试覆盖新增 IPC 与界面交互。
