# Changelog

## [Unreleased]

## [v0.2.0] - 2026-12-29

### Added
- **Testing Workbench Plugin (`com.orbit.testing` v0.1.0) & OPP v1.1 (`daemon` + `webview`)**: Added cross-platform API debugging and infinite-canvas DAG functional testing workbench (`plugins/com.orbit.testing`, Rust `orbit-testing-engine` + React/ReactFlow Web UI) backed by native `PluginWorkspaceTabView` on macOS and Tauri `orbit-plugin:` WebView protocol on Windows.
- **Seven-Layer Correctness Assurance System (L1–L7)**: Added read-only static contract checker (`scripts/check_contracts.py`), unified fast/full runner (`scripts/check.py`, `Makefile` `check-fast`/`check`/`install-hooks`, optional `.githooks/pre-push`), zero-dependency L4 invariant/property test suite (`orbit-rs/tests/model_invariants_tests.rs`), expanded CI (`clippy::correctness`, `ORBIT_CHECK_CBINDGEN=1`, `--tests`, Windows `--bins`, conditional `Testing Plugin Checks`), and single-source rule index (`.agents/references/quality-rules.md`).
- **Unified Release Pipeline & Website Assets**: Consolidated release workflows into `.github/workflows/release.yml` with `scripts/release_preflight.py` and added `website/` assets.

### Changed
- **Hostwren Product Branding**: Unified macOS, Windows, docs, and official plugins under the **Hostwren** brand while keeping historical Bundle IDs (`com.orbit.terminal` / `com.orbit.terminal.windows`), CLI/MCP binaries, local data paths, and release artifact naming for upgrade compatibility.
- **Default Secret-Stripped Config Export on macOS**: Aligned macOS config export with Windows to exclude credentials by default with an opt-in checkbox (`orbit_export_config_with_options`).

### Fixed
- **Credential Redaction & Vault Integrity**: Centralized secret stripping in `redact::CREDENTIAL_JSON_FIELDS` / `strip_secret_fields` (closing `proxy_password` export leak), expanded `has_encrypted_vault_data` to scan `proxy_password` and `plugin_secrets`, and switched `:memory:` databases to ephemeral in-memory keys.
- **Plugin Security Boundaries**: Replaced line-scanning manifest checks in `plugins/policy.rs` with strict multi-document YAML & duplicate-key-rejecting JSON parsing (blocking flow/escape/CR/tab/case-shadow bypasses), blocked Hostwren data directories and sensitive key paths (including symlinks) in `host.sftp.upload`, and sandboxed Windows `open_local_path` to `plugins/.data` with `\\?\` prefix stripping for `explorer.exe`.
- **Shutdown, Migrations & Sync Convergence**: Moved `SshManager` shutdown and `port_forwards` cleanup outside mutex locks, made SQLite `ALTER TABLE` migrations fail-closed on non-duplicate errors, and added `server_tag_links` tombstones with RFC3339 UTC timestamp normalization in `sync/merge.rs`.

## [v0.1.17] - 2026-12-22

### Changed
- **Hierarchical AI Agent Settings Subpages (macOS & Windows)**: Refactored the AI Agent settings panel into a macOS System Settings–style 3-level drill-down layout (Level 1 Overview with compact gateway/security controls and live summary rows → Level 2 Servers Exposure, Read-Only Databases, Plugin Capability Boundaries, Active Sessions & Audit, and MCP/CLI Setup with copy buttons → Level 3 per-target plugin policy editor with sticky save footer), plus capability-driven `supportsScopeAllowlist` / `supportsResourceDenylist` UI gating that hides Kubernetes Namespace and Secret controls for non-K8s plugins such as Docker.

### Fixed
- **Kubernetes Local Kubeconfig & GUI `kubectl` Resolution**: Resolved multi-context kubeconfig handling, GUI `kubectl` PATH lookup, and cluster configuration form modes (`6f56bc4`).

## [v0.1.16] - 2026-12-22

### Added
- **Official Kubernetes Plugin (`com.orbit.k8s`) & 4-Layer Scoped AI Agent MCP Capability Boundaries (Rust, macOS & Windows)**: Dual-mode K8s cluster access (`ssh_kubectl` borrowing saved Orbit SSH servers without exposing raw `orbit_exec` / `orbit_shell_open`, plus `local_kube` supporting `~/.kube/config`, Vault-encrypted inline kubeconfig, Bearer Token, and X.509 client-certificate mTLS Python HTTPS REST fallback when `kubectl` is absent), 4-tab L3 K8s console (`概览`, `工作负载`, `服务与配置`, `集群管理`), 12 dynamic `orbit_k8s_*` MCP tools (`orbit-mcp` & `orbit-cli tools|call`), and a 4-layer host-enforced policy engine (`plugin_agent_policies`: per-cluster default-deny toggle with live grant revocation, Namespace wildcard allowlist/denylist & cluster-scope escape prevention, `read_only` vs `write_with_approval` session write & per-call SHA-256 fingerprint `perCallHighRisk` approvals, and default-disabled `exec`/`delete`/`apply` + `Secret` read blocking & multi-document YAML manifest inspection). See [docs/k8s-plugin.md](docs/k8s-plugin.md).
- **Windows & macOS Workspace and 5-View Database Studio Parity**: Global right-click context menus (`ContextMenu.tsx`), pre-save `Test Connection` preserving stored secrets on edit for SSH & database dialogs, collapsible database table column accordions on both macOS and Windows, full 5-view Windows Database Studio (`对象`, `表数据`, `结构与索引`, `SQL 查询`, `ER 图`) with editable paginated grids, SFTP interactive breadcrumbs & `cd` bar, multiline terminal paste guard & close confirmation, live traffic statusbar, and plugin extension center popover.

### Changed
- **Unified Plugin Distribution via Online Registry & Local Directory Install**: Removed bundled local built-in plugin templates in favor of the GitHub plugin registry (`ibreez3/orbit-plugins`) and local directory/archive installation.

### Fixed
- **Windows Sidebar Tree Root, Asset Dialog, Titlebar Zoom, Broadcast Layout & Python Plugin Runtime**: Refined server tree root organization, asset dialog layout, titlebar zoom controls, broadcast command bar wrapping, and overflow layout, plus Windows UTF-8 (`PYTHONUTF8=1` / `PYTHONIOENCODING=utf-8`) stdio enforcement and `py -3` launcher fallback for process plugins.

## [v0.1.15] - 2026-12-21

### Added
- **Catppuccin 4-Flavor Full-UI Theme Suite & Bundled Maple Mono Font (macOS & Windows)**: Added full application UI + terminal theming for Catppuccin Latte, Frappé, Macchiato, and Mocha with Mauve accent (`#8839ef` / `#ca9ee6` / `#c6a0f6` / `#cba6f7`), bundled Maple Mono variable font with ligatures enabled by default in terminal and code editor surfaces, and a 4-card Catppuccin theme selector in Settings.
- **Server Multi-Tagging & Tag-Based Batch AI Agent Exposure (Rust, macOS & Windows)**: Added multi-tag assignment during Xshell/`~/.ssh/config` import, single-server editing, folder subtree context menus, and a dedicated bulk tagging dialog, plus tag/filter-driven batch AI Agent server authorization (`gateway_expose_batch` / `AgentExposureStore`).
- **OPP Plugin Host Extensions (Rust, macOS & Windows)**: Added per-plugin isolated data directories (`ORBIT_PLUGIN_DATA_DIR` / `initialize.dataDir`, cleaned on uninstall), reverse callbacks `host.servers.list` (`servers.read`), `host.sftp.upload` and `host.sftp.download` (`sftp.transfer`, confined to the plugin data dir), guarded `openPath`/`open_local_path` local report opening, `autoRefreshSec` panel polling, and full `form` field rendering (`text`, `number`, `textarea`, `select`, `boolean`, `file` with `multiple`/`extensions`).
- **Built-in JMeter Load Test Console (`com.orbit.jmeter`)**: Added an official built-in plugin for remote single-node and distributed (Master-Slave) non-GUI JMeter tests over SSH/SFTP, with environment checks, node group management, precheck/upload flow, live `summary =` progress refresh, `statistics.json` parsing, and one-click local HTML report pullback/opening. See [docs/jmeter-plugin.md](docs/jmeter-plugin.md).

### Fixed
- **Minimized-Window AI Approval Wakeup (Windows & macOS)**: Unminimized, surfaced, and requested user attention when an external AI Agent creates a new admission or write approval request while Orbit is minimized, cleared attention once no pending approvals remain, and refreshed approval UI on window visibility/focus.
- **Windows Workspace UI, Asset Sidebar Resize & Modal Fixes**: Made the asset sidebar splitter resizable and resolved 15 workspace UI, modal scrim, layout, and keyboard/focus bugs on Windows.
- **macOS Theme Resource Loading & CoreText Ligatures**: Loaded bundled `.orbit-theme` files from both `Themes/` and flat app bundle resources, and applied proper CoreText common-ligatures + contextual-alternates feature selectors so Maple Mono ligatures render cleanly.
- **Plugin Form Default Value Submission (macOS & Windows)**: Merged every field's `default` value into submitted form payloads even when untouched.

## [v0.1.14] - 2026-12-15

### Fixed
- **Windows Flashing Black Console Window (`CREATE_NO_WINDOW`)**: Applied `CREATE_NO_WINDOW` (`0x08000000`) to all background subprocess invocations (`curl`, `tar`, L2 plugin RPC processes, and `pg_dump`) on Windows and lazy-mounted the Plugins settings tab so opening Settings or running plugins/transfers never flashes a transient console window.

## [v0.1.13] - 2026-12-15

### Fixed
- **Windows `id_ed25519` & OpenSSH Private Key Authentication (`Session error: unknown error`)**: Enabled `ssh2/openssl-on-win32` in `orbit-rs` so Windows links against the vendored OpenSSL backend instead of WinCNG (which lacked Ed25519/ECDSA and `OPENSSH PRIVATE KEY` support), added UTF-8 BOM/CRLF key normalization and Windows `~\` path expansion, and surfaced clear diagnostics for proprietary Xshell `.pri` / PuTTY `.ppk` files.
- **Windows File Logging (`orbit.log`)**: Initialized daily rolling `tracing` log files (`orbit.log.YYYY-MM-DD`) inside `DesktopCore::new` under `%LOCALAPPDATA%\com.orbit.terminal.windows\` and included `orbit_core` and `orbit_windows` targets in default log filters.

## [v0.1.12] - 2026-12-15

### Added
- **Cross-Platform Xshell Session Import (macOS & Windows)**: Added native Xshell import support in `orbit-rs` (`preview_xshell_import`, `apply_xshell_import`, and C ABI exports) for Xshell `Sessions` folders, `.xsh` files (UTF-16LE/BE, UTF-8, GB18030/ANSI), and `.xts`/`.zip` export archives (pure-Rust Store/Deflate parser with OS-native GBK/GB18030 ZIP entry decoding), Xshell 8 `AuthMethodList` authentication detection, `~/.ssh` key auto-matching, and 3-level clamped nested folder hierarchy preservation across macOS `SshConfigImportSheet` and Windows `ImportDialog`.
- **Server Input Pre-Save Connection Check (`server.test_input`)**: Added backend `server.test_input` desktop action and a `测试连接` button inside the Windows server dialog footer to validate SSH/jump/proxy connectivity before saving.

### Changed
- **Windows UI Alignment with macOS**: Unified the double top header into a single 40px macOS-style `.global-toolbar` merging the tab strip, `+` menu, and compact quick-connect (`Ctrl K`), synchronized UI dark/light color scheme dynamically from terminal background luminance, added a collapsible `48px`/`245px` asset sidebar, redesigned theme swatch cards and 7px overlay scrollbars, and rebuilt `ServerDialog` with horizontal macOS-style form rows (`基本信息` / `连接` / `认证`), segmented auth/key-source controls, and a password visibility toggle.

## [v0.1.11] - 2026-12-09

### Added
- **Cross-Platform Plugin System — OPP v1.0 (macOS & Windows)**: Built a shared Rust `PluginHost` supporting L1 zero-code YAML declarative packs (highlights & command snippets), L2 out-of-process NDJSON JSON-RPC 2.0 plugins with reverse host callbacks (`host.secrets.get`, `host.storage.get|set`, `host.ssh.exec` with secret redaction, `host.ui.toast`), per-plugin AES-256-GCM encrypted Vault namespaces, idempotent cloud inventory sync (`inventory.sync`), and native L3 declarative UI panels on macOS SwiftUI and Windows React.
- **Online Plugin Marketplace & Custom Plugin Support (macOS & Windows)**: Connected Settings → Plugins to the official GitHub plugin registry (`https://github.com/ibreez3/orbit-plugins`) with live search, category filtering, version update badges, SHA-256 archive verification, pre-extraction Zip-Slip & symlink rejection, custom enterprise `registry.json` sources, direct GitHub/archive URL installation, and local folder/archive import.
- **Native Table Multi-Select & Bulk Actions + Responsive Widths**: Extended L3 declarative tables with header select-all checkboxes, row-level `selectable` protection, contextual bulk action toolbars with `{{count}}` confirmation interpolation, dynamic proportional column widths eliminating empty right-side voids when resizing the plugin drawer, and `•••` overflow menus for dense row actions.
- **Official Plugin Suite**: Shipped **Docker Workbench (`com.orbit.docker` v1.1.1)** covering containers (exec shell, logs, live log stream, inspect, stats, lifecycle & batch start/stop/restart/delete), images (pull, history, prune unused & batch delete), Compose v2/v1 projects, volumes/networks (batch delete with built-in network protection), and system disk usage/deep prune; plus **Aliyun ECS & Security Group**, **Tencent Cloud CVM**, and **Log Highlight & Snippet Pack**.
- **Plugin Documentation**: Added the comprehensive [Plugin Integration & Development Guide](docs/plugin-guide.md) and [OPP v1.0 Protocol Specification](docs/plugin-protocol.md), and updated `README.md` / `README_cn.md`.

### Fixed
- **Plugin Panel Switching Race Conditions (macOS & Windows)**: Isolated plugin panel view identity by composite `pluginId::panelId` key, added monotonic request-sequence guards, in-flight task cancellation, and document ownership verification so rapidly switching between plugins never leaks stale views across panels.

## [v0.1.10] - 2026-12-09

### Added
- **Redesigned Terminal AI Agent Workbench (macOS & Windows)**: Upgraded the AI assistant into a unified streaming Agent turn timeline featuring collapsible tool-call execution cards (with live status, duration, exit code, and expandable stdout/stderr drawers), reasoning-model thinking disclosure (`reasoning_content`), context-aware one-click diagnostic prompts, and inline command editing before approval.
- **Three-Tier Execution Permission Policies (macOS & Windows)**: Added persistent execution permission controls (`每次询问` / `自动审批` / `完全执行`) in both the AI composer toolbar and Settings, backed by a multi-segment shell command safety classifier that auto-approves read-only diagnostics while gating mutations and high-risk commands.
- **Native Block-Level Markdown & Formatted Code Cards (macOS & Windows)**: Built a dedicated Markdown renderer supporting headings, GFM tables, lists, blockquotes, syntax-highlighted fenced code blocks (including unclosed blocks during live streaming), and enlarged Copy / Insert / Run toolbars.

### Fixed
- **Isolated Command Execution & Zero Duplicate Output**: Replaced raw terminal scrollback scraping with isolated `agentExec` SSH channels (plus isolated local shell execution and marker-delimited temporary SSH fallback), eliminating stale screen pollution, truncated output, and repeated prior responses across multi-step Agent loops.
- **Markdown & Shell Formatting Glitches**: Fixed stripped code fences, single-tilde ranges (`0.01~0.02`, `5~15`) being misparsed as cross-line strikethrough, shell globs (`*`) turning into italics, and multiline `#` comments being flattened onto the same line as executable commands.

## [v0.1.9] - 2026-12-08

### Added
- **Multi-Session Broadcast Input & Command Assist Bar (macOS & Windows)**: Added real-time keystroke mirroring across selected terminal panes/tabs, a dedicated broadcast command bar with persistent fuzzy history and preset command suggestions, and an `@` remote file picker backed by the SFTP directory cache.
- **SFTP File Transfer Loop Upgrade (macOS & Windows)**: Added right/bottom dock placement toggle with resizable height, directory listing cache with silent background refresh, streaming `tar.gz` packed folder upload/download, recursive non-empty directory deletion, and live transfer speed telemetry in the transfer queue.
- **Four-Tab Operations Monitor & Network Diagnostics (macOS & Windows)**: Upgraded the Monitor workspace to four aligned tabs (`概览` / `进程` / `端口监听` / `网络诊断`) featuring all disk mount points, disk read/write I/O throughput, TCP established/listening counts, one-click copyable system info, interactive process `SIGTERM`/`SIGKILL`, listening port filtering & termination (`ss`/`netstat`), and remote `Ping`/`Traceroute` diagnostics with parsed latency/loss summaries.
- **Dynamic Snippet Parameters, Enhanced Code Editor & Proxy Support (macOS & Windows)**: Added `{{param:default}}` dynamic snippet parameter prompts with history and live preview, upgraded the remote text editor with line numbers, 10+ language syntax highlighting, collapsible structure outline, and 256KB read-only tail preview for >2MB files, and added full SOCKS5 & HTTP CONNECT proxy support (with encrypted credential storage).
- **Expanded Theme Library & Wallpaper Support (macOS & Windows)**: Expanded built-in terminal themes from 8 to 24, added Ghostty and iTerm2 (`.itermcolors`) theme import, and added terminal background wallpaper with dimming and blur controls.

### Fixed
- **macOS Terminal UX & Right Tool Rail**: Aligned the Ghostty-inspired 38px unified top bar with the terminal area, eliminated tab-switching lag, added native resize cursors (`↔`/`↕`) on split dividers and sidebars, redesigned the four-tab Monitor tables to eliminate header misalignment and column collisions, and fixed `SessionToolDockView` missing `TabState` observation that left right-rail shortcuts disabled after connecting.

## [v0.1.8] - 2026-12-08

### Added
- **Two-Level Grouped Settings Navigation (macOS & Windows)**: Reorganized settings into 5 structured groups (工作台, 连接与网络, AI 与 Agent, 扩展工具, 数据与系统), embedded app version and Sparkle update controls directly in macOS Settings (`关于`), and surfaced unified `-L / -R / -D` SSH tunnel management under `端口转发`.
- **Pin-to-Dock Tool Drawer**: Wired the floating tool card Pin action to toggle between a floating overlay and a full-height docked side panel next to the terminal, with click-to-toggle on the right tool dock.
- **Home & Asset Sidebar Synchronization**: Added live switching between `最近连接`, `全部服务器`, and active tag views on the Home canvas, inline connection status badges, a direct `+` Add Server button in the sidebar header, and clearer primary/secondary Home action hierarchy.

### Fixed
- **Settings Card Layout & Alignment**: Fixed `SettingsGroup` splitting multi-child sections into separate gray cards, aligned AI Assistant switches and input widths, standardized pane headers, and fixed copy/contrast issues across Settings.
- **Right Dock, Floating Overlays & Monitor Accuracy**: Replaced the dark-gray right rail in Light Mode with a semantic surface, unified Chinese overlay titles/tooltips, removed duplicate inner headers and dead Expand buttons, tightened Tab Bar pills, skipped virtual container NICs (`docker*`, `veth*`, `br-*`, etc.) in Linux monitor fallback, and added live byte-delta network throughput + localized uptime in the Monitor overlay.

## [v0.1.7] - 2026-12-07

### Added
- **AI / Agent Secret Auto-Redaction**: Automatic deterministic redaction (`PemPrivateKey`, `UrlCredentials`, `BearerAuth`, `KnownApiToken`, `SensitiveKv`) across streaming Agent jobs, persistent shells, read-only database Agent queries, and built-in AI chat on macOS and Windows, with redaction audit counts and opt-out warning dialogs.
- **`~/.ssh/config` Host & Jump-Host Import**: Two-step Preview → Apply importer supporting First-Match-Wins evaluation, safe recursive `Include`, wildcard/negation patterns, `IdentityFile` probing, and multi-hop `ProxyJump` dependency linking without overwriting existing secrets.
- **OSC 7 Directory Sync & Native SFTP Safe Remote Editor**: Real-time terminal `OSC 7` directory following in the SFTP drawer, plus a native `ssh2::Sftp` text editor with SHA-256 conflict detection, permission-preserving atomic save, multi-window editing (macOS), line numbers, find/replace, and go-to-line.
- **Dynamic SOCKS5 (`-D`) & Remote (`-R`) Port Forwarding**: SQLite-persisted `-L`/`-R`/`-D` tunnel rules with RFC 1928 loopback-only SOCKS5 proxy, live connection/byte telemetry, `FollowSession` lifecycle cleanup, and a session-scoped tunnel dock panel on macOS & Windows.
- **Encrypted Offline Backup & WebDAV / S3 Cross-Device Sync**: Portable `.hostwrenbak` encrypted vault (`ORBSYNC1`, PBKDF2-HMAC-SHA256 600k + AES-256-GCM with AAD) and cross-device WebDAV / AWS S3 SigV4 sync with monotonic LWW + 90-day tombstone merging.

### Changed
- Aligned local DMG packaging scripts (`Makefile`, `scripts/build-dmg.sh`) and user documentation with `Hostwren.app` and file-backed `orbit.key` credential storage.

## [v0.0.14] - 2026-11-12

### Added
- Store the credential encryption key in macOS Keychain; transactionally migrate legacy credentials, encrypt saved AI API keys, and preserve original data on migration or Keychain failures.
- Add persistent SFTP transfer queues with cancellation, retry, explicit overwrite confirmation, and staged atomic replacement.
- Redesign full and compact SFTP views with a shared file browser, filtering, and actionable transfer status.
- Verify SSH host keys before authentication for direct connections, jump hosts, and tunneled targets. Persist trust by host and port, require explicit first-use approval, and show old/new SHA256 fingerprints with a second confirmation for key replacement. Existing server configurations remain compatible; trust approval requires a manual connection retry.

### Fixed
- Clean up jump-host proxy threads when target verification or authentication fails.

## [v0.0.13] - 2026-11-11

### Added
- Standalone About Orbit window with version, update status, last check time, automatic check preference, and embedded release notes.
- Immediate update checks at launch when automatic checking is enabled; installation still requires user confirmation.

### Changed
- Upgrade SwiftTerm to exact 1.99.3 for native TUI mouse handling, streaming selection and inline IME composition; builds require Xcode 27.2+.
- Disable keyword highlighting, error detection and `! ` AI interception while alternate-screen or mouse-tracking applications are active. Plain shell behavior is preserved.
- Require Command-click to open links in TUI applications. Font changes wait until the TUI exits; real window resizes still clear selections in SwiftTerm.
- Keep Metal rendering opt-in while the visual matrix is validated: it is off by default and can be enabled with `terminalUseMetal` or `ORBIT_TERMINAL_METAL=1`; failures fall back to CoreGraphics.
- Only stable `vX.Y.Z` tags publish the default signed appcast; preview releases stay outside the stable channel.
- Preview releases update a separate `docs/appcast-preview.xml` for local verification; the default stable feed is unchanged.
- Stable release notes are required and embedded as Markdown in the appcast.
- Require signed Sparkle feeds and verify update archives before extraction.

### Fixed
- Reset terminal modes when starting or reconnecting a session, so a TUI that exits without restoring the alternate screen or mouse tracking cannot leak those modes into the new shell.
- Forward wheel, right-click, and middle-click input to full-screen TUI applications, keep selections alive during streaming output, and copy a selection only once.
- Show inline IME pre-edit text for Chinese, Japanese, Korean, and other composed input.
- Avoid redundant font resets and window-size changes when unrelated SwiftUI state updates; settings now apply only the fields that changed.
- Show error banners only for the active tab and focused pane, including split-pane layouts.
- Use installed Nerd Fonts as fallbacks for missing terminal prompt icons while preserving the selected text font.
- Reject reused or decreasing build numbers across releases and prevent appcast rollback, while allowing same-tag publishing retries.
- Avoid missed update prompts caused by the default check interval during short app sessions.
- Preserve normal no-update status instead of treating Sparkle's no-update callback as a failure.

## [v0.0.11] - 2026-11-10

### Added
- Local AI Agent gateway: `orbit-mcp` (MCP bridge) and `orbit-cli` let Claude Code, Codex, and other local agents use selected servers without receiving SSH credentials.
- Per-server AI exposure, session admission approval, a read/write command guard, session-scoped write grants, session revocation, job polling with incremental output, persistent shells, and an audit log.
- AI Agent settings pane showing gateway status, exposed servers, active sessions, and recent activity.
- `docs/agent-mcp-setup.md` with setup instructions for Claude Code, Codex, and CLI-only agents.

### Fixed
- MCP stdio initialization no longer stalls before the first tool call.

## [v0.0.10-pre] - 2026-11-09

### Changed
- Redesigned the Add Server dialog around a consistent two-column form: aligned labels and fields, grouped basic/connection/authentication sections, segmented pickers for jump host and authentication source/method, inline tag chips, and a clear test/cancel/save footer.
- The dialog now expands for private-key authentication so the key editor and passphrase stay visible, and it supports Return to save and Escape to cancel.

## [v0.0.9-pre] - 2026-11-09

### Changed
- Rotated the Sparkle EdDSA update signing key and enabled signed DMG and appcast publishing in the release workflow.
- Existing installations need one manual install of this build; automatic updates resume after that.

## [v0.0.8-pre] - 2026-11-08

### Fixed
- Splitting a local terminal now opens a second local shell pane instead of failing with an SSH channel error; each pane keeps its own shell, and closing a pane or tab terminates only its shell.
- The workspace window supports the standard title-bar behaviors again: double-clicking the title bar or an empty part of the global bar zooms the window (or minimizes it, following the system double-click preference), and the window can be dragged by its title bar.
- The settings window is resizable and supports title-bar double-click zoom.
- Every control in the settings window now takes effect: SSH timeout, keepalive, auto-reconnect interval, AI enable gating, all customizable keybindings, database query timeout and auto-`LIMIT`, custom theme selection, window background blur, and the select-to-copy default.
- Settings that change live UI state (AI dock availability, keybinding rows, status-bar shortcut hints) refresh immediately instead of waiting for an unrelated redraw.
- Keybinding rows are now clickable across the full row, and key recording no longer depends on which control owns keyboard focus.
- Removed the non-functional Metal GPU renderer toggle.

## [v0.0.7-pre] - 2026-11-08

### Added
- Server-first homepage with a single quick-connect input, recent connections, and compact secondary actions.
- Server folders up to three levels, multi-tag classification, drag-and-drop organization, and tag filtering.
- Temporary SSH connections with inline authentication and optional promotion into saved assets.
- Command palette on `⌘⇧P`; quick connect on `⌘K`; resizable and collapsible asset sidebar.
- Connection attempt and result metadata persisted by the Rust core.
- XCTest unit suite, XCUITest UI suite, and environment-gated real-server smoke tests.

### Changed
- Spotlight is now a command-only palette; server search lives in the global input.
- Server organization uses folder and tag tables with transactional legacy group migration.
- Window minimum size is 1024×640; the right tool dock keeps its 52pt width.

### Fixed
- Reconnect for saved, temporary, and local terminals, including split-pane teardown and orphan session cleanup.
- Temporary connection panel layout collapse, port formatting, focus restoration, and `Esc` priority.
- Quick terminal input routing, `Ctrl+\`` hotkey under IME, and menu entry.
- Status bar session count and database dock entry.
- SSH TCP and handshake timeouts; proxy bind failures return errors instead of panicking.
- Partial server updates no longer wipe omitted credentials.
- Monitor process CPU/memory parsing and SFTP percent escaping.
- User-facing API error text no longer exposes internal error codes.

## [v0.0.6-pre] - 2026-07-02

### Added
- Settings controls for SSH timeouts, reconnect behavior, monitor refresh, database defaults, keybinding recording, config import/export, and SFTP drag-and-drop uploads.
- Snippet template variables for host, user, port, server name, and group.
- Batch command execution with concurrency, timeout, cancellation, and result status.
- Local port forwarding rules backed by SSH tunnel start/stop APIs.

### Changed
- Split the previous monolithic AppState into focused state objects to reduce SwiftUI recomputation.
- Optimized SSH terminal hot paths with O(1) channel lookup, larger read buffers, batched terminal pumping, and lower idle CPU usage.
- Improved keyword highlighting with prefilters before UTF-8 decoding and regex injection.
- Reduced terminal settings, JSON decoding, connection-pool, SFTP, and terminal cache overhead.
- Updated packaging for Apple Silicon preview builds with consistent macOS deployment target and entitlement checks.

### Fixed
- Preserved required network and file entitlements in generated Xcode projects.
- Improved SSH error reporting for failed connection/channel setup paths.
- Reduced SFTP/exec connection-pool reference leaks by using scoped leases.

## [v0.0.5-pre.2] - 2026-07-01

### Added
- Docker management panel for remote servers over the existing Orbit SSH connection.
- Container list with status, image, CPU, memory, ports, metadata, and search.
- Container lifecycle actions: start, stop, restart, and remove.
- One-click streaming terminal actions for `docker exec -it` shell access and `docker logs -f`.
- Docker log loading with keyword filtering and matched-line counts.

### Changed
- Docker tabs now preserve their current view state when switching between tabs.
- Docker refresh keeps the previous container list visible while new data is loading.
- Docker panel state is cleaned up when its tab or parent server is removed.

### Added
- Spotlight command palette (⌘K) for quick server/database access
- Safari-style tab bar with connection status indicators
- SFTP bottom drawer with dual-pane local/remote file browsing
- Database 3-panel view (tables / SQL editor / results)
- Theme system with 8 built-in themes (Dark, Light, Nord, Dracula, Catppuccin Mocha, Gruvbox Dark, Solarized Dark, Tokyo Night)
- Quick Terminal (Ctrl+`) — floating dropdown terminal
- Local shell support (no SSH required)
- Terminal split panes (⌘D / ⌘⇧D) with draggable dividers
- Multi-line paste protection (confirms when >3 lines)
- Settings panel with font, cursor, theme, scrollback, and keybinding display
- Configurable scrollback buffer (1K–50K lines, default 10K)
- Enhanced font ligatures (liga + dlig + calt) for programming fonts
- Frame-batched terminal output for better rendering throughput
- Key binding configuration model with JSON persistence
- Server monitoring with CPU, memory, disk, and process charts
- SSH jump host (bastion) support
- AES-256-GCM encrypted credential storage

### Known limitations
- Database panel uses mock data (backend integration pending)
- Metal GPU rendering temporarily disabled (SwiftTerm compatibility)
- Monitoring scripts require Linux server (macOS/BSD not supported)
- Application is unsigned — requires right-click → Open or `xattr -cr` on first launch
- macOS 13.0 minimum deployment target
