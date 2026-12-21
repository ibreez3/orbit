import SwiftUI

struct StatusBarView: View {
    let appState: AppState
    @EnvironmentObject private var tabState: TabState
    @EnvironmentObject private var broadcastState: BroadcastState
    @EnvironmentObject private var sftpDrawer: SftpDrawerState
    @Environment(\.orbitThemeChrome) private var chrome
    @ObservedObject private var keyBindings = KeyBindings.shared
    @State private var sshTraffic: (read: UInt64, written: UInt64)?
    private let trafficTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        let context = appState.activeSessionContext
        let broadcastCount = appState.resolvedBroadcastTargets.count
        let activeDirectory = activeTerminalDirectory

        HStack(spacing: 8) {
            if activeSessionCount > 0 {
                Circle()
                    .fill(statusColor(for: context))
                    .frame(width: 6, height: 6)
                Text("已连接 \(activeSessionCount) 个会话")
                    .lineLimit(1)
                    .accessibilityIdentifier("statusBarSummary")

                Divider()
                    .frame(height: 10)

                Button(action: { appState.toggleBroadcastCommandBar() }) {
                    HStack(spacing: 4) {
                        Image(systemName: "paperplane")
                            .font(.system(size: 10))
                        Text("群发命令")
                    }
                    .foregroundStyle(broadcastState.commandBarVisible ? Color.accentColor : .secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(broadcastState.commandBarVisible ? Color.accentColor.opacity(0.12) : Color.clear)
                    .clipShape(Capsule())
                }
                .buttonStyle(.plain)
                .help("多会话群发命令栏 (\(keyBindings.binding(for: "toggleBroadcastBar").displayString))")
                .accessibilityIdentifier("statusBarBroadcastBarButton")

                Button(action: { appState.toggleBroadcastSyncInput() }) {
                    HStack(spacing: 4) {
                        Image(systemName: "antenna.radiowaves.left.and.right")
                            .font(.system(size: 10))
                        if broadcastState.syncInputEnabled {
                            Text("同步输入中 · \(broadcastCount) 个会话")
                                .fontWeight(.medium)
                        } else {
                            Text("同步输入")
                        }
                    }
                    .foregroundStyle(broadcastState.syncInputEnabled ? Color.orange : .secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(broadcastState.syncInputEnabled ? Color.orange.opacity(0.15) : Color.clear)
                    .clipShape(Capsule())
                }
                .buttonStyle(.plain)
                .help(
                    broadcastState.syncInputEnabled
                        ? "点击关闭实时同步输入 (\(keyBindings.binding(for: "toggleBroadcastInput").displayString))"
                        : "开启实时同步输入，键入将同步到多个会话 (\(keyBindings.binding(for: "toggleBroadcastInput").displayString))"
                )
                .accessibilityIdentifier("statusBarSyncInputButton")
            }

            if let dir = activeDirectory {
                Divider()
                    .frame(height: 10)
                Button(action: { appState.openTool(.sftp) }) {
                    HStack(spacing: 4) {
                        Image(systemName: "folder")
                            .font(.system(size: 9.5))
                        Text(dir)
                            .lineLimit(1)
                            .truncationMode(.head)
                            .frame(maxWidth: 220, alignment: .leading)
                    }
                }
                .buttonStyle(.plain)
                .help("当前远端目录：\(dir)（点击打开 SFTP）")
            }

            Spacer()

            if let traffic = sshTraffic {
                HStack(spacing: 6) {
                    Text("↑ \(Self.formatBytes(traffic.written))")
                    Text("↓ \(Self.formatBytes(traffic.read))")
                }
                .font(.system(size: 10.5, design: .monospaced))
                .foregroundStyle(.tertiary)
                .help("当前 SSH 通道累计收发流量")

                Divider()
                    .frame(height: 10)
            }

            Text("\(keyBindings.binding(for: "commandPalette").displayString) 命令面板")
        }
        .font(.system(size: 11))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .background(chrome.isCatppuccin ? AnyShapeStyle(chrome.topBarBg) : AnyShapeStyle(.ultraThinMaterial))
        .onReceive(trafficTimer) { _ in
            refreshTraffic()
        }
        .onChange(of: activeSSHChannelId) { _ in
            refreshTraffic()
        }
        .onAppear {
            refreshTraffic()
        }
    }

    private var activeTerminalDirectory: String? {
        guard let tabId = tabState.activeTabId else { return nil }
        return sftpDrawer.terminalDirectories[tabId]
    }

    private var activeSSHChannelId: String? {
        guard let activeId = tabState.activeTabId,
              let tab = tabState.tabs.first(where: { $0.id == activeId }),
              tab.type == .terminal,
              let channelId = tab.focusedChannelId ?? tab.sessionId,
              !tab.isLocalChannel(channelId) else {
            return nil
        }
        return channelId
    }

    private func refreshTraffic() {
        guard let channelId = activeSSHChannelId else {
            sshTraffic = nil
            return
        }
        sshTraffic = try? OrbitBridge.shared.getSSHTraffic(sessionId: channelId)
    }

    static func formatBytes(_ bytes: UInt64) -> String {
        if bytes < 1024 {
            return "\(bytes)B"
        }
        let kb = Double(bytes) / 1024.0
        if kb < 1024.0 {
            return String(format: "%.1fK", kb)
        }
        let mb = kb / 1024.0
        if mb < 1024.0 {
            return String(format: "%.1fM", mb)
        }
        return String(format: "%.2fG", mb / 1024.0)
    }

    private var activeSessionCount: Int {
        tabState.tabs.reduce(into: 0) { count, tab in
            if let paneTree = tab.paneTree {
                count += paneTree.channelIds.count
            } else if tab.sessionId != nil {
                count += 1
            }
        }
    }

    private func statusColor(for context: ActiveSessionContext) -> Color {
        switch context.connectionStatus {
        case .connected:
            return chrome.success
        case .connecting:
            return chrome.warning
        case .failed:
            return chrome.danger
        case .closing:
            return chrome.warning
        case .disconnected:
            return .secondary
        }
    }
}
