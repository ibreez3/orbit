import SwiftUI

struct TabBarView: View {
    let appState: AppState
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var broadcastState: BroadcastState
    @EnvironmentObject var themeState: ThemeState
    @Environment(\.orbitThemeChrome) private var chrome
    @State private var hoveredTabId: String? = nil

    private var activeTabFill: Color {
        if chrome.isCatppuccin {
            return chrome.surfaceBg
        }
        let tc = ThemeColors.colors(for: themeState.theme)
        return Color(red: tc.background.red, green: tc.background.green, blue: tc.background.blue)
    }

    var body: some View {
        HStack(spacing: 4) {
            ViewThatFits(in: .horizontal) {
                tabStrip
                ScrollView(.horizontal, showsIndicators: false) {
                    tabStrip
                }
                .fixedSize(horizontal: false, vertical: true)
            }

            newTabMenu
                .padding(.leading, 2)

            networkIndicator
                .padding(.leading, 4)
        }
        .padding(.leading, 6)
        .frame(height: 38)
        .clipped()
    }

    private var tabStrip: some View {
        HStack(spacing: 4) {
            ForEach(Array(tabState.tabs.enumerated()), id: \.element.id) { index, tab in
                let isActive = tab.id == tabState.activeTabId
                let prevIsActive = index > 0 && tabState.tabs[index - 1].id == tabState.activeTabId
                if index > 0 && !isActive && !prevIsActive {
                    Rectangle()
                        .fill(Color.primary.opacity(0.08))
                        .frame(width: 1, height: 12)
                }
                tabPill(tab)
            }
        }
    }

    private var newTabMenu: some View {
        Menu {
            Button("快速连接") { appState.openWorkspaceEntry(.quickConnect) }
            Button("本地终端") { appState.addLocalTerminalTab() }
            Divider()
            Button("添加服务器") { appState.openDialog() }
            Button("新建凭据组") { appState.openCgDialog() }
            Divider()
            Button("批量执行命令") {
                NotificationCenter.default.post(name: .openBatchExecution, object: nil)
            }
            .disabled(!appState.canUsePersistedServerTools)
            if !appState.workspaceTabPluginEntries.isEmpty {
                Divider()
                ForEach(appState.workspaceTabPluginEntries) { entry in
                    Button {
                        appState.openPluginWorkspaceTab(
                            pluginId: entry.plugin.id,
                            panelId: entry.panel.id,
                            title: entry.panel.title,
                            icon: entry.panel.icon
                        )
                    } label: {
                        Label(entry.panel.title, systemImage: entry.panel.icon)
                    }
                }
            }
        } label: {
            Image(systemName: "plus")
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(.secondary)
                .frame(width: 24, height: 24)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 6))
        }
        .menuStyle(.borderlessButton)
        .menuIndicator(.hidden)
        .fixedSize()
        .help("新建连接或终端")
        .accessibilityLabel("新增")
    }

    // MARK: - Network status indicator

    private var networkIndicator: some View {
        let activeTab = tabState.tabs.first(where: { $0.id == tabState.activeTabId })
        let isConnectionTab = activeTab?.type == .terminal || activeTab?.type == .sftp || activeTab?.type == .monitor

        guard let tab = activeTab, isConnectionTab else {
            return AnyView(EmptyView())
        }

        if tab.type == .sftp {
            return AnyView(
                Label("按需连接", systemImage: "arrow.left.arrow.right")
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .help("SFTP 文件操作按需建立 SSH 连接")
            )
        }

        let isConnected = tab.sessionId != nil
        if isConnected {
            return AnyView(EmptyView())
        }
        return AnyView(
            HStack(spacing: 4) {
                Circle()
                    .fill(Color.orange)
                    .frame(width: 7, height: 7)
                Text("离线")
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.orange)
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 3)
            .background(Color.orange.opacity(0.1))
            .clipShape(Capsule())
            .help("\(tab.serverName) 未连接")
            .accessibilityLabel("\(tab.serverName) 未连接")
        )
    }

    // MARK: - Tab pill

    private func tabPill(_ tab: TabItem) -> some View {
        let isActive = tab.id == tabState.activeTabId
        let isHovered = tab.id == hoveredTabId
        let showClose = isActive || isHovered
        let showDot = tab.type == .terminal || tab.type == .sftp || tab.type == .monitor
        let isBroadcastTargeted = appState.isTabBroadcastTargeted(tab.id)

        return HStack(spacing: 6) {
            HStack(spacing: 5) {
                if showDot {
                    Circle()
                        .fill(connectionColor(tab))
                        .frame(width: 6, height: 6)
                } else if tab.type == .plugin {
                    Image(systemName: tab.pluginIcon ?? "flask")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(isActive ? chrome.accentColor : .secondary)
                }
                if isBroadcastTargeted {
                    Image(systemName: "antenna.radiowaves.left.and.right")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(Color.orange)
                        .help("同步输入广播中")
                }
                Text(displayTitle(for: tab))
                    .font(.system(size: 12, weight: isActive ? .medium : .regular))
                    .foregroundStyle(isActive ? .primary : .secondary)
                    .lineLimit(1)
            }

            Button(action: { closeTab(tab) }) {
                Image(systemName: "xmark")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.secondary)
                    .frame(width: 16, height: 16)
                    .background(Color.primary.opacity(isHovered ? 0.08 : 0.04))
                    .clipShape(Circle())
            }
            .buttonStyle(.plain)
            .opacity(showClose ? 1 : 0)
            .allowsHitTesting(showClose)
            .help("关闭 \(tab.title)")
            .accessibilityLabel("关闭 \(tab.title)")
        }
        .padding(.leading, 10)
        .padding(.trailing, 7)
        .frame(height: 28)
        .background(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .fill(isActive ? activeTabFill : (isHovered ? Color.primary.opacity(0.055) : Color.clear))
        )
        .overlay(
            RoundedRectangle(cornerRadius: 7, style: .continuous)
                .strokeBorder(
                    isActive ? chrome.accentColor.opacity(0.32) : (isHovered ? Color.primary.opacity(0.08) : Color.clear),
                    lineWidth: 1
                )
        )
        .shadow(color: isActive ? Color.black.opacity(0.06) : .clear, radius: 2, x: 0, y: 1)
        .clipShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        .contentShape(RoundedRectangle(cornerRadius: 7, style: .continuous))
        .onTapGesture {
            appState.requestActivateTab(tab.id)
        }
        .onHover { hovering in
            hoveredTabId = hovering ? tab.id : (hoveredTabId == tab.id ? nil : hoveredTabId)
        }
        .contextMenu {
            if tab.type == .terminal {
                if case .local = tab.connectionTarget {
                    EmptyView()
                } else {
                    Button("打开 SFTP") {
                        if appState.requestActivateTab(tab.id) {
                            appState.openTool(.sftp)
                        }
                    }
                    Button("重新连接") {
                        if appState.requestActivateTab(tab.id) {
                            NotificationCenter.default.post(name: .reconnectSession, object: nil)
                        }
                    }
                    Divider()
                }
            }
            Button("关闭标签页") { closeTab(tab) }
            if tabState.tabs.count > 1 {
                Button("关闭其他标签页") { appState.closeOtherTabs(keeping: tab.id) }
                if let idx = tabState.tabs.firstIndex(where: { $0.id == tab.id }),
                   idx + 1 < tabState.tabs.count {
                    Button("关闭右侧标签页") { appState.closeTabsToRight(of: tab.id) }
                }
            }
        }
    }

    private func displayTitle(for tab: TabItem) -> String {
        if tab.type == .terminal, tab.title.hasPrefix("SSH: ") {
            return String(tab.title.dropFirst(5))
        }
        return tab.title
    }

    private func connectionColor(_ tab: TabItem) -> Color {
        if tab.sessionId != nil { return .green }
        return .secondary
    }

    private func closeTab(_ tab: TabItem) {
        appState.requestCloseTab(tab)
    }
}

// MARK: - TabItem Identifiable for popover

extension TabItem: Equatable {
    static func == (lhs: TabItem, rhs: TabItem) -> Bool {
        lhs.id == rhs.id
    }
}
