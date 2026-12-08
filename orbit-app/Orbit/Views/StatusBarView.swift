import SwiftUI

struct StatusBarView: View {
    let appState: AppState
    @EnvironmentObject private var tabState: TabState
    @EnvironmentObject private var broadcastState: BroadcastState
    @ObservedObject private var keyBindings = KeyBindings.shared

    var body: some View {
        let context = appState.activeSessionContext
        let broadcastCount = appState.resolvedBroadcastTargets.count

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

            Spacer()

            Text("\(keyBindings.binding(for: "commandPalette").displayString) 命令面板")
        }
        .font(.system(size: 11))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 12)
        .padding(.vertical, 4)
        .background(.ultraThinMaterial)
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
            return .green
        case .connecting:
            return .orange
        case .failed:
            return .red
        case .closing:
            return .yellow
        case .disconnected:
            return .secondary
        }
    }
}
