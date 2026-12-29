# JMeter 压测控制台插件指南 (`com.orbit.jmeter`)

Hostwren 官方插件市场 (`ibreez3/orbit-plugins`) 提供的 **JMeter 压测控制台** 插件（在 **设置 → 插件 → 在线市场** 一键安装），基于 OPP v1.0 宿主扩展，通过 SSH 与 SFTP 在远端 Linux 主机上编排 **单机** 与 **分布式（Master-Slave）** 非 GUI 压测，并支持一键将 HTML 报告拉回本机默认浏览器打开。

> 协议细节请参阅 [docs/plugin-protocol.md](plugin-protocol.md) 与 [docs/plugin-guide.md](plugin-guide.md)。

---

## 1. 前置条件

- **Master 与所有 Slave 节点**均为 Linux 主机，且已在 Hostwren 中保存为正式服务器资产（临时连接不能作为 Master）。
- **Java 8+ / 17** 与 **Apache JMeter 5.6.x** 已安装在 Master 与所有 Slave 上，且**所有节点的 JMeter 主版本必须保持一致**（可在插件「环境」页签一键检测，并插入安装命令到终端）。
- 宿主端运行时：macOS 使用 `python3`，Windows 使用 `python`（Python 3.8+ 标准库，无需额外第三方包）。
- **插件包不包含 JMeter 或 JRE**（OPP 归档包上限为 50 MB）。

---

## 2. JMX 测试计划约定

为了直接通过插件表单动态调整并发参数，建议在 `.jmx` 中使用 `${__P()}` 属性函数：

| 属性 | 示例写法 | 说明 |
| :--- | :--- | :--- |
| 并发线程数 | `${__P(threads,10)}` | 对应表单 `threads`（`-Jthreads` / `-Gthreads`） |
| 爬坡时间（秒） | `${__P(rampUp,10)}` | 对应表单 `rampUp` |
| 持续时间（秒） | `${__P(duration,60)}` | 对应表单 `duration`，请在线程组勾选 **Scheduler** |
| 共享数据文件目录 | `${__P(dataDir,.)}/users.csv` | 每次运行自动传入 `<dataDir>/<runId>` |
| 自定义附加属性 | `${__P(targetHost,127.0.0.1)}` | 在表单「附加属性」按行填写 `key=value` |

分布式模式下插件会同时下发 `-JdataDir`（Master）与 `-GdataDir`（Slave），并把表单上传的 CSV 等数据文件同步分发到 Master 与所有施压节点的相同绝对路径下。

---

## 3. 单机压测流程

1. 连接一台已保存的 Linux SSH 服务器，在右侧工具栏打开 **JMeter 压测** 面板。
2. 切到 **环境** 页签确认 Java / JMeter 可用且 `ulimit -n` 足够（建议 `>= 65535`）。
3. 切到 **新建压测** 页签：
   - 选择 **本地 `.jmx` 文件** 或填写 **远端已有 `.jmx` 路径**（二选一）。
   - 按需多选上传参数化数据文件（如 CSV）。
   - 保持压测模式为 **单机**，设置 `threads` / `rampUp` / `duration` 与是否生成 HTML 报告。
4. 点击 **执行预检并上传**，核对待确认摘要后点击 **确认启动压测**（会弹出二次确认，请确认目标系统允许压测）。
5. 自动跳转 **任务与报告** 页签，运行期间每 **5 秒**自动刷新一次 `summary =` 指标与日志尾部；也支持「优雅停止（`stoptest.sh` / `SIGTERM`）」「强制终止（`SIGKILL`）」与「终端跟踪日志」。
6. 任务结束后点击 **查看结果** 解析 `statistics.json` 汇总表，或点击 **打开报告** 拉回 HTML 报告并在本机浏览器打开。

---

## 4. 分布式压测流程（Master-Slave）

1. 连接作为 **Master** 的已保存 Linux SSH 服务器，打开 **JMeter 压测** 面板。
2. 切到 **分布式节点** 页签（列表自动排除当前 Master）：
   - 勾选目标 Slave 节点，点击 **加入施压组**。
   - 点击 **检查节点** 确认 Java / JMeter 环境就绪。
   - 点击 **批量启动**（或行内 **启动**）以 `nohup jmeter -s ...` 后台启动 `jmeter-server` 并记录 PID 与 RMI 地址。
3. 切到 **新建压测** 页签，将压测模式改为 **分布式（Master-Slave）**，执行 **执行预检并上传**。
   - 预检会校验：施压组非空、各节点 `jmeter-server` 存活、Master 到每个 Slave 的 TCP `rmiServerPort` 可达，并把数据文件同步上传至所有 Slave 的 `<dataDir>/<runId>/`。
4. 预检通过后点击 **确认启动压测**。插件不传递 `-X`，因此压测结束后 Slave 会保持常驻以便下次复用；需要时可在 **分布式节点** 页签手动停止。

---

## 5. 端口与防火墙要求

| 方向 | 默认端口 | 配置项 | 说明 |
| :--- | :--- | :--- | :--- |
| Master → Slave | `1099` | `rmiServerPort` | JMeter RMI 注册表端口 |
| Master → Slave | `50000` | `rmiLocalPort` | Slave 固定 RMI 通信端口 |
| Slave → Master | `60000` | `clientRmiPort` | Master 接收回调的固定端口 |

> **网络与安全提示**：
> - 所有节点之间必须能通过 IP **直连**；仅配置 SSH 跳板机无法建立 RMI 通信。若节点位于内网多网卡环境，请将「RMI 地址策略」设为 **内网 IP 自动探测**（`hostname -I`）。
> - 当前分布式模式默认设置 `-Jserver.rmi.ssl.disable=true` 以免除复杂的 JKS 证书分发，**仅限在受信任的内网/隔离压测环境中使用**。

---

## 6. HTML 报告拉回与缓存位置

点击 **打开报告** 时，插件通过 `host.sftp.download`（`directory: true`）将远端 `<runDir>/report` 打包拉回当前插件的独立数据目录：

- **macOS**：`~/Library/Application Support/orbit/plugins/.data/com.orbit.jmeter/reports/<runId>/report/index.html`
- **Windows**：`%APPDATA%\orbit\plugins\.data\com.orbit.jmeter\reports\<runId>\report\index.html`

重复点击会直接打开本地缓存，无需重新下载；删除压测记录时会同步清理远端 `runDir`、远端 `dataDir/<runId>` 以及本地缓存目录。宿主会对 `openPath` 强制校验，仅允许打开该插件数据目录内的普通文件。

---

## 7. 已知限制

- **单次插件 RPC 上限 120 秒**（`host.ssh.exec` 单次上限 60 秒）：超大 CSV/JMX 上传或多节点串行分发可能触发超时，超大文件建议先通过 Hostwren SFTP 手动上传。
- **`host.ssh.exec` 输出上限 64 KB**：`查看结果` 读取的 `statistics.json` 超过 64 KB 时会截断并给出警告，请改用「打开报告」查看完整 HTML 报告。
- **临时连接不支持作为 Master**：插件依赖保存的 `serverId` 调起 SSH 与 SFTP 回调。
- **右侧固定栏上限**：Hostwren 默认最多固定 4 个插件图标（`MAX_PINNED_PLUGINS = 4`），若已满可从插件扩展菜单打开。
