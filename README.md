<div align="center">

<img src="app-icon.png" width="128" height="128" alt="Hostwren app icon" />

# Hostwren

A native cross-platform SSH workspace for developers and operators (macOS & Windows).

> **Naming note:** The product brand across macOS and Windows is **Hostwren**. The repository URL (`ibreez3/orbit`), release artifact filenames (`Orbit-v*`), CLI/MCP binaries (`orbit-cli`, `orbit-mcp`), local data paths, and plugin protocol identifiers ([ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins), OPP v1.0/v1.1) retain `orbit` for ecosystem and upgrade compatibility.

[![Release](https://img.shields.io/github/v/release/ibreez3/orbit?include_prereleases&label=release)](https://github.com/ibreez3/orbit/releases)
[![CI](https://github.com/ibreez3/orbit/actions/workflows/ci.yml/badge.svg)](https://github.com/ibreez3/orbit/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](LICENSE)
[![Platforms](https://img.shields.io/badge/platform-macOS%2013%2B%20%7C%20Windows%2010%2F11-blue)](#requirements)
[![Plugins](https://img.shields.io/badge/plugins-orbit--plugins-0ea5e9)](https://github.com/ibreez3/orbit-plugins)

[中文文档](README_cn.md) · [Plugin Guide](docs/plugin-guide.md) · [Contributing](CONTRIBUTING.md) · [Security](SECURITY.md) · [Discussions](https://github.com/ibreez3/orbit/discussions)

</div>

---

Hostwren brings the tools you use to run Linux servers into a focused, native desktop workbench (SwiftUI/AppKit on macOS, Tauri + React on Windows): SSH terminals, SFTP, remote editing, resource monitoring, databases, batch execution, an extensible online plugin ecosystem, and AI-assisted operations. SSH, SFTP, storage, plugins, and the AI agent core run in a shared Rust engine.

Hostwren is designed for developers and operators who work with many servers every day and would rather keep one focused workspace open than juggle a terminal, a file browser, a monitor, and a chat window.

## Highlights

- **Native, not Electron** — a SwiftUI/AppKit macOS app and Tauri Windows client sharing a unified Rust core.
- **One workspace for daily operations** — terminal tabs and split panes, SFTP with directory cache & packed transfers, 4-tab monitoring, database queries, multi-session broadcast & batch execution, dynamic snippets, jump hosts, and `-L/-R/-D` port forwarding.
- **Cross-platform plugin system & online marketplace (OPP v1.0)** — install verified plugins from [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins) (Docker workbench, Aliyun ECS, Tencent CVM, JMeter, Log Pack), import custom plugins from GitHub/URL/local folders, or connect private enterprise registries.
- **AI under your control** — a streaming terminal AI Agent with 3-tier execution policies (`Ask` / `Auto-Approve Read-Only` / `Full Auto`), formatted Markdown/code cards, plus an opt-in MCP/CLI gateway through Hostwren's approval and audit layer.
- **Credentials stay local** — passwords, private keys, and per-plugin Vault secrets are encrypted locally with AES-256-GCM and are never handed to AI agents.

## Features

### Terminal and workspace

- `xterm-256color` terminal built on SwiftTerm, with tabs, split panes, resize handling, and high-throughput output.
- Local terminal sessions alongside remote SSH sessions.
- Command palette on `⌘⇧P` and quick connect on `⌘K`.
- Configurable keybindings, built-in themes, and terminal keyword highlighting.

### Remote files and editing

- SFTP file manager: browse, upload, download, rename, delete, drag-and-drop upload, and transfer progress.
- Remote text editor for common text, config, and code files, saving changes back over SFTP.

### Monitoring and operations

- Resource monitoring: CPU, memory, disk, network, process list, and Swift Charts trend views.
- Batch execution across multiple servers with concurrency, timeout, cancellation, and per-server status.
- Snippets with `{{host}}`, `{{user}}`, `{{port}}`, `{{server_name}}`, and `{{group}}` variables.
- Jump host support through bastion servers with local TCP forwarding.
- Port forwarding rules managed from settings.

### Database

- Connect to remote SQLite (over SSH), MySQL, and PostgreSQL.
- SQL editor with read-only mode, query timeout, automatic `LIMIT`, result tables, and schema browsing.
- Backup and import with column mapping for common data formats.

### AI assistant

- A built-in streaming AI Agent workbench supporting any OpenAI-compatible endpoint (OpenAI, DeepSeek, Qwen, Kimi, Ollama) with collapsible command execution cards, reasoning-model disclosure, and native block-level Markdown/table/code rendering.
- Three-tier execution permission policies (`Ask Every Time` / `Auto-Approve Safe` / `Full Auto`) backed by a multi-segment shell safety classifier and isolated SSH command execution.
- AI activity is recorded in the per-session audit trail shown in the AI panel.

### Plugin system & online marketplace (OPP v1.0)

Hostwren includes a Rust-hosted cross-platform plugin engine (macOS & Windows) supporting both **L1 zero-code YAML declarative packs** and **L2 out-of-process JSON-RPC 2.0 plugins** rendered with native L3 declarative UI blocks (including multi-select tables and bulk actions).

- **Online Marketplace** — connected to [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins) with automatic version update detection, SHA-256 integrity checks, Zip-Slip/symlink protection, and offline cache fallback.
- **Official Plugins** — **Docker Workbench** (containers, images, Compose, volumes/networks, system disk cleanup & batch operations), **Aliyun ECS & Security Group**, **Tencent Cloud CVM**, and **Log Highlight & Snippet Pack**.
- **Custom Plugins & Private Sources** — install directly from any GitHub repo URL, `.tar.gz`/`.zip` link, local directory, or custom enterprise `registry.json` source; each plugin's secrets are isolated in Hostwren's AES-256-GCM Vault.

See the [Plugin Integration & Development Guide](docs/plugin-guide.md) and [OPP v1.0 Protocol Specification](docs/plugin-protocol.md) to get started.

### AI Agent gateway (MCP + CLI)

Hostwren can expose selected servers to local AI agents such as Claude Code, Codex, or any agent with shell access. Agents never receive SSH credentials; every command goes through Hostwren's admission, approval, and audit layer.

- **MCP bridge** — `orbit-mcp` exposes tools for server listing, read/write execution, long-running jobs, persistent shells, and approval status.
- **CLI** — `orbit-cli` provides `auth`, `servers`, `exec`, `job`, and `shell` subcommands for agents without MCP support.
- **Local only** — the gateway listens on a Unix socket (`agent.sock`, mode `0600`) and never opens a TCP port.
- **Approval and audit** — sessions require user approval; servers are exposed individually; writes require a session-scoped grant; sessions can be revoked; calls are written to `~/Library/Application Support/Hostwren/agent/audit.log`.

See [docs/agent-mcp-setup.md](docs/agent-mcp-setup.md) for the full setup and security model.

## Screenshots

### Native SSH Workspace & SFTP Drawer

![Hostwren native SSH workspace with SFTP drawer](docs/screenshots/workspace-sftp.png)

### Core Workbenches

| AI Agent Operations Workbench | Docker Plugin Workbench (OPP v1.0) |
| --- | --- |
| ![AI Agent operations workbench](docs/screenshots/ai-agent.jpg) | ![Docker plugin workbench with multi-select](docs/screenshots/plugin-docker.jpg) |

| Full-Tab SFTP File Manager | Command Snippets & Quick Actions |
| --- | --- |
| ![Full-tab SFTP file manager](docs/screenshots/sftp-tab.png) | ![Terminal with command snippets popover](docs/screenshots/snippets-terminal.jpg) |

<details>
<summary><strong>More screenshots: Resource Monitoring, Themes & Terminal Settings</strong></summary>

#### Resource Monitoring (Overview · Listening Ports · Network Diagnostics)

![Resource monitor overview and disk partitions](docs/screenshots/monitor-overview.png)

| Listening Ports | Network Diagnostics (Ping / Traceroute) |
| --- | --- |
| ![Listening ports monitor](docs/screenshots/monitor-ports.png) | ![Network ping diagnostics](docs/screenshots/monitor-network.png) |

#### Themes, Font Ligatures & Keyword Highlighting

| Built-in Themes & Ghostty/iTerm2 Import | Terminal Rendering & Ligatures | Keyword Highlighting |
| --- | --- | --- |
| ![Themes and Ghostty/iTerm2 import](docs/screenshots/settings-themes.jpg) | ![Terminal font and ligatures settings](docs/screenshots/settings-terminal.jpg) | ![Regex keyword highlighting settings](docs/screenshots/settings-highlights.jpg) |

</details>

## Requirements

Using the app:

- **macOS**: macOS 13.0+ on Apple Silicon (arm64)
- **Windows**: Windows 10 / 11 (x64)
- Linux servers for resource monitoring and Docker plugin features

Development:

- **Shared Rust Core**: Rust 1.77+ (`aarch64-apple-darwin` target for macOS builds)
- **macOS Client**: macOS 13.0+, Xcode 27.2+, XcodeGen (`brew install xcodegen`)
- **Windows Client**: Node.js 20+, npm, Rust Windows toolchain

## Install

Hostwren was previously called Orbit. To update the name shown in macOS search, quit the app and rename the existing `Orbit.app` to `Hostwren.app` in Applications. Sparkle updates keep the installed filename. The bundle ID, credentials and settings remain compatible. Update any CLI or MCP configuration that uses the old absolute path.

Download the latest release from [GitHub Releases](https://github.com/ibreez3/orbit/releases).

| Asset | Description |
| --- | --- |
| `Orbit-v*-AppleSilicon.dmg` | Recommended installer for Apple Silicon Macs |
| `Orbit-v*-Windows-x64-setup.exe` | Signed NSIS installer for Windows 10/11 (x64) |
| `Orbit*.zip` | Archive build when available |

Release builds are ad-hoc signed but not Apple-notarized yet. On first launch, right-click `Hostwren.app`, choose **Open**, then confirm. You can also clear quarantine from Terminal:

```bash
xattr -cr /Applications/Hostwren.app
```

## First connection

Choose **Add Server** on Home and enter the SSH host, port, username and authentication method. Verify the SHA256 host fingerprint through a trusted channel, approve it, then reconnect. Open SFTP or Monitor from the terminal session to browse files or inspect server resources.

## AI agent setup

Enable **Settings → AI Agent → 允许 MCP / CLI Agent 接入 Hostwren** (Allow MCP / CLI agent access), then expose the servers the agent may use. The first connection requires approval in Hostwren.

Claude Code:

```bash
claude mcp add orbit -- /Applications/Hostwren.app/Contents/MacOS/orbit-mcp
```

Codex (`~/.codex/config.toml`):

```toml
[mcp_servers.orbit]
command = "/Applications/Hostwren.app/Contents/MacOS/orbit-mcp"
```

Agents without MCP support can use the CLI:

```bash
/Applications/Hostwren.app/Contents/MacOS/orbit-cli auth --client "My Agent"
/Applications/Hostwren.app/Contents/MacOS/orbit-cli servers
/Applications/Hostwren.app/Contents/MacOS/orbit-cli exec --server "prod-1" --mode read -- "docker ps"
```

Use `--mode write` for changes. The first write to a server opens a one-time approval panel; later writes in the same session reuse the grant. Long commands return a `jobId` that can be polled with `orbit-cli job status|output|cancel`.

## Build from source

```bash
git clone https://github.com/ibreez3/orbit.git
cd orbit

# Generate the Xcode project, build Release, and verify signing/entitlements.
make build-app

# Open the project for development.
open orbit-app/Orbit.xcodeproj
```

Useful commands:

```bash
cd orbit-app && xcodegen generate && cd ..
cd orbit-app && xcodebuild -project Orbit.xcodeproj -scheme Orbit -configuration Release -arch arm64 build
cargo test --manifest-path orbit-rs/Cargo.toml --release --target aarch64-apple-darwin
```

The SSH host-key integration test starts isolated loopback SSH servers and requires local networking permission. It does not use existing servers or credentials:

```bash
cargo test --manifest-path orbit-rs/Cargo.toml direct_and_jump_handshakes -- --ignored
```

## Project layout

```text
orbit/
├── orbit-app/                 # SwiftUI/AppKit macOS app
│   ├── project.yml            # XcodeGen source of truth
│   ├── AgentKit/              # Agent gateway protocol, MCP/CLI support
│   ├── OrbitCLI/              # orbit-cli entry point
│   ├── OrbitMCP/              # orbit-mcp entry point
│   └── Orbit/
│       ├── OrbitApp.swift     # app entry point
│       ├── OrbitBridge.swift  # Swift/C FFI bridge
│       ├── Agent/             # gateway services and approval UI
│       ├── Models/            # data models and services
│       ├── ViewModels/        # split ObservableObject states
│       └── Views/             # UI views
├── orbit-rs/                  # Rust core compiled as a static library
│   ├── src/ffi.rs             # C ABI exports
│   ├── src/ssh.rs             # SSH session and terminal channel manager
│   ├── src/sftp.rs            # SFTP operations
│   ├── src/transport.rs       # direct and jump-host transports
│   ├── src/plugins/           # OPP v1.0 plugin host, JSON-RPC runner, online registry
│   ├── src/database/          # database query, backup, and import support
│   ├── src/db.rs              # SQLite storage
│   └── include/orbit.h        # generated C header
├── orbit-windows/             # Tauri + React Windows desktop client
├── scripts/                   # build and verification scripts
└── docs/                      # appcast, agent setup, plugin guide/protocol, and design docs
```

## Security notes

- SSH host keys are checked before authentication for direct connections, jump hosts, and tunneled targets. First use (including previously saved servers) requires SHA256 fingerprint approval in Hostwren. Changed keys block the connection and require reviewing both fingerprints and confirming replacement twice.
- Trust is stored locally by host and port, independent of server name or username; `~/.ssh/known_hosts` is not imported automatically. After approval, manually retry the connection or operation. Commands are not replayed automatically.

- Credentials are encrypted locally with AES-256-GCM using a random key stored in a user-restricted local `orbit.key` file. Legacy credentials migrate transactionally; unavailable keys or damaged ciphertext stop migration without replacing the original values.
- Moving encrypted data requires the matching `orbit.key` file (existing system keys are read once for migration). See [credential recovery and SFTP behavior](docs/credentials-and-sftp.md).
- The AI agent gateway listens on a local Unix socket only and requires explicit approval for every new agent session.
- Read commands run without per-command confirmation. Write commands require a grant that is scoped to one agent session and one server.
- The command guard and approval flow are safety layers, not a sandbox: an agent can still read remote secrets into its own context if a command exposes them.
- Release builds are not Apple-notarized yet.
- Jump hosts require `AllowTcpForwarding yes` on the bastion server.

## Known limitations

- Monitoring scripts target Linux servers and are not intended for macOS/BSD hosts.
- The primary packaged build is Apple Silicon arm64.
- Some advanced SSH features depend on the remote server's configuration.

## Contributing

Issues, discussions, plugins, and pull requests are welcome!

1. Read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).
2. Fork the repository and branch from `develop`: `git checkout -b feat/my-feature origin/develop`.
3. Keep changes focused and treat `orbit-app/project.yml` as the source of truth for Xcode settings.
4. Run the relevant Rust, Python, macOS, and Windows test commands.
5. Open a pull request against `develop`.

For architecture notes and FFI conventions, see [AGENTS.md](AGENTS.md). To report security issues privately, see [SECURITY.md](SECURITY.md). To publish plugins, see [ibreez3/orbit-plugins](https://github.com/ibreez3/orbit-plugins).

## License

Hostwren is released under the [MIT License](LICENSE).
