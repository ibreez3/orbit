import AgentKit
import SwiftUI

struct MainView: View {
    @StateObject private var appState: AppState
    @ObservedObject private var tabState: TabState
    @ObservedObject private var uiState: UIState
    @ObservedObject private var themeState: ThemeState
    @ObservedObject private var inventoryState: InventoryState
    @ObservedObject private var toolState: ToolState
    @ObservedObject private var broadcastState: BroadcastState
    @ObservedObject private var sftpDrawer: SftpDrawerState
    @State private var batchExecutionVisible: Bool = false
    @State private var assetTreeDragStartWidth: CGFloat?
    @State private var pinnedToolWidth: CGFloat = 460
    @State private var pinnedToolDragStartWidth: CGFloat?
    @State private var bottomToolDragStartHeight: CGFloat?
    @State private var workspaceKeyMonitor: Any?
    @State private var isWindowFullScreen: Bool = false
    @State private var workspaceWindowIdentity = WorkspaceWindowIdentity()
    @AppStorage("backgroundBlur") private var backgroundBlur: Bool = false
    @AppStorage("terminalBackgroundImagePath") private var terminalBackgroundImagePath: String = ""
    @AppStorage("terminalBackgroundBlurRadius") private var terminalBackgroundBlurRadius: Double = 6

    init(appState: AppState = AppState()) {
        _appState = StateObject(wrappedValue: appState)
        _tabState = ObservedObject(wrappedValue: appState.tabState)
        _uiState = ObservedObject(wrappedValue: appState.uiState)
        _themeState = ObservedObject(wrappedValue: appState.themeState)
        _inventoryState = ObservedObject(wrappedValue: appState.inventoryState)
        _toolState = ObservedObject(wrappedValue: appState.toolState)
        _broadcastState = ObservedObject(wrappedValue: appState.broadcastState)
        _sftpDrawer = ObservedObject(wrappedValue: appState.sftpDrawer)
    }

    var body: some View {
        let chrome = ThemeChrome.chrome(for: themeState.theme)
        let base = ZStack {
            mainLayout
            spotlightOverlay
            quitConfirmationOverlay
            terminalCloseConfirmationOverlay
        }
        .frame(minWidth: 1024, minHeight: 640)
        .environmentObject(appState.tabState)
        .environmentObject(appState.uiState)
        .environmentObject(appState.themeState)
        .environmentObject(appState.inventoryState)
        .environmentObject(appState.snippetState)
        .environmentObject(appState.toolState)
        .environmentObject(appState.aiState)
        .environmentObject(appState.sftpDrawer)
        .environmentObject(appState.broadcastState)
        .sheet(isPresented: Binding(
            get: { uiState.dialogOpen },
            set: { if !$0 { appState.closeDialog() } }
        )) {
            ServerDialog(appState: appState)
                .environmentObject(appState.inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .sheet(isPresented: Binding(
            get: { uiState.cgDialogOpen },
            set: { if !$0 { appState.closeCgDialog() } }
        )) {
            CredentialGroupDialog(appState: appState)
                .environmentObject(appState.inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .sheet(isPresented: Binding(
            get: { batchExecutionVisible },
            set: { batchExecutionVisible = $0 }
        )) {
            BatchExecutionView(appState: appState)
                .environmentObject(appState.inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .sheet(isPresented: Binding(
            get: { appState.databaseConnectionDialogOpen },
            set: { if !$0 { appState.closeDatabaseConnectionDialog() } }
        )) {
            DatabaseConnectionDialog(appState: appState)
                .environmentObject(appState.inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .sheet(isPresented: Binding(
            get: { uiState.sshConfigImportOpen },
            set: { uiState.sshConfigImportOpen = $0 }
        )) {
            SshConfigImportSheet(appState: appState)
                .environmentObject(appState.inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .modifier(AlertModifier(appState: appState, uiState: uiState))
        .background(WorkspaceWindowReader { windowNumber in
            workspaceWindowIdentity.windowNumber = windowNumber
        })
        .alert("确认切换会话", isPresented: Binding(
            get: { toolState.pendingContextSwitchTabId != nil },
            set: { if !$0 { appState.cancelPendingContextSwitch() } }
        )) {
            Button("继续切换", role: .destructive) {
                appState.confirmPendingContextSwitch()
            }
            Button("取消", role: .cancel) {
                appState.cancelPendingContextSwitch()
            }
        } message: {
            Text(toolState.pendingContextSwitchMessage ?? "")
        }
        .onAppear {
            installWorkspaceKeyMonitor()
            configureAgentGateway()
            if inventoryState.servers.isEmpty { appState.loadServers() }
            if inventoryState.credentialGroups.isEmpty { appState.loadCredentialGroups() }
            if inventoryState.databaseConnections.isEmpty { appState.loadDatabaseConnections() }
        }
        .onDisappear {
            removeWorkspaceKeyMonitor()
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.willEnterFullScreenNotification)) { note in
            if (note.object as? NSWindow)?.windowNumber == workspaceWindowIdentity.windowNumber {
                isWindowFullScreen = true
            }
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.didExitFullScreenNotification)) { note in
            if (note.object as? NSWindow)?.windowNumber == workspaceWindowIdentity.windowNumber {
                isWindowFullScreen = false
            }
        }

        return base
            .applyOrbitThemeChrome(chrome)
            .onExitCommand {
                appState.handleEscape()
            }
            .onReceive(nc(.newTerminal)) { _ in openWorkspaceEntryIfActive(.quickConnect) }
            .onReceive(nc(.focusQuickConnect)) { _ in openWorkspaceEntryIfActive(.quickConnect) }
            .onReceive(nc(.openCommandPalette)) { _ in openWorkspaceEntryIfActive(.commandPalette) }
            .onReceive(nc(.splitHorizontal)) { _ in appState.splitCurrentPane(direction: .horizontal) }
            .onReceive(nc(.splitVertical)) { _ in appState.splitCurrentPane(direction: .vertical) }
            .onReceive(nc(.closePane)) { _ in appState.closeCurrentPane() }
            .onReceive(nc(.navigatePrevPane)) { _ in appState.navigatePane(forward: false) }
            .onReceive(nc(.navigateNextPane)) { _ in appState.navigatePane(forward: true) }
            .onReceive(nc(.navigateLeftPane)) { _ in appState.navigatePane(direction: .left) }
            .onReceive(nc(.navigateRightPane)) { _ in appState.navigatePane(direction: .right) }
            .onReceive(nc(.growPane)) { _ in appState.resizePane(grow: true) }
            .onReceive(nc(.shrinkPane)) { _ in appState.resizePane(grow: false) }
            .modifier(SftpDrawerModifier(appState: appState))
            .modifier(ClearScreenModifier(appState: appState))
            .modifier(FindInTerminalModifier(appState: appState))
            .modifier(ReconnectModifier(appState: appState))
            .onReceive(nc(.openSettings)) { _ in SettingsWindowController.shared.open(with: appState) }
            .onReceive(nc(.toggleAIPanel)) { _ in appState.toggleAIPanel() }
            .onReceive(nc(.openSnippetPicker)) { _ in appState.openTool(.snippets) }
            .onReceive(nc(.toggleBroadcastInput)) { _ in appState.toggleBroadcastSyncInput() }
            .onReceive(nc(.toggleBroadcastBar)) { _ in appState.toggleBroadcastCommandBar() }
            .onReceive(nc(.openBatchExecution)) { _ in
                if appState.canUsePersistedServerTools {
                    batchExecutionVisible = true
                }
            }
    }

    private func nc(_ name: Notification.Name) -> NotificationCenter.Publisher {
        NotificationCenter.default.publisher(for: name)
    }

    private var mainLayout: some View {
        VStack(spacing: 0) {
            unifiedTopBar
                .zIndex(20)
            workspaceLayout
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
                .clipped()
                .zIndex(0)
        }
        .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
        .clipped()
        .ignoresSafeArea(.container, edges: .top)
    }

    private var sidebarDisplayWidth: CGFloat {
        SidebarPresentation(
            collapsed: uiState.assetTreeCollapsed,
            width: uiState.assetTreeWidth
        ).displayWidth
    }

    private var themeChrome: ThemeChrome {
        ThemeChrome.chrome(for: themeState.theme)
    }

    private var themeTerminalColor: Color {
        let tc = ThemeColors.colors(for: themeState.theme)
        return Color(red: tc.background.red, green: tc.background.green, blue: tc.background.blue)
    }

    private var unifiedTopBar: some View {
        let showLeadingColumn = !uiState.assetTreeCollapsed || isWindowFullScreen
        let leadingColumnWidth: CGFloat = uiState.assetTreeCollapsed ? 48 : sidebarDisplayWidth

        return HStack(spacing: 0) {
            if showLeadingColumn {
                WindowDragArea()
                    .frame(width: leadingColumnWidth, height: 38)
                    .background(themeChrome.sidebarBg)
                    .overlay(alignment: .bottom) {
                        Divider()
                    }

                Divider()
                    .frame(height: 38)
            }

            HStack(spacing: 6) {
                if uiState.assetTreeCollapsed && !isWindowFullScreen {
                    WindowDragArea()
                        .frame(width: 78, height: 38)
                }

                TabBarView(appState: appState)
                    .layoutPriority(1)

                WindowDragArea()
                    .frame(minWidth: 20, maxWidth: .infinity)

                ServerQuickConnectView(appState: appState)
                    .frame(width: uiState.serverQuickConnectInputFocused ? 260 : 196)
                    .animation(.easeOut(duration: 0.14), value: uiState.serverQuickConnectInputFocused)

                Button {
                    SettingsWindowController.shared.open(with: appState)
                } label: {
                    Image(systemName: "gearshape")
                        .font(.system(size: 12.5))
                        .foregroundStyle(.secondary)
                        .frame(width: 26, height: 26)
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("设置")
                .accessibilityLabel("设置")
            }
            .padding(.trailing, 10)
            .frame(maxWidth: .infinity, maxHeight: 38)
            .background(
                ZStack(alignment: .bottom) {
                    if themeChrome.isCatppuccin {
                        themeChrome.topBarBg
                    } else {
                        themeTerminalColor
                        Color.primary.opacity(themeColorScheme == .dark ? 0.055 : 0.04)
                    }
                    WindowDragArea()
                    Divider()
                }
            )
        }
        .frame(height: 38)
    }

    private var workspaceLayout: some View {
        HStack(spacing: 0) {
            HStack(spacing: 0) {
                AssetTreeView(appState: appState)
                    .frame(width: sidebarDisplayWidth)
                    .clipped()

                Divider()
            }
            .overlay(alignment: .trailing) {
                if !uiState.assetTreeCollapsed {
                    resizeHandle
                }
            }

            VStack(spacing: 0) {
                ZStack(alignment: .topTrailing) {
                    contentArea
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .contentShape(Rectangle())
                        .onTapGesture {
                            appState.closeOverlayTool(onlyFloating: true)
                        }

                    SessionToolOverlayView(appState: appState, mode: .floating)
                }
                .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
                .clipped()
                .layoutPriority(1)
                if let activeTool = toolState.activeTool,
                   activeTool.tool == .sftp,
                   activeTool.presentation == .pinned,
                   sftpDrawer.dockPlacement == .bottom {
                    Divider()
                    bottomPinnedToolResizeHandle
                    SessionToolOverlayView(
                        appState: appState,
                        mode: .bottomPinned,
                        pinnedHeight: sftpDrawer.bottomHeight
                    )
                }
                if broadcastState.commandBarVisible && !appState.allBroadcastTargets.isEmpty {
                    Divider()
                    BroadcastCommandBarView(appState: appState)
                }
                StatusBarView(appState: appState)
            }
            .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
            .clipped()

            if let activeTool = toolState.activeTool,
               activeTool.tool != .ai,
               activeTool.presentation == .pinned,
               !(activeTool.tool == .sftp && sftpDrawer.dockPlacement == .bottom) {
                pinnedToolResizeHandle
                Divider()
                SessionToolOverlayView(
                    appState: appState,
                    mode: .pinned,
                    pinnedWidth: pinnedToolWidth
                )
            }

            if toolState.aiPanelOpen {
                Divider()
                AIChatView(appState: appState)
            }

            if let activePluginPanel = toolState.activePluginPanel {
                Divider()
                PluginPanelView(appState: appState, activePanel: activePluginPanel)
                    .id(activePluginPanel.id)
            }

            Divider()
            SessionToolDockView(appState: appState)
        }
        .background(WindowBackdrop(color: themeChrome.windowBg, nsColor: themeChrome.nsWindowBg, blurEnabled: backgroundBlur))
        .preferredColorScheme(themeColorScheme)
    }

    private var resizeHandle: some View {
        SplitDividerHandleView(
            isHorizontal: true,
            onHoverChanged: { _ in },
            onDragChanged: { delta in
                if assetTreeDragStartWidth == nil {
                    assetTreeDragStartWidth = uiState.assetTreeWidth
                }
                let startWidth = assetTreeDragStartWidth ?? uiState.assetTreeWidth
                uiState.assetTreeWidth = SidebarPresentation.clampedWidth(startWidth + delta)
            },
            onDragEnded: { delta in
                let startWidth = assetTreeDragStartWidth ?? uiState.assetTreeWidth
                uiState.assetTreeWidth = SidebarPresentation.clampedWidth(startWidth + delta)
                assetTreeDragStartWidth = nil
                appState.saveAssetTreePresentation()
            }
        )
        .frame(width: 6)
    }

    private var pinnedToolResizeHandle: some View {
        SplitDividerHandleView(
            isHorizontal: true,
            onHoverChanged: { _ in },
            onDragChanged: { delta in
                if pinnedToolDragStartWidth == nil {
                    pinnedToolDragStartWidth = pinnedToolWidth
                }
                let startWidth = pinnedToolDragStartWidth ?? pinnedToolWidth
                pinnedToolWidth = min(max(startWidth - delta, 320), 760)
            },
            onDragEnded: { delta in
                let startWidth = pinnedToolDragStartWidth ?? pinnedToolWidth
                pinnedToolWidth = min(max(startWidth - delta, 320), 760)
                pinnedToolDragStartWidth = nil
            },
            onDoubleClick: {
                pinnedToolWidth = 460
            }
        )
        .frame(width: 6)
    }

    private var bottomPinnedToolResizeHandle: some View {
        SplitDividerHandleView(
            isHorizontal: false,
            onHoverChanged: { _ in },
            onDragChanged: { delta in
                if bottomToolDragStartHeight == nil {
                    bottomToolDragStartHeight = sftpDrawer.bottomHeight
                }
                let startHeight = bottomToolDragStartHeight ?? sftpDrawer.bottomHeight
                sftpDrawer.bottomHeight = min(max(startHeight - delta, 180), 560)
            },
            onDragEnded: { delta in
                let startHeight = bottomToolDragStartHeight ?? sftpDrawer.bottomHeight
                sftpDrawer.bottomHeight = min(max(startHeight - delta, 180), 560)
                bottomToolDragStartHeight = nil
            },
            onDoubleClick: {
                sftpDrawer.bottomHeight = 280
            }
        )
        .frame(height: 6)
    }

    private var themeWindowColor: Color {
        let tc = ThemeColors.colors(for: themeState.theme)
        return Color(red: tc.windowBg.red, green: tc.windowBg.green, blue: tc.windowBg.blue)
    }

    private var themeColorScheme: ColorScheme {
        themeChrome.colorScheme
    }

    @ViewBuilder
    private var contentArea: some View {
        if tabState.tabs.isEmpty || tabState.activeTabId == nil {
            emptyState
        } else {
            ZStack {
                ForEach(tabState.tabs.filter { $0.type == .terminal }) { tab in
                    let isActive = tab.id == tabState.activeTabId
                    terminalTabContainer(tab, isActive: isActive)
                        .opacity(isActive ? 1 : 0)
                        .allowsHitTesting(isActive)
                        .accessibilityHidden(!isActive)
                        .zIndex(isActive ? 1 : 0)
                }

                ForEach(tabState.tabs.filter { $0.type == .plugin }) { tab in
                    let isActive = tab.id == tabState.activeTabId
                    PluginWorkspaceTabView(tab: tab, isActive: isActive, appState: appState)
                        .id(tab.id)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .opacity(isActive ? 1 : 0)
                        .allowsHitTesting(isActive)
                        .accessibilityHidden(!isActive)
                        .zIndex(isActive ? 2 : 0)
                }

                if let activeTab = tabState.tabs.first(where: { $0.id == tabState.activeTabId }),
                   activeTab.type != .terminal,
                   activeTab.type != .plugin {
                    tabContent(activeTab)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .zIndex(3)
                }
            }
            .background {
                if !terminalBackgroundImagePath.isEmpty,
                   let nsImage = NSImage(contentsOfFile: terminalBackgroundImagePath) {
                    GeometryReader { proxy in
                        Image(nsImage: nsImage)
                            .resizable()
                            .scaledToFill()
                            .frame(width: proxy.size.width, height: proxy.size.height)
                            .blur(radius: CGFloat(terminalBackgroundBlurRadius))
                            .clipped()
                    }
                    .allowsHitTesting(false)
                }
            }
            .transaction { $0.animation = nil }
            .frame(minWidth: 0, maxWidth: .infinity, minHeight: 0, maxHeight: .infinity)
            .clipped()
        }
    }

    @ViewBuilder
    private func terminalTabContainer(_ tab: TabItem, isActive: Bool) -> some View {
        if let tree = tab.paneTree {
            ZStack(alignment: .bottomTrailing) {
                SplitPaneView(
                    node: tree,
                    connectionTarget: tab.connectionTarget,
                    tabId: tab.id,
                    isActiveTab: isActive,
                    appState: appState
                )
                if isActive {
                    tabBanners(tab)
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            tabContent(tab, isActive: isActive)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private func tabBanners(_ tab: TabItem) -> some View {
        VStack(alignment: .trailing, spacing: 8) {
            if let failure = tabState.temporaryPromotionFailures[tab.id] {
                TemporaryPromotionRetryBanner(
                    failure: failure,
                    retry: {
                        Task {
                            await appState.retryTemporaryPromotion(tabId: tab.id)
                        }
                    },
                    dismiss: {
                        appState.dismissTemporaryPromotionFailure(tabId: tab.id)
                    }
                )
            }
            if let activeTabError = tabState.visibleActiveTabError {
                AIErrorBanner(error: activeTabError, appState: appState)
            }
        }
        .padding(12)
    }

    @ViewBuilder
    private func tabContent(_ tab: TabItem, isActive: Bool = true) -> some View {
        switch tab.type {
        case .terminal:
            ZStack(alignment: .bottomTrailing) {
                TerminalView(
                    channelId: tab.sessionId,
                    connectionTarget: tab.connectionTarget,
                    tabId: tab.id,
                    sessionGeneration: tab.sessionGeneration,
                    isActive: isActive,
                    appState: appState
                )
                .id(tab.id)
                .overlay(
                    Group {
                        if appState.isChannelBroadcastTargeted(tab.sessionId) {
                            Rectangle()
                                .strokeBorder(Color.orange.opacity(0.75), lineWidth: 1.5)
                        }
                    }
                    .allowsHitTesting(false)
                )
                if tab.id == tabState.activeTabId {
                    tabBanners(tab)
                }
            }
        case .sftp:
            SftpView(tab: tab, appState: appState)
                .id(tab.id)
        case .monitor:
            MonitorView(tab: tab, appState: appState)
                .id(tab.id)
        case .database:
            DatabaseView(tab: tab, appState: appState)
                .id(tab.id)
        case .plugin:
            PluginWorkspaceTabView(tab: tab, isActive: isActive, appState: appState)
                .id(tab.id)
        }
    }

    private var emptyState: some View {
        HomeView(appState: appState)
    }

    @ViewBuilder
    private var spotlightOverlay: some View {
        if uiState.spotlightOpen {
            ZStack {
                Color.black.opacity(0.3)
                    .ignoresSafeArea()
                    .onTapGesture { appState.closeSpotlight() }

                SpotlightView(appState: appState)
            }
        }
    }

    @ViewBuilder
    private var terminalCloseConfirmationOverlay: some View {
        if let tab = pendingCloseTab {
            ZStack {
                Color.black.opacity(0.18)
                    .ignoresSafeArea()
                    .onTapGesture { appState.cancelCloseTab() }

                VStack(alignment: .leading, spacing: 16) {
                    Text("关闭「\(tab.serverName)」的终端？")
                        .font(.system(size: 16, weight: .semibold))
                        .fixedSize(horizontal: false, vertical: true)

                    Text("SSH 连接将断开，正在运行的交互命令可能中止。")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)

                    HStack(spacing: 12) {
                        Spacer()

                        Button("取消") {
                            appState.cancelCloseTab()
                        }
                        .keyboardShortcut(.cancelAction)
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                        .background(Color.primary.opacity(0.08))
                        .clipShape(RoundedRectangle(cornerRadius: 6))

                        Button("关闭终端") {
                            appState.confirmCloseTab()
                        }
                        .keyboardShortcut(.defaultAction)
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                        .background(Color.red.opacity(0.85))
                        .foregroundStyle(.white)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                }
                .padding(22)
                .frame(width: 360)
                .background(themeChrome.isCatppuccin ? AnyShapeStyle(themeChrome.elevatedBg) : AnyShapeStyle(.ultraThinMaterial))
                .clipShape(RoundedRectangle(cornerRadius: 14))
                .shadow(color: .black.opacity(0.22), radius: 24, y: 12)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
    }

    @ViewBuilder
    private var quitConfirmationOverlay: some View {
        if uiState.showQuitConfirmation {
            ZStack {
                Color.black.opacity(0.3)
                    .ignoresSafeArea()

                VStack(spacing: 16) {
                    Image(systemName: "power")
                        .font(.system(size: 28))
                        .foregroundStyle(.secondary)

                    Text("退出 Hostwren")
                        .font(.system(size: 16, weight: .semibold))

                    Text("关闭所有标签页后将退出应用程序。")
                        .font(.system(size: 13))
                        .foregroundStyle(.secondary)

                    HStack(spacing: 12) {
                        Button("取消") {
                            appState.cancelQuit()
                        }
                        .keyboardShortcut(.cancelAction)
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                        .background(Color.primary.opacity(0.08))
                        .clipShape(RoundedRectangle(cornerRadius: 6))

                        Button("退出") {
                            appState.confirmQuit()
                        }
                        .keyboardShortcut(.defaultAction)
                        .buttonStyle(.plain)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 6)
                        .background(Color.red.opacity(0.85))
                        .foregroundStyle(.white)
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                }
                .padding(28)
                .frame(width: 320)
                .background(themeChrome.isCatppuccin ? AnyShapeStyle(themeChrome.elevatedBg) : AnyShapeStyle(.ultraThinMaterial))
                .clipShape(RoundedRectangle(cornerRadius: 14))
                .shadow(color: .black.opacity(0.3), radius: 20, y: 10)
            }
        }
    }

    private var pendingCloseTab: TabItem? {
        guard let id = uiState.pendingCloseTabId else { return nil }
        return tabState.tabs.first { $0.id == id }
    }

    private func openWorkspaceEntryIfActive(_ entry: WorkspaceEntryPoint) {
        guard workspaceWindowIdentity.windowNumber == NSApp.keyWindow?.windowNumber else { return }
        appState.openWorkspaceEntry(entry)
    }

    private func configureAgentGateway() {
        let service = AgentExecService(
            transport: OrbitBridge.shared,
            inventory: { appState.servers },
            organization: { appState.serverOrganization },
            exposure: AgentExposureStore.shared
        )
        AgentGateway.shared.configure(
            execService: service,
            approval: AgentApprovalController.shared,
            audit: AgentAuditStore.shared
        )
        let enabled = UserDefaults.standard.object(forKey: "agentGatewayEnabled") as? Bool ?? true
        if AgentGateway.shouldAutoStart(enabled: enabled) {
            do {
                try AgentGateway.shared.start()
            } catch {
                print("[Orbit] Failed to start agent gateway: \(error)")
            }
        }
    }

    private func installWorkspaceKeyMonitor() {
        removeWorkspaceKeyMonitor()
        workspaceKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            let isWorkspaceWindow = event.windowNumber == workspaceWindowIdentity.windowNumber
            if isWorkspaceWindow,
               event.keyCode == 53,
               uiState.pendingCloseTabId == nil,
               !uiState.showQuitConfirmation,
               appState.dismissHighestWorkspaceLayer() != nil {
                return nil
            }

            let flags = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            if isWorkspaceWindow,
               flags == .command,
               !event.isARepeat,
               let chars = event.charactersIgnoringModifiers,
               chars.count == 1,
               let digit = Int(chars),
               (1...9).contains(digit),
               !appState.tabs.isEmpty {
                let targetIndex = digit == 9
                    ? appState.tabs.count - 1
                    : min(digit - 1, appState.tabs.count - 1)
                appState.requestActivateTab(appState.tabs[targetIndex].id)
                return nil
            }
            if isWorkspaceWindow,
               flags == [.command, .shift],
               let chars = event.charactersIgnoringModifiers,
               (chars == "[" || chars == "]" || chars == "{" || chars == "}"),
               appState.tabs.count > 1,
               let activeId = appState.activeTabId,
               let idx = appState.tabs.firstIndex(where: { $0.id == activeId }) {
                let forward = (chars == "]" || chars == "}")
                let nextIdx = (idx + (forward ? 1 : -1) + appState.tabs.count) % appState.tabs.count
                appState.requestActivateTab(appState.tabs[nextIdx].id)
                return nil
            }

            let input = WorkspaceKeyboardInput(
                key: KeyBinding.token(
                    keyCode: event.keyCode,
                    characters: event.charactersIgnoringModifiers
                ) ?? "",
                modifiers: KeyBinding.Modifiers(
                    flags: flags
                ),
                isRepeat: event.isARepeat,
                isWorkspaceWindow: isWorkspaceWindow
            )

            switch WorkspaceKeyboardRouter(bindings: .shared).route(for: input) {
            case .passThrough:
                return event
            case .consume:
                return nil
            case .dispatch(let entry):
                appState.openWorkspaceEntry(entry)
                return nil
            }
        }
    }

    private func removeWorkspaceKeyMonitor() {
        guard let workspaceKeyMonitor else { return }
        NSEvent.removeMonitor(workspaceKeyMonitor)
        self.workspaceKeyMonitor = nil
    }
}

private final class WorkspaceWindowIdentity {
    var windowNumber: Int?
}

private struct WorkspaceWindowReader: NSViewRepresentable {
    let resolve: (Int?) -> Void

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        resolveWindow(for: view)
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        resolveWindow(for: nsView)
    }

    private func resolveWindow(for view: NSView) {
        DispatchQueue.main.async {
            resolve(view.window?.windowNumber)
        }
    }
}

private struct TemporaryPromotionRetryBanner: View {
    let failure: TemporaryPromotionFailure
    let retry: () -> Void
    let dismiss: () -> Void

    var body: some View {
        HStack(spacing: 8) {
            Image(systemName: "exclamationmark.triangle")
                .foregroundStyle(.orange)
            Text(failure.message)
                .font(.system(size: 11))
                .lineLimit(2)
            Button(failure.isRetrying ? "保存中" : "重试保存", action: retry)
                .disabled(failure.isRetrying)
            Button(action: dismiss) {
                Image(systemName: "xmark")
                    .font(.system(size: 9, weight: .bold))
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)
            .help("关闭保存提示")
            .accessibilityLabel("关闭保存提示")
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(.ultraThinMaterial)
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(Color.orange.opacity(0.35))
        )
    }
}

private struct SftpDrawerModifier: ViewModifier {
    let appState: AppState
    func body(content: Content) -> some View {
        content.onReceive(NotificationCenter.default.publisher(for: .toggleSftpDrawer)) { _ in
            if let activeId = appState.activeTabId,
               let tab = appState.tabs.first(where: { $0.id == activeId }),
               tab.type == .terminal {
                appState.openTool(.sftp)
            }
        }
    }
}

private struct ClearScreenModifier: ViewModifier {
    let appState: AppState
    func body(content: Content) -> some View {
        content.onReceive(NotificationCenter.default.publisher(for: .clearScreen)) { _ in
            if let activeId = appState.activeTabId,
               let tab = appState.tabs.first(where: { $0.id == activeId }),
               let sid = tab.focusedChannelId ?? tab.sessionId,
               let tv = OrbitBridge.shared.terminalView(for: sid) as? OrbitTerminalView {
                tv.clearScreenAndScrollback()
            }
        }
    }
}

private struct FindInTerminalModifier: ViewModifier {
    let appState: AppState
    func body(content: Content) -> some View {
        content.onReceive(NotificationCenter.default.publisher(for: .findInTerminal)) { _ in
            if let activeId = appState.activeTabId,
               let tab = appState.tabs.first(where: { $0.id == activeId }),
               let sid = tab.focusedChannelId ?? tab.sessionId,
               let tv = OrbitBridge.shared.terminalView(for: sid) as? OrbitTerminalView {
                tv.performFindPanelAction(NSTextFinder.Action.showFindInterface.rawValue)
            }
        }
    }
}

private struct ReconnectModifier: ViewModifier {
    let appState: AppState
    func body(content: Content) -> some View {
        content.onReceive(NotificationCenter.default.publisher(for: .reconnectSession)) { _ in
            if let activeId = appState.activeTabId,
               let tab = appState.tabs.first(where: { $0.id == activeId }),
               tab.type == .terminal {
                appState.reconnectTab(activeId)
            }
        }
    }
}

private struct AlertModifier: ViewModifier {
    let appState: AppState
    @ObservedObject var uiState: UIState

    func body(content: Content) -> some View {
        content.alert(uiState.alertTitle, isPresented: Binding(
            get: { uiState.alertMessage != nil },
            set: { if !$0 { appState.alertMessage = nil } }
        )) {
            Button("确定") { appState.alertMessage = nil }
        } message: {
            Text(uiState.alertMessage ?? "")
        }
    }
}

// MARK: - Window blur backdrop

private struct WindowBackdrop: View {
    let color: Color
    let nsColor: NSColor
    let blurEnabled: Bool

    var body: some View {
        ZStack {
            if blurEnabled {
                VisualEffectBackground()
                    .ignoresSafeArea()
                color.opacity(0.82)
            } else {
                color
            }
            WindowTransparencyConfigurator(transparent: blurEnabled, backgroundColor: nsColor)
        }
        .ignoresSafeArea()
    }
}

private struct VisualEffectBackground: NSViewRepresentable {
    func makeNSView(context: Context) -> NSVisualEffectView {
        let view = NSVisualEffectView()
        view.blendingMode = .behindWindow
        view.state = .active
        view.material = .hudWindow
        view.isEmphasized = false
        return view
    }

    func updateNSView(_ nsView: NSVisualEffectView, context: Context) {}
}

private struct WindowTransparencyConfigurator: NSViewRepresentable {
    let transparent: Bool
    let backgroundColor: NSColor

    func makeNSView(context: Context) -> NSView {
        let view = NSView()
        DispatchQueue.main.async { apply(to: view) }
        return view
    }

    func updateNSView(_ nsView: NSView, context: Context) {
        DispatchQueue.main.async { apply(to: nsView) }
    }

    private func apply(to view: NSView) {
        guard let window = view.window else { return }
        if !window.titlebarAppearsTransparent {
            window.titlebarAppearsTransparent = true
        }
        if window.titleVisibility != .hidden {
            window.titleVisibility = .hidden
        }
        let targetOpaque = !transparent
        if window.isOpaque != targetOpaque {
            window.isOpaque = targetOpaque
        }
        let targetBg: NSColor = transparent ? .clear : backgroundColor
        if window.backgroundColor != targetBg {
            window.backgroundColor = targetBg
        }
    }
}

private struct WindowDragArea: NSViewRepresentable {
    func makeNSView(context: Context) -> WindowDragNSView {
        WindowDragNSView()
    }

    func updateNSView(_ nsView: WindowDragNSView, context: Context) {}
}

private final class WindowDragNSView: NSView {
    override var mouseDownCanMoveWindow: Bool { false }

    override func mouseDown(with event: NSEvent) {
        guard let window else {
            super.mouseDown(with: event)
            return
        }
        if event.clickCount >= 2 {
            TitlebarInteractionController.performDoubleClickAction(on: window)
            return
        }
        window.performDrag(with: event)
    }
}
