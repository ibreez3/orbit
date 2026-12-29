# Hostwren 插件接入与开发手册 (OPP v1.0)

本文档面向两类读者：
- **终端与运维用户**：如何通过在线插件市场安装/更新官方与社区插件、对接阿里云/腾讯云/Docker，以及接入团队内部私有插件源。
- **插件开发者与平台团队**：如何基于 **Orbit Plugin Protocol (OPP v1.0)** 快速开发 L1 零代码插件或 L2 进程外插件，并通过本地导入、GitHub 链接或 `ibreez3/orbit-plugins` 市场分发给 macOS 与 Windows 双端用户。

> 协议字段与完整 JSON-RPC 2.0 契约请同时参阅 [docs/plugin-protocol.md](plugin-protocol.md)。

---

## 1. 架构与核心优势

Hostwren 插件体系运行在共享的 Rust 核心（`orbit-rs`）中，**一次开发即可同时在 macOS（SwiftUI）和 Windows（Tauri + React）原生运行**：

| 层次 | 能力说明 | 适用场景 |
| :--- | :--- | :--- |
| **L1 声明式插件** | 仅需一个 `manifest.yaml`，无需任何代码或运行时 | 终端日志关键词高亮规则、团队高频排障命令片段包 |
| **L2 进程外插件** | 独立子进程通过 `stdin`/`stdout` NDJSON JSON-RPC 2.0 通信（支持 Python / Node.js / Go / Rust 任意语言） | Docker 管理、阿里云 ECS、腾讯云 CVM、K8s、CMDB、内网堡垒机对接 |
| **L3 声明式 UI** | 插件返回结构化 JSON 块（`stats_row`、`action_bar`、`table` 含多选与 `bulkActions`、`key_value`、`code_block`、`form`、`markdown`、`empty_state`），由客户端原生渲染 | 零前端代码即可呈现高颜值交互式运维抽屉面板 |

### 安全隔离机制
1. **凭据隔离**：插件声明的 `secrets` 全部使用 AES-256-GCM 独立加密存放在 Hostwren Vault，按 `plugin_id` 命名空间隔离，无法跨插件读取。
2. **最小权限声明**：插件必须在 `manifest.yaml` 中显式声明 `permissions`（如 `ssh.exec`、`inventory.provide`、`panel.render`、`network`），宿主在反向回调时逐项校验。
3. **在线安装安全流水线**：从在线市场安装时强制执行 **SHA-256 完整性校验**、**解压前路径穿越检查（防 Zip-Slip）**、**递归拒绝符号链接** 与 **`manifest.yaml` 预校验**；升级时自动保留已有配置与 Vault 加密凭据。

---

## 2. 用户快速接入指南

打开 **设置 → 插件**，你会看到三个标签页（macOS）或功能分区（Windows）：

### 2.1 在线插件市场（官方集合）
Hostwren 默认连接 GitHub 官方插件集合仓库：
- 仓库地址：https://github.com/ibreez3/orbit-plugins
- 索引地址：`https://raw.githubusercontent.com/ibreez3/orbit-plugins/main/registry.json`

官方插件市场标杆插件（全部托管于 `ibreez3/orbit-plugins`，客户端本地不内置插件）：
- **Docker 容器管理 (`com.orbit.docker`)**：基于当前 SSH 会话一站式管理远程 Docker 容器（进终端、日志、实时日志流、Inspect 详情、Stats 快照、启停/重启/删除与多选批量操作）、镜像（拉取、层历史、清理未使用镜像、批量删除）、Compose 编排（兼容 v2/v1）、数据卷/网络（批量删除且自动保护内置网络）与磁盘空间清理（`docker system df` + 一键深度清理）。
- **阿里云 ECS 与安全组 (`com.orbit.aliyun`)**：同步阿里云 ECS 到左侧资产树（Region 映射文件夹、云标签映射 Tag），支持复用 `~/.aliyun/config.json` 或 Vault AK/SK，支持一键放行本机公网 IP 到安全组与实例重启。
- **腾讯云 CVM 与安全组 (`com.orbit.tencent`)**：原生 `TC3-HMAC-SHA256` 签名（零第三方 Python 依赖），支持同步 CVM 实例到资产树与生命周期操作。
- **JMeter 压测控制台 (`com.orbit.jmeter`)**：通过 SSH/SFTP 编排单机与分布式（Master-Slave）JMeter 非 GUI 压测，支持实时进度刷新与一键拉回本地打开 HTML 报告（详见 [docs/jmeter-plugin.md](jmeter-plugin.md)）。
- **日志高亮与排查片段包 (`com.orbit.log-pack`)**：L1 纯 YAML 零代码插件，自动注入错误/警告高亮与常用排障命令片段。

当官方或社区发布新版本时，在线市场与已安装列表会自动展示 **「更新至 vX.Y.Z」** 按钮，一键在线热更新，无需升级 Hostwren 主程序。

### 2.2 右侧工具栏入口
- 已安装并启用的面板类插件可在插件卡片中点击 **「固定右侧栏」**（最多固定 4 个快捷图标）。
- 其余未固定插件可在右侧工具栏底部的 **`🧩 插件扩展中心`** 弹出菜单中随时打开。

### 2.3 安装第三方自定义插件（三种方式）
1. **从 GitHub 仓库或压缩包 URL 直装**：
   在 **自定义与源** 中粘贴任意 GitHub 仓库链接（如 `https://github.com/alice/orbit-plugin-k8s`，自动拉取 `main`/`master` 源码归档并识别单层根目录）或 `.tar.gz` / `.zip` 直链即可安装。
2. **从本地目录或压缩包导入（适合开发调试）**：
   直接选择包含 `manifest.yaml` 的本地插件文件夹或 `.tar.gz` / `.zip` 压缩包，Hostwren 会校验后原子复制到插件目录并立即生效。
3. **添加企业内网 / 团队私有插件源**：
   团队可以部署自己的 `registry.json`（格式见第 6 节），在 **自定义与源 → 在线插件市场源** 中添加名称与 URL，即可与官方源合并展示和推送更新。

本地插件安装路径：
- **macOS**：`~/Library/Application Support/orbit/plugins/`
- **Windows**：`%APPDATA%\orbit\plugins\`

---

## 3. 5 分钟开发 L1 零代码插件

创建一个目录（目录名须与 `id` 一致），例如 `com.team.ops-pack/`，放入 `manifest.yaml`：

```yaml
apiVersion: orbit.plugin/v1
id: com.team.ops-pack
name: 团队日志高亮与排障包
version: 1.0.0
minOrbitVersion: 0.1.10
author: Platform Team
description: 为团队常见业务异常注入高亮规则与标准排障命令片段
runtime:
  type: declarative
permissions: []
contributes:
  highlights:
    - id: biz-timeout
      pattern: "(?i)(timeout|deadline exceeded|connection refused)"
      colorHex: "#FF9500"
    - id: biz-fatal
      pattern: "(?i)(panic|fatal|oom-killer|out of memory)"
      colorHex: "#FF3B30"
  snippets:
    - name: 排查端口占用
      command: "ss -tulpn | grep -E ':({{port:8080}})'"
      description: 查看指定端口的监听进程
      tags: ["network", "ops"]
    - name: 实时追踪 systemd 日志
      command: "journalctl -u {{service:nginx}} -f -n 100"
      description: 跟随查看指定服务最近 100 行日志
      tags: ["systemd", "logs"]
```

在 Hostwren **设置 → 插件 → 自定义与源 → 选择本地目录** 导入 `com.team.ops-pack/`，终端高亮与快捷命令片段立即生效。

---

## 4. 开发 L2 进程外交互插件（JSON-RPC 2.0）

### 4.1 目录结构

```text
com.team.redis-ops/
├── manifest.yaml
└── bin/
    └── main.py
```

### 4.2 `manifest.yaml` 示例

```yaml
apiVersion: orbit.plugin/v1
id: com.team.redis-ops
name: Redis 运维面板
version: 1.0.0
minOrbitVersion: 0.1.10
author: Platform Team
description: 通过当前 SSH 会话查看远端 Redis 信息、慢查询与批量清理 Key
runtime:
  type: process
  command: python3
  args: ["bin/main.py"]
  timeoutMs: 15000
configSchema:
  - key: port
    label: Redis 端口
    type: number
    default: 6379
secrets:
  - key: redisPassword
    label: Redis 密码（可选）
    placeholder: 留空表示无密码
    required: false
permissions:
  - ssh.exec
  - panel.render
contributes:
  panels:
    - id: redis-panel
      title: Redis 运维
      icon: cylinder.split.1x2
      location: right_dock
      scope: ssh_session
```

### 4.3 `bin/main.py` 通信与多选表格示例

插件按行读取 `stdin` 的 JSON-RPC 2.0 请求，按行向 `stdout` 输出响应（**注意：调试日志请输出到 `stderr`，不要打印到 `stdout`**，Hostwren 会在插件设置页展示最近的 `stderr` 日志）：

```python
import json
import shlex
import sys

config = {}
cb_seq = 0

def send(obj):
    sys.stdout.write(json.dumps(obj, ensure_ascii=False) + "\n")
    sys.stdout.flush()

def call_host(method, params):
    global cb_seq
    cb_seq += 1
    req_id = f"cb-{cb_seq}"
    send({"jsonrpc": "2.0", "id": req_id, "method": method, "params": params})
    while True:
        line = sys.stdin.readline()
        if not line:
            raise RuntimeError("host closed stdin")
        msg = json.loads(line)
        if msg.get("id") == req_id:
            if "error" in msg:
                raise RuntimeError(msg["error"].get("message", "host error"))
            return msg.get("result")

def render_panel(ctx):
    server_id = (ctx or {}).get("serverId") or ""
    if not server_id:
        return {
            "title": "Redis 运维",
            "blocks": [{
                "type": "empty_state",
                "title": "请先连接 SSH 服务器",
                "message": "连接服务器后即可查看 Redis 状态与执行快捷管理。"
            }]
        }
    port = int(config.get("port", 6379) or 6379)
    res = call_host("host.ssh.exec", {
        "serverId": server_id,
        "command": f"redis-cli -p {port} INFO server 2>&1 | head -n 20",
        "timeoutMs": 8000
    })
    return {
        "title": f"Redis · {ctx.get('serverName') or 'SSH'}",
        "subtitle": f"Port {port}",
        "blocks": [
            {
                "type": "table",
                "title": "示例批量操作列表",
                "searchable": True,
                "columns": [
                    {"key": "name", "title": "对象"},
                    {"key": "status", "title": "状态"}
                ],
                "bulkActions": [
                    {
                        "id": "batch_delete",
                        "label": "批量删除",
                        "style": "danger",
                        "confirm": {
                            "title": "确认删除选中的 {{count}} 项？",
                            "message": "该操作不可撤销。"
                        }
                    }
                ],
                "rows": [
                    {"id": "item-1", "cells": {"name": "cache:a", "status": "active"}, "rowActions": []},
                    {"id": "item-2", "cells": {"name": "cache:b", "status": "expired"}, "rowActions": []}
                ]
            },
            {
                "type": "code_block",
                "title": "Redis INFO",
                "language": "text",
                "code": (res.get("stdout") or res.get("stderr") or "").strip()
            }
        ]
    }

def handle(method, params):
    global config
    if method == "initialize":
        config = (params or {}).get("config") or {}
        return {"ok": True}
    if method == "panel.render":
        return render_panel((params or {}).get("sessionContext"))
    if method == "panel.action":
        action_id = (params or {}).get("actionId")
        payload = (params or {}).get("payload") or {}
        ctx = (params or {}).get("sessionContext") or {}
        if action_id == "batch_delete":
            ids = payload.get("ids") or []
            return {
                "toast": {"level": "success", "message": f"已处理 {len(ids)} 项：{', '.join(ids)}"},
                "panel": render_panel(ctx)
            }
        return {"panel": render_panel(ctx)}
    return {"ok": True}

for raw in sys.stdin:
    raw = raw.strip()
    if not raw:
        continue
    msg = json.loads(raw)
    if msg.get("method") == "shutdown":
        break
    req_id = msg.get("id")
    try:
        res = handle(msg.get("method"), msg.get("params"))
        if req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "result": res})
    except Exception as exc:
        if req_id is not None:
            send({"jsonrpc": "2.0", "id": req_id, "error": {"code": -32000, "message": str(exc)}})
```

### 4.4 宿主反向回调能力（Plugin → Host）

| 回调方法 | 所需权限 | 说明 |
| :--- | :--- | :--- |
| `host.secrets.get` | 无需额外声明（自动隔离到本插件） | 读取 Vault 中当前插件的加密密钥：`{"key": "accessKeySecret"}` |
| `host.storage.get` / `host.storage.set` | 无需额外声明（自动隔离到本插件） | 持久化插件本地状态（如上次选中的页签、筛选条件） |
| `host.servers.list` | `servers.read` | 获取已保存服务器列表（仅含 `id/name/host/port/username/groupName`，绝不暴露密码或私钥） |
| `host.sftp.upload` | `sftp.transfer` | 将本地绝对路径普通文件上传到远端绝对路径，返回 `{"ok": true, "bytes": N}` |
| `host.sftp.download` | `sftp.transfer` | 将远端文件或目录（`directory: true`）下载到插件专属数据目录 `<dataDir>/<localSubdir>/` 下，禁止路径穿越 |
| `host.ssh.exec` | `ssh.exec` | 在已保存的 SSH 服务器上执行隔离命令并返回 `{stdout, stderr, exitCode}`（自动应用脱敏策略） |
| `host.ui.toast` | 无 | 向当前面板推送提示消息：`{"level": "info\|success\|warning\|error", "message": "..."}` |

每个插件在 `initialize.params.dataDir` 与环境变量 `ORBIT_PLUGIN_DATA_DIR` 中都会获得独立的持久化数据目录（`<pluginsDir>/.data/<pluginId>/`），升级重装时会保留，卸载时一并清理。

### 4.5 `panel.action` 支持的返回值字段与表单能力
- `panel`：刷新渲染的新 `PluginPanelDocument`（支持可选 `autoRefreshSec >= 3` 自动轮询）
- `toast`：`{"level": "success|info|warning|error", "message": "..."}`
- `insertCommand`：向当前活跃 SSH 终端直接插入交互命令（如 `docker exec -it ...`、`docker logs -f ...`）
- `openPath`：使用系统默认应用打开本地文件（宿主强制校验该路径必须解析到插件数据目录 `<dataDir>` 内的普通文件）
- `form` 控件支持 `text`、`number`、`textarea`、`select`、`boolean`、`file`（支持 `multiple` 与 `extensions`）；提交时所有字段值均以字符串传递（多选文件路径以 `\n` 分隔，布尔值为 `"true"`/`"false"`），未编辑字段自动带入 `default`。

---

## 5. 对接云厂商与外部 CMDB 资产同步

如果插件声明了 `permissions: [inventory.provide]` 和 `contributes.inventoryProvider`，只需实现 `inventory.sync` 方法即可将阿里云、腾讯云、AWS、公司内部 CMDB 或堡垒机资产幂等同步到 Hostwren 左侧服务器树：

```json
{
  "folders": [
    { "externalId": "cn-hangzhou", "name": "阿里云 · cn-hangzhou" }
  ],
  "servers": [
    {
      "externalId": "i-bp1234567890",
      "name": "prod-api-01",
      "host": "47.96.1.10",
      "port": 22,
      "username": "root",
      "folderId": "cn-hangzhou",
      "tags": ["aliyun", "prod", "running"],
      "metadata": { "region": "cn-hangzhou", "instanceType": "ecs.c7.large" }
    }
  ]
}
```

幂等同步保证：
- 根据 `(plugin_id, externalId)` 映射表精准创建或更新服务器记录；
- 再次同步时**自动保留用户手工绑定的凭据组、跳板机与本地备注**，绝不覆盖敏感登录凭据。

---

## 6. 发布到官方市场或搭建团队私有源

### 6.1 提交到官方 `ibreez3/orbit-plugins`
1. Fork https://github.com/ibreez3/orbit-plugins。
2. 将你的插件放入 `plugins/<your-plugin-id>/`（目录名必须与 `manifest.yaml` 中的 `id` 完全一致，且不包含符号链接）。
3. 运行官方确定性打包脚本生成 `.tar.gz` 与更新 `registry.json`：
   ```bash
   python3 scripts/build_registry.py
   python3 scripts/build_registry.py --check
   ```
4. 提交 Pull Request，CI 自动完成 manifest 校验、确定性 SHA-256 核验与 Python 语法检查，合并后所有 Hostwren 用户即可在「在线市场」看到并一键安装。

### 6.2 搭建企业内网私有源
1. 克隆 `orbit-plugins` 到公司内网 GitLab / Gitea / 对象存储。
2. 打包时通过 `--base-url` 指定内网下载地址：
   ```bash
   python3 scripts/build_registry.py --base-url "https://git.internal.corp/ops/orbit-plugins/-/raw/main/dist"
   ```
3. 让团队成员在 Hostwren 的 **设置 → 插件 → 自定义与源 → 添加源** 填入私有 `registry.json` 地址即可。
