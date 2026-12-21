import SwiftUI
import AppKit
import Charts

enum MonitorTab: String, CaseIterable {
    case overview = "概览"
    case processes = "进程"
    case ports = "端口监听"
    case diagnostics = "网络诊断"

    var icon: String {
        switch self {
        case .overview: return "gauge.with.dots.needle.33percent"
        case .processes: return "cpu"
        case .ports: return "network"
        case .diagnostics: return "waveform.path.ecg"
        }
    }
}

enum ProcessSortField {
    case pid, user, cpu, mem, rss, stat, command
}

enum ProcessQuickFilter: String, CaseIterable {
    case all = "全部"
    case highCpu = "CPU > 5%"
    case highMem = "内存 > 2%"
}

enum PortSortField {
    case proto, port, address, state, pid, process
}

enum PortProtocolFilter: String, CaseIterable {
    case all = "全部"
    case tcp = "TCP"
    case udp = "UDP"
}

struct PingSummary: Equatable {
    let transmitted: Int
    let received: Int
    let packetLossPercent: Double
    let minMs: Double?
    let avgMs: Double?
    let maxMs: Double?

    static func parse(from output: String) -> PingSummary? {
        var transmitted: Int?
        var received: Int?
        var loss: Double?
        var minMs: Double?
        var avgMs: Double?
        var maxMs: Double?

        for rawLine in output.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            if line.contains("packets transmitted") {
                let parts = line.components(separatedBy: ",")
                for part in parts {
                    let trimmed = part.trimmingCharacters(in: .whitespaces)
                    if trimmed.contains("transmitted"), let n = firstNumber(in: trimmed) {
                        transmitted = Int(n)
                    } else if trimmed.contains("received"), let n = firstNumber(in: trimmed) {
                        received = Int(n)
                    } else if trimmed.contains("loss"), let n = firstNumber(in: trimmed) {
                        loss = n
                    }
                }
            } else if line.contains("min/avg/max") || line.hasPrefix("rtt ") || line.hasPrefix("round-trip ") {
                if let eqIdx = line.firstIndex(of: "=") {
                    let rhs = line[line.index(after: eqIdx)...].trimmingCharacters(in: .whitespaces)
                    let token = rhs.split(separator: " ").first.map(String.init) ?? ""
                    let values = token.split(separator: "/").compactMap { Double($0) }
                    if values.count >= 3 {
                        minMs = values[0]
                        avgMs = values[1]
                        maxMs = values[2]
                    }
                }
            }
        }

        guard let tx = transmitted, let rx = received else { return nil }
        let computedLoss = loss ?? (tx > 0 ? Double(tx - rx) / Double(tx) * 100.0 : 0)
        return PingSummary(
            transmitted: tx,
            received: rx,
            packetLossPercent: computedLoss,
            minMs: minMs,
            avgMs: avgMs,
            maxMs: maxMs
        )
    }

    private static func firstNumber(in text: String) -> Double? {
        let pattern = #"[0-9]+(\.[0-9]+)?"#
        guard let range = text.range(of: pattern, options: .regularExpression) else { return nil }
        return Double(text[range])
    }
}

private struct ProcessColumnLayout {
    let totalWidth: CGFloat
    let pid: CGFloat = 72
    let user: CGFloat = 96
    let cpu: CGFloat = 76
    let mem: CGFloat = 76
    let rss: CGFloat = 82
    let stat: CGFloat = 68
    let actions: CGFloat = 96
    let spacing: CGFloat = 12
    let horizontalPadding: CGFloat = 14

    static let minTableWidth: CGFloat = 900

    var command: CGFloat {
        let fixed = pid + user + cpu + mem + rss + stat + actions + spacing * 7 + horizontalPadding * 2
        return max(totalWidth - fixed, 220)
    }
}

private struct PortColumnLayout {
    let totalWidth: CGFloat
    let proto: CGFloat = 68
    let port: CGFloat = 84
    let state: CGFloat = 90
    let pid: CGFloat = 80
    let actions: CGFloat = 112
    let spacing: CGFloat = 12
    let horizontalPadding: CGFloat = 14

    static let minTableWidth: CGFloat = 840

    private var flexWidth: CGFloat {
        let fixed = proto + port + state + pid + actions + spacing * 6 + horizontalPadding * 2
        return max(totalWidth - fixed, 300)
    }

    var address: CGFloat {
        floor(flexWidth * 0.44)
    }

    var process: CGFloat {
        flexWidth - address
    }
}

struct MonitorView: View {
    @Environment(\.orbitThemeChrome) private var chrome
    let tab: TabItem
    let appState: AppState
    @StateObject private var monitorState = MonitorState()
    @State private var selectedTab: MonitorTab = .overview
    @State private var processSearchQuery = ""
    @State private var processFilter: ProcessQuickFilter = .all
    @State private var portSearchQuery = ""
    @State private var portProtocolFilter: PortProtocolFilter = .all
    @State private var sortField: ProcessSortField = .cpu
    @State private var sortAscending = false
    @State private var portSortField: PortSortField = .port
    @State private var portSortAscending = true
    @State private var hoveredProcessId: UInt32?
    @State private var hoveredPortId: String?
    @State private var pendingKillProcess: (pid: UInt32, name: String, force: Bool)?
    @State private var killActionNotice: String?
    @State private var copiedSysInfo = false
    @State private var diagTargetHost = "1.1.1.1"
    @State private var diagMode: String = "ping"
    @State private var diagPingCount: Int = 4
    @State private var diagLastCommand = ""
    @State private var diagOutput = ""
    @State private var diagRunning = false
    @AppStorage("monitorRefreshInterval") private var monitorRefreshInterval: Double = 3
    @AppStorage("monitorDiskThreshold") private var monitorDiskThreshold: Double = 80
    @AppStorage("monitorHistoryPoints") private var monitorHistoryPoints: Double = 60

    private let diagPresets = ["1.1.1.1", "8.8.8.8", "223.5.5.5", "github.com", "baidu.com"]

    var body: some View {
        VStack(spacing: 0) {
            headerBar
            Divider().opacity(0.6)

            switch selectedTab {
            case .overview:
                overviewContent
            case .processes:
                processContent
            case .ports:
                portsContent
            case .diagnostics:
                diagnosticsContent
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .onAppear {
            applyMonitorSettings()
            if let serverId = tab.serverId {
                monitorState.start(serverId: serverId, bridge: appState.bridge)
            }
        }
        .onDisappear {
            monitorState.stop()
        }
        .onChange(of: monitorRefreshInterval) { _ in applyMonitorSettings(restartAutoRefresh: true) }
        .onChange(of: monitorHistoryPoints) { _ in applyMonitorSettings() }
        .alert(
            pendingKillProcess?.force == true ? "确认强制终止进程 (SIGKILL)？" : "确认终止进程 (SIGTERM)？",
            isPresented: Binding(get: { pendingKillProcess != nil }, set: { if !$0 { pendingKillProcess = nil } })
        ) {
            Button("取消", role: .cancel) { pendingKillProcess = nil }
            Button(pendingKillProcess?.force == true ? "强制终止" : "终止", role: .destructive) {
                if let target = pendingKillProcess {
                    executeKill(pid: target.pid, force: target.force)
                }
                pendingKillProcess = nil
            }
        } message: {
            if let target = pendingKillProcess {
                Text("PID \(String(target.pid)) · \(target.name)")
            }
        }
    }

    private var headerBar: some View {
        HStack(spacing: 12) {
            HStack(spacing: 8) {
                Circle()
                    .fill(monitorState.error == nil ? Color.green : Color.orange)
                    .frame(width: 7, height: 7)

                Text(tab.serverName)
                    .font(.system(size: 13, weight: .semibold))
                    .lineLimit(1)

                Text("资源监控")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
            }

            Divider()
                .frame(height: 16)
                .opacity(0.6)

            HStack(spacing: 4) {
                ForEach(MonitorTab.allCases, id: \.self) { t in
                    let isSelected = selectedTab == t
                    let badgeCount = tabBadgeCount(for: t)
                    Button {
                        selectedTab = t
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: t.icon)
                                .font(.system(size: 10.5))
                            Text(t.rawValue)
                                .font(.system(size: 11.5, weight: isSelected ? .semibold : .medium))
                            if let count = badgeCount, count > 0 {
                                Text("\(count)")
                                    .font(.system(size: 10, weight: .medium, design: .monospaced))
                                    .foregroundStyle(isSelected ? Color.white.opacity(0.9) : .secondary)
                                    .padding(.horizontal, 5)
                                    .padding(.vertical, 1)
                                    .background(isSelected ? Color.white.opacity(0.18) : Color.primary.opacity(0.08))
                                    .clipShape(Capsule())
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 5)
                        .foregroundStyle(isSelected ? Color.white : .primary.opacity(0.85))
                        .background(
                            RoundedRectangle(cornerRadius: 6, style: .continuous)
                                .fill(isSelected ? Color.accentColor : Color.clear)
                        )
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(2)
            .background(Color.primary.opacity(0.05))
            .clipShape(RoundedRectangle(cornerRadius: 8, style: .continuous))

            Spacer(minLength: 8)

            if let notice = killActionNotice {
                Text(notice)
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(Color.accentColor)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color.accentColor.opacity(0.12))
                    .clipShape(Capsule())
            }

            if monitorState.autoRefresh {
                Text("\(monitorState.interval)s")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.tertiary)
            }

            Picker("", selection: $monitorState.autoRefresh) {
                Text("手动").tag(false)
                Text("自动").tag(true)
            }
            .labelsHidden()
            .pickerStyle(.segmented)
            .frame(width: 96)
            .onChange(of: monitorState.autoRefresh) { _ in
                if let serverId = tab.serverId {
                    monitorState.toggleAutoRefresh(serverId: serverId, bridge: appState.bridge)
                }
            }

            Button(action: {
                if let serverId = tab.serverId {
                    monitorState.refresh(serverId: serverId, bridge: appState.bridge)
                }
            }) {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(.secondary)
                    .frame(width: 26, height: 26)
                    .background(Color.primary.opacity(0.05))
                    .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                    .rotationEffect(.degrees(monitorState.loading ? 360 : 0))
                    .animation(monitorState.loading ? .linear(duration: 1).repeatForever(autoreverses: false) : .default, value: monitorState.loading)
            }
            .buttonStyle(.plain)
            .disabled(monitorState.loading)
            .help("立即刷新监控数据")
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(chrome.isCatppuccin ? AnyShapeStyle(chrome.topBarBg) : AnyShapeStyle(.ultraThinMaterial))
    }

    private func tabBadgeCount(for t: MonitorTab) -> Int? {
        switch t {
        case .processes: return monitorState.processes.isEmpty ? nil : monitorState.processes.count
        case .ports: return monitorState.ports.isEmpty ? nil : monitorState.ports.count
        case .overview, .diagnostics: return nil
        }
    }

    @ViewBuilder
    private var overviewContent: some View {
        if let error = monitorState.error {
            errorView(error)
        } else if let stats = monitorState.stats {
            ScrollView {
                VStack(spacing: 14) {
                    statsCards(stats)
                    infoCards(stats)
                    networkAndDiskIOGrid(stats)
                    if monitorState.history.count > 1 {
                        chartSection
                    }
                    if !stats.disks.isEmpty {
                        diskMountsSection(stats.disks)
                    }
                    systemInfoSection(stats)
                }
                .frame(maxWidth: 1200)
                .padding(.horizontal, 20)
                .padding(.vertical, 18)
                .frame(maxWidth: .infinity)
            }
        } else {
            loadingView
        }
    }

    @ViewBuilder
    private var processContent: some View {
        VStack(spacing: 12) {
            HStack(spacing: 10) {
                HStack(spacing: 7) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    TextField("搜索进程名称、用户、PID...", text: $processSearchQuery)
                        .textFieldStyle(.plain)
                        .font(.system(size: 12))
                    if !processSearchQuery.isEmpty {
                        Button(action: { processSearchQuery = "" }) {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .frame(maxWidth: 340)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .stroke(Color.primary.opacity(0.09), lineWidth: 1)
                )

                HStack(spacing: 4) {
                    ForEach(ProcessQuickFilter.allCases, id: \.self) { filter in
                        let active = processFilter == filter
                        Button {
                            processFilter = filter
                        } label: {
                            Text(filter.rawValue)
                                .font(.system(size: 11, weight: active ? .semibold : .regular))
                                .padding(.horizontal, 9)
                                .padding(.vertical, 4)
                                .foregroundStyle(active ? Color.accentColor : .secondary)
                                .background(active ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.03))
                                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                        }
                        .buttonStyle(.plain)
                    }
                }

                Spacer(minLength: 8)

                Text("显示 \(filteredProcesses.count) / \(monitorState.processes.count) 个进程")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.secondary)
            }

            if monitorState.processes.isEmpty && !monitorState.loading {
                VStack(spacing: 8) {
                    if let processError = monitorState.processError {
                        Image(systemName: "exclamationmark.triangle")
                            .font(.system(size: 20))
                            .foregroundStyle(.orange)
                        Text(processError)
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                    } else {
                        Text("暂无进程数据")
                            .font(.system(size: 12.5))
                            .foregroundStyle(.tertiary)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(tableCardBackground)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(tableCardBorder)
            } else {
                GeometryReader { proxy in
                    let layout = ProcessColumnLayout(totalWidth: max(proxy.size.width, ProcessColumnLayout.minTableWidth))
                    let needsHScroll = proxy.size.width < ProcessColumnLayout.minTableWidth
                    ScrollView(.horizontal, showsIndicators: needsHScroll) {
                        VStack(spacing: 0) {
                            processHeaderRow(layout: layout)
                            Divider().opacity(0.6)
                            if filteredProcesses.isEmpty {
                                VStack(spacing: 6) {
                                    Text("没有匹配的进程")
                                        .font(.system(size: 12.5))
                                        .foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                            } else {
                                ScrollView(.vertical) {
                                    LazyVStack(spacing: 0) {
                                        ForEach(Array(filteredProcesses.enumerated()), id: \.element.id) { index, proc in
                                            processRow(proc, index: index, layout: layout)
                                        }
                                    }
                                    .padding(.vertical, 2)
                                }
                            }
                        }
                        .frame(width: layout.totalWidth, height: proxy.size.height, alignment: .topLeading)
                    }
                }
                .background(tableCardBackground)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(tableCardBorder)
            }
        }
        .frame(maxWidth: 1360, maxHeight: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func processHeaderRow(layout: ProcessColumnLayout) -> some View {
        HStack(spacing: layout.spacing) {
            processHeaderCol("PID", width: layout.pid, alignment: .trailing, field: .pid)
            processHeaderCol("用户", width: layout.user, alignment: .leading, field: .user)
            processHeaderCol("CPU%", width: layout.cpu, alignment: .trailing, field: .cpu)
            processHeaderCol("MEM%", width: layout.mem, alignment: .trailing, field: .mem)
            processHeaderCol("RSS", width: layout.rss, alignment: .trailing, field: .rss)
            processHeaderCol("STAT", width: layout.stat, alignment: .center, field: .stat)
            processHeaderCol("命令", width: layout.command, alignment: .leading, field: .command)
            Text("操作")
                .frame(width: layout.actions, alignment: .trailing)
        }
        .font(.system(size: 11, weight: .semibold))
        .foregroundStyle(.secondary)
        .padding(.horizontal, layout.horizontalPadding)
        .padding(.vertical, 9)
        .background(Color.primary.opacity(0.04))
    }

    private func processHeaderCol(_ title: String, width: CGFloat, alignment: Alignment, field: ProcessSortField) -> some View {
        Button(action: {
            if sortField == field {
                sortAscending.toggle()
            } else {
                sortField = field
                sortAscending = (field == .pid || field == .user || field == .stat || field == .command)
            }
        }) {
            HStack(spacing: 3) {
                if alignment == .trailing { Spacer(minLength: 0) }
                Text(title)
                    .foregroundStyle(sortField == field ? .primary : .secondary)
                if sortField == field {
                    Image(systemName: sortAscending ? "chevron.up" : "chevron.down")
                        .font(.system(size: 8.5, weight: .semibold))
                        .foregroundStyle(Color.accentColor)
                }
                if alignment == .leading { Spacer(minLength: 0) }
            }
            .frame(width: width, alignment: alignment)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func processRow(_ proc: ServerProcess, index: Int, layout: ProcessColumnLayout) -> some View {
        let isHovered = hoveredProcessId == proc.pid
        return HStack(spacing: layout.spacing) {
            Text(String(proc.pid))
                .frame(width: layout.pid, alignment: .trailing)
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(.secondary)

            Text(proc.user)
                .frame(width: layout.user, alignment: .leading)
                .font(.system(size: 11.5))
                .lineLimit(1)
                .truncationMode(.tail)

            Text(String(format: "%.1f%%", proc.cpu))
                .frame(width: layout.cpu, alignment: .trailing)
                .font(.system(size: 11.5, weight: proc.cpu > 20 ? .semibold : .regular, design: .monospaced))
                .foregroundStyle(proc.cpu > 50 ? .red : proc.cpu > 20 ? .orange : .primary)

            Text(String(format: "%.1f%%", proc.mem))
                .frame(width: layout.mem, alignment: .trailing)
                .font(.system(size: 11.5, weight: proc.mem > 20 ? .semibold : .regular, design: .monospaced))
                .foregroundStyle(proc.mem > 50 ? .red : proc.mem > 20 ? .orange : .primary)

            Text(formatMemory(proc.rss * 1024))
                .frame(width: layout.rss, alignment: .trailing)
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(.secondary)

            Text(proc.stat)
                .font(.system(size: 10, weight: .medium, design: .monospaced))
                .foregroundStyle(.secondary)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(Color.primary.opacity(0.06))
                .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                .frame(width: layout.stat, alignment: .center)

            Text(proc.command)
                .font(.system(size: 11.5, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.tail)
                .help(proc.command)
                .frame(width: layout.command, alignment: .leading)

            HStack(spacing: 8) {
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(proc.command, forType: .string)
                    showNotice("已复制命令")
                } label: {
                    Image(systemName: "doc.on.doc")
                        .font(.system(size: 11))
                        .frame(width: 22, height: 22)
                        .background(Color.primary.opacity(isHovered ? 0.07 : 0.0))
                        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("复制完整命令")

                if proc.pid > 1 {
                    Button {
                        pendingKillProcess = (proc.pid, proc.command, false)
                    } label: {
                        Image(systemName: "stop.circle")
                            .font(.system(size: 12))
                            .frame(width: 22, height: 22)
                            .background(Color.orange.opacity(isHovered ? 0.14 : 0.0))
                            .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.orange)
                    .help("终止进程 (SIGTERM)")

                    Button {
                        pendingKillProcess = (proc.pid, proc.command, true)
                    } label: {
                        Image(systemName: "xmark.octagon")
                            .font(.system(size: 12))
                            .frame(width: 22, height: 22)
                            .background(Color.red.opacity(isHovered ? 0.14 : 0.0))
                            .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.red)
                    .help("强制终止 (SIGKILL)")
                }
            }
            .frame(width: layout.actions, alignment: .trailing)
        }
        .padding(.horizontal, layout.horizontalPadding)
        .padding(.vertical, 5)
        .background(
            isHovered
                ? Color.accentColor.opacity(0.09)
                : (index % 2 == 1 ? Color.primary.opacity(0.022) : Color.clear)
        )
        .onHover { hovering in
            if hovering {
                hoveredProcessId = proc.pid
            } else if hoveredProcessId == proc.pid {
                hoveredProcessId = nil
            }
        }
        .contextMenu {
            Button("复制 PID") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(String(proc.pid), forType: .string)
                showNotice("已复制 PID \(String(proc.pid))")
            }
            Button("复制完整命令行") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(proc.command, forType: .string)
                showNotice("已复制命令行")
            }
            if proc.pid > 1 {
                Divider()
                Button("终止进程 (SIGTERM)", role: .destructive) {
                    pendingKillProcess = (proc.pid, proc.command, false)
                }
                Button("强制终止 (SIGKILL)", role: .destructive) {
                    pendingKillProcess = (proc.pid, proc.command, true)
                }
            }
        }
    }

    @ViewBuilder
    private var portsContent: some View {
        VStack(spacing: 12) {
            HStack(spacing: 10) {
                HStack(spacing: 7) {
                    Image(systemName: "magnifyingglass")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    TextField("搜索端口、协议、地址、进程名、PID...", text: $portSearchQuery)
                        .textFieldStyle(.plain)
                        .font(.system(size: 12))
                    if !portSearchQuery.isEmpty {
                        Button(action: { portSearchQuery = "" }) {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
                .frame(maxWidth: 340)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                .overlay(
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .stroke(Color.primary.opacity(0.09), lineWidth: 1)
                )

                HStack(spacing: 4) {
                    ForEach(PortProtocolFilter.allCases, id: \.self) { filter in
                        let active = portProtocolFilter == filter
                        Button {
                            portProtocolFilter = filter
                        } label: {
                            Text(filter.rawValue)
                                .font(.system(size: 11, weight: active ? .semibold : .regular))
                                .padding(.horizontal, 9)
                                .padding(.vertical, 4)
                                .foregroundStyle(active ? Color.accentColor : .secondary)
                                .background(active ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.03))
                                .clipShape(RoundedRectangle(cornerRadius: 6, style: .continuous))
                        }
                        .buttonStyle(.plain)
                    }
                }

                Spacer(minLength: 8)

                Text("显示 \(filteredPorts.count) / \(monitorState.ports.count) 个监听端口")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.secondary)
            }

            if monitorState.ports.isEmpty && !monitorState.loading {
                VStack(spacing: 8) {
                    Image(systemName: "network.slash")
                        .font(.system(size: 20))
                        .foregroundStyle(.secondary)
                    Text(monitorState.portsError ?? "暂无端口监听数据（需服务器安装 ss 或 netstat）")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(tableCardBackground)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(tableCardBorder)
            } else {
                GeometryReader { proxy in
                    let layout = PortColumnLayout(totalWidth: max(proxy.size.width, PortColumnLayout.minTableWidth))
                    let needsHScroll = proxy.size.width < PortColumnLayout.minTableWidth
                    ScrollView(.horizontal, showsIndicators: needsHScroll) {
                        VStack(spacing: 0) {
                            portHeaderRow(layout: layout)
                            Divider().opacity(0.6)
                            if filteredPorts.isEmpty {
                                VStack(spacing: 6) {
                                    Text("没有匹配的监听端口")
                                        .font(.system(size: 12.5))
                                        .foregroundStyle(.secondary)
                                }
                                .frame(maxWidth: .infinity, maxHeight: .infinity)
                            } else {
                                ScrollView(.vertical) {
                                    LazyVStack(spacing: 0) {
                                        ForEach(Array(filteredPorts.enumerated()), id: \.element.id) { index, item in
                                            portRow(item, index: index, layout: layout)
                                        }
                                    }
                                    .padding(.vertical, 2)
                                }
                            }
                        }
                        .frame(width: layout.totalWidth, height: proxy.size.height, alignment: .topLeading)
                    }
                }
                .background(tableCardBackground)
                .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
                .overlay(tableCardBorder)
            }
        }
        .frame(maxWidth: 1120, maxHeight: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 14)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func portHeaderRow(layout: PortColumnLayout) -> some View {
        HStack(spacing: layout.spacing) {
            portHeaderCol("协议", width: layout.proto, alignment: .leading, field: .proto)
            portHeaderCol("端口", width: layout.port, alignment: .trailing, field: .port)
            portHeaderCol("监听地址", width: layout.address, alignment: .leading, field: .address)
            portHeaderCol("状态", width: layout.state, alignment: .center, field: .state)
            portHeaderCol("PID", width: layout.pid, alignment: .trailing, field: .pid)
            portHeaderCol("进程", width: layout.process, alignment: .leading, field: .process)
            Text("操作")
                .frame(width: layout.actions, alignment: .trailing)
        }
        .font(.system(size: 11, weight: .semibold))
        .foregroundStyle(.secondary)
        .padding(.horizontal, layout.horizontalPadding)
        .padding(.vertical, 9)
        .background(Color.primary.opacity(0.04))
    }

    private func portHeaderCol(_ title: String, width: CGFloat, alignment: Alignment, field: PortSortField) -> some View {
        Button {
            if portSortField == field {
                portSortAscending.toggle()
            } else {
                portSortField = field
                portSortAscending = true
            }
        } label: {
            HStack(spacing: 3) {
                if alignment == .trailing { Spacer(minLength: 0) }
                Text(title)
                    .foregroundStyle(portSortField == field ? .primary : .secondary)
                if portSortField == field {
                    Image(systemName: portSortAscending ? "chevron.up" : "chevron.down")
                        .font(.system(size: 8.5, weight: .semibold))
                        .foregroundStyle(Color.accentColor)
                }
                if alignment == .leading { Spacer(minLength: 0) }
            }
            .frame(width: width, alignment: alignment)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    private func portRow(_ item: ListeningPortInfo, index: Int, layout: PortColumnLayout) -> some View {
        let isHovered = hoveredPortId == item.id
        let protoUpper = item.proto.uppercased()
        let protoColor: Color = protoUpper.hasPrefix("UDP") ? .teal : (protoUpper.hasSuffix("6") ? .indigo : .cyan)
        let addrPort = "\(item.local_address):\(item.port)"

        return HStack(spacing: layout.spacing) {
            Text(protoUpper)
                .font(.system(size: 10, weight: .semibold, design: .monospaced))
                .foregroundStyle(protoColor)
                .padding(.horizontal, 6)
                .padding(.vertical, 2)
                .background(protoColor.opacity(0.13))
                .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                .frame(width: layout.proto, alignment: .leading)

            Text(item.port)
                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                .foregroundStyle(Color.accentColor)
                .frame(width: layout.port, alignment: .trailing)

            Text(item.local_address)
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(.primary.opacity(0.9))
                .lineLimit(1)
                .truncationMode(.middle)
                .help(item.local_address)
                .frame(width: layout.address, alignment: .leading)

            HStack(spacing: 4) {
                Circle()
                    .fill(item.state.uppercased() == "LISTEN" ? Color.green : Color.secondary)
                    .frame(width: 5, height: 5)
                Text(item.state)
                    .font(.system(size: 10.5, weight: .medium, design: .monospaced))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 7)
            .padding(.vertical, 2)
            .background(Color.primary.opacity(0.05))
            .clipShape(Capsule())
            .frame(width: layout.state, alignment: .center)

            Text(item.pid.map(String.init) ?? "—")
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(.secondary)
                .frame(width: layout.pid, alignment: .trailing)

            Text(item.process_name.isEmpty ? "—" : item.process_name)
                .font(.system(size: 11.5, design: .monospaced))
                .foregroundStyle(item.process_name.isEmpty ? .tertiary : .primary)
                .lineLimit(1)
                .truncationMode(.tail)
                .help(item.process_name)
                .frame(width: layout.process, alignment: .leading)

            HStack(spacing: 6) {
                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(addrPort, forType: .string)
                    showNotice("已复制 \(addrPort)")
                } label: {
                    Image(systemName: "doc.on.doc")
                        .font(.system(size: 11))
                        .frame(width: 22, height: 22)
                        .background(Color.primary.opacity(isHovered ? 0.07 : 0.0))
                        .clipShape(RoundedRectangle(cornerRadius: 4, style: .continuous))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("复制地址与端口")

                if let pid = item.pid, pid > 1 {
                    Button {
                        pendingKillProcess = (pid, item.process_name.isEmpty ? "PID \(String(pid))" : item.process_name, false)
                    } label: {
                        HStack(spacing: 3) {
                            Image(systemName: "stop.circle")
                                .font(.system(size: 10.5))
                            Text("终止")
                                .font(.system(size: 10.5, weight: .medium))
                        }
                        .foregroundStyle(.orange)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 3)
                        .background(Color.orange.opacity(isHovered ? 0.18 : 0.1))
                        .clipShape(RoundedRectangle(cornerRadius: 5, style: .continuous))
                    }
                    .buttonStyle(.plain)
                    .help("终止占用端口的进程 (SIGTERM)")
                }
            }
            .frame(width: layout.actions, alignment: .trailing)
        }
        .padding(.horizontal, layout.horizontalPadding)
        .padding(.vertical, 6)
        .background(
            isHovered
                ? Color.accentColor.opacity(0.09)
                : (index % 2 == 1 ? Color.primary.opacity(0.022) : Color.clear)
        )
        .onHover { hovering in
            if hovering {
                hoveredPortId = item.id
            } else if hoveredPortId == item.id {
                hoveredPortId = nil
            }
        }
        .contextMenu {
            Button("复制 \(addrPort)") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(addrPort, forType: .string)
                showNotice("已复制 \(addrPort)")
            }
            if let pid = item.pid {
                Button("复制 PID (\(String(pid)))") {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(String(pid), forType: .string)
                    showNotice("已复制 PID \(String(pid))")
                }
            }
            if let pid = item.pid, pid > 1 {
                Divider()
                Button("终止占用进程 (SIGTERM)", role: .destructive) {
                    pendingKillProcess = (pid, item.process_name.isEmpty ? "PID \(String(pid))" : item.process_name, false)
                }
                Button("强制终止 (SIGKILL)", role: .destructive) {
                    pendingKillProcess = (pid, item.process_name.isEmpty ? "PID \(String(pid))" : item.process_name, true)
                }
            }
        }
    }

    private var filteredPorts: [ListeningPortInfo] {
        var result = monitorState.ports
        switch portProtocolFilter {
        case .all:
            break
        case .tcp:
            result = result.filter { $0.proto.lowercased().hasPrefix("tcp") }
        case .udp:
            result = result.filter { $0.proto.lowercased().hasPrefix("udp") }
        }
        let q = portSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !q.isEmpty {
            result = result.filter {
                $0.port.lowercased().contains(q)
                    || $0.proto.lowercased().contains(q)
                    || $0.local_address.lowercased().contains(q)
                    || $0.process_name.lowercased().contains(q)
                    || ($0.pid.map(String.init)?.contains(q) ?? false)
            }
        }
        result.sort { a, b in
            let asc: Bool
            switch portSortField {
            case .proto:
                asc = a.proto.localizedCaseInsensitiveCompare(b.proto) == .orderedAscending
            case .port:
                let pa = Int(a.port) ?? 0
                let pb = Int(b.port) ?? 0
                asc = pa != pb ? pa < pb : a.proto < b.proto
            case .address:
                asc = a.local_address.localizedCaseInsensitiveCompare(b.local_address) == .orderedAscending
            case .state:
                asc = a.state.localizedCaseInsensitiveCompare(b.state) == .orderedAscending
            case .pid:
                asc = (a.pid ?? 0) < (b.pid ?? 0)
            case .process:
                asc = a.process_name.localizedCaseInsensitiveCompare(b.process_name) == .orderedAscending
            }
            return portSortAscending ? asc : !asc
        }
        return result
    }

    @ViewBuilder
    private var diagnosticsContent: some View {
        let pingSummary = diagMode == "ping" ? PingSummary.parse(from: diagOutput) : nil

        VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 10) {
                HStack(spacing: 10) {
                    Picker("", selection: $diagMode) {
                        Text("Ping").tag("ping")
                        Text("Traceroute").tag("traceroute")
                    }
                    .labelsHidden()
                    .pickerStyle(.segmented)
                    .frame(width: 176)

                    HStack(spacing: 6) {
                        Image(systemName: "globe")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                        TextField("目标主机或 IP（如 1.1.1.1 / github.com）", text: $diagTargetHost)
                            .textFieldStyle(.plain)
                            .font(.system(size: 12.5, design: .monospaced))
                            .onSubmit { runNetworkDiagnostic() }
                        if !diagTargetHost.isEmpty {
                            Button {
                                diagTargetHost = ""
                            } label: {
                                Image(systemName: "xmark.circle.fill")
                                    .font(.system(size: 11))
                                    .foregroundStyle(.secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .background(Color.primary.opacity(0.04))
                    .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
                    .overlay(
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .stroke(Color.primary.opacity(0.1), lineWidth: 1)
                    )

                    if diagMode == "ping" {
                        Picker("", selection: $diagPingCount) {
                            Text("4 次").tag(4)
                            Text("10 次").tag(10)
                        }
                        .labelsHidden()
                        .pickerStyle(.segmented)
                        .frame(width: 108)
                    }

                    Button {
                        runNetworkDiagnostic()
                    } label: {
                        HStack(spacing: 5) {
                            if diagRunning {
                                ProgressView()
                                    .controlSize(.mini)
                            } else {
                                Image(systemName: "play.fill")
                                    .font(.system(size: 10))
                            }
                            Text(diagRunning ? "检测中" : "开始检测")
                                .font(.system(size: 12, weight: .medium))
                        }
                        .padding(.horizontal, 12)
                        .padding(.vertical, 6)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.regular)
                    .disabled(diagRunning || diagTargetHost.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }

                HStack(spacing: 6) {
                    Text("常用目标:")
                        .font(.system(size: 11))
                        .foregroundStyle(.tertiary)
                    ForEach(diagPresets, id: \.self) { host in
                        let selected = diagTargetHost == host
                        Button {
                            diagTargetHost = host
                        } label: {
                            Text(host)
                                .font(.system(size: 11, design: .monospaced))
                                .padding(.horizontal, 8)
                                .padding(.vertical, 3)
                                .foregroundStyle(selected ? Color.accentColor : .secondary)
                                .background(selected ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.04))
                                .clipShape(Capsule())
                        }
                        .buttonStyle(.plain)
                    }
                    Spacer()
                }
            }
            .padding(14)
            .background(tableCardBackground)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(tableCardBorder)

            if let summary = pingSummary {
                HStack(spacing: 12) {
                    diagMetricTile(
                        title: "收发包",
                        value: "\(summary.received) / \(summary.transmitted)",
                        accent: summary.received == summary.transmitted ? .green : .orange
                    )
                    diagMetricTile(
                        title: "丢包率",
                        value: String(format: "%.1f%%", summary.packetLossPercent),
                        accent: summary.packetLossPercent == 0 ? .green : (summary.packetLossPercent < 20 ? .orange : .red)
                    )
                    diagMetricTile(
                        title: "最小延迟",
                        value: summary.minMs.map { String(format: "%.2f ms", $0) } ?? "—",
                        accent: .cyan
                    )
                    diagMetricTile(
                        title: "平均延迟",
                        value: summary.avgMs.map { String(format: "%.2f ms", $0) } ?? "—",
                        accent: latencyColor(summary.avgMs)
                    )
                    diagMetricTile(
                        title: "最大延迟",
                        value: summary.maxMs.map { String(format: "%.2f ms", $0) } ?? "—",
                        accent: latencyColor(summary.maxMs)
                    )
                }
            }

            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    Image(systemName: "terminal")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    Text(diagLastCommand.isEmpty ? "远程诊断输出" : diagLastCommand)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.tail)
                    Spacer()
                    if !diagOutput.isEmpty {
                        Button {
                            NSPasteboard.general.clearContents()
                            NSPasteboard.general.setString(diagOutput, forType: .string)
                            showNotice("已复制诊断结果")
                        } label: {
                            Label("复制", systemImage: "doc.on.doc")
                                .font(.system(size: 11))
                        }
                        .buttonStyle(.borderless)

                        Button {
                            diagOutput = ""
                            diagLastCommand = ""
                        } label: {
                            Label("清空", systemImage: "trash")
                                .font(.system(size: 11))
                        }
                        .buttonStyle(.borderless)
                        .foregroundStyle(.secondary)
                    }
                }
                .padding(.horizontal, 14)
                .padding(.vertical, 8)
                .background(Color.primary.opacity(0.04))

                Divider().opacity(0.6)

                if diagOutput.isEmpty {
                    VStack(spacing: 10) {
                        Image(systemName: "waveform.path.ecg")
                            .font(.system(size: 26))
                            .foregroundStyle(.tertiary)
                        Text("从远程服务器发起 Ping 延迟/丢包检测或 Traceroute 路由追踪")
                            .font(.system(size: 12.5))
                            .foregroundStyle(.secondary)
                        Text("选择上方常用目标或输入域名 / IP 后点击「开始检测」")
                            .font(.system(size: 11))
                            .foregroundStyle(.tertiary)
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .padding(24)
                } else {
                    ScrollView {
                        Text(diagOutput)
                            .font(.system(size: 12, design: .monospaced))
                            .lineSpacing(4)
                            .foregroundStyle(.primary)
                            .textSelection(.enabled)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(14)
                    }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(tableCardBackground)
            .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
            .overlay(tableCardBorder)
        }
        .frame(maxWidth: 1040, maxHeight: .infinity)
        .padding(.horizontal, 20)
        .padding(.vertical, 16)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func diagMetricTile(title: String, value: String, accent: Color) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(title)
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
            Text(value)
                .font(.system(size: 16, weight: .semibold, design: .monospaced))
                .foregroundStyle(accent)
        }
        .padding(.horizontal, 14)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 9, style: .continuous))
        .overlay(tableCardBorder)
    }

    private func latencyColor(_ ms: Double?) -> Color {
        guard let ms else { return .secondary }
        if ms < 60 { return .green }
        if ms < 160 { return .orange }
        return .red
    }

    private func runNetworkDiagnostic() {
        guard let serverId = tab.serverId else { return }
        let rawHost = diagTargetHost.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !rawHost.isEmpty else { return }
        let safeHost = rawHost.filter { $0.isLetter || $0.isNumber || $0 == "." || $0 == "-" || $0 == ":" }
        guard !safeHost.isEmpty else {
            diagOutput = "目标地址包含非法字符"
            return
        }
        diagRunning = true
        let cmd: String
        if diagMode == "ping" {
            diagLastCommand = "ping -c \(diagPingCount) -W 2 \(safeHost)"
            cmd = "ping -c \(diagPingCount) -W 2 '\(safeHost)' 2>&1"
        } else {
            diagLastCommand = "traceroute -n -m 20 -w 2 \(safeHost)"
            cmd = "(command -v traceroute >/dev/null 2>&1 && traceroute -n -m 20 -w 2 '\(safeHost)' 2>&1) || (command -v tracepath >/dev/null 2>&1 && tracepath -n '\(safeHost)' 2>&1) || echo '服务器未安装 traceroute 或 tracepath'"
        }
        diagOutput = "正在远程执行 \(diagLastCommand)...\n"
        let bridge = appState.bridge
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let output = try bridge.execCommand(serverId: serverId, command: cmd, timeoutMs: 30_000)
                DispatchQueue.main.async {
                    self.diagOutput = output.isEmpty ? "(无输出)" : output
                    self.diagRunning = false
                }
            } catch {
                DispatchQueue.main.async {
                    self.diagOutput = "执行失败: \(error.localizedDescription)"
                    self.diagRunning = false
                }
            }
        }
    }

    private func executeKill(pid: UInt32, force: Bool) {
        guard let serverId = tab.serverId else { return }
        Task {
            do {
                try await appState.bridge.killServerProcessAsync(serverId: serverId, pid: pid, force: force)
                await MainActor.run {
                    showNotice("已向 PID \(String(pid)) 发送 \(force ? "SIGKILL" : "SIGTERM")")
                    monitorState.refresh(serverId: serverId, bridge: appState.bridge)
                }
            } catch {
                await MainActor.run {
                    showNotice("终止失败: \(error.localizedDescription)")
                }
            }
        }
    }

    private func showNotice(_ text: String) {
        killActionNotice = text
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.5) {
            if killActionNotice == text {
                killActionNotice = nil
            }
        }
    }

    private var filteredProcesses: [ServerProcess] {
        var result = monitorState.processes
        switch processFilter {
        case .all:
            break
        case .highCpu:
            result = result.filter { $0.cpu > 5.0 }
        case .highMem:
            result = result.filter { $0.mem > 2.0 }
        }
        let q = processSearchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if !q.isEmpty {
            result = result.filter {
                $0.command.lowercased().contains(q) ||
                $0.user.lowercased().contains(q) ||
                String($0.pid).contains(q)
            }
        }
        result.sort { a, b in
            let asc: Bool
            switch sortField {
            case .pid: asc = a.pid < b.pid
            case .user: asc = a.user.localizedCaseInsensitiveCompare(b.user) == .orderedAscending
            case .cpu: asc = a.cpu != b.cpu ? a.cpu < b.cpu : a.pid < b.pid
            case .mem: asc = a.mem != b.mem ? a.mem < b.mem : a.pid < b.pid
            case .rss: asc = a.rss != b.rss ? a.rss < b.rss : a.pid < b.pid
            case .stat: asc = a.stat.localizedCaseInsensitiveCompare(b.stat) == .orderedAscending
            case .command: asc = a.command.localizedCaseInsensitiveCompare(b.command) == .orderedAscending
            }
            return sortAscending ? asc : !asc
        }
        return result
    }

    private var tableCardBackground: Color {
        Color.primary.opacity(0.025)
    }

    private var tableCardBorder: some View {
        RoundedRectangle(cornerRadius: 10, style: .continuous)
            .stroke(Color.primary.opacity(0.08), lineWidth: 1)
    }

    private var loadingView: some View {
        VStack(spacing: 8) {
            if monitorState.loading {
                ProgressView()
                    .scaleEffect(0.8)
                Text("正在获取数据...")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            } else {
                Text("暂无数据")
                    .font(.system(size: 13))
                    .foregroundStyle(.tertiary)
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func errorView(_ message: String) -> some View {
        VStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 24))
                .foregroundStyle(.orange)
            Text(message)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            Button("重试") {
                if let serverId = tab.serverId {
                    monitorState.refresh(serverId: serverId, bridge: appState.bridge)
                }
            }
            .buttonStyle(.plain)
            .padding(.horizontal, 16)
            .padding(.vertical, 6)
            .background(Color.accentColor.opacity(0.1))
            .clipShape(Capsule())
        }
        .padding(20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private func statsCards(_ stats: ServerStats) -> some View {
        let diskColor: Color = stats.disk_percent >= monitorDiskThreshold ? .red : .yellow
        return HStack(spacing: 12) {
            metricCard(icon: "cpu", title: "CPU", value: String(format: "%.1f", stats.cpu_usage),
                       unit: "%", color: .cyan, progress: stats.cpu_usage / 100,
                       detail: stats.cpu_cores > 0 ? "\(stats.cpu_cores) 核心" : nil)
            metricCard(icon: "memorychip", title: "内存", value: String(format: "%.1f", stats.mem_percent),
                       unit: "%", color: .purple, progress: stats.mem_percent / 100,
                       detail: "\(formatMB(stats.mem_used_mb)) / \(formatMB(stats.mem_total_mb))")
            metricCard(icon: "harddrive", title: "磁盘", value: String(format: "%.1f", stats.disk_percent),
                       unit: "%", color: diskColor, progress: stats.disk_percent / 100,
                       detail: "\(stats.disk_used) / \(stats.disk_total)")
        }
    }

    private func applyMonitorSettings(restartAutoRefresh: Bool = false) {
        monitorState.configure(
            interval: Int(monitorRefreshInterval),
            maxPoints: Int(monitorHistoryPoints)
        )
        if restartAutoRefresh, monitorState.autoRefresh, let serverId = tab.serverId {
            monitorState.toggleAutoRefresh(serverId: serverId, bridge: appState.bridge)
        }
    }

    private func metricCard(icon: String, title: String, value: String, unit: String, color: Color, progress: Double, detail: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: icon)
                    .font(.system(size: 11))
                    .foregroundStyle(color)
                Text(title)
                    .font(.system(size: 11.5, weight: .medium))
                    .foregroundStyle(.secondary)
            }
            HStack(alignment: .firstTextBaseline, spacing: 2) {
                Text(value)
                    .font(.system(size: 28, weight: .bold, design: .rounded))
                    .foregroundStyle(color)
                Text(unit)
                    .font(.system(size: 13))
                    .foregroundStyle(.secondary)
            }
            ProgressView(value: min(max(progress, 0), 1))
                .tint(color)
                .scaleEffect(y: 1.4, anchor: .center)
            Text(detail ?? " ")
                .font(.system(size: 11, design: .monospaced))
                .foregroundStyle(.tertiary)
                .lineLimit(1)
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(tableCardBorder)
    }

    private func infoCards(_ stats: ServerStats) -> some View {
        HStack(spacing: 12) {
            infoCard(icon: "clock", title: "运行时间", value: stats.uptime.isEmpty ? "N/A" : stats.uptime)
            infoCard(icon: "waveform.path", title: "负载均值", value: stats.load_avg.isEmpty ? "N/A" : stats.load_avg)
            infoCard(icon: "point.3.connected.trianglepath.dotted", title: "TCP 连接", value: "活跃 \(stats.tcp_established) · 监听 \(stats.tcp_listen)")
        }
    }

    private func networkAndDiskIOGrid(_ stats: ServerStats) -> some View {
        HStack(spacing: 12) {
            infoCard(icon: "arrow.down.circle", title: "网络下行", value: formatRate(stats.net_rx_kbps), subtitle: networkInterface(stats))
            infoCard(icon: "arrow.up.circle", title: "网络上行", value: formatRate(stats.net_tx_kbps), subtitle: networkInterface(stats))
            infoCard(icon: "arrow.down.doc", title: "磁盘读取", value: formatRate(monitorState.diskReadKBps))
            infoCard(icon: "arrow.up.doc", title: "磁盘写入", value: formatRate(monitorState.diskWriteKBps))
        }
    }

    private func diskMountsSection(_ disks: [DiskMountInfo]) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("全分区磁盘", systemImage: "internaldrive")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Text("\(disks.count) 个挂载点")
                    .font(.system(size: 11, design: .monospaced))
                    .foregroundStyle(.tertiary)
            }
            VStack(spacing: 8) {
                ForEach(disks) { disk in
                    let tint: Color = disk.percent >= monitorDiskThreshold ? .red : (disk.percent >= 70 ? .orange : .accentColor)
                    HStack(spacing: 12) {
                        VStack(alignment: .leading, spacing: 2) {
                            Text(disk.mount_point)
                                .font(.system(size: 12, weight: .semibold, design: .monospaced))
                                .lineLimit(1)
                                .truncationMode(.middle)
                            Text(disk.filesystem)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(.tertiary)
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                        .frame(width: 220, alignment: .leading)

                        ProgressView(value: min(max(disk.percent / 100.0, 0), 1))
                            .tint(tint)
                            .frame(maxWidth: .infinity)

                        Text("\(disk.used) / \(disk.total)")
                            .font(.system(size: 11.5, design: .monospaced))
                            .foregroundStyle(.secondary)
                            .frame(width: 136, alignment: .trailing)

                        Text("可用 \(disk.available)")
                            .font(.system(size: 11, design: .monospaced))
                            .foregroundStyle(.tertiary)
                            .frame(width: 96, alignment: .trailing)

                        Text(String(format: "%.0f%%", disk.percent))
                            .font(.system(size: 11.5, weight: .semibold, design: .monospaced))
                            .foregroundStyle(tint)
                            .frame(width: 44, alignment: .trailing)
                    }
                    .padding(.vertical, 3)
                }
            }
        }
        .padding(14)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(tableCardBorder)
    }

    private func systemInfoSection(_ stats: ServerStats) -> some View {
        let items: [(String, String)] = [
            ("主机名", stats.hostname.isEmpty ? tab.serverName : stats.hostname),
            ("操作系统", stats.os_name.isEmpty ? "N/A" : stats.os_name),
            ("内核版本", stats.kernel.isEmpty ? "N/A" : stats.kernel),
            ("CPU", stats.cpu_model.isEmpty ? "\(stats.cpu_cores) Cores" : "\(stats.cpu_model) (\(stats.cpu_cores)C)"),
            ("IP 地址", stats.ip_addresses.isEmpty ? "N/A" : stats.ip_addresses),
        ]
        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Label("系统信息", systemImage: "server.rack")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Button {
                    let summary = items.map { "\($0.0): \($0.1)" }.joined(separator: "\n")
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(summary, forType: .string)
                    copiedSysInfo = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { copiedSysInfo = false }
                } label: {
                    Label(copiedSysInfo ? "已复制" : "一键复制系统信息", systemImage: copiedSysInfo ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 11))
                }
                .buttonStyle(.borderless)
            }
            LazyVGrid(columns: [GridItem(.flexible(), spacing: 16), GridItem(.flexible(), spacing: 16)], alignment: .leading, spacing: 8) {
                ForEach(items, id: \.0) { label, value in
                    HStack(alignment: .top, spacing: 10) {
                        Text(label)
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .frame(width: 64, alignment: .leading)
                        Text(value)
                            .font(.system(size: 11.5, design: .monospaced))
                            .textSelection(.enabled)
                            .lineLimit(2)
                        Spacer(minLength: 0)
                    }
                    .padding(.vertical, 2)
                }
            }
        }
        .padding(14)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(tableCardBorder)
    }

    private func infoCard(icon: String, title: String, value: String, subtitle: String? = nil) -> some View {
        HStack(spacing: 10) {
            Image(systemName: icon)
                .font(.system(size: 14))
                .foregroundStyle(.secondary)
                .frame(width: 20)
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(title)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    if let subtitle, subtitle != "N/A" {
                        Text(subtitle)
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.tertiary)
                    }
                }
                Text(value)
                    .font(.system(size: 13, weight: .medium, design: .monospaced))
                    .foregroundStyle(.primary)
                    .lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(tableCardBorder)
    }

    private var chartSection: some View {
        let now = Date()
        let windowStart = now.addingTimeInterval(-600)

        return VStack(alignment: .leading, spacing: 10) {
            HStack {
                Text("CPU / 内存趋势")
                    .font(.system(size: 12, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                HStack(spacing: 12) {
                    Label("CPU", systemImage: "circle.fill")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.cyan)
                    Label("内存", systemImage: "circle.fill")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.purple)
                }
            }

            Chart {
                ForEach(monitorState.history) { point in
                    LineMark(x: .value("时间", point.date, unit: .second), y: .value("CPU", point.cpu))
                        .foregroundStyle(.cyan)
                        .lineStyle(StrokeStyle(lineWidth: 1.5))
                    AreaMark(x: .value("时间", point.date, unit: .second), y: .value("CPU", point.cpu))
                        .foregroundStyle(.linearGradient(colors: [.cyan.opacity(0.2), .cyan.opacity(0.01)], startPoint: .top, endPoint: .bottom))
                    LineMark(x: .value("时间", point.date, unit: .second), y: .value("内存", point.mem))
                        .foregroundStyle(.purple)
                        .lineStyle(StrokeStyle(lineWidth: 1.5))
                    AreaMark(x: .value("时间", point.date, unit: .second), y: .value("内存", point.mem))
                        .foregroundStyle(.linearGradient(colors: [.purple.opacity(0.2), .purple.opacity(0.01)], startPoint: .top, endPoint: .bottom))
                }
            }
            .chartXScale(domain: windowStart...now)
            .chartYScale(domain: 0...100)
            .chartXAxis {
                AxisMarks(values: .stride(by: .minute, count: 2)) { _ in
                    AxisGridLine(stroke: StrokeStyle(lineWidth: 0.5)).foregroundStyle(Color.primary.opacity(0.06))
                    AxisValueLabel(format: .dateTime.hour().minute()).font(.system(size: 10))
                }
            }
            .chartYAxis {
                AxisMarks(position: .leading, values: .stride(by: 25)) { value in
                    AxisGridLine(stroke: StrokeStyle(lineWidth: 0.5)).foregroundStyle(Color.primary.opacity(0.06))
                    AxisValueLabel {
                        if let v = value.as(Double.self) {
                            Text("\(Int(v))%").font(.system(size: 10)).foregroundStyle(.secondary)
                        }
                    }
                }
            }
            .frame(height: 220)
        }
        .padding(14)
        .background(tableCardBackground)
        .clipShape(RoundedRectangle(cornerRadius: 10, style: .continuous))
        .overlay(tableCardBorder)
    }

    private func formatMB(_ mb: UInt64) -> String {
        if mb >= 1024 { return String(format: "%.1fG", Double(mb) / 1024.0) }
        return "\(mb)M"
    }

    private func formatMemory(_ bytes: UInt64) -> String {
        if bytes >= 1073741824 { return String(format: "%.1fG", Double(bytes) / 1073741824.0) }
        if bytes >= 1048576 { return String(format: "%.0fM", Double(bytes) / 1048576.0) }
        if bytes >= 1024 { return String(format: "%.0fK", Double(bytes) / 1024.0) }
        return "\(bytes)B"
    }

    private func formatRate(_ value: Double?) -> String {
        guard let value else { return "N/A" }
        if value >= 1024 {
            return String(format: "%.1f MB/s", value / 1024.0)
        }
        return String(format: "%.1f KB/s", value)
    }

    private func networkInterface(_ stats: ServerStats) -> String {
        guard let iface = stats.net_interface, !iface.isEmpty else { return "N/A" }
        return iface
    }
}

class MonitorState: ObservableObject {
    @Published var stats: ServerStats?
    @Published var loading = false
    @Published var error: String?
    @Published var history: [HistoryPoint] = []
    @Published var autoRefresh = false
    @Published var processes: [ServerProcess] = []
    @Published var processError: String?
    @Published var ports: [ListeningPortInfo] = []
    @Published var portsError: String?
    @Published var diskReadKBps: Double?
    @Published var diskWriteKBps: Double?
    @Published var interval = 3

    private var maxPoints = 200
    private var timer: Timer?
    private var lastNetworkSample: NetworkSample?
    private var lastDiskIOSample: DiskIOSample?

    private struct NetworkSample {
        let serverId: String
        let interface: String?
        let rxBytes: UInt64
        let txBytes: UInt64
        let timestamp: Date
    }

    private struct DiskIOSample {
        let serverId: String
        let readBytes: UInt64
        let writeBytes: UInt64
        let timestamp: Date
    }

    func configure(interval: Int, maxPoints: Int) {
        self.interval = max(1, interval)
        self.maxPoints = max(1, maxPoints)
        if history.count > self.maxPoints {
            history.removeFirst(history.count - self.maxPoints)
        }
    }

    func start(serverId: String, bridge: OrbitBridge) {
        lastNetworkSample = nil
        lastDiskIOSample = nil
        diskReadKBps = nil
        diskWriteKBps = nil
        refresh(serverId: serverId, bridge: bridge)
    }

    func stop() {
        timer?.invalidate()
        timer = nil
        lastNetworkSample = nil
        lastDiskIOSample = nil
    }

    func toggleAutoRefresh(serverId: String, bridge: OrbitBridge) {
        timer?.invalidate()
        timer = nil
        if autoRefresh {
            timer = Timer.scheduledTimer(withTimeInterval: TimeInterval(interval), repeats: true) { [weak self] _ in
                self?.refresh(serverId: serverId, bridge: bridge)
            }
        }
    }

    func refresh(serverId: String, bridge: OrbitBridge) {
        loading = true
        error = nil
        processError = nil
        portsError = nil

        Task {
            async let statsResult = fetchStats(serverId: serverId, bridge: bridge)
            async let processesResult = fetchProcesses(serverId: serverId, bridge: bridge)
            async let portsResult = fetchPorts(serverId: serverId, bridge: bridge)

            let (s, p, lp) = await (statsResult, processesResult, portsResult)

            await MainActor.run { [weak self] in
                guard let self = self else { return }
                if let s = s {
                    let now = Date()
                    let stats = self.statsWithComputedNetworkRates(s.stats, serverId: serverId, at: now)
                    self.updateDiskIORates(stats, serverId: serverId, at: now)
                    self.stats = stats
                    let point = HistoryPoint(date: now, cpu: stats.cpu_usage, mem: stats.mem_percent)
                    self.history.append(point)
                    let cutoff = Date().addingTimeInterval(-600)
                    self.history.removeAll { $0.date < cutoff }
                    if self.history.count > self.maxPoints {
                        self.history.removeFirst(self.history.count - self.maxPoints)
                    }
                    self.error = s.error
                }
                if let p = p {
                    self.processes = p.processes
                    self.processError = p.error
                }
                if let lp = lp {
                    self.ports = lp.ports
                    self.portsError = lp.error
                }
                self.loading = false
            }
        }
    }

    private struct StatsResult { let stats: ServerStats; let error: String? }
    private struct ProcessesResult { let processes: [ServerProcess]; let error: String? }
    private struct PortsResult { let ports: [ListeningPortInfo]; let error: String? }

    private func updateDiskIORates(_ stats: ServerStats, serverId: String, at timestamp: Date) {
        guard let readBytes = stats.disk_read_bytes, let writeBytes = stats.disk_write_bytes else {
            lastDiskIOSample = nil
            diskReadKBps = nil
            diskWriteKBps = nil
            return
        }
        if let prev = lastDiskIOSample, prev.serverId == serverId {
            let elapsed = max(timestamp.timeIntervalSince(prev.timestamp), 0.001)
            if readBytes >= prev.readBytes {
                diskReadKBps = Double(readBytes - prev.readBytes) / 1024.0 / elapsed
            }
            if writeBytes >= prev.writeBytes {
                diskWriteKBps = Double(writeBytes - prev.writeBytes) / 1024.0 / elapsed
            }
        }
        lastDiskIOSample = DiskIOSample(serverId: serverId, readBytes: readBytes, writeBytes: writeBytes, timestamp: timestamp)
    }

    private func statsWithComputedNetworkRates(_ stats: ServerStats, serverId: String, at timestamp: Date) -> ServerStats {
        var rxKbps = stats.net_rx_kbps
        var txKbps = stats.net_tx_kbps

        if let rxBytes = stats.net_rx_bytes,
           let txBytes = stats.net_tx_bytes {
            if let previous = lastNetworkSample,
               previous.serverId == serverId,
               previous.interface == stats.net_interface {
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
                interface: stats.net_interface,
                rxBytes: rxBytes,
                txBytes: txBytes,
                timestamp: timestamp
            )
        } else {
            lastNetworkSample = nil
        }

        return ServerStats(
            cpu_usage: stats.cpu_usage,
            mem_total_mb: stats.mem_total_mb,
            mem_used_mb: stats.mem_used_mb,
            mem_percent: stats.mem_percent,
            disk_total: stats.disk_total,
            disk_used: stats.disk_used,
            disk_percent: stats.disk_percent,
            net_rx_kbps: rxKbps,
            net_tx_kbps: txKbps,
            net_rx_bytes: stats.net_rx_bytes,
            net_tx_bytes: stats.net_tx_bytes,
            net_interface: stats.net_interface,
            uptime: stats.uptime,
            load_avg: stats.load_avg,
            disks: stats.disks,
            disk_read_bytes: stats.disk_read_bytes,
            disk_write_bytes: stats.disk_write_bytes,
            os_name: stats.os_name,
            kernel: stats.kernel,
            cpu_model: stats.cpu_model,
            cpu_cores: stats.cpu_cores,
            hostname: stats.hostname,
            ip_addresses: stats.ip_addresses,
            tcp_established: stats.tcp_established,
            tcp_listen: stats.tcp_listen
        )
    }

    private func fetchStats(serverId: String, bridge: OrbitBridge) async -> StatsResult? {
        do {
            let result = try await bridge.getServerStatsAsync(serverId: serverId)
            return StatsResult(stats: result, error: nil)
        } catch {
            return StatsResult(stats: stats ?? ServerStats(cpu_usage: 0, mem_total_mb: 0, mem_used_mb: 0, mem_percent: 0, disk_total: "", disk_used: "", disk_percent: 0, net_rx_kbps: nil, net_tx_kbps: nil, net_rx_bytes: nil, net_tx_bytes: nil, net_interface: nil, uptime: "", load_avg: ""), error: "获取监控数据失败: \(error.localizedDescription)")
        }
    }

    private func fetchProcesses(serverId: String, bridge: OrbitBridge) async -> ProcessesResult? {
        do {
            let result = try await bridge.getServerProcessesAsync(serverId: serverId)
            return ProcessesResult(processes: result, error: nil)
        } catch {
            return ProcessesResult(processes: [], error: "获取进程列表失败: \(error.localizedDescription)")
        }
    }

    private func fetchPorts(serverId: String, bridge: OrbitBridge) async -> PortsResult? {
        do {
            let result = try await bridge.getServerPortsAsync(serverId: serverId)
            return PortsResult(ports: result, error: nil)
        } catch {
            return PortsResult(ports: [], error: "获取监听端口失败: \(error.localizedDescription)")
        }
    }

    deinit {
        timer?.invalidate()
    }
}
