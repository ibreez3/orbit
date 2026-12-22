# Kubernetes 集群与 AI 运维插件指南 (`com.orbit.k8s`)

`com.orbit.k8s` 是 Orbit / Hostwren 提供的官方 Kubernetes 插件，基于 OPP v1.0 协议扩展与宿主四层策略引擎，支持 **SSH 远端 `kubectl`** 与 **本机 Kubeconfig / Vault 加密 Token 直连** 两种接入模式，并向外部 AI Agent 暴露受控的 MCP 工具集。

## 1. 安装方式

与 JMeter / Docker 插件一致，走插件目录安装：

1. 打开 Orbit **设置 → 插件 → 从本地目录安装**，选择仓库内的 `plugins/com.orbit.k8s` 目录（后续也可发布至 `ibreez3/orbit-plugins` 插件市场一键安装）。
2. 插件仅使用 Python 3.8+ 标准库，macOS 默认调用 `python3`，Windows 默认调用 `python`。

## 2. 双模式集群接入

在右侧工具栏打开 **Kubernetes** 面板，切到 **集群管理** 添加集群：

| 模式 | 适用场景 | 凭据存储与执行方式 |
| :--- | :--- | :--- |
| **SSH 远端 `kubectl` (`ssh_kubectl`)** | 内网隔离集群、堡垒机后方集群、本机未安装 `kubectl` | 绑定已保存的 Orbit SSH 节点，参数经白名单与 `shlex.quote` 校验后回调 `host.ssh.exec` 执行，不接触 SSH 密码/私钥 |
| **本机 `~/.kube/config` / 内联 Kubeconfig / Token (`local_kube`)** | 公网云 K8s、本机开发集群或配合 SSH 隧道访问的内网 API Server | Token 与内联 Kubeconfig 以 `ORB2` AES-256-GCM 密文存入 `plugin_secrets`；优先使用本机 `kubectl`（临时 `0600` 文件用毕即删），无 `kubectl` 时自动使用标准库 HTTPS REST 兜底 |

> **防绕过最佳实践**：使用 `ssh_kubectl` 模式时，**无需**在「设置 → AI Agent → 服务器暴露」中开放该跳板机给 AI。这样外部 Agent 无法通过 `orbit_exec` / `orbit_shell_open` 绕过 K8s 权限边界执行 `kubectl get secret -A`，只能调用受宿主策略护栏约束的 `orbit_k8s_*` 工具。

## 3. 四层 AI Agent MCP 能力边界

在 **设置 → AI Agent → 插件与 Kubernetes 能力边界** 中为每个集群独立配置（所有新集群默认关闭）：

1. **第一层 · 集群暴露开关**：显式启用后才在 `orbit_k8s_list_clusters` 与动态 MCP 工具中可见；关闭时立即吊销活跃会话在该集群的写授权与一次性高危授权。
2. **第二层 · Namespace 作用域边界**：支持精确名、`prefix*` 前缀通配与 `*`，并默认屏蔽 `kube-system`、`kube-node-lease`。设置受限白名单时，宿主强制拦截空 Namespace、`allNamespaces: true` (`-A`) 以及 `Node`/`PersistentVolume`/`ClusterRole` 等集群级资源。
3. **第三层 · 访问模式分级**：
   - `read_only`（默认）：仅放行只读工具（`orbit_k8s_rollout` 的 `status`/`history` 自动按只读处理），其余直接拒绝。
   - `write_with_approval`：`write` 工具按「会话 + 集群」审批一次；`high_risk` 工具（`exec`/`delete`/`apply`）**每次调用均需人工弹窗审批**，不记住会话免批。
4. **第四层 · 单工具开关与资源黑名单**：
   - `orbit_k8s_exec`、`orbit_k8s_delete`、`orbit_k8s_apply` **默认禁用**且不出现在 MCP `tools/list`。
   - **默认禁止读取 `Secret`**（归一化拦截 `sec`/`secret`/`secrets`/`v1/Secret`/`pod,sec`）；`write` / `high_risk` 默认禁止修改 `Secret`、RBAC、`Node`、`PersistentVolume`、`Namespace`、Webhooks 与 CRD。
   - `orbit_k8s_apply` 由宿主逐文档解析 YAML/JSON 中的 `kind` 与 `metadata.namespace`，任一文档越界或命中黑名单则整单拒绝。

## 4. 12 个标准 K8s MCP 工具

| 工具名 | 风险级别 | 默认状态 | 说明 |
| :--- | :---: | :---: | :--- |
| `orbit_k8s_list_clusters` | `read` | 开启 | 列出已开放集群与各自生效边界 |
| `orbit_k8s_list_namespaces` | `read` | 开启 | 列出允许访问的 Namespace（交集过滤） |
| `orbit_k8s_get` | `read` | 开启 | 查询资源列表或详情（`table`/`yaml`/`json`） |
| `orbit_k8s_describe` | `read` | 开启 | 查看资源详细状态与事件 |
| `orbit_k8s_logs` | `read` | 开启 | 读取 Pod 日志尾部（`tailLines` 1..2000） |
| `orbit_k8s_events` | `read` | 开启 | 查询 Namespace 近期事件（支持仅 Warning） |
| `orbit_k8s_top` | `read` | 开启 | 查询 Pod 或 Node 实时 CPU/内存用量 |
| `orbit_k8s_rollout` | `write` | 开启 | `status`/`history` 只读，`restart`/`undo` 需会话写审批 |
| `orbit_k8s_scale` | `write` | 开启 | 调整 Deployment/StatefulSet 副本数（0..200） |
| `orbit_k8s_exec` | `high_risk` | **禁用** | Pod 容器内单条非交互诊断命令（逐次审批） |
| `orbit_k8s_delete` | `high_risk` | **禁用** | 删除单个受允许资源（逐次审批） |
| `orbit_k8s_apply` | `high_risk` | **禁用** | 提交受控 YAML/JSON 清单（逐文档校验 + 逐次审批） |
