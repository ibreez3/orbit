import AgentKit
import AppKit
import Combine
import SwiftUI

enum AgentSettingsRoute: Equatable {
    case overview
    case servers
    case databases
    case plugins
    case pluginTarget(pluginId: String, targetId: String)
    case activity
    case setup

    var parent: AgentSettingsRoute? {
        switch self {
        case .overview:
            return nil
        case .servers, .databases, .plugins, .activity, .setup:
            return .overview
        case .pluginTarget:
            return .plugins
        }
    }

    var title: String {
        switch self {
        case .overview:
            return "AI Agent"
        case .servers:
            return "服务器暴露"
        case .databases:
            return "数据库只读访问"
        case .plugins:
            return "插件能力边界"
        case .pluginTarget:
            return "目标策略配置"
        case .activity:
            return "活跃会话与审计"
        case .setup:
            return "MCP / CLI 接入"
        }
    }

    var backLabel: String {
        switch self {
        case .overview:
            return ""
        case .servers, .databases, .plugins, .activity, .setup:
            return "AI Agent"
        case .pluginTarget:
            return "插件能力边界"
        }
    }
}

enum AgentPluginPolicyUI {
    static func showsScopeRules(for spec: PluginAIPolicySpec?) -> Bool {
        spec?.supportsScopeAllowlist ?? false
    }

    static func showsResourceDenylist(for spec: PluginAIPolicySpec?) -> Bool {
        spec?.supportsResourceDenylist ?? false
    }
}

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
    @Environment(\.orbitThemeChrome) private var chrome
    @AppStorage("agentGatewayEnabled") private var gatewayEnabled = true
    @AppStorage("agentRedactSecrets") private var agentRedactSecrets = true

    @State private var route: AgentSettingsRoute = .overview
    @State private var copiedKey: String?
    @State private var showDisableRedactionAlert = false
    @State private var showRestartGatewayAlert = false
    @State private var sessions: [AgentActiveSession] = []
    @State private var auditEvents: [AgentAuditEvent] = []
    @State private var pluginAgentItems: [PluginAgentOverviewItem] = []
    @State private var pluginDrafts: [String: PluginPolicyDraft] = [:]
    @State private var pluginPolicyMessage: String?
    @State private var pluginPolicyLoading = false
    @State private var gatewayRunning = false
    @State private var gatewayHealthy = false
    @State private var errorMessage: String?
    @State private var revision = 0
    @State private var serverSearchQuery = ""
    @State private var selectedTagFilter: AgentServerExposureFilter.TagFilter = .all

    private let refreshTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        Group {
            switch route {
            case .overview:
                overviewPage
            case .servers:
                subpageContainer(title: route.title) {
                    serversSubpage
                }
            case .databases:
                subpageContainer(title: route.title) {
                    databasesSubpage
                }
            case .plugins:
                subpageContainer(title: route.title, trailing: {
                    Button("刷新目标") {
                        Task { await loadPluginPolicies() }
                    }
                    .font(.system(size: 11))
                    .controlSize(.small)
                    .disabled(pluginPolicyLoading)
                }) {
                    pluginsSubpage
                }
            case .pluginTarget(let pluginId, let targetId):
                let resolved = resolvePluginTarget(pluginId: pluginId, targetId: targetId)
                subpageContainer(title: resolved?.target.target.name ?? route.title) {
                    pluginTargetDetailSubpage(pluginId: pluginId, targetId: targetId, resolved: resolved)
                }
            case .activity:
                subpageContainer(title: route.title) {
                    activitySubpage
                }
            case .setup:
                subpageContainer(title: route.title) {
                    setupSubpage
                }
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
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
        .alert("重启 AI Agent 网关？", isPresented: $showRestartGatewayAlert) {
            Button("取消", role: .cancel) {}
            Button("确认重启", role: .destructive) {
                restartGateway()
            }
        } message: {
            Text("重启会重新绑定本机通信通道，并断开当前 \(sessions.count) 个已授权 AI 会话与进行中的 Agent 作业（不会影响已打开的终端标签页）。")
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

    // MARK: - Level 1: Overview

    private var overviewPage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsHeader("AI Agent", "管理本机 MCP / CLI Agent 接入权限、资源暴露与能力边界")

                SettingsGroup("网关与安全") {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack(spacing: 8) {
                            Circle()
                                .fill(gatewayRunning ? (gatewayHealthy ? Color.green : Color.orange) : Color.gray.opacity(0.5))
                                .frame(width: 8, height: 8)
                            Text(gatewayRunning ? (gatewayHealthy ? "运行中" : "监听异常") : "已停止")
                                .font(.system(size: 12.5, weight: .medium))
                                .accessibilityIdentifier("agentGatewayStatusLabel")
                            Spacer()
                            Text(lastActivityLabel)
                                .font(.system(size: 10.5))
                                .foregroundStyle(.secondary)
                                .accessibilityIdentifier("agentGatewayLastActivity")
                            Button("重启网关") {
                                if sessions.isEmpty {
                                    restartGateway()
                                } else {
                                    showRestartGatewayAlert = true
                                }
                            }
                            .font(.system(size: 10.5))
                            .controlSize(.mini)
                            .disabled(!gatewayEnabled && !gatewayRunning)
                            .accessibilityIdentifier("agentGatewayRestartButton")
                        }

                        HStack(spacing: 8) {
                            Text(AgentPaths.socketPath)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                                .textSelection(.enabled)
                                .accessibilityIdentifier("agentGatewaySocketPath")
                            Spacer(minLength: 4)
                            copyButton(key: "socket", value: AgentPaths.socketPath, label: "复制")
                        }

                        Divider()

                        toggleRow(
                            title: "允许 MCP / CLI Agent 接入 Hostwren",
                            subtitle: "接入需要在本机由用户批准；凭据只保留在 Hostwren 中。",
                            isOn: $gatewayEnabled,
                            identifier: "agentGatewayEnabledToggle"
                        )

                        Divider()

                        toggleRow(
                            title: "自动脱敏 Agent 返回的敏感凭据",
                            subtitle: "自动遮蔽远端命令、持久 Shell 与只读数据库查询结果中的私钥、数据库密码、Bearer Token 和常见 API Key。",
                            isOn: Binding(
                                get: { agentRedactSecrets },
                                set: { newValue in
                                    if !newValue {
                                        showDisableRedactionAlert = true
                                    } else {
                                        agentRedactSecrets = true
                                        OrbitBridge.shared.setAgentRedactSecrets(true)
                                    }
                                }
                            ),
                            identifier: "agentRedactSecretsToggle"
                        )

                        if gatewayRunning && !gatewayHealthy && errorMessage == nil {
                            Text("本机 Agent socket 文件丢失或已被替换，请点击「重启网关」恢复连接。")
                                .font(.system(size: 11))
                                .foregroundStyle(.orange)
                                .accessibilityIdentifier("agentGatewayHealthWarning")
                        }

                        if let errorMessage {
                            Text(errorMessage)
                                .font(.system(size: 11))
                                .foregroundStyle(.red)
                                .accessibilityIdentifier("agentGatewayError")
                        }
                    }
                }

                SettingsGroup("资源与能力边界") {
                    VStack(spacing: 0) {
                        AgentNavigationRow(
                            icon: "server.rack",
                            title: "服务器暴露",
                            subtitle: "按标签或目录筛选并控制 SSH 主机授权范围",
                            summary: serverExposureSummary,
                            identifier: "agentNavServers"
                        ) {
                            route = .servers
                        }
                        Divider()
                        AgentNavigationRow(
                            icon: "cylinder",
                            title: "数据库只读访问",
                            subtitle: "控制已批准 Agent 可查询的只读数据库连接",
                            summary: databaseExposureSummary,
                            identifier: "agentNavDatabases"
                        ) {
                            route = .databases
                        }
                        Divider()
                        AgentNavigationRow(
                            icon: "puzzlepiece.extension",
                            title: "插件能力边界",
                            subtitle: "为每个插件目标独立配置读写权限、作用域与工具",
                            summary: pluginExposureSummary,
                            identifier: "agentNavPlugins"
                        ) {
                            route = .plugins
                        }
                    }
                }

                SettingsGroup("运行与接入") {
                    VStack(spacing: 0) {
                        AgentNavigationRow(
                            icon: "waveform.path.ecg",
                            title: "活跃会话与审计活动",
                            subtitle: "查看并撤销当前授权会话，审查近期工具调用记录",
                            summary: activitySummary,
                            identifier: "agentNavActivity"
                        ) {
                            route = .activity
                        }
                        Divider()
                        AgentNavigationRow(
                            icon: "terminal",
                            title: "MCP / CLI 接入指引",
                            subtitle: "查看本地桥接二进制路径与客户端配置模板",
                            summary: "orbit-mcp · orbit-cli",
                            identifier: "agentNavSetup"
                        ) {
                            route = .setup
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    // MARK: - Sub-page Shell

    private func subpageContainer<Trailing: View, Content: View>(
        title: String,
        @ViewBuilder trailing: () -> Trailing = { EmptyView() },
        @ViewBuilder content: () -> Content
    ) -> some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                Button {
                    route = route.parent ?? .overview
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: "chevron.left")
                            .font(.system(size: 11.5, weight: .semibold))
                        Text(route.backLabel)
                            .font(.system(size: 12.5, weight: .medium))
                    }
                    .foregroundStyle(Color.accentColor)
                    .padding(.vertical, 3)
                    .padding(.horizontal, 6)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityIdentifier("agentSubpageBackButton")

                Divider()
                    .frame(height: 14)

                Text(title)
                    .font(.system(size: 14, weight: .semibold))
                    .lineLimit(1)
                    .truncationMode(.tail)

                Spacer(minLength: 8)

                trailing()
            }
            .padding(.horizontal, 20)
            .padding(.vertical, 12)
            .background(chrome.surfaceBg)

            Divider()

            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        }
    }

    // MARK: - Level 2: Servers

    @ViewBuilder
    private var serversSubpage: some View {
        if inventoryState.servers.isEmpty {
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    SettingsGroup("SSH 服务器") {
                        Text("暂无服务器")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                }
                .padding(24)
            }
        } else {
            let projection = ServerTreeProjection(snapshot: appState.serverOrganization, servers: inventoryState.servers)
            let filtered = filteredServers
            let exposedCount = filtered.filter { AgentExposureStore.shared.isEnabled(serverId: $0.id) }.count

            VStack(spacing: 0) {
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
                        .controlSize(.small)
                        .disabled(filtered.isEmpty)
                        Button(batchRevokeLabel(for: projection)) {
                            setExposure(false, for: filtered)
                        }
                        .font(.system(size: 11))
                        .controlSize(.small)
                        .disabled(filtered.isEmpty)
                    }
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 14)

                Divider()

                ScrollView {
                    if filtered.isEmpty {
                        Text("无匹配服务器")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(24)
                    } else {
                        LazyVStack(spacing: 8) {
                            ForEach(filtered) { server in
                                let serverTags = projection.tags(forServerId: server.id)
                                HStack(spacing: 10) {
                                    Image(systemName: "server.rack")
                                        .foregroundStyle(.secondary)
                                        .frame(width: 18)
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(server.name)
                                            .font(.system(size: 12.5, weight: .medium))
                                        HStack(spacing: 6) {
                                            Text("\(server.host):\(server.port)")
                                                .font(.system(size: 10.5))
                                                .foregroundStyle(.secondary)
                                            ForEach(serverTags) { tag in
                                                Text(tag.name)
                                                    .font(.system(size: 9.5))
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
                                .padding(.horizontal, 12)
                                .padding(.vertical, 9)
                                .background(chrome.cardBg)
                                .clipShape(RoundedRectangle(cornerRadius: 8))
                                .overlay(
                                    RoundedRectangle(cornerRadius: 8)
                                        .stroke(chrome.border, lineWidth: 1)
                                )
                            }
                        }
                        .padding(24)
                    }
                }
            }
        }
    }

    // MARK: - Level 2: Databases

    private var databasesSubpage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsGroup("只读数据库连接") {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("启用后，已批准的 Agent 可查询该连接账号有权读取的数据。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        if inventoryState.databaseConnections.isEmpty {
                            Text("暂无数据库连接")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                                .padding(.vertical, 4)
                        } else {
                            ForEach(Array(inventoryState.databaseConnections.enumerated()), id: \.element.id) { idx, connection in
                                if idx > 0 { Divider() }
                                HStack(spacing: 10) {
                                    Image(systemName: "cylinder")
                                        .foregroundStyle(.secondary)
                                        .frame(width: 18)
                                    Text(connection.name)
                                        .font(.system(size: 12.5))
                                    Spacer()
                                    Toggle("", isOn: Binding(
                                        get: { AgentExposureStore.shared.isEnabled(databaseId: connection.id) },
                                        set: {
                                            AgentExposureStore.shared.setEnabled($0, databaseId: connection.id)
                                            revision += 1
                                        }
                                    ))
                                    .labelsHidden()
                                    .toggleStyle(.switch)
                                }
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    // MARK: - Level 2: Plugins Summary List

    private var pluginsSubpage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                Text("为每个插件目标独立配置暴露开关、访问模式及工具权限。SSH 借道模式无需在「服务器暴露」中开放通用 SSH 服务器。")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)

                if let pluginPolicyMessage {
                    Text(pluginPolicyMessage)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 10)
                        .padding(.vertical, 6)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(chrome.cardBg)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                        .overlay(RoundedRectangle(cornerRadius: 6).stroke(chrome.border, lineWidth: 1))
                }

                if pluginAgentItems.isEmpty {
                    SettingsGroup("已安装 AI 插件") {
                        Text("暂无已安装的 AI 插件（可在插件设置中安装 com.orbit.k8s）")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                } else {
                    ForEach(pluginAgentItems) { item in
                        SettingsGroup("\(item.pluginName) (\(item.pluginId))") {
                            if let err = item.targetError {
                                Text("加载目标失败：\(err)")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.red)
                            } else if item.targets.isEmpty {
                                Text("插件内尚未配置任何 \(item.aiPolicy?.targetLabel ?? "目标")")
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(.secondary)
                            } else {
                                VStack(spacing: 0) {
                                    ForEach(Array(item.targets.enumerated()), id: \.element.id) { idx, targetOverview in
                                        if idx > 0 { Divider() }
                                        pluginTargetSummaryRow(item: item, targetOverview: targetOverview)
                                    }
                                }
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    private func pluginTargetSummaryRow(
        item: PluginAgentOverviewItem,
        targetOverview: PluginAgentTargetOverview
    ) -> some View {
        let key = draftKey(item.pluginId, targetOverview.target.id)
        let draft = pluginDrafts[key] ?? makeDraft(from: targetOverview.policy)
        let configurableTools = item.tools.filter { !$0.isListTargets }
        let modeText = draft.accessMode == "write_with_approval" ? "读写审批" : "仅只读"

        return HStack(spacing: 10) {
            Button {
                route = .pluginTarget(pluginId: item.pluginId, targetId: targetOverview.target.id)
            } label: {
                VStack(alignment: .leading, spacing: 4) {
                    Text(targetOverview.target.name)
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(.primary)
                    if let subtitle = targetOverview.target.subtitle, !subtitle.isEmpty {
                        Text(subtitle)
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    HStack(spacing: 6) {
                        statusPill(
                            text: draft.enabled ? "已开放" : "未开放",
                            tint: draft.enabled ? .green : .secondary
                        )
                        statusPill(
                            text: modeText,
                            tint: draft.accessMode == "write_with_approval" ? .orange : Color.accentColor
                        )
                        statusPill(
                            text: "\(draft.enabledTools.count)/\(configurableTools.count) 工具",
                            tint: .secondary
                        )
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)

            Toggle("", isOn: Binding(
                get: { pluginDrafts[key]?.enabled ?? targetOverview.policy.enabled },
                set: { enabled in
                    var next = pluginDrafts[key] ?? makeDraft(from: targetOverview.policy)
                    next.enabled = enabled
                    pluginDrafts[key] = next
                    Task { await savePluginPolicy(pluginId: item.pluginId, targetId: targetOverview.target.id) }
                }
            ))
            .labelsHidden()
            .toggleStyle(.switch)

            Button {
                route = .pluginTarget(pluginId: item.pluginId, targetId: targetOverview.target.id)
            } label: {
                HStack(spacing: 3) {
                    Text("配置")
                        .font(.system(size: 11.5))
                    Image(systemName: "chevron.right")
                        .font(.system(size: 10, weight: .semibold))
                }
            }
            .controlSize(.small)
            .accessibilityIdentifier("agentPluginTargetConfig-\(item.pluginId)-\(targetOverview.target.id)")
        }
        .padding(.vertical, 6)
    }

    // MARK: - Level 3: Plugin Target Detail

    @ViewBuilder
    private func pluginTargetDetailSubpage(
        pluginId: String,
        targetId: String,
        resolved: (item: PluginAgentOverviewItem, target: PluginAgentTargetOverview)?
    ) -> some View {
        if let resolved {
            let item = resolved.item
            let targetOverview = resolved.target
            let key = draftKey(pluginId, targetId)
            let draftBinding = Binding<PluginPolicyDraft>(
                get: { pluginDrafts[key] ?? makeDraft(from: targetOverview.policy) },
                set: { pluginDrafts[key] = $0 }
            )

            VStack(spacing: 0) {
                ScrollView {
                    VStack(alignment: .leading, spacing: 18) {
                        SettingsGroup("基本权限") {
                            VStack(alignment: .leading, spacing: 10) {
                                HStack {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(targetOverview.target.name)
                                            .font(.system(size: 13, weight: .semibold))
                                        Text(item.pluginName)
                                            .font(.system(size: 11))
                                            .foregroundStyle(.secondary)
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

                                Divider()

                                VStack(alignment: .leading, spacing: 6) {
                                    Text("访问模式")
                                        .font(.system(size: 11, weight: .medium))
                                        .foregroundStyle(.secondary)
                                    Picker("访问模式", selection: draftBinding.accessMode) {
                                        Text("仅只读").tag("read_only")
                                        Text("读写（写会话审批 / 高危逐次审批）").tag("write_with_approval")
                                    }
                                    .labelsHidden()
                                    .pickerStyle(.segmented)
                                }
                            }
                        }

                        if AgentPluginPolicyUI.showsScopeRules(for: item.aiPolicy) {
                            let scopeLabel = item.aiPolicy?.scopeLabel ?? "Namespace"
                            SettingsGroup("\(scopeLabel) 作用域") {
                                VStack(alignment: .leading, spacing: 10) {
                                    HStack(spacing: 10) {
                                        VStack(alignment: .leading, spacing: 3) {
                                            Text("允许的 \(scopeLabel)（逗号分隔，支持 prefix* 或 *）")
                                                .font(.system(size: 10.5))
                                                .foregroundStyle(.secondary)
                                            TextField("default, app-*", text: draftBinding.allowedScopesText)
                                                .textFieldStyle(.roundedBorder)
                                                .font(.system(size: 11.5, design: .monospaced))
                                        }
                                        VStack(alignment: .leading, spacing: 3) {
                                            Text("禁止的 \(scopeLabel)")
                                                .font(.system(size: 10.5))
                                                .foregroundStyle(.secondary)
                                            TextField("kube-system, kube-node-lease", text: draftBinding.deniedScopesText)
                                                .textFieldStyle(.roundedBorder)
                                                .font(.system(size: 11.5, design: .monospaced))
                                        }
                                    }

                                    if !targetOverview.target.knownScopes.isEmpty {
                                        let selectedScopes = Set(splitScopes(draftBinding.wrappedValue.allowedScopesText))
                                        VStack(alignment: .leading, spacing: 6) {
                                            Text("快捷选择")
                                                .font(.system(size: 10.5))
                                                .foregroundStyle(.secondary)
                                            ScrollView(.horizontal, showsIndicators: false) {
                                                HStack(spacing: 5) {
                                                    ForEach(targetOverview.target.knownScopes, id: \.self) { scope in
                                                        let active = selectedScopes.contains(scope)
                                                        Button(scope) {
                                                            var current = splitScopes(draftBinding.wrappedValue.allowedScopesText)
                                                            if let idx = current.firstIndex(of: scope) {
                                                                current.remove(at: idx)
                                                            } else {
                                                                current.append(scope)
                                                            }
                                                            var next = draftBinding.wrappedValue
                                                            next.allowedScopesText = current.joined(separator: ", ")
                                                            draftBinding.wrappedValue = next
                                                        }
                                                        .font(.system(size: 10.5, weight: active ? .medium : .regular))
                                                        .padding(.horizontal, 8)
                                                        .padding(.vertical, 3)
                                                        .background(active ? Color.accentColor.opacity(0.16) : Color.primary.opacity(0.05))
                                                        .foregroundStyle(active ? Color.accentColor : .secondary)
                                                        .clipShape(Capsule())
                                                        .buttonStyle(.plain)
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }

                        if AgentPluginPolicyUI.showsResourceDenylist(for: item.aiPolicy) {
                            SettingsGroup("资源保护") {
                                toggleRow(
                                    title: "禁止读取 Secret（推荐保持开启）",
                                    subtitle: "默认拦截敏感资源读取请求，降低凭据泄露风险。",
                                    isOn: draftBinding.denySecretRead
                                )
                            }
                        }

                        SettingsGroup("允许暴露的 MCP 工具") {
                            let configurableTools = item.tools.filter { !$0.isListTargets }
                            if configurableTools.isEmpty {
                                Text("此插件暂无可配置工具")
                                    .font(.system(size: 12))
                                    .foregroundStyle(.secondary)
                            } else {
                                VStack(alignment: .leading, spacing: 8) {
                                    ForEach(Array(configurableTools.enumerated()), id: \.element.id) { idx, tool in
                                        if idx > 0 { Divider() }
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
                                        let badgeTint: Color = tool.mode == "high_risk" ? .red : (tool.mode == "write" ? .orange : Color.accentColor)
                                        HStack(spacing: 8) {
                                            VStack(alignment: .leading, spacing: 2) {
                                                HStack(spacing: 6) {
                                                    statusPill(text: badge, tint: badgeTint)
                                                    Text(tool.title)
                                                        .font(.system(size: 12, weight: .medium))
                                                }
                                                Text(tool.mcpName)
                                                    .font(.system(size: 10, design: .monospaced))
                                                    .foregroundStyle(.secondary)
                                            }
                                            Spacer()
                                            Toggle("", isOn: isOn)
                                                .labelsHidden()
                                                .toggleStyle(.switch)
                                        }
                                    }
                                }
                            }
                        }
                    }
                    .padding(24)
                }

                Divider()

                HStack(spacing: 12) {
                    if let pluginPolicyMessage {
                        Text(pluginPolicyMessage)
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                            .truncationMode(.tail)
                    }
                    Spacer()
                    Button("保存策略") {
                        Task { await savePluginPolicy(pluginId: pluginId, targetId: targetId) }
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                }
                .padding(.horizontal, 24)
                .padding(.vertical, 12)
                .background(chrome.surfaceBg)
            }
        } else {
            VStack(alignment: .leading, spacing: 12) {
                Text("未找到该插件目标，可能已被移除或尚未加载。")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                Button("返回插件能力边界") {
                    route = .plugins
                }
                .controlSize(.small)
            }
            .padding(24)
        }
    }

    // MARK: - Level 2: Activity

    private var activitySubpage: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsGroup("活跃 AI 会话") {
                    if sessions.isEmpty {
                        Text("暂无活跃会话")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    } else {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(Array(sessions.enumerated()), id: \.element.sessionId) { idx, session in
                                if idx > 0 { Divider() }
                                HStack(spacing: 10) {
                                    VStack(alignment: .leading, spacing: 2) {
                                        Text(session.agentName)
                                            .font(.system(size: 12.5, weight: .medium))
                                        Text("jobs \(session.openJobCount) · shells \(session.openShellCount)")
                                            .font(.system(size: 10.5))
                                            .foregroundStyle(.secondary)
                                    }
                                    Spacer()
                                    Button("撤销") {
                                        AgentGateway.shared.revokeSession(session.sessionId)
                                        refresh()
                                    }
                                    .font(.system(size: 11))
                                    .controlSize(.small)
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
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(Array(auditEvents.reversed().enumerated()), id: \.element.id) { idx, event in
                                if idx > 0 { Divider() }
                                HStack(alignment: .top, spacing: 8) {
                                    Text(event.type)
                                        .font(.system(size: 10, design: .monospaced))
                                        .foregroundStyle(.secondary)
                                        .frame(width: 144, alignment: .leading)
                                    VStack(alignment: .leading, spacing: 2) {
                                        if event.type == "agent.database", let agent = event.agent {
                                            Text(agent).font(.system(size: 11, weight: .medium))
                                        }
                                        if let tool = event.tool {
                                            Text(tool)
                                                .font(.system(size: 11, weight: .medium))
                                        }
                                        if let command = event.command {
                                            Text(command)
                                                .font(.system(size: 10, design: .monospaced))
                                                .lineLimit(3)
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
            }
            .padding(24)
        }
    }

    // MARK: - Level 2: Setup

    private var setupSubpage: some View {
        let mcpPath = "\(Bundle.main.bundleURL.path)/Contents/MacOS/orbit-mcp"
        let cliPath = "\(Bundle.main.bundleURL.path)/Contents/MacOS/orbit-cli"
        let claudeCommand = "claude mcp add hostwren -- \"\(mcpPath)\""
        let codexSnippet = "[mcp_servers.hostwren]\ncommand = \"\(mcpPath)\""

        return ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsGroup("本地二进制路径") {
                    VStack(alignment: .leading, spacing: 10) {
                        setupCommandRow(key: "mcp", title: "MCP bridge", value: mcpPath)
                        Divider()
                        setupCommandRow(key: "cli", title: "CLI 工具", value: cliPath)
                    }
                }

                SettingsGroup("客户端配置示例") {
                    VStack(alignment: .leading, spacing: 12) {
                        setupCommandRow(key: "claude", title: "Claude Code", value: claudeCommand)
                        Divider()
                        setupCommandRow(key: "codex", title: "Codex (~/.codex/config.toml)", value: codexSnippet)
                    }
                }
            }
            .padding(24)
        }
    }

    // MARK: - Shared Helpers

    private func toggleRow(
        title: String,
        subtitle: String? = nil,
        isOn: Binding<Bool>,
        identifier: String? = nil
    ) -> some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(title)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.primary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 8)
            if let identifier {
                Toggle("", isOn: isOn)
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .accessibilityIdentifier(identifier)
            } else {
                Toggle("", isOn: isOn)
                    .labelsHidden()
                    .toggleStyle(.switch)
            }
        }
    }

    private func setupCommandRow(key: String, title: String, value: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(title)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(.primary)
                Spacer()
                copyButton(key: key, value: value, label: "复制")
            }
            Text(value)
                .font(.system(size: 10.5, design: .monospaced))
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(8)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 6))
        }
    }

    private func copyButton(key: String, value: String, label: String) -> some View {
        let isCopied = copiedKey == key
        return Button(isCopied ? "已复制" : label) {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(value, forType: .string)
            copiedKey = key
            DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
                if copiedKey == key {
                    copiedKey = nil
                }
            }
        }
        .font(.system(size: 10.5))
        .controlSize(.mini)
    }

    private func statusPill(text: String, tint: Color) -> some View {
        Text(text)
            .font(.system(size: 9.5, weight: .medium))
            .padding(.horizontal, 6)
            .padding(.vertical, 1.5)
            .background(tint.opacity(0.14))
            .foregroundStyle(tint)
            .clipShape(Capsule())
    }

    // MARK: - Summaries

    private var serverExposureSummary: String {
        _ = revision
        let total = inventoryState.servers.count
        guard total > 0 else { return "暂无" }
        let exposed = inventoryState.servers.filter { AgentExposureStore.shared.isEnabled(serverId: $0.id) }.count
        return "已开放 \(exposed)/\(total)"
    }

    private var databaseExposureSummary: String {
        _ = revision
        let total = inventoryState.databaseConnections.count
        guard total > 0 else { return "暂无" }
        let exposed = inventoryState.databaseConnections.filter { AgentExposureStore.shared.isEnabled(databaseId: $0.id) }.count
        return "已开放 \(exposed)/\(total)"
    }

    private var pluginExposureSummary: String {
        guard !pluginAgentItems.isEmpty else { return "暂无插件" }
        let allTargets = pluginAgentItems.flatMap { item in
            item.targets.map { (item.pluginId, $0) }
        }
        let exposed = allTargets.filter { pluginId, target in
            let key = draftKey(pluginId, target.target.id)
            return pluginDrafts[key]?.enabled ?? target.policy.enabled
        }.count
        return "\(pluginAgentItems.count) 个插件 · \(exposed)/\(allTargets.count) 已开放"
    }

    private var activitySummary: String {
        sessions.isEmpty ? "\(auditEvents.count) 条活动" : "\(sessions.count) 个活跃会话"
    }

    private var lastActivityLabel: String {
        guard let date = auditEvents.last?.timestamp else {
            return "最后活动：暂无"
        }
        let formatter = RelativeDateTimeFormatter()
        formatter.unitsStyle = .short
        return "最后活动：" + formatter.localizedString(for: date, relativeTo: Date())
    }

    // MARK: - Server Filtering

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

    private func restartGateway() {
        do {
            try AgentGateway.shared.restart()
            sessions = []
            errorMessage = nil
            if !gatewayEnabled {
                gatewayEnabled = true
            }
        } catch {
            errorMessage = "无法重启 AI Agent 网关：\(error.localizedDescription)"
        }
        refresh()
    }

    private func refresh() {
        gatewayRunning = AgentGateway.shared.isRunning
        gatewayHealthy = AgentGateway.shared.isSocketHealthy
        sessions = AgentGateway.shared.activeSessions
        auditEvents = AgentAuditStore.shared.recent(limit: 20)
        _ = revision
    }

    // MARK: - Plugin Policy State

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

    private func splitScopes(_ text: String) -> [String] {
        text.split(separator: ",")
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
    }

    private func resolvePluginTarget(pluginId: String, targetId: String) -> (item: PluginAgentOverviewItem, target: PluginAgentTargetOverview)? {
        guard let item = pluginAgentItems.first(where: { $0.pluginId == pluginId }),
              let target = item.targets.first(where: { $0.target.id == targetId }) else {
            return nil
        }
        return (item, target)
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
                    "allowedScopes": splitScopes(draft.allowedScopesText),
                    "deniedScopes": splitScopes(draft.deniedScopesText),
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
}

private struct AgentNavigationRow: View {
    let icon: String
    let title: String
    let subtitle: String
    let summary: String
    let identifier: String
    let action: () -> Void

    @State private var isHovered = false

    var body: some View {
        Button(action: action) {
            HStack(spacing: 12) {
                Image(systemName: icon)
                    .font(.system(size: 13, weight: .medium))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 28, height: 28)
                    .background(Color.accentColor.opacity(0.12))
                    .clipShape(RoundedRectangle(cornerRadius: 7))

                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.system(size: 12.5, weight: .medium))
                        .foregroundStyle(.primary)
                    Text(subtitle)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer(minLength: 8)

                Text(summary)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Image(systemName: "chevron.right")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 8)
            .background(isHovered ? Color.primary.opacity(0.05) : Color.clear)
            .clipShape(RoundedRectangle(cornerRadius: 6))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .onHover { isHovered = $0 }
        .accessibilityIdentifier(identifier)
    }
}
