# Hostwren Plugin Protocol (OPP v1.0) & External Integration Standard

Hostwren provides a cross-platform, Rust-hosted plugin architecture (`orbit-rs/src/plugins`) shared identically by **macOS (SwiftUI)** and **Windows (Tauri/React)**. Plugins are written once in any language (or declaratively in YAML/JSON) and run with process isolation, least-privilege permissions, and namespace-isolated encrypted secret storage.

## 1. Architecture Overview

Hostwren supports three progressive extension layers:

1. **Layer 1 (Declarative Extensions)**: Zero-code packages (`manifest.yaml` or `manifest.json`) contributing themes, snippet packs, terminal keyword highlights, and output triggers.
2. **Layer 2 (Out-of-Process JSON-RPC 2.0 Plugins)**: Any executable or script (Python, Node.js, Go, Rust, Shell) communicating with `orbit-rs` over stdio NDJSON (`\n`-delimited JSON-RPC 2.0). Logs go to `stderr`.
3. **Layer 3 (Declarative UI Schema)**: Plugins return a platform-neutral JSON UI tree (`stats_row`, `table`, `key_value`, `form`, `action_bar`, `markdown`, `code_block`, `section`, `badge`, `empty_state`), rendered natively in SwiftUI on macOS and React on Windows.

## 2. Plugin Directory Layout

Plugins live under the Hostwren application data directory:
- macOS: `~/Library/Application Support/orbit/plugins/<plugin-id>/`
- Windows: `%APPDATA%\orbit\plugins\<plugin-id>\`

```text
com.example.my-plugin/
├── manifest.yaml        # or manifest.json (required)
├── bin/
│   └── main.py          # executable/script for runtime.type = process
└── README.md
```

## 3. Manifest Specification (`manifest.yaml` / `manifest.json`)

```yaml
apiVersion: orbit.plugin/v1
id: com.orbit.aliyun
name: 阿里云 ECS 与安全组
version: 1.0.0
minOrbitVersion: 0.1.10
author: Hostwren Official
description: 同步阿里云 ECS 实例到左侧资产树，并在右侧面板管理实例与安全组放行
runtime:
  type: process           # declarative | process
  command: python3
  args: ["bin/main.py"]
  timeoutMs: 15000
configSchema:
  - key: authMode
    label: 认证方式
    type: select          # text | select | boolean | number
    default: access_key
    options:
      - label: Hostwren Vault AccessKey
        value: access_key
      - label: 本机 ~/.aliyun/config.json
        value: cli_profile
  - key: regions
    label: 同步地域（逗号分隔）
    type: text
    default: cn-hangzhou,cn-shanghai
secrets:
  - key: accessKeyId
    label: AccessKey ID
  - key: accessKeySecret
    label: AccessKey Secret
permissions:
  - inventory.provide
  - panel.render
  - ai.tool
  - network
contributes:
  inventoryProvider:
    id: aliyun-ecs
    title: 阿里云 ECS
    icon: cloud
  panels:
    - id: aliyun-inspector
      title: 阿里云管理
      icon: cloud
      location: right_dock
      scope: any          # any | ssh_session
  commands:
    - id: aliyun.allowMyIp
      title: 阿里云：一键放行本机公网 IP 到安全组
      risk: write         # read | write | high_risk
  aiTools:
    - id: aliyun.describeInstance
      description: 查询当前主机在阿里云的规格、状态与安全组规则
      mode: read
  highlights:
    - id: aliyun-err
      pattern: "InvalidAccessKeyId|Throttling"
      colorHex: "#FF5252"
  snippets:
    - name: 查看阿里云实例元数据
      command: curl -s http://100.100.100.200/latest/meta-data/instance-id
      tags: ["aliyun", "metadata"]
```

### 3.1 AI Policy & Dynamic MCP Schema (`contributes.aiPolicy` / `contributes.aiTools`)

Backward-compatible optional fields under `orbit.plugin/v1`:

- `contributes.aiPolicy`: declares `targetLabel`, `scopeLabel`, `supportsTargets`, `supportsScopeAllowlist`, `supportsResourceDenylist`, `defaultAllowedScopes`, `defaultDeniedScopes`, `defaultDeniedReadResources`, `defaultDeniedWriteResources`, `defaultDisabledTools`.
- `contributes.aiTools[]`: supports `mcpName`, `title`, `description`, `mode` (`read | write | high_risk`), `defaultEnabled`, `inputSchema` (JSON Schema), and `policyBindings` (`isListTargets`, `targetParam`, `scopeParam`, `allScopesParam`, `requiresScope`, `clusterScoped`, `resourceKindParam`, `fixedResourceKind`, `manifestParam`, `actionParam`, `readActions`).
- Hosts merge exposed plugin tools dynamically via `list_tools` into `tools/list`, hiding disabled tools and enforcing target exposure, namespace allow/denylist, access mode tiering, resource alias normalization, and multi-document YAML inspection before invoking `ai.invokeTool`.

## 4. JSON-RPC 2.0 Wire Protocol (stdio NDJSON)

Every message is a single UTF-8 JSON line terminated by `\n`.

### 4.1 Handshake

Host sends `initialize` after spawning the plugin process:

```json
{"jsonrpc":"2.0","id":"init","method":"initialize","params":{"protocolVersion":"1.0","pluginId":"com.orbit.aliyun","dataDir":"/path/to/plugins/.data/com.orbit.aliyun","config":{"regions":"cn-hangzhou"}}}
```

Plugin responds:

```json
{"jsonrpc":"2.0","id":"init","result":{"ok":true}}
```

### 4.2 Host -> Plugin Methods

- `inventory.sync`: Returns `{ "folders": [...], "servers": [...] }`. Hostwren upserts external assets under the provider namespace while preserving local user bindings (`credential_group_id`, `jump_server_id`, proxy overrides).
- `connection.resolve`: Given `{ "externalId", "metadata" }`, resolves dynamic host/port/jump/ephemeral credential or local tunnel endpoint.
- `panel.render`: Given `{ "panelId", "sessionContext" }`, returns a Layer 3 UI document `{ "title", "subtitle?", "refreshAction?", "autoRefreshSec?", "blocks": [...] }`.
  - When `autoRefreshSec >= 3`, hosts automatically re-invoke `panel.render` after that delay (cancelled on panel switch, unmount, or while a confirmation prompt is open).
- `panel.action`: Given `{ "panelId", "actionId", "payload", "sessionContext" }`, executes the action and returns `{ "toast"?: {...}, "panel"?: {...}, "insertCommand"?: "...", "openPath"?: "..." }`.
  - `openPath`: Absolute path to a regular file inside the plugin's isolated `dataDir` (`ORBIT_PLUGIN_DATA_DIR`, i.e., `<pluginsDir>/.data/<pluginId>/`). Hosts reject and strip any path outside `dataDir` (or symlinks resolving outside it) and emit an error toast.
- `command.execute`: Invoked from the command palette (`Cmd+K`).
- `sftp.action`: Invoked from SFTP context actions.
- `ai.listTargets`: Returns `{ "targets": [{ "id", "name", "mode?", "subtitle?", "serverId?", "knownScopes": [...] }] }` so Hostwren hosts can render per-target AI Agent policy controls.
- `ai.invokeTool`: Invoked by Hostwren AI Agent after passing the host 6-gate policy engine. Receives `{ "toolId", "mcpName", "arguments", "policyContext" }`; host enforces output truncation (`256 KiB`) and `redact_text` redaction.

### 4.3 Plugin -> Host Callbacks

While handling any request, a plugin may send JSON-RPC requests back to the host on `stdout` and read the host response on `stdin`:

- `host.secrets.get`: `{ "key": "accessKeySecret" }` — returns `{ "value": "..." }` strictly scoped to this plugin's encrypted Vault namespace.
- `host.secrets.set` / `host.secrets.delete`: `{ "key": "...", "value": "..." }` — stores or deletes encrypted secrets strictly within this plugin's Vault namespace (empty `value` deletes the key).
- `host.storage.get` / `host.storage.set`: Plugin-scoped KV persistence.
- `host.servers.list`: `{}` — requires `servers.read` permission; returns `{ "servers": [{ "id", "name", "host", "port", "username", "groupName" }] }` without any password, private key, or passphrase fields.
- `host.sftp.upload`: `{ "serverId": "...", "localPath": "...", "remotePath": "...", "overwrite"?: true }` — requires `sftp.transfer` permission; `localPath` must be an absolute path to an existing regular file, `remotePath` must start with `/` without NUL/newlines. Returns `{ "ok": true, "bytes": N }`.
- `host.sftp.download`: `{ "serverId": "...", "remotePath": "...", "localSubdir": "...", "directory"?: false }` — requires `sftp.transfer` permission; `remotePath` must be an absolute POSIX path and `localSubdir` must be a relative path containing only normal components (no `..`, root, prefix, backslashes, or control characters). Downloads into `<dataDir>/<localSubdir>/<basename>` (never outside `dataDir`) and returns `{ "localPath": "..." }`.
- `host.ssh.exec`: `{ "serverId": "...", "command": "..." }` — requires `ssh.exec` permission; executes via `orbit-rs` isolated `agentExec` with automatic secret redaction.
- `host.ui.toast`: `{ "level": "info|success|warning|error", "message": "..." }`.

Each plugin process also receives its isolated persistent data directory via both `initialize.params.dataDir` and the `ORBIT_PLUGIN_DATA_DIR` environment variable.

## 5. Layer 3 Declarative UI Schema

Supported block types in `panel.blocks`:

- `stats_row`: `{ "type": "stats_row", "items": [{ "label", "value", "tone"?: "default|success|warning|danger" }] }`
- `action_bar`: `{ "type": "action_bar", "actions": [{ "id", "label", "style"?: "primary|secondary|danger", "payload"?: {}, "confirm"?: { "title", "message" } }] }`
- `table`: `{ "type": "table", "title"?, "searchable"?: true, "columns": [{ "key", "title" }], "rows": [{ "id", "cells": {...}, "rowActions"?: [...] }] }`
- `key_value`: `{ "type": "key_value", "title"?, "items": [{ "key", "value", "mono"?: true }] }`
- `markdown`: `{ "type": "markdown", "content": "..." }`
- `code_block`: `{ "type": "code_block", "title"?, "language": "bash", "code": "..." }`
- `table`: `{ "type": "table", "title"?, "searchable"?: true, "columns": [{ "key", "title" }], "bulkActions"?: [{ "id", "label", "style"?, "confirm"?: { "title", "message" } }], "rows": [{ "id", "cells": {...}, "rowActions"?: [...], "selectable"?: true }] }`
  - When `bulkActions` is non-empty, hosts render header select-all and per-row checkboxes (respecting `selectable: false`), display a contextual bulk action bar when `>= 1` rows are checked, substitute `{{count}}` in `confirm` prompts, and pass `{"ids": [...], "count": N}` in `panel.action` payload.
- `form`: `{ "type": "form", "title"?, "submitAction": "...", "submitLabel": "提交", "fields": [{ "key", "label", "type": "text|number|textarea|select|boolean|file", "default"?, "placeholder"?, "options"?: [{ "label", "value" }], "multiple"?: false, "extensions"?: ["jmx"] }] }`
  - All field values are submitted as strings (booleans as `"true"`/`"false"`, multi-file selections joined by `\n`), and hosts merge every field's `default` into the submitted payload even if the user did not edit that field.
- `empty_state`: `{ "type": "empty_state", "title", "message", "action"?: {...} }`

## 6. Online Plugin Registry (`registry.json`) & Installation Security

1. **Default Official Registry**: `https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json` (source repo: `https://github.com/ibreez3/orbit-plugins`). Users and enterprise teams can register additional custom `registry.json` URLs or install directly from GitHub repo links, `.tar.gz`/`.zip` URLs, or local folders.
2. **Registry Entry Schema**:
   ```json
   {
     "schemaVersion": 1,
     "registryName": "Hostwren Official Plugins",
     "updatedAt": "2026-12-09T00:00:00Z",
     "plugins": [
       {
         "id": "com.orbit.docker",
         "name": "Docker 容器管理",
         "version": "1.1.1",
         "minOrbitVersion": "0.1.10",
         "author": "Hostwren Official",
         "category": "容器与运维",
         "runtimeType": "process",
         "description": "...",
         "icon": "shippingbox",
         "homepage": "https://github.com/ibreez3/orbit-plugins/tree/main/plugins/com.orbit.docker",
         "permissions": ["ssh.exec", "panel.render", "ai.tool"],
         "downloadUrl": "https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/dist/com.orbit.docker-1.1.1.tar.gz",
         "sha256": "<64-char-hex>",
         "size": 7800,
         "official": true
       }
     ]
   }
   ```
3. **Host Verification Pipeline**: Every remote archive installation enforces size caps (50 MB), mandatory SHA-256 verification when provided by a registry, pre-extraction Zip-Slip / absolute-path rejection, post-extraction recursive symlink rejection, `manifest.yaml` validation, and atomic swap preserving existing user config and encrypted Vault secrets.

## 7. External Platform Integration Standards

1. **Cloud Compute (Aliyun ECS / Tencent CVM / AWS EC2)**: Implement `inventory.sync` to map `Region -> Folder`, cloud tags -> Hostwren `Tag`, and instance metadata -> `ExternalAsset`; implement `panel.render` + `panel.action` for one-click security group IP allowlisting and instance lifecycle actions.
2. **Cloud-Native Access & Bastions (SSM / TAT / OOS / JumpServer / Tailscale)**: Implement `connection.resolve` to supply ephemeral SSH keys, local forwarded tunnels, or bastion targets without static passwords.
3. **Cloud Object Storage (OSS / COS / S3)**: Implement `sftp.action` to accelerate large-file relay through cloud intranet URLs.
4. **Containers & AI Joint Diagnostics (Docker / Kubernetes / CloudMonitor)**: Implement `panel.render` using `host.ssh.exec` and expose read-only `aiTools` so Hostwren AI Agent correlates OS metrics with cloud infrastructure state.

For a practical step-by-step tutorial, see [docs/plugin-guide.md](plugin-guide.md).

## 8. OPP v1.1 Workbench Extension (Backward Compatible)

OPP v1.1 extends v1.0 for full-width interactive workbenches (e.g. `com.orbit.testing`) while preserving full compatibility with `orbit.plugin/v1`:

- `apiVersion`: accepts `orbit.plugin/v1` and `orbit.plugin/v1.1`.
- `runtime.lifecycle`: `"oneshot"` (default) or `"daemon"` (keeps a persistent stdio JSON-RPC subprocess alive across calls; cleanly stopped on disable, config save, upgrade, uninstall, or app shutdown).
- `contributes.panels[].location`: `"right_dock"` (default) or `"workspace_tab"` (full-width center workspace tab kept alive across tab switches). **Platform status**: `workspace_tab` is currently implemented on **macOS** only; Windows hosts currently render panels in the declarative drawer (`right_dock`).
- `contributes.panels[].renderer`: `"declarative"` (default) or `"webview"` (sandboxed local bundle served via `orbit-plugin://<plugin-id>/<entry>`, with strict path-traversal protection and injected `window.orbit` RPC + theme CSS variables). **Platform status**: `webview` is currently implemented on **macOS** only; Windows hosts currently support `declarative` panels only.
- `contributes.panels[].entry`: relative path inside the plugin directory (required when `renderer: "webview"`, no `..` or absolute paths).
- Permission `ssh.tunnel` + host callback `host.tunnel.socks5`: requests `{ "serverId": "<id>" }` and returns `{ "host": "127.0.0.1", "port": <ephemeral>, "tunnelId": "<id>" }` reusing Hostwren's SSH / jump-host `TunnelRegistry`. Ephemeral plugin tunnels are scoped to `plugin:<plugin-id>` and automatically stopped when the plugin is disabled, uninstalled, or Hostwren shuts down. `host.tunnel.socks5` is only enabled on interactive plugin calls (`plugins.call`); AI Agent paths (`ai.listTargets` / `ai.invokeTool`) do not support tunnels.
- Permission validation & clipboard permissions: `manifest.yaml` `permissions` entries are validated against known permissions (`inventory.provide`, `panel.render`, `ai.tool`, `network`, `servers.read`, `sftp.transfer`, `ssh.exec`, `ssh.tunnel`, `clipboard.read`, `clipboard.write`, each optionally scoped with `:scope`). Wildcard `*` and unknown permissions are rejected. In the WebView bridge, `window.orbit.copyText(text)` requires `clipboard.write` and `window.orbit.readClipboard()` requires `clipboard.read`; undeclared calls are rejected with `ok = false`.
- `com.orbit.testing` JS script sandbox platform differences:
  - **macOS**: uses the system `JavaScriptCore.framework` with a dedicated `JSContextGroup` per execution and `JSContextGroupSetExecutionTimeLimit` watchdog (no external runtime required).
  - **Non-macOS (Windows / Linux)**: requires `node` (>= 16) on `PATH`. Scripts execute inside `node:vm` (`vm.runInNewContext`) with a null-prototype whitelist sandbox exposing only `inputs`, `env`, `nodes`, `crypto`, `uuid`, `btoa`, `atob`, and `console` (so `require`, `process`, `module`, `Buffer`, and `global` are unavailable) plus VM `timeout` and Rust-side `Child` `kill` + `wait` enforcement. Minor JSC vs V8 runtime differences may exist, and `node:vm` is an isolation boundary for user scripts rather than a hard OS sandbox against adversarial code.
