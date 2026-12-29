<div align="center">

<img src="app-icon.png" width="128" height="128" alt="Hostwren app icon" />

# Hostwren

原生跨平台 SSH 工作台（macOS & Windows），面向开发者与运维人员。

> **命名说明：** macOS 与 Windows 双端产品品牌统一为 **Hostwren**；开源仓库地址（`ibreez3/orbit`）、安装包文件名（`Orbit-v*`）、CLI/MCP 工具（`orbit-cli` / `orbit-mcp`）、本地数据目录及插件协议标识（[ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins)、OPP v1.0/v1.1）沿用 `orbit` 以保障生态与升级兼容。

[![Release](https://img.shields.io/github/v/release/ibreez3/orbit?include_prereleases&label=release)](https://github.com/ibreez3/orbit/releases)
[![CI](https://github.com/ibreez3/orbit/actions/workflows/ci.yml/badge.svg)](https://github.com/ibreez3/orbit/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-macOS%2013%2B%20%7C%20Windows%2010%2F11-blue)](#环境要求)
[![Plugins](https://img.shields.io/badge/plugins-orbit--plugins-0ea5e9)](https://github.com/ibreez3/orbit-plugins)

[English](README.md) · [插件手册](docs/plugin-guide.md) · [贡献指南](CONTRIBUTING.md) · [安全策略](SECURITY.md) · [社区讨论](https://github.com/ibreez3/orbit/discussions)

</div>

---

Hostwren 把日常管理 Linux 服务器所需的工具集中到一个专注的原生桌面工作台里（macOS 基于 SwiftUI 与 AppKit，Windows 基于 Tauri + React）：SSH 终端、SFTP、远程编辑、资源监控、数据库、批量执行、可扩展在线插件生态和 AI 辅助运维。SSH、SFTP、存储、插件宿主和 AI 核心由同一套 Rust 引擎驱动。

Hostwren 面向每天需要操作多台服务器的开发者与运维人员：与其在终端、文件浏览器、监控面板和聊天窗口之间来回切换，不如把工作集中在一个专注的桌面应用里。

## 核心亮点

- **原生实现，不是 Electron** —— macOS 采用 SwiftUI/AppKit、Windows 采用 Tauri + React，双端共享同一套 Rust 核心。
- **一个工作台覆盖日常运维** —— 终端标签页与分屏、SFTP（右侧/底部切换、打包传输、目录缓存）、四页签资源监控、数据库查询、多会话广播与批量执行、动态参数命令片段、跳板机和 `-L/-R/-D` 端口转发。
- **跨平台插件体系与在线市场（OPP v1.0）** —— 内接 [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins) 官方插件集合（Docker 运维工作台、阿里云 ECS、腾讯云 CVM、JMeter 压测控制台、日志增强包），支持在线安装与热更新、GitHub/URL 直装、本地目录导入及企业内网私有源。
- **AI 能力可控** —— 内置流式 AI Agent 工作台（支持每次询问 / 自动审批只读 / 完全执行三档权限与原生 Markdown/代码卡片），并可选开启 MCP/CLI 网关经过授权与审计层执行命令。
- **凭据留在本地** —— 密码、私钥和每个插件独立的 Vault 密钥全部使用 AES-256-GCM 本地加密，绝不交给 AI Agent。

## 功能特性

### 终端与工作区

- 基于 SwiftTerm 的 `xterm-256color` 终端，支持标签页、分屏、尺寸同步和高吞吐输出。
- 除远程 SSH 会话外，也支持本地终端会话。
- `⌘⇧P` 命令面板，`⌘K` 快速连接。
- 可自定义快捷键、内置多套主题，并支持终端关键词高亮。

### 远程文件与编辑

- SFTP 文件管理：浏览、上传、下载、重命名、删除、拖拽上传和传输进度。
- 远程文本编辑：打开常见文本、配置和代码文件，修改后通过 SFTP 保存回服务器。

### 监控与运维

- 资源监控：CPU、内存、磁盘、网络、进程列表和 Swift Charts 趋势图。
- 批量执行：跨多台服务器并发执行命令，支持超时、取消和逐台结果状态。
- 命令片段：模板支持 `{{host}}`、`{{user}}`、`{{port}}`、`{{server_name}}` 和 `{{group}}` 变量。
- 跳板机支持：通过堡垒机连接目标服务器，自动建立本地 TCP 转发。
- 端口转发：在设置中管理本地到远端的 SSH 隧道规则。

### 数据库

- 支持远程 SQLite（通过 SSH）、MySQL 和 PostgreSQL。
- SQL 编辑器支持只读模式、查询超时、自动 `LIMIT`、结果表格和表结构浏览。
- 支持备份，以及带列映射的常见数据格式导入。

### AI 助手

- 内置流式 AI Agent 工作台，可接入任意兼容 OpenAI 的接口（OpenAI、DeepSeek、Qwen、Kimi、Ollama 等），支持可折叠命令执行步骤卡、思考过程折叠以及原生块级 Markdown / 表格 / 语法高亮代码卡片。
- 提供三档执行权限策略（`每次询问` / `自动审批` / `完全执行`），通过多段 Shell 安全分类器与隔离 SSH 通道安全执行命令。
- AI 活动会写入会话审计记录，并在 AI 面板中显示。

### 插件体系与在线市场（OPP v1.0）

Hostwren 内置跨平台 Rust 插件宿主（macOS 与 Windows 同步支持），覆盖 **L1 零代码 YAML 声明式扩展** 与 **L2 进程外 JSON-RPC 2.0 插件**，并通过 L3 声明式 UI 块（支持表格多选、批量操作与响应式列宽）原生渲染交互面板。

- **在线插件市场** —— 默认对接 [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins)，支持版本更新检测、一键热更新、SHA-256 完整性校验、防路径穿越/符号链接安全检查与离线缓存兜底。
- **官方标杆插件** —— **Docker 运维工作台**（容器/镜像/Compose/卷与网络/系统磁盘清理与全模块批量操作）、**阿里云 ECS 与安全组**、**腾讯云 CVM**、**JMeter 压测控制台**、**日志高亮与排查片段包**（全部托管于 GitHub，客户端本地不内置插件）。
- **自定义插件与企业私有源** —— 支持粘贴 GitHub 仓库链接、`.tar.gz`/`.zip` 直链、导入本地插件目录，或添加企业内网 `registry.json` 私有源；插件凭据按命名空间独立加密存储在 Hostwren Vault。

完整接入与开发流程请参阅：[插件接入与开发手册](docs/plugin-guide.md)｜[OPP v1.0 协议规范](docs/plugin-protocol.md)。

### AI Agent 网关（MCP + CLI）

Hostwren 可以把指定服务器开放给本机 AI Agent，例如 Claude Code、Codex，或任何具备 shell 能力的 Agent。Agent 不会拿到 SSH 凭据，所有命令都要经过 Hostwren 的接入、授权和审计层。

- **MCP bridge** —— `orbit-mcp` 提供服务器列表、读写执行、长任务、持久 shell 和授权状态等工具。
- **CLI** —— `orbit-cli` 提供 `auth`、`servers`、`exec`、`job` 和 `shell` 子命令，供不支持 MCP 的 Agent 使用。
- **仅本机访问** —— 网关只监听 Unix socket（`agent.sock`，权限 `0600`），不开放 TCP 端口。
- **授权与审计** —— 新会话需要用户批准；服务器逐台开放；写操作需要会话级授权；会话可随时撤销；调用记录写入 `~/Library/Application Support/Hostwren/agent/audit.log`。

完整接入方式与安全模型见 [docs/agent-mcp-setup.md](docs/agent-mcp-setup.md)。

## 界面预览

### 原生 SSH 工作台与 SFTP 侧栏抽屉

![Hostwren 原生 SSH 工作台与 SFTP 抽屉](docs/screenshots/workspace-sftp.png)

### 核心运维工作台

| AI Agent 运维工作台（三档执行权限） | Docker 插件工作台（OPP v1.0 多选管理） |
| --- | --- |
| ![AI Agent 运维工作台](docs/screenshots/ai-agent.jpg) | ![Docker 插件工作台](docs/screenshots/plugin-docker.jpg) |

| 独立标签页 SFTP 文件管理 | 快捷命令片段浮层 |
| --- | --- |
| ![独立标签页 SFTP 文件管理](docs/screenshots/sftp-tab.png) | ![终端与快捷命令片段浮层](docs/screenshots/snippets-terminal.jpg) |

<details>
<summary><strong>展开更多截图：资源监控、主题配色、字体连字与关键词高亮</strong></summary>

#### 资源监控（概览与全分区磁盘 · 端口监听 · 网络诊断）

![资源监控概览与全分区磁盘](docs/screenshots/monitor-overview.png)

| 端口监听 | 网络诊断（Ping / Traceroute） |
| --- | --- |
| ![端口监听列表](docs/screenshots/monitor-ports.png) | ![网络诊断面板](docs/screenshots/monitor-network.png) |

#### 外观主题、终端渲染与关键词高亮

| 8 套主题与 Ghostty / iTerm2 导入 | 终端字体连字与交互设置 | 终端关键词正则高亮 |
| --- | --- | --- |
| ![外观与主题设置](docs/screenshots/settings-themes.jpg) | ![终端字体与渲染设置](docs/screenshots/settings-terminal.jpg) | ![关键词正则高亮设置](docs/screenshots/settings-highlights.jpg) |

</details>

## 环境要求

使用应用：

- **macOS**：macOS 13.0 或更高版本（Apple Silicon arm64）
- **Windows**：Windows 10 / 11（x64）
- 资源监控与 Docker 插件主要面向 Linux 服务器

开发环境：

- **共享 Rust 核心**：Rust 1.77 或更高版本（macOS 构建需 `aarch64-apple-darwin` target）
- **macOS 客户端**：macOS 13.0+、Xcode 27.2+、XcodeGen（`brew install xcodegen`）
- **Windows 客户端**：Node.js 20+、npm、Rust Windows 工具链

## 安装

Hostwren 原名 Orbit。如需更新 macOS 搜索中显示的名称，请退出应用，再到「应用程序」将现有的 `Orbit.app` 改名为 `Hostwren.app`。Sparkle 会沿用已安装的文件名。Bundle ID、凭据和设置继续兼容，使用旧绝对路径的 CLI 或 MCP 配置需要更新路径。

前往 [GitHub Releases](https://github.com/ibreez3/orbit/releases) 下载最新版本。

| 文件 | 说明 |
| --- | --- |
| `Orbit-v*-AppleSilicon.dmg` | 推荐的 Apple Silicon Mac 安装包 |
| `Orbit-v*-Windows-x64-setup.exe` | Windows 10/11（x64）签名 NSIS 安装包 |
| `Orbit*.zip` | 可用时提供的压缩包 |

发布版本使用临时签名（ad-hoc），暂未 Apple 公证。首次打开时，请右键点击 `Hostwren.app`，选择「打开」，然后确认。也可以在终端执行：

```bash
xattr -cr /Applications/Hostwren.app
```

## 第一次连接

在首页选择「添加服务器」，填写主机、端口、用户名和认证方式。首次连接时，从独立可信渠道核对 SHA256 指纹，确认信任后重新连接。在终端会话中可打开 SFTP 浏览文件，或打开监控查看服务器资源。

## AI Agent 接入

先打开 **设置 → AI Agent → 允许 MCP / CLI Agent 接入 Hostwren**，再按服务器逐台开放。首次连接需要在 Hostwren 中批准。

Claude Code：

```bash
claude mcp add orbit -- /Applications/Hostwren.app/Contents/MacOS/orbit-mcp
```

Codex（`~/.codex/config.toml`）：

```toml
[mcp_servers.orbit]
command = "/Applications/Hostwren.app/Contents/MacOS/orbit-mcp"
```

不支持 MCP 的 Agent 可以直接使用 CLI：

```bash
/Applications/Hostwren.app/Contents/MacOS/orbit-cli auth --client "My Agent"
/Applications/Hostwren.app/Contents/MacOS/orbit-cli servers
/Applications/Hostwren.app/Contents/MacOS/orbit-cli exec --server "prod-1" --mode read -- "docker ps"
```

需要修改状态时使用 `--mode write`。对某台服务器的第一次写操作会弹出一次授权面板，同一会话内的后续写操作复用该授权。长命令会返回 `jobId`，可用 `orbit-cli job status|output|cancel` 轮询或取消。

## 从源码构建

```bash
git clone https://github.com/ibreez3/orbit.git
cd orbit

# 生成 Xcode 工程、构建 Release，并验证签名和关键权限
make build-app

# 打开 Xcode 工程进行开发
open orbit-app/Orbit.xcodeproj
```

常用命令：

```bash
cd orbit-app && xcodegen generate && cd ..
cd orbit-app && xcodebuild -project Orbit.xcodeproj -scheme Orbit -configuration Release -arch arm64 build
cargo test --manifest-path orbit-rs/Cargo.toml --release --target aarch64-apple-darwin
```

SSH 主机指纹集成测试会启动临时的本机 SSH 服务，需要允许监听回环地址，不使用已有服务器或凭据：

```bash
cargo test --manifest-path orbit-rs/Cargo.toml direct_and_jump_handshakes -- --ignored
```

## 项目结构

```text
orbit/
├── orbit-app/                 # SwiftUI/AppKit macOS 应用
│   ├── project.yml            # XcodeGen 工程配置源码
│   ├── AgentKit/              # Agent 网关协议、MCP/CLI 支持
│   ├── OrbitCLI/              # orbit-cli 入口
│   ├── OrbitMCP/              # orbit-mcp 入口
│   └── Orbit/
│       ├── OrbitApp.swift     # 应用入口
│       ├── OrbitBridge.swift  # Swift/C FFI 桥接层
│       ├── Agent/             # 网关服务与授权 UI
│       ├── Models/            # 数据模型和服务
│       ├── ViewModels/        # 拆分后的 ObservableObject 状态
│       └── Views/             # UI 视图
├── orbit-rs/                  # Rust 核心，编译为静态库
│   ├── src/ffi.rs             # C ABI 导出函数
│   ├── src/ssh.rs             # SSH 会话和终端 channel 管理
│   ├── src/sftp.rs            # SFTP 操作
│   ├── src/transport.rs       # 直连和跳板机传输层
│   ├── src/plugins/           # OPP v1.0 插件宿主、JSON-RPC 运行时与在线市场引擎
│   ├── src/database/          # 数据库查询、备份和导入
│   ├── src/db.rs              # SQLite 存储
│   └── include/orbit.h        # 生成的 C 头文件
├── orbit-windows/             # Tauri + React Windows 桌面端
├── scripts/                   # 构建和验证脚本
└── docs/                      # appcast、Agent 接入、插件手册/协议与设计文档
```

## 安全说明

- SSH 在认证前校验主机公钥，直连、跳板机和经跳板机连接的目标分别校验。首次连接（包括升级前保存的服务器）需在 Hostwren 中核对并信任 SHA256 指纹；指纹变化默认阻止，核对新旧指纹并二次确认后才可替换。
- 信任记录按主机地址和端口保存在本机数据库中，不依赖服务器名称或账号，也不自动导入 `~/.ssh/known_hosts`。确认后需手动重试连接或操作，不会自动重放命令。

- 凭据使用 AES-256-GCM 本地加密，随机密钥保存在限制当前用户访问的本地 `orbit.key` 文件。旧凭据通过事务迁移；密钥不可用或密文损坏时保留原值并停止迁移。
- 迁移加密数据需要匹配的 `orbit.key` 文件；已有系统密钥仅在首次迁移时读取，详见[凭据恢复与 SFTP 行为](docs/credentials-and-sftp.md)。
- AI Agent 网关只监听本机 Unix socket，每个新 Agent 会话都需要显式批准。
- 读命令不逐条确认；写命令需要绑定「Agent 会话 + 服务器」的授权。
- 命令守卫和授权流程是安全辅助层，不是沙箱：如果命令本身暴露了远端敏感信息，Agent 仍可能把它带进自己的上下文。
- 发布版本暂未 Apple 公证。
- 跳板机需要开启 `AllowTcpForwarding yes`。

## 已知限制

- 资源监控脚本面向 Linux 服务器，不适用于 macOS/BSD 主机。
- 当前主要发布 Apple Silicon arm64 构建。
- 部分高级 SSH 能力取决于远端服务器配置。

## 贡献

欢迎提交 Issue、参与 Discussions 讨论、贡献插件或发起 Pull Request！

1. 阅读 [贡献指南（CONTRIBUTING.md）](CONTRIBUTING.md) 与 [行为准则（CODE_OF_CONDUCT.md）](CODE_OF_CONDUCT.md)。
2. Fork 本仓库并从 `develop` 创建功能分支：`git checkout -b feat/my-feature origin/develop`。
3. 保持改动聚焦，并以 `orbit-app/project.yml` 作为 Xcode 配置的唯一源码。
4. 运行相关 Rust、Python、macOS 与 Windows 构建测试命令。
5. 向 `develop` 分支提交 Pull Request。

架构说明、FFI 规范和开发约定请参考 [AGENTS.md](AGENTS.md)；安全漏洞请通过 [SECURITY.md](SECURITY.md) 私下披露；插件投稿请前往 [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins)。

## 许可证

Hostwren 使用 [MIT License](LICENSE) 开源。
