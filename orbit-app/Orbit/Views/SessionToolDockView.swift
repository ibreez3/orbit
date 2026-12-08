import SwiftUI

struct SessionToolDockView: View {
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var toolState: ToolState
    @EnvironmentObject var inventoryState: InventoryState
    @EnvironmentObject var aiState: AIState
    let appState: AppState
    @State private var hoveredId: String?

    var body: some View {
        let _ = (tabState.activeTabId, tabState.tabs.count)
        let hasSavedServers = !inventoryState.servers.isEmpty

        VStack(spacing: 6) {
            dockButton(.sftp, symbol: "folder", title: "文件管理 (SFTP)")
            dockButton(.monitor, symbol: "waveform.path.ecg", title: "资源监控")
            dockButton(.snippets, symbol: "text.insert", title: "快捷命令片段")
            dockButton(.tunnels, symbol: "arrow.left.arrow.right.circle", title: "SSH 隧道")
            dockButton(.ai, symbol: "sparkles", title: "AI 助手")

            Divider()
                .padding(.horizontal, 9)
                .padding(.vertical, 2)

            dockButton(.logs, symbol: "list.bullet.rectangle", title: "会话日志")

            Button(action: {
                NotificationCenter.default.post(name: .openBatchExecution, object: nil)
            }) {
                Image(systemName: "rectangle.stack")
                    .font(.system(size: 14, weight: .medium))
                    .frame(width: 32, height: 32)
                    .background(
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .fill(hoveredId == "batch" && hasSavedServers ? Color.primary.opacity(0.08) : Color.clear)
                    )
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(!hasSavedServers)
            .foregroundStyle(hasSavedServers ? Color.primary.opacity(0.75) : Color.secondary.opacity(0.28))
            .onHover { hovering in
                hoveredId = hovering ? "batch" : (hoveredId == "batch" ? nil : hoveredId)
            }
            .help(hasSavedServers ? "批量执行命令" : "暂无已保存服务器")
            .accessibilityLabel("批量执行命令")
            .accessibilityIdentifier("dock-batch-execution")

            Spacer()
        }
        .padding(.vertical, 10)
        .frame(width: 42)
        .background(Color(NSColor.controlBackgroundColor))
    }

    private func dockButton(_ tool: SessionTool, symbol: String, title: String) -> some View {
        let disabledReason = appState.canOpenTool(tool)
        let isEnabled = disabledReason == nil
        let isActive = toolState.activeTool?.tool == tool || (tool == .ai && toolState.aiPanelOpen)
        let isHovered = hoveredId == tool.rawValue && isEnabled

        return Button(action: {
            if tool == .ai {
                appState.toggleAIDrawerForCurrentContext()
            } else if isActive {
                appState.closeOverlayTool()
            } else {
                appState.openTool(tool)
            }
        }) {
            Image(systemName: symbol)
                .font(.system(size: 14, weight: isActive ? .semibold : .medium))
                .frame(width: 32, height: 32)
                .background(
                    RoundedRectangle(cornerRadius: 7, style: .continuous)
                        .fill(
                            isActive
                                ? Color.accentColor.opacity(0.16)
                                : (isHovered ? Color.primary.opacity(0.08) : Color.clear)
                        )
                )
                .overlay(alignment: .trailing) {
                    if isActive {
                        RoundedRectangle(cornerRadius: 1.5)
                            .fill(Color.accentColor)
                            .frame(width: 2.5, height: 16)
                            .offset(x: 4)
                    }
                }
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .disabled(!isEnabled)
        .foregroundStyle(
            isEnabled
                ? (isActive ? Color.accentColor : Color.primary.opacity(isHovered ? 0.95 : 0.72))
                : Color.secondary.opacity(0.28)
        )
        .onHover { hovering in
            hoveredId = hovering ? tool.rawValue : (hoveredId == tool.rawValue ? nil : hoveredId)
        }
        .help(disabledReason ?? title)
        .accessibilityLabel(title)
        .accessibilityIdentifier("dock-\(tool.rawValue)")
    }
}
