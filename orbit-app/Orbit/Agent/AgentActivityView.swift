import AgentKit
import Combine
import SwiftUI

enum AgentServerExposureFilter {
    enum TagFilter: Hashable {
        case all
        case untagged
        case tag(String)
    }

    static func filter(
        servers: [Server],
        organization: ServerOrganizationSnapshot,
        tagFilter: TagFilter,
        query: String
    ) -> [Server] {
        let projection = ServerTreeProjection(snapshot: organization, servers: servers)
        let normalizedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return servers.filter { server in
            let tags = projection.tags(forServerId: server.id)
            switch tagFilter {
            case .all:
                break
            case .untagged:
                if !tags.isEmpty { return false }
            case .tag(let tagId):
                if !tags.contains(where: { $0.id == tagId }) { return false }
            }
            guard !normalizedQuery.isEmpty else { return true }
            let folderPath = projection.path(forServerId: server.id) ?? ""
            let haystack = "\(server.name) \(server.host) \(server.username) \(folderPath) \(tags.map(\.name).joined(separator: " "))".lowercased()
            return haystack.contains(normalizedQuery)
        }
    }
}

struct AgentPane: View {
    @ObservedObject var appState: AppState
    @EnvironmentObject private var inventoryState: InventoryState
    @AppStorage("agentGatewayEnabled") private var gatewayEnabled = true
    @AppStorage("agentRedactSecrets") private var agentRedactSecrets = true

    @State private var showDisableRedactionAlert = false
    @State private var sessions: [AgentActiveSession] = []
    @State private var auditEvents: [AgentAuditEvent] = []
    @State private var pluginAgentItems: [PluginAgentOverviewItem] = []
    @State private var pluginDrafts: [String: PluginPolicyDraft] = [:]
    @State private var pluginPolicyMessage: String?
    @State private var pluginPolicyLoading = false
    @State private var gatewayRunning = false
    @State private var errorMessage: String?
    @State private var revision = 0
    @State private var serverSearchQuery = ""
    @State private var selectedTagFilter: AgentServerExposureFilter.TagFilter = .all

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
                        let projection = ServerTreeProjection(snapshot: appState.serverOrganization, servers: inventoryState.servers)
                        let filtered = filteredServers
                        let exposedCount = filtered.filter { AgentExposureStore.shared.isEnabled(serverId: $0.id) }.count
                        VStack(alignment: .leading, spacing: 10) {
                            TextField("按名称、地址、目录或标签筛选…", text: $serverSearchQuery)
                                .textFieldStyle(.roundedBorder)

                            ScrollView(.horizontal, showsIndicators: false) {
                                HStack(spacing: 6) {
                                    tagFilterChip(title: "全部 (\(inventoryState.servers.count))", filter: .all)
                                    let untaggedCount = inventoryState.servers.filter { projection.tags(forServerId: $0.id).isEmpty }.count
                                    if untaggedCount > 0 {
                                        tagFilterChip(title: "未打标 (\(untaggedCount))", filter: .untagged)
                                    }
                                    ForEach(projection.tags) { tag in
                                        let tagged = projection.servers(tagged: tag.id)
                                        let openCount = tagged.filter { AgentExposureStore.shared.isEnabled(serverId: $0.id) }.count
                                        tagFilterChip(title: "\(tag.name) (\(openCount)/\(tagged.count))", filter: .tag(tag.id))
                                    }
                                }
                            }

                            HStack(spacing: 8) {
                                Text("当前 \(filtered.count) 台 · 已开放 \(exposedCount) 台")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                                Spacer()
                                Button(batchOpenLabel(for: projection)) {
                                    setExposure(true, for: filtered)
                                }
                                .font(.system(size: 11))
                                .disabled(filtered.isEmpty)
                                Button(batchRevokeLabel(for: projection)) {
                                    setExposure(false, for: filtered)
                                }
                                .font(.system(size: 11))
                                .disabled(filtered.isEmpty)
                            }

                            if filtered.isEmpty {
                                Text("无匹配服务器")
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                            } else {
                                ForEach(filtered) { server in
                                    let serverTags = projection.tags(forServerId: server.id)
                                    HStack(spacing: 10) {
                                        Image(systemName: "server.rack")
                                            .foregroundStyle(.secondary)
                                        VStack(alignment: .leading, spacing: 2) {
                                            Text(server.name)
                                                .font(.system(size: 12))
                                            HStack(spacing: 6) {
                                                Text("\(server.host):\(server.port)")
                                                    .font(.system(size: 10))
                                                    .foregroundStyle(.secondary)
                                                ForEach(serverTags) { tag in
                                                    Text(tag.name)
                                                        .font(.system(size: 9))
                                                        .padding(.horizontal, 5)
                                                        .padding(.vertical, 1)
                                                        .background(Color.accentColor.opacity(0.14))
                                                        .foregroundStyle(Color.accentColor)
                                                        .clipShape(Capsule())
                                                }
                                            }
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

                SettingsGroup("插件与 Kubernetes 能力边界") {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack {
                            Text("为每个集群独立配置暴露开关、访问模式、Namespace 作用域、资源黑名单与 MCP 工具开关。SSH 借道模式无需在上方开放通用 SSH 服务器。")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                            Spacer()
                            Button("刷新目标") {
                                Task { await loadPluginPolicies() }
                            }
                            .font(.system(size: 11))
                            .disabled(pluginPolicyLoading)
                        }
                        if let pluginPolicyMessage {
                            Text(pluginPolicyMessage)
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                        if pluginAgentItems.isEmpty {
                            Text("暂无已安装的 AI 插件（可在插件设置中安装 com.orbit.k8s）")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                        } else {
                            ForEach(pluginAgentItems) { item in
                                VStack(alignment: .leading, spacing: 8) {
                                    Text("\(item.pluginName) (\(item.pluginId))")
                                        .font(.system(size: 12, weight: .semibold))
                                    if let err = item.targetError {
                                        Text("加载目标失败：\(err)")
                                            .font(.system(size: 11))
                                            .foregroundStyle(.red)
                                    } else if item.targets.isEmpty {
                                        Text("插件内尚未配置任何 \(item.aiPolicy?.targetLabel ?? "目标")")
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
                                    } else {
                                        ForEach(item.targets) { targetOverview in
                                            pluginTargetPolicyCard(item: item, targetOverview: targetOverview)
                                        }
                                    }
                                }
                            }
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
            Task { await loadPluginPolicies() }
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

    private var filteredServers: [Server] {
        AgentServerExposureFilter.filter(
            servers: inventoryState.servers,
            organization: appState.serverOrganization,
            tagFilter: selectedTagFilter,
            query: serverSearchQuery
        )
    }

    private func batchOpenLabel(for projection: ServerTreeProjection) -> String {
        if case .tag(let id) = selectedTagFilter,
           serverSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           let tag = projection.tags.first(where: { $0.id == id }) {
            return "开放「\(tag.name)」"
        }
        return "全部开放"
    }

    private func batchRevokeLabel(for projection: ServerTreeProjection) -> String {
        if case .tag(let id) = selectedTagFilter,
           serverSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty,
           let tag = projection.tags.first(where: { $0.id == id }) {
            return "撤销「\(tag.name)」"
        }
        return "全部撤销"
    }

    @ViewBuilder
    private func tagFilterChip(title: String, filter: AgentServerExposureFilter.TagFilter) -> some View {
        let active = selectedTagFilter == filter
        Button {
            selectedTagFilter = (active && filter != .all) ? .all : filter
        } label: {
            Text(title)
                .font(.system(size: 11, weight: active ? .medium : .regular))
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background(active ? Color.accentColor.opacity(0.16) : Color.primary.opacity(0.05))
                .foregroundStyle(active ? Color.accentColor : .secondary)
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    private func setExposure(_ enabled: Bool, for servers: [Server]) {
        let ids = servers.map(\.id)
        guard !ids.isEmpty else { return }
        AgentExposureStore.shared.setEnabled(enabled, serverIds: ids)
        AgentGateway.shared.applyServerExposureChange(serverIds: ids, enabled: enabled)
        revision += 1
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

    private struct PluginPolicyDraft: Equatable {
        var enabled: Bool
        var accessMode: String
        var allowedScopesText: String
        var deniedScopesText: String
        var denySecretRead: Bool
        var enabledTools: Set<String>
        var deniedReadResources: [String]
        var deniedWriteResources: [String]
    }

    private func draftKey(_ pluginId: String, _ targetId: String) -> String {
        "\(pluginId)::\(targetId)"
    }

    private func makeDraft(from policy: EffectivePluginPolicy) -> PluginPolicyDraft {
        PluginPolicyDraft(
            enabled: policy.enabled,
            accessMode: policy.accessMode,
            allowedScopesText: policy.allowedScopes.joined(separator: ", "),
            deniedScopesText: policy.deniedScopes.joined(separator: ", "),
            denySecretRead: policy.deniedReadResources.contains("secret"),
            enabledTools: Set(policy.effectiveEnabledTools),
            deniedReadResources: policy.deniedReadResources,
            deniedWriteResources: policy.deniedWriteResources
        )
    }

    private func loadPluginPolicies() async {
        pluginPolicyLoading = true
        defer { pluginPolicyLoading = false }
        do {
            let response = try await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_overview",
                arguments: [:],
                as: PluginAgentOverviewResponse.self
            )
            pluginAgentItems = response.plugins
            var nextDrafts = pluginDrafts
            for item in response.plugins {
                for target in item.targets {
                    nextDrafts[draftKey(item.pluginId, target.target.id)] = makeDraft(from: target.policy)
                }
            }
            pluginDrafts = nextDrafts
            pluginPolicyMessage = nil
        } catch {
            pluginPolicyMessage = "加载插件策略失败：\(error.localizedDescription)"
        }
    }

    private func savePluginPolicy(pluginId: String, targetId: String) async {
        guard let draft = pluginDrafts[draftKey(pluginId, targetId)] else { return }
        let splitList: (String) -> [String] = { text in
            text.split(separator: ",")
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
        }
        var deniedRead = draft.deniedReadResources.filter { $0 != "secret" }
        if draft.denySecretRead {
            deniedRead.append("secret")
        }
        do {
            let saved = try await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_save_policy",
                arguments: [
                    "pluginId": pluginId,
                    "targetId": targetId,
                    "enabled": draft.enabled,
                    "accessMode": draft.accessMode,
                    "allowedScopes": splitList(draft.allowedScopesText),
                    "deniedScopes": splitList(draft.deniedScopesText),
                    "deniedReadResources": deniedRead,
                    "deniedWriteResources": draft.deniedWriteResources,
                    "enabledTools": Array(draft.enabledTools).sorted()
                ],
                as: EffectivePluginPolicy.self
            )
            pluginDrafts[draftKey(pluginId, targetId)] = makeDraft(from: saved)
            AgentGateway.shared.applyPluginTargetPolicyChange(
                pluginId: pluginId,
                targetId: targetId,
                allowWrite: saved.enabled && saved.accessMode == "write_with_approval"
            )
            pluginPolicyMessage = "已保存策略：\(targetId)"
        } catch {
            pluginPolicyMessage = "保存失败：\(error.localizedDescription)"
        }
    }

    @ViewBuilder
    private func pluginTargetPolicyCard(
        item: PluginAgentOverviewItem,
        targetOverview: PluginAgentTargetOverview
    ) -> some View {
        let key = draftKey(item.pluginId, targetOverview.target.id)
        let draftBinding = Binding<PluginPolicyDraft>(
            get: { pluginDrafts[key] ?? makeDraft(from: targetOverview.policy) },
            set: { pluginDrafts[key] = $0 }
        )
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(targetOverview.target.name)
                        .font(.system(size: 12, weight: .medium))
                    if let subtitle = targetOverview.target.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }
                Spacer()
                Toggle("开放给 AI", isOn: draftBinding.enabled)
                    .toggleStyle(.switch)
            }
            Picker("访问模式", selection: draftBinding.accessMode) {
                Text("仅只读").tag("read_only")
                Text("读写（写会话审批 / 高危逐次审批）").tag("write_with_approval")
            }
            .pickerStyle(.segmented)
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text("允许的 \(item.aiPolicy?.scopeLabel ?? "Namespace")（逗号分隔，支持 prefix* 或 *）")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    TextField("default, app-*", text: draftBinding.allowedScopesText)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 11, design: .monospaced))
                }
                VStack(alignment: .leading, spacing: 2) {
                    Text("禁止的 \(item.aiPolicy?.scopeLabel ?? "Namespace")")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    TextField("kube-system, kube-node-lease", text: draftBinding.deniedScopesText)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 11, design: .monospaced))
                }
            }
            if !targetOverview.target.knownScopes.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(targetOverview.target.knownScopes, id: \.self) { scope in
                            Button(scope) {
                                var current = draftBinding.wrappedValue.allowedScopesText
                                    .split(separator: ",")
                                    .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                                    .filter { !$0.isEmpty }
                                if let idx = current.firstIndex(of: scope) {
                                    current.remove(at: idx)
                                } else {
                                    current.append(scope)
                                }
                                var next = draftBinding.wrappedValue
                                next.allowedScopesText = current.joined(separator: ", ")
                                draftBinding.wrappedValue = next
                            }
                            .font(.system(size: 10))
                            .buttonStyle(.bordered)
                        }
                    }
                }
            }
            Toggle("禁止读取 Secret（推荐保持开启）", isOn: draftBinding.denySecretRead)
                .toggleStyle(.switch)
                .font(.system(size: 11))
            VStack(alignment: .leading, spacing: 4) {
                Text("允许暴露的 MCP 工具")
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                ForEach(item.tools.filter { !$0.isListTargets }) { tool in
                    let isOn = Binding<Bool>(
                        get: { draftBinding.wrappedValue.enabledTools.contains(tool.mcpName) },
                        set: { value in
                            var next = draftBinding.wrappedValue
                            if value {
                                next.enabledTools.insert(tool.mcpName)
                            } else {
                                next.enabledTools.remove(tool.mcpName)
                            }
                            draftBinding.wrappedValue = next
                        }
                    )
                    let badge = tool.mode == "high_risk" ? "高危·逐次" : (tool.mode == "write" ? "写审批" : "只读")
                    Toggle("[\(badge)] \(tool.title) (\(tool.mcpName))", isOn: isOn)
                        .font(.system(size: 11))
                }
            }
            HStack {
                Spacer()
                Button("保存策略") {
                    Task { await savePluginPolicy(pluginId: item.pluginId, targetId: targetOverview.target.id) }
                }
                .buttonStyle(.borderedProminent)
                .font(.system(size: 11))
            }
        }
        .padding(10)
        .background(Color(nsColor: .controlBackgroundColor))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }
}
