# Hostwren Kubernetes 插件 (`com.orbit.k8s`)

面向 Hostwren 的官方 Kubernetes 插件，遵循 OPP v1.0 协议，仅依赖 Python 3.8+ 标准库。

## 核心能力

- **双模式集群接入**：
  - `ssh_kubectl`：借道已保存的 Hostwren SSH 节点执行严格转义的 `kubectl`，无需将该 SSH 服务器开放给 AI Agent。
  - `local_kube`：支持本机 `~/.kube/config`、Vault 加密内联 Kubeconfig 以及 Vault 加密 API Server + Bearer Token（无本机 `kubectl` 时自动使用标准库 HTTPS REST 兜底）。
- **右侧 L3 运维面板**：概览、工作负载（Pod 日志/Describe/批量删除/Deployment 滚动重启与扩缩容）、服务与配置（Service/Ingress/ConfigMap/PVC）、集群管理。
- **12 个四层边界受控 MCP 工具**：详见仓库 `docs/k8s-plugin.md`。

## 本地安装

在 Hostwren **设置 → 插件 → 从本地目录安装** 选择 `plugins/com.orbit.k8s` 目录即可启用。
