import SwiftUI

struct TabBarView: View {
    let appState: AppState
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var broadcastState: BroadcastState
    @State private var hoveredTabId: String? = nil

    var body: some View {
        HStack(spacing: 0) {
            ScrollView(.horizontal, showsIndicators: false) {
                HStack(spacing: 2) {
                    ForEach(tabState.tabs) { tab in
                        tabPill(tab)
                    }
                }
                .padding(.horizontal, 8)
            }

            Spacer()

            networkIndicator
        }
        .padding(.horizontal, 8)
        .padding(.vertical, 6)
        .background(.ultraThinMaterial)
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
        let showSftp = isHovered && tab.type == .terminal
        let showDot = tab.type == .terminal || tab.type == .sftp || tab.type == .monitor
        let isBroadcastTargeted = appState.isTabBroadcastTargeted(tab.id)

        return HStack(spacing: 5) {
            if showDot {
                Circle()
                    .fill(connectionColor(tab))
                    .frame(width: 6, height: 6)
            }
            if isBroadcastTargeted {
                Image(systemName: "antenna.radiowaves.left.and.right")
                    .font(.system(size: 9.5, weight: .semibold))
                    .foregroundStyle(Color.orange)
                    .help("同步输入广播中")
            }
            Text(tab.title)
                .font(.system(size: 12))
                .lineLimit(1)

            if showSftp {
                Button(action: {
                    if appState.requestActivateTab(tab.id) {
                        appState.openTool(.sftp)
                    }
                }) {
                    Image(systemName: "folder")
                        .font(.system(size: 9))
                        .foregroundStyle(.secondary)
                        .frame(width: 18, height: 18)
                        .background(Color.primary.opacity(0.06))
                        .clipShape(Circle())
                }
                .buttonStyle(.plain)
                .help("打开 SFTP")
                .accessibilityLabel("打开 \(tab.title) 的 SFTP")
            }

            if showClose {
                Button(action: { closeTab(tab) }) {
                    Image(systemName: "xmark")
                        .font(.system(size: 8, weight: .bold))
                        .foregroundStyle(.secondary)
                        .frame(width: 18, height: 18)
                        .background(Color.primary.opacity(0.08))
                        .clipShape(Circle())
                }
                .buttonStyle(.plain)
                .help("关闭 \(tab.title)")
                .accessibilityLabel("关闭 \(tab.title)")
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 5)
        .background(isActive ? Color.primary.opacity(0.06) : Color.clear)
        .clipShape(Capsule())
        .contentShape(Capsule())
        .onHover { hovering in
            hoveredTabId = hovering ? tab.id : nil
        }
        .onTapGesture { appState.requestActivateTab(tab.id) }
        .onTapGesture(count: 2) {
            if tab.type == .terminal {
                if appState.requestActivateTab(tab.id) {
                    appState.openTool(.sftp)
                }
            }
        }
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
