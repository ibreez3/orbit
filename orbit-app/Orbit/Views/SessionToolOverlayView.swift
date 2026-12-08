import Combine
import SwiftUI

struct SessionToolOverlayView: View {
    enum DisplayMode {
        case floating
        case pinned
        case bottomPinned
    }

    let appState: AppState
    var mode: DisplayMode = .floating
    var pinnedWidth: CGFloat = 460
    var pinnedHeight: CGFloat = 280
    @EnvironmentObject private var toolState: ToolState
    @EnvironmentObject private var inventoryState: InventoryState
    @ObservedObject private var sftpDrawer: SftpDrawerState

    init(
        appState: AppState,
        mode: DisplayMode = .floating,
        pinnedWidth: CGFloat = 460,
        pinnedHeight: CGFloat = 280
    ) {
        self.appState = appState
        self.mode = mode
        self.pinnedWidth = pinnedWidth
        self.pinnedHeight = pinnedHeight
        self._sftpDrawer = ObservedObject(wrappedValue: appState.sftpDrawer)
    }

    var body: some View {
        if let state = toolState.activeTool,
           state.tool != .ai,
           matchesMode(state) {
            let isPinned = state.presentation == .pinned
            let isBottom = mode == .bottomPinned
            let floatingSize = state.tool == .sftp
                ? CGSize(width: 540, height: 600)
                : CGSize(width: 420, height: 520)
            let card = FloatingToolCard(
                title: title(for: state.tool),
                subtitle: subtitle(for: state.boundContext),
                isPinned: isPinned,
                pinnedWidth: pinnedWidth,
                pinnedHeight: isBottom ? pinnedHeight : nil,
                floatingSize: floatingSize,
                dockPlacement: state.tool == .sftp ? sftpDrawer.dockPlacement : nil,
                onToggleDockPlacement: state.tool == .sftp ? { sftpDrawer.toggleDockPlacement() } : nil,
                onPin: { appState.toggleOverlayToolPin() },
                onExpand: canExpand(state.tool) ? { expand(state.tool, context: state.boundContext) } : nil,
                onClose: { appState.closeOverlayTool() }
            ) {
                content(for: state)
            }

            if isPinned {
                card
            } else {
                card
                    .padding(.top, 14)
                    .padding(.trailing, 14)
                    .transition(.scale(scale: 0.98).combined(with: .opacity))
            }
        }
    }

    private func matchesMode(_ state: BoundToolState) -> Bool {
        switch mode {
        case .floating:
            return state.presentation != .pinned
        case .pinned:
            if state.presentation != .pinned { return false }
            if state.tool == .sftp && sftpDrawer.dockPlacement == .bottom { return false }
            return true
        case .bottomPinned:
            return state.presentation == .pinned && state.tool == .sftp && sftpDrawer.dockPlacement == .bottom
        }
    }

    private func canExpand(_ tool: SessionTool) -> Bool {
        tool == .sftp || tool == .monitor
    }

    @ViewBuilder
    private func content(for state: BoundToolState) -> some View {
        switch state.tool {
        case .sftp:
            SftpQuickOverlay(appState: appState, context: state.boundContext)
        case .monitor:
            MonitorQuickOverlay(appState: appState, context: state.boundContext)
        case .tunnels:
            SessionTunnelView(
                appState: appState,
                serverId: state.boundContext.serverId,
                ownerSession: state.boundContext.tabId,
                showHeaderTitle: false
            )
        case .logs:
            LogsQuickOverlay(context: state.boundContext)
        case .snippets:
            SnippetsQuickOverlay(appState: appState, context: state.boundContext)
        case .ai:
            EmptyView()
        }
    }

    private func title(for tool: SessionTool) -> String {
        switch tool {
        case .ai:       return "AI 助手"
        case .sftp:     return "文件管理 (SFTP)"
        case .monitor:  return "资源监控"
        case .tunnels:  return "SSH 隧道"
        case .logs:     return "审计日志"
        case .snippets: return "命令片段"
        }
    }

    private func subtitle(for context: ActiveSessionContext) -> String {
        context.serverName ?? "暂无活动会话"
    }

    private func expand(_ tool: SessionTool, context: ActiveSessionContext) {
        switch tool {
        case .sftp:
            if let serverId = context.serverId,
               let server = inventoryState.servers.first(where: { $0.id == serverId }) {
                appState.addTab(server: server, type: .sftp)
                appState.closeOverlayTool()
            }
        case .monitor:
            if let serverId = context.serverId,
               let server = inventoryState.servers.first(where: { $0.id == serverId }) {
                appState.addTab(server: server, type: .monitor)
                appState.closeOverlayTool()
            }
        default:
            break
        }
    }
}

private struct SftpQuickOverlay: View {
    let appState: AppState
    let context: ActiveSessionContext

    var body: some View {
        if let tabId = context.tabId, let tab = appState.tabs.first(where: { $0.id == tabId }) {
            SftpView(
                tab: tab,
                appState: appState,
                compact: true,
                serverIdOverride: context.serverId,
                channelIdOverride: context.sessionId
            )
            .id("\(tab.id)-\(context.serverId ?? "")")
        } else {
            Text("请先连接服务器").foregroundStyle(.secondary)
        }
    }
}

private struct MonitorQuickOverlay: View {
    private struct NetworkSample {
        let serverId: String
        let interface: String?
        let rxBytes: UInt64
        let txBytes: UInt64
        let timestamp: Date
    }

    let appState: AppState
    @State private var stats: ServerStats?
    @State private var loading = false
    @State private var error: String?
    @State private var refreshTask: Task<Void, Never>?
    @State private var lastNetworkSample: NetworkSample?
    @State private var sampleCount = 0
    let context: ActiveSessionContext

    private let autoRefreshTimer = Timer.publish(every: 3, on: .main, in: .common).autoconnect()

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 8) {
                    Text("实时快照")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(.secondary)
                        .accessibilityIdentifier("monitorOverlayTitle")

                    Spacer()

                    Button(action: refresh) {
                        HStack(spacing: 4) {
                            Image(systemName: "arrow.clockwise")
                                .font(.system(size: 10, weight: .medium))
                                .rotationEffect(.degrees(loading ? 360 : 0))
                                .animation(loading ? .linear(duration: 1).repeatForever(autoreverses: false) : .default, value: loading)
                            Text("刷新")
                                .font(.system(size: 10.5))
                        }
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                    .disabled(context.serverId == nil || loading)
                    .help("刷新监控数据")
                }

                if context.serverId == nil {
                    emptyState("当前没有可监控的 SSH 会话")
                } else if let error, hasNoUsableStats {
                    errorState(error)
                } else if let stats {
                    statsContent(stats)
                } else if let error {
                    errorState(error)
                } else {
                    loadingState
                }
            }
            .padding(12)
        }
        .onAppear(perform: start)
        .onReceive(autoRefreshTimer) { _ in
            if context.serverId != nil && !loading {
                refresh()
            }
        }
        .onDisappear {
            refreshTask?.cancel()
            refreshTask = nil
        }
    }

    private func start() {
        lastNetworkSample = nil
        sampleCount = 0
        refresh()
    }

    private func refresh() {
        guard let serverId = context.serverId else { return }
        refreshTask?.cancel()
        loading = true
        error = nil

        refreshTask = Task {
            do {
                let raw = try await appState.bridge.getServerStatsAsync(serverId: serverId)
                guard !Task.isCancelled else { return }
                let now = Date()
                await MainActor.run {
                    stats = statsWithNetworkRates(raw, serverId: serverId, at: now)
                    sampleCount += 1
                    loading = false
                }
            } catch {
                guard !Task.isCancelled else { return }
                await MainActor.run {
                    self.error = "获取监控数据失败: \(error.localizedDescription)"
                    loading = false
                }
            }
        }
    }

    private func statsWithNetworkRates(_ raw: ServerStats, serverId: String, at timestamp: Date) -> ServerStats {
        var rxKbps = raw.net_rx_kbps
        var txKbps = raw.net_tx_kbps

        if let rxBytes = raw.net_rx_bytes, let txBytes = raw.net_tx_bytes {
            if let previous = lastNetworkSample,
               previous.serverId == serverId,
               previous.interface == raw.net_interface {
                let elapsed = max(timestamp.timeIntervalSince(previous.timestamp), 0.001)
                if rxBytes >= previous.rxBytes {
                    rxKbps = Double(rxBytes - previous.rxBytes) / 1024.0 / elapsed
                }
                if txBytes >= previous.txBytes {
                    txKbps = Double(txBytes - previous.txBytes) / 1024.0 / elapsed
                }
            }
            lastNetworkSample = NetworkSample(
                serverId: serverId,
                interface: raw.net_interface,
                rxBytes: rxBytes,
                txBytes: txBytes,
                timestamp: timestamp
            )
        } else {
            lastNetworkSample = nil
        }

        return ServerStats(
            cpu_usage: raw.cpu_usage,
            mem_total_mb: raw.mem_total_mb,
            mem_used_mb: raw.mem_used_mb,
            mem_percent: raw.mem_percent,
            disk_total: raw.disk_total,
            disk_used: raw.disk_used,
            disk_percent: raw.disk_percent,
            net_rx_kbps: rxKbps,
            net_tx_kbps: txKbps,
            net_rx_bytes: raw.net_rx_bytes,
            net_tx_bytes: raw.net_tx_bytes,
            net_interface: raw.net_interface,
            uptime: raw.uptime,
            load_avg: raw.load_avg,
            disks: raw.disks,
            disk_read_bytes: raw.disk_read_bytes,
            disk_write_bytes: raw.disk_write_bytes,
            os_name: raw.os_name,
            kernel: raw.kernel,
            cpu_model: raw.cpu_model,
            cpu_cores: raw.cpu_cores,
            hostname: raw.hostname,
            ip_addresses: raw.ip_addresses,
            tcp_established: raw.tcp_established,
            tcp_listen: raw.tcp_listen
        )
    }

    @ViewBuilder
    private func statsContent(_ stats: ServerStats) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 8) {
                compactMetric(
                    "CPU",
                    value: percentage(stats.cpu_usage),
                    detail: "当前利用率",
                    icon: "cpu",
                    tint: .cyan,
                    progress: stats.cpu_usage
                )
                compactMetric(
                    "内存",
                    value: percentage(stats.mem_percent),
                    detail: "\(formatMB(stats.mem_used_mb)) / \(formatMB(stats.mem_total_mb))",
                    icon: "memorychip",
                    tint: .purple,
                    progress: stats.mem_percent
                )
            }

            HStack(spacing: 8) {
                compactMetric(
                    "磁盘",
                    value: percentage(stats.disk_percent),
                    detail: "\(stats.disk_used) / \(stats.disk_total)",
                    icon: "harddrive",
                    tint: .orange,
                    progress: stats.disk_percent
                )
                compactInfo(
                    "系统负载",
                    value: stats.load_avg.isEmpty ? "N/A" : stats.load_avg,
                    detail: "1m / 5m / 15m 平均负载",
                    icon: "waveform.path.ecg"
                )
            }

            networkCard(stats)

            if !stats.disks.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("磁盘分区 (\(stats.disks.count))")
                        .font(.system(size: 10.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                    ForEach(stats.disks.prefix(5)) { disk in
                        VStack(alignment: .leading, spacing: 2) {
                            HStack {
                                Text(disk.mount_point)
                                    .font(.system(size: 10.5, design: .monospaced))
                                    .lineLimit(1)
                                Spacer()
                                Text("\(disk.used)/\(disk.total) (\(Int(disk.percent))%)")
                                    .font(.system(size: 10, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                            ProgressView(value: min(max(disk.percent / 100.0, 0), 1))
                                .tint(disk.percent >= 80 ? .red : .accentColor)
                        }
                    }
                }
                .padding(10)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            if !stats.os_name.isEmpty || !stats.ip_addresses.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text("系统信息")
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        Button("复制") {
                            let info = [
                                "OS: \(stats.os_name)",
                                "Kernel: \(stats.kernel)",
                                "CPU: \(stats.cpu_model) (\(stats.cpu_cores)C)",
                                "IP: \(stats.ip_addresses)",
                                "TCP: Estab \(stats.tcp_established) / Listen \(stats.tcp_listen)"
                            ].joined(separator: "\n")
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(info, forType: .string)
                        }
                        .buttonStyle(.plain)
                        .font(.system(size: 10))
                        .foregroundStyle(Color.accentColor)
                    }
                    if !stats.os_name.isEmpty {
                        Text(stats.os_name)
                            .font(.system(size: 10.5))
                            .lineLimit(1)
                    }
                    if !stats.ip_addresses.isEmpty {
                        Text("IP: \(stats.ip_addresses)")
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .lineLimit(1)
                    }
                    Text("TCP 活跃 \(stats.tcp_established) · 监听 \(stats.tcp_listen)")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                }
                .padding(10)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            HStack(spacing: 8) {
                Image(systemName: "clock")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Text("运行时间")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Spacer(minLength: 4)
                Text(formatUptime(stats.uptime))
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.primary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 8)
            .background(Color.primary.opacity(0.04))
            .clipShape(RoundedRectangle(cornerRadius: 8))

            if let error {
                HStack(alignment: .top, spacing: 6) {
                    Image(systemName: "exclamationmark.triangle")
                        .font(.system(size: 10))
                        .foregroundStyle(.orange)
                    Text(error)
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                        .lineLimit(2)
                }
                .padding(8)
                .background(Color.orange.opacity(0.08))
                .clipShape(RoundedRectangle(cornerRadius: 6))
            }
        }
    }

    private func compactMetric(
        _ title: String,
        value: String,
        detail: String,
        icon: String,
        tint: Color,
        progress: Double
    ) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Image(systemName: icon)
                    .font(.system(size: 10))
                    .foregroundStyle(tint)
                Text(title)
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
            }
            Text(value)
                .font(.system(size: 18, weight: .bold, design: .rounded))
                .foregroundStyle(.primary)
            ProgressView(value: clamped(progress) / 100)
                .tint(tint)
                .scaleEffect(y: 1.2, anchor: .center)
            Text(detail)
                .font(.system(size: 10, design: .monospaced))
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
        .padding(10)
        .frame(maxWidth: .infinity, minHeight: 88, alignment: .leading)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func compactInfo(_ title: String, value: String, detail: String, icon: String) -> some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 5) {
                Image(systemName: icon)
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                Text(title)
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
            }
            Text(value)
                .font(.system(size: 15, weight: .semibold, design: .rounded))
                .lineLimit(1)
                .minimumScaleFactor(0.75)
            Spacer(minLength: 4)
            Text(detail)
                .font(.system(size: 10))
                .foregroundStyle(.secondary)
                .lineLimit(1)
        }
        .padding(10)
        .frame(maxWidth: .infinity, minHeight: 88, alignment: .leading)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func networkCard(_ stats: ServerStats) -> some View {
        HStack(spacing: 12) {
            Image(systemName: "arrow.down.arrow.up")
                .font(.system(size: 12, weight: .medium))
                .foregroundStyle(.blue)
                .frame(width: 22)

            VStack(alignment: .leading, spacing: 4) {
                HStack(spacing: 6) {
                    Text("网络吞吐")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                    if let iface = stats.net_interface, !iface.isEmpty {
                        Text(iface)
                            .font(.system(size: 9.5, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(Color.primary.opacity(0.06))
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                }

                if stats.net_rx_kbps == nil && stats.net_tx_kbps == nil && sampleCount <= 1 {
                    Text("正在采集网络速率…")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                } else {
                    HStack(spacing: 16) {
                        Text("↓ \(formatRate(stats.net_rx_kbps))")
                        Text("↑ \(formatRate(stats.net_tx_kbps))")
                    }
                    .font(.system(size: 13, weight: .semibold, design: .monospaced))
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                }
            }

            Spacer(minLength: 0)
        }
        .padding(10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func formatUptime(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return "N/A" }
        guard trimmed.lowercased().hasPrefix("up ") else { return trimmed }
        var text = String(trimmed.dropFirst(3))
        let replacements: [(String, String)] = [
            (" weeks", "周"), (" week", "周"),
            (" days", "天"), (" day", "天"),
            (" hours", "小时"), (" hour", "小时"),
            (" minutes", "分"), (" minute", "分"),
            (",", "")
        ]
        for (en, zh) in replacements {
            text = text.replacingOccurrences(of: en, with: zh)
        }
        return text.trimmingCharacters(in: .whitespaces)
    }

    private var loadingState: some View {
        VStack(spacing: 10) {
            ProgressView()
                .scaleEffect(0.8)
            Text("正在获取 CPU、内存、磁盘和负载数据...")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
        }
        .frame(maxWidth: .infinity, minHeight: 180)
    }

    private func emptyState(_ message: String) -> some View {
        Text(message)
            .font(.system(size: 11))
            .foregroundStyle(.secondary)
            .frame(maxWidth: .infinity, minHeight: 180)
    }

    private func errorState(_ message: String) -> some View {
        VStack(spacing: 10) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 20))
                .foregroundStyle(.orange)
            Text(message)
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Button("重试") {
                refresh()
            }
            .buttonStyle(.borderless)
            .disabled(context.serverId == nil || loading)
        }
        .frame(maxWidth: .infinity, minHeight: 180)
    }

    private func percentage(_ value: Double) -> String {
        String(format: "%.1f%%", value)
    }

    private func clamped(_ value: Double) -> Double {
        min(max(value, 0), 100)
    }

    private func formatMB(_ mb: UInt64) -> String {
        if mb >= 1024 { return String(format: "%.1fG", Double(mb) / 1024.0) }
        return "\(mb)M"
    }

    private func formatRate(_ value: Double?) -> String {
        guard let value else { return "N/A" }
        if value >= 1024 {
            return String(format: "%.1f MB/s", value / 1024.0)
        }
        return String(format: "%.1f KB/s", value)
    }

    private var hasNoUsableStats: Bool {
        guard let stats else { return true }
        return stats.mem_total_mb == 0 &&
            stats.disk_total.isEmpty &&
            stats.disk_used.isEmpty &&
            stats.uptime.isEmpty &&
            stats.load_avg.isEmpty
    }
}

private struct LogsQuickOverlay: View {
    @EnvironmentObject private var aiState: AIState
    let context: ActiveSessionContext

    var body: some View {
        let events = aiState.auditEventsByContext[context.identity] ?? []
        let recentEvents = Array(events.suffix(30).reversed())

        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 6) {
                Circle()
                    .fill(Color.green)
                    .frame(width: 6, height: 6)
                Text("当前会话审计记录已开启")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Spacer()
            }

            HStack(spacing: 8) {
                logStatCard("总数", value: "\(events.count)", tint: .blue)
                logStatCard("成功", value: "\(events.filter { $0.result == .succeeded }.count)", tint: .green)
                logStatCard("失败", value: "\(events.filter { $0.result == .failed }.count)", tint: .red)
            }

            if recentEvents.isEmpty {
                VStack(spacing: 8) {
                    Image(systemName: "list.bullet.rectangle")
                        .font(.system(size: 20))
                        .foregroundStyle(.tertiary)
                    Text("当前会话还没有审计事件")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 6) {
                        Text("最近事件")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(.secondary)
                        ForEach(recentEvents) { event in
                            logEventRow(event)
                        }
                    }
                }
            }
        }
        .padding(12)
    }

    private func logStatCard(_ title: String, value: String, tint: Color) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            Text(title)
                .font(.system(size: 10))
                .foregroundStyle(.secondary)
            Text(value)
                .font(.system(size: 16, weight: .bold, design: .rounded))
                .foregroundStyle(tint)
        }
        .padding(9)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func logEventRow(_ event: AuditEvent) -> some View {
        VStack(alignment: .leading, spacing: 5) {
            HStack(spacing: 6) {
                Circle()
                    .fill(resultColor(event.result))
                    .frame(width: 6, height: 6)
                Text(categoryTitle(event.category))
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                Text(resultTitle(event.result))
                    .font(.system(size: 9, weight: .medium))
                    .foregroundStyle(resultColor(event.result))
                Spacer(minLength: 0)
                Text(Self.timeFormatter.string(from: event.timestamp))
                    .font(.system(size: 9, design: .monospaced))
                    .foregroundStyle(.tertiary)
            }

            Text(event.summary)
                .font(.system(size: 11))
                .foregroundStyle(.primary)
                .lineLimit(2)

            if let target = event.target, !target.isEmpty {
                Text(target)
                    .font(.system(size: 9, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
        }
        .padding(8)
        .background(Color.primary.opacity(0.025))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private func categoryTitle(_ category: AuditCategory) -> String {
        switch category {
        case .connection: return "连接"
        case .terminalCommand: return "命令"
        case .aiAction: return "AI"
        case .sftp: return "SFTP"
        case .monitor: return "监控"
        case .database: return "数据库"
        case .tool: return "工具"
        case .error: return "错误"
        }
    }

    private func resultTitle(_ result: AuditResult) -> String {
        switch result {
        case .requested: return "请求"
        case .authorized: return "授权"
        case .denied: return "拒绝"
        case .succeeded: return "成功"
        case .failed: return "失败"
        case .canceled: return "取消"
        }
    }

    private func resultColor(_ result: AuditResult) -> Color {
        switch result {
        case .succeeded, .authorized:
            return .green
        case .failed, .denied:
            return .red
        case .canceled:
            return .orange
        case .requested:
            return .blue
        }
    }

    private static let timeFormatter: DateFormatter = {
        let formatter = DateFormatter()
        formatter.dateFormat = "HH:mm:ss"
        return formatter
    }()
}

private struct SnippetsQuickOverlay: View {
    let appState: AppState
    @EnvironmentObject private var snippetState: SnippetState
    let context: ActiveSessionContext

    @State private var searchText = ""
    @State private var selectedTag: String? = nil
    @AppStorage("snippetsGridMode") private var gridMode = true
    @AppStorage("snippetsAutoExecute") private var autoExecute = false
    @State private var pendingParamSnippet: CommandSnippet?
    @State private var pendingExecuteMode = false
    @State private var paramValues: [String: String] = [:]

    private var allTags: [String] {
        Array(Set(snippetState.snippets.flatMap(\.tags))).sorted()
    }

    private var filteredSnippets: [CommandSnippet] {
        let q = searchText.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return snippetState.snippets.filter { snippet in
            if let tag = selectedTag, !snippet.tags.contains(tag) { return false }
            guard !q.isEmpty else { return true }
            return snippet.name.lowercased().contains(q)
                || snippet.command.lowercased().contains(q)
                || snippet.description.lowercased().contains(q)
                || snippet.tags.contains(where: { $0.lowercased().contains(q) })
        }
    }

    private var activeServer: Server? {
        guard let serverId = context.serverId else { return nil }
        return appState.servers.first(where: { $0.id == serverId })
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                HStack(spacing: 4) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                    TextField("搜索命令片段...", text: $searchText)
                        .textFieldStyle(.plain)
                        .font(.system(size: 11.5))
                    if !searchText.isEmpty {
                        Button { searchText = "" } label: {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 10))
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 7)
                .padding(.vertical, 4)
                .background(Color.primary.opacity(0.05))
                .clipShape(RoundedRectangle(cornerRadius: 6))

                Button {
                    gridMode.toggle()
                } label: {
                    Image(systemName: gridMode ? "list.bullet" : "square.grid.2x2")
                        .font(.system(size: 11))
                        .frame(width: 24, height: 22)
                        .background(Color.primary.opacity(0.05))
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)
                .help(gridMode ? "切换为列表视图" : "切换为快捷网格视图")

                Button(action: { appState.openSnippetEditor() }) {
                    Image(systemName: "plus")
                        .font(.system(size: 11, weight: .semibold))
                        .frame(width: 24, height: 22)
                        .background(Color.accentColor.opacity(0.14))
                        .foregroundStyle(Color.accentColor)
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)
                .help("新建命令片段")
            }

            HStack(spacing: 6) {
                Toggle(isOn: $autoExecute) {
                    Text(autoExecute ? "点击直接执行 (带回车)" : "点击仅填入终端")
                        .font(.system(size: 10.5))
                        .foregroundStyle(autoExecute ? .orange : .secondary)
                }
                .toggleStyle(.switch)
                .controlSize(.mini)
                Spacer()
                Text("\(filteredSnippets.count) 条")
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
            }

            if !allTags.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 5) {
                        tagPill("全部", active: selectedTag == nil) { selectedTag = nil }
                        ForEach(allTags, id: \.self) { tag in
                            tagPill(tag, active: selectedTag == tag) {
                                selectedTag = selectedTag == tag ? nil : tag
                            }
                        }
                    }
                }
            }

            if let pending = pendingParamSnippet {
                parameterPromptCard(pending)
            }

            if filteredSnippets.isEmpty {
                VStack(spacing: 10) {
                    Image(systemName: "text.insert")
                        .font(.system(size: 20))
                        .foregroundStyle(.tertiary)
                    Text(snippetState.snippets.isEmpty ? "暂无命令片段" : "无匹配片段")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    if gridMode {
                        LazyVGrid(
                            columns: [GridItem(.adaptive(minimum: 118, maximum: 200), spacing: 6)],
                            spacing: 6
                        ) {
                            ForEach(filteredSnippets) { snippet in
                                snippetGridTile(snippet)
                            }
                        }
                    } else {
                        VStack(spacing: 6) {
                            ForEach(filteredSnippets) { snippet in
                                snippetListRow(snippet)
                            }
                        }
                    }
                }
            }
        }
        .padding(12)
    }

    private func tagPill(_ title: String, active: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 10.5, weight: active ? .semibold : .regular))
                .padding(.horizontal, 8)
                .padding(.vertical, 3)
                .background(active ? Color.accentColor.opacity(0.16) : Color.primary.opacity(0.05))
                .foregroundStyle(active ? Color.accentColor : .secondary)
                .clipShape(Capsule())
        }
        .buttonStyle(.plain)
    }

    private func snippetGridTile(_ snippet: CommandSnippet) -> some View {
        let hasParams = !SnippetTemplateResolver.extractCustomParameters(from: snippet.command).isEmpty
        return Button(action: { trigger(snippet, execute: autoExecute) }) {
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 4) {
                    Text(snippet.name)
                        .font(.system(size: 11.5, weight: .medium))
                        .lineLimit(1)
                    Spacer(minLength: 0)
                    if hasParams {
                        Image(systemName: "slider.horizontal.3")
                            .font(.system(size: 9))
                            .foregroundStyle(Color.accentColor)
                    }
                }
                Text(snippet.command)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.tail)
            }
            .padding(.horizontal, 8)
            .padding(.vertical, 7)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(Color.primary.opacity(0.045))
            .overlay(
                RoundedRectangle(cornerRadius: 6)
                    .stroke(Color.primary.opacity(0.06), lineWidth: 0.5)
            )
            .clipShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .help("\(snippet.name)\n\(snippet.command)")
        .contextMenu { snippetContextMenu(snippet) }
    }

    private func snippetListRow(_ snippet: CommandSnippet) -> some View {
        let hasParams = !SnippetTemplateResolver.extractCustomParameters(from: snippet.command).isEmpty
        return HStack(spacing: 6) {
            Button(action: { trigger(snippet, execute: autoExecute) }) {
                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 4) {
                        Text(snippet.name)
                            .font(.system(size: 12, weight: .medium))
                        if hasParams {
                            Text("参数")
                                .font(.system(size: 9, weight: .semibold))
                                .padding(.horizontal, 4)
                                .padding(.vertical, 1)
                                .background(Color.accentColor.opacity(0.14))
                                .foregroundStyle(Color.accentColor)
                                .clipShape(RoundedRectangle(cornerRadius: 3))
                        }
                    }
                    Text(snippet.command)
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
            }
            .buttonStyle(.plain)

            Button {
                trigger(snippet, execute: true)
            } label: {
                Image(systemName: "play.fill")
                    .font(.system(size: 10))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 22, height: 22)
                    .background(Color.accentColor.opacity(0.12))
                    .clipShape(RoundedRectangle(cornerRadius: 5))
            }
            .buttonStyle(.plain)
            .help("立即执行")
        }
        .padding(8)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 6))
        .contextMenu { snippetContextMenu(snippet) }
    }

    @ViewBuilder
    private func snippetContextMenu(_ snippet: CommandSnippet) -> some View {
        Button("仅填入终端") { trigger(snippet, execute: false) }
        Button("填入并执行") { trigger(snippet, execute: true) }
        Divider()
        Button("编辑") { appState.openSnippetEditor(snippet: snippet) }
        Button("删除", role: .destructive) { appState.deleteSnippet(snippet.id) }
    }

    private func parameterPromptCard(_ snippet: CommandSnippet) -> some View {
        let params = SnippetTemplateResolver.extractCustomParameters(from: snippet.command)
        let preview = SnippetTemplateResolver.resolve(
            template: snippet.command,
            server: activeServer,
            customValues: paramValues
        )
        return VStack(alignment: .leading, spacing: 8) {
            HStack {
                Label("填写参数 · \(snippet.name)", systemImage: "slider.horizontal.3")
                    .font(.system(size: 11.5, weight: .semibold))
                Spacer()
                Button { pendingParamSnippet = nil } label: {
                    Image(systemName: "xmark")
                        .font(.system(size: 10))
                }
                .buttonStyle(.plain)
            }

            ForEach(params) { param in
                HStack(spacing: 6) {
                    Text(param.name)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .frame(width: 78, alignment: .trailing)
                    TextField(param.defaultValue.isEmpty ? "输入 \(param.name)" : param.defaultValue, text: Binding(
                        get: { paramValues[param.name] ?? "" },
                        set: { paramValues[param.name] = $0 }
                    ))
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 11.5, design: .monospaced))
                    .onSubmit {
                        confirmParamSnippet(snippet, execute: pendingExecuteMode)
                    }
                }
            }

            Text(preview)
                .font(.system(size: 10.5, design: .monospaced))
                .foregroundStyle(.secondary)
                .lineLimit(2)
                .padding(6)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 5))

            HStack {
                Spacer()
                Button("仅填入") {
                    confirmParamSnippet(snippet, execute: false)
                }
                .controlSize(.small)
                Button("执行 ↵") {
                    confirmParamSnippet(snippet, execute: true)
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
            }
        }
        .padding(10)
        .background(Color.accentColor.opacity(0.06))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(Color.accentColor.opacity(0.25), lineWidth: 1)
        )
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private func trigger(_ snippet: CommandSnippet, execute: Bool) {
        let params = SnippetTemplateResolver.extractCustomParameters(from: snippet.command)
        if params.isEmpty {
            let resolved = SnippetTemplateResolver.resolve(
                template: snippet.command,
                server: activeServer,
                customValues: [:]
            )
            sendToTerminal(resolved, execute: execute)
            return
        }
        let history = SnippetTemplateResolver.loadHistory()
        var initial: [String: String] = [:]
        for p in params {
            initial[p.name] = history[p.name] ?? p.defaultValue
        }
        paramValues = initial
        pendingExecuteMode = execute
        pendingParamSnippet = snippet
    }

    private func confirmParamSnippet(_ snippet: CommandSnippet, execute: Bool) {
        SnippetTemplateResolver.saveHistory(paramValues)
        let resolved = SnippetTemplateResolver.resolve(
            template: snippet.command,
            server: activeServer,
            customValues: paramValues
        )
        pendingParamSnippet = nil
        sendToTerminal(resolved, execute: execute)
    }

    private func sendToTerminal(_ command: String, execute: Bool) {
        let payload = execute ? "\(command)\r" : command
        if let sessionId = context.sessionId {
            try? appState.sendTerminalInput(payload, sessionId: sessionId)
        } else {
            NSPasteboard.general.clearContents()
            NSPasteboard.general.setString(command, forType: .string)
        }
    }
}
