import AgentKit
import Combine
import SwiftUI

struct AgentPane: View {
    let appState: AppState
    @EnvironmentObject private var inventoryState: InventoryState
    @AppStorage("agentGatewayEnabled") private var gatewayEnabled = true
    @AppStorage("agentRedactSecrets") private var agentRedactSecrets = true

    @State private var showDisableRedactionAlert = false
    @State private var sessions: [AgentActiveSession] = []
    @State private var auditEvents: [AgentAuditEvent] = []
    @State private var gatewayRunning = false
    @State private var errorMessage: String?
    @State private var revision = 0

    private let refreshTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsHeader("AI Agent", "管理本机 MCP / CLI Agent 接入权限、服务器暴露与只读数据库访问")

                SettingsGroup("网关状态") {
                    VStack(alignment: .leading, spacing: 8) {
                        HStack(spacing: 8) {
                            Circle()
                                .fill(gatewayRunning ? Color.green : Color.gray.opacity(0.5))
                                .frame(width: 8, height: 8)
                            Text(gatewayRunning ? "运行中" : "已停止")
                                .font(.system(size: 12, weight: .medium))
                                .accessibilityIdentifier("agentGatewayStatusLabel")
                            Spacer()
                            Text(lastActivityLabel)
                                .font(.system(size: 10))
                                .foregroundStyle(.secondary)
                                .accessibilityIdentifier("agentGatewayLastActivity")
                        }
                        Text(AgentPaths.socketPath)
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.middle)
                            .textSelection(.enabled)
                            .accessibilityIdentifier("agentGatewaySocketPath")
                    }
                }

                SettingsGroup("AI Agent 接入") {
                    VStack(alignment: .leading, spacing: 10) {
                        Toggle("允许 MCP / CLI Agent 接入 Hostwren", isOn: $gatewayEnabled)
                            .toggleStyle(.switch)
                            .accessibilityIdentifier("agentGatewayEnabledToggle")
                        Text("接入需要在本机由用户批准；凭据只保留在 Hostwren 中。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        Toggle("自动脱敏 Agent 返回的敏感凭据", isOn: Binding(
                            get: { agentRedactSecrets },
                            set: { newValue in
                                if !newValue {
                                    showDisableRedactionAlert = true
                                } else {
                                    agentRedactSecrets = true
                                    OrbitBridge.shared.setAgentRedactSecrets(true)
                                }
                            }
                        ))
                        .toggleStyle(.switch)
                        .accessibilityIdentifier("agentRedactSecretsToggle")
                        Text("自动遮蔽远端命令、持久 Shell 与只读数据库查询结果中的私钥、数据库密码、Bearer Token 和常见 API Key。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        if let errorMessage {
                            Text(errorMessage)
                                .font(.system(size: 11))
                                .foregroundStyle(.red)
                                .accessibilityIdentifier("agentGatewayError")
                        }
                    }
                }

                SettingsGroup("服务器暴露") {
                    if inventoryState.servers.isEmpty {
                        Text("暂无服务器")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(inventoryState.servers) { server in
                                HStack(spacing: 10) {
                                    Image(systemName: "server.rack")
                                        .foregroundStyle(.secondary)
                                    VStack(alignment: .leading, spacing: 1) {
                                        Text(server.name)
                                            .font(.system(size: 12))
                                        Text("\(server.host):\(server.port)")
                                            .font(.system(size: 10))
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Toggle("", isOn: exposureBinding(for: server))
                                        .labelsHidden()
                                        .toggleStyle(.switch)
                                }
                            }
                        }
                    }
                }

                SettingsGroup("数据库只读访问") {
                    VStack(alignment: .leading, spacing: 8) {
                        Text("启用后，已批准的 Agent 可查询该连接账号有权读取的数据。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        if inventoryState.databaseConnections.isEmpty {
                            Text("暂无数据库连接")
                        }
                        ForEach(inventoryState.databaseConnections) { connection in
                            Toggle(connection.name, isOn: Binding(
                                get: { AgentExposureStore.shared.isEnabled(databaseId: connection.id) },
                                set: {
                                    AgentExposureStore.shared.setEnabled($0, databaseId: connection.id)
                                    revision += 1
                                }
                            ))
                            .toggleStyle(.switch)
                        }
                    }
                }

                SettingsGroup("活跃 AI 会话") {
                    if sessions.isEmpty {
                        Text("暂无活跃会话")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(sessions, id: \.sessionId) { session in
                                HStack(spacing: 10) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(session.agentName)
                                            .font(.system(size: 12, weight: .medium))
                                        Text("jobs \(session.openJobCount) · shells \(session.openShellCount)")
                                            .font(.system(size: 10))
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Button("撤销") {
                                        AgentGateway.shared.revokeSession(session.sessionId)
                                        refresh()
                                    }
                                    .font(.system(size: 11))
                                }
                            }
                        }
                    }
                }

                SettingsGroup("AI 活动") {
                    if auditEvents.isEmpty {
                        Text("暂无 AI 活动")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(auditEvents.reversed(), id: \.id) { event in
                                HStack(alignment: .top, spacing: 8) {
                                    Text(event.type)
                                        .font(.system(size: 10, design: .monospaced))
                                        .foregroundStyle(.secondary)
                                        .frame(width: 150, alignment: .leading)
                                    VStack(alignment: .leading, spacing: 1) {
                                        if event.type == "agent.database", let agent = event.agent {
                                            Text(agent).font(.system(size: 11))
                                        }
                                        if let tool = event.tool {
                                            Text(tool)
                                                .font(.system(size: 11))
                                        }
                                        if let command = event.command {
                                            Text(command)
                                                .font(.system(size: 10, design: .monospaced))
                                                .lineLimit(2)
                                                .foregroundStyle(.secondary)
                                        }
                                        if let result = event.result {
                                            Text(result)
                                                .font(.system(size: 10))
                                                .foregroundStyle(.tertiary)
                                        }
                                        if let count = event.redactionCount, count > 0 {
                                            Text("已自动脱敏 \(count) 处敏感凭据")
                                                .font(.system(size: 10, weight: .medium))
                                                .foregroundStyle(.orange)
                                        }
                                    }
                                }
                            }
                        }
                    }
                }

                SettingsGroup("MCP / CLI 接入") {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("MCP bridge：\(Bundle.main.bundleURL.lastPathComponent)/Contents/MacOS/orbit-mcp")
                        Text("CLI：\(Bundle.main.bundleURL.lastPathComponent)/Contents/MacOS/orbit-cli")
                        Text("Claude Code：claude mcp add orbit -- <上面的 orbit-mcp 路径>")
                        Text("Codex：在 ~/.codex/config.toml 中配置 [mcp_servers.orbit] command")
                    }
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .textSelection(.enabled)
                }
            }
            .padding(20)
        }
        .onAppear {
            appState.loadDatabaseConnections()
            OrbitBridge.shared.setAgentRedactSecrets(agentRedactSecrets)
            if gatewayEnabled {
                startGateway()
            }
            refresh()
        }
        .alert("关闭敏感信息自动脱敏？", isPresented: $showDisableRedactionAlert) {
            Button("保持开启", role: .cancel) {}
            Button("确认关闭", role: .destructive) {
                agentRedactSecrets = false
                OrbitBridge.shared.setAgentRedactSecrets(false)
            }
        } message: {
            Text("关闭后，远端服务器输出中的 .env 密码、私钥和 API Token 将以明文返回给外部 AI Agent。建议仅在必要时临时关闭。")
        }
        .onReceive(refreshTimer) { _ in
            refresh()
        }
        .onChange(of: gatewayEnabled) { enabled in
            if enabled {
                startGateway()
            } else {
                AgentGateway.shared.stop()
                sessions = []
            }
            refresh()
        }
    }

    private var lastActivityLabel: String {
        guard let date = auditEvents.last?.timestamp else {
            return "最后活动：暂无"
        }
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .short
        return "最后活动：" + formatter.localizedString(for: date, relativeTo: Date())
    }

    private func exposureBinding(for server: Server) -> Binding<Bool> {
        Binding(
            get: { AgentExposureStore.shared.isEnabled(serverId: server.id) },
            set: { enabled in
                AgentExposureStore.shared.setEnabled(enabled, serverId: server.id)
                AgentGateway.shared.applyServerExposureChange(
                    serverId: server.id,
                    enabled: enabled
                )
                revision += 1
            }
        )
    }

    private func startGateway() {
        do {
            try AgentGateway.shared.start()
            errorMessage = nil
        } catch {
            errorMessage = "无法启动 AI Agent 网关：\(error.localizedDescription)"
        }
    }

    private func refresh() {
        gatewayRunning = AgentGateway.shared.isRunning
        sessions = AgentGateway.shared.activeSessions
        auditEvents = AgentAuditStore.shared.recent(limit: 20)
        _ = revision
    }
}
