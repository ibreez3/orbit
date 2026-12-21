import AppKit
import SwiftUI

struct SessionToolDockView: View {
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var toolState: ToolState
    @EnvironmentObject var inventoryState: InventoryState
    @EnvironmentObject var aiState: AIState
    @Environment(\.orbitThemeChrome) private var chrome
    let appState: AppState
    @State private var hoveredId: String?
    @State private var showPluginPopover: Bool = false

    private struct PluginDockEntry: Identifiable {
        let plugin: InstalledPluginView
        let panel: PluginPanelContribution
        var id: String { "\(plugin.id)::\(panel.id)" }
    }

    private var enabledPlugins: [InstalledPluginView] {
        (toolState.pluginCatalog?.installed ?? []).filter { $0.enabled && $0.loadError == nil }
    }

    private var pinnedPanelEntries: [PluginDockEntry] {
        enabledPlugins
            .filter(\.pinned)
            .compactMap { plugin in
                guard let firstPanel = plugin.manifest.contributes.panels.first else { return nil }
                return PluginDockEntry(plugin: plugin, panel: firstPanel)
            }
            .prefix(4)
            .map { $0 }
    }

    private var allPanelEntries: [PluginDockEntry] {
        enabledPlugins.flatMap { plugin in
            plugin.manifest.contributes.panels.map { PluginDockEntry(plugin: plugin, panel: $0) }
        }
    }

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

            Divider()
                .padding(.horizontal, 9)
                .padding(.vertical, 2)

            ForEach(pinnedPanelEntries) { entry in
                pinnedPluginButton(plugin: entry.plugin, panel: entry.panel)
            }

            Button {
                showPluginPopover.toggle()
            } label: {
                Image(systemName: "puzzlepiece.extension")
                    .font(.system(size: 14, weight: showPluginPopover ? .semibold : .medium))
                    .frame(width: 32, height: 32)
                    .background(
                        RoundedRectangle(cornerRadius: 7, style: .continuous)
                            .fill(
                                showPluginPopover
                                    ? Color.accentColor.opacity(0.16)
                                    : (hoveredId == "plugins" ? Color.primary.opacity(0.08) : Color.clear)
                            )
                    )
                    .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .foregroundStyle(showPluginPopover ? Color.accentColor : Color.primary.opacity(hoveredId == "plugins" ? 0.95 : 0.72))
            .onHover { hovering in
                hoveredId = hovering ? "plugins" : (hoveredId == "plugins" ? nil : hoveredId)
            }
            .help("插件扩展中心")
            .accessibilityLabel("插件扩展中心")
            .accessibilityIdentifier("dock-plugins")
            .popover(isPresented: $showPluginPopover, arrowEdge: .leading) {
                pluginCenterPopover
            }

            Spacer()
        }
        .padding(.vertical, 10)
        .frame(width: 42)
        .background(chrome.sidebarBg)
    }

    private var pluginCenterPopover: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack {
                Text("插件扩展中心")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Button("管理插件") {
                    showPluginPopover = false
                    SettingsWindowController.shared.open(with: appState)
                }
                .font(.system(size: 11))
                .buttonStyle(.plain)
                .foregroundStyle(Color.accentColor)
            }

            Divider()

            if allPanelEntries.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("尚未安装面板类插件")
                        .font(.system(size: 11.5, weight: .medium))
                    Text("可在「设置 → 插件」一键安装 Docker 容器管理、阿里云 ECS、腾讯云 CVM 等官方插件。")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    Button("前往安装官方插件") {
                        showPluginPopover = false
                        SettingsWindowController.shared.open(with: appState)
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .padding(.top, 2)
                }
                .padding(.vertical, 4)
            } else {
                ForEach(allPanelEntries) { entry in
                    let isActive = toolState.activePluginPanel?.pluginId == entry.plugin.id && toolState.activePluginPanel?.panelId == entry.panel.id
                    HStack(spacing: 8) {
                        Button {
                            showPluginPopover = false
                            appState.openPluginPanel(
                                pluginId: entry.plugin.id,
                                panelId: entry.panel.id,
                                title: entry.panel.title,
                                icon: entry.panel.icon
                            )
                        } label: {
                            HStack(spacing: 8) {
                                Image(systemName: safeSymbol(entry.panel.icon))
                                    .font(.system(size: 12))
                                    .foregroundStyle(isActive ? Color.accentColor : .secondary)
                                    .frame(width: 18)
                                VStack(alignment: .leading, spacing: 1) {
                                    Text(entry.panel.title)
                                        .font(.system(size: 12, weight: .medium))
                                        .foregroundStyle(.primary)
                                    Text(entry.plugin.manifest.name)
                                        .font(.system(size: 10))
                                        .foregroundStyle(.secondary)
                                }
                                Spacer()
                            }
                            .contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)

                        Button {
                            Task {
                                try? await appState.setPluginState(
                                    pluginId: entry.plugin.id,
                                    enabled: entry.plugin.enabled,
                                    pinned: !entry.plugin.pinned
                                )
                            }
                        } label: {
                            Image(systemName: entry.plugin.pinned ? "pin.fill" : "pin")
                                .font(.system(size: 10.5))
                                .foregroundStyle(entry.plugin.pinned ? Color.accentColor : Color.secondary.opacity(0.6))
                                .frame(width: 22, height: 22)
                        }
                        .buttonStyle(.plain)
                        .help(entry.plugin.pinned ? "取消固定" : "固定到右侧栏")
                    }
                    .padding(.horizontal, 6)
                    .padding(.vertical, 5)
                    .background(isActive ? Color.accentColor.opacity(0.1) : Color.primary.opacity(0.035))
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                }
            }
        }
        .padding(12)
        .frame(width: 260)
    }

    private func pinnedPluginButton(plugin: InstalledPluginView, panel: PluginPanelContribution) -> some View {
        let key = "plugin:\(plugin.id):\(panel.id)"
        let isActive = toolState.activePluginPanel?.pluginId == plugin.id && toolState.activePluginPanel?.panelId == panel.id
        let isHovered = hoveredId == key

        return Button {
            appState.openPluginPanel(pluginId: plugin.id, panelId: panel.id, title: panel.title, icon: panel.icon)
        } label: {
            Image(systemName: safeSymbol(panel.icon))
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
        .foregroundStyle(isActive ? Color.accentColor : Color.primary.opacity(isHovered ? 0.95 : 0.72))
        .onHover { hovering in
            hoveredId = hovering ? key : (hoveredId == key ? nil : hoveredId)
        }
        .help(panel.title)
        .accessibilityLabel(panel.title)
    }

    private func safeSymbol(_ name: String) -> String {
        NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil ? name : "puzzlepiece.extension"
    }

    private func dockButton(_ tool: SessionTool, symbol: String, title: String) -> some View {
        let disabledReason = appState.canOpenTool(tool)
        let isEnabled = disabledReason == nil
        let isActive = toolState.activeTool?.tool == tool || (tool == .ai && toolState.aiPanelOpen)
        let isHovered = hoveredId == tool.rawValue && isEnabled

        return Button(action: {
            if tool == .ai {
                toolState.activePluginPanel = nil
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
