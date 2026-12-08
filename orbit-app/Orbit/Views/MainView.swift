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
    @State private var batchExecutionVisible: Bool = false
    @State private var assetTreeDragStartWidth: CGFloat?
    @State private var workspaceKeyMonitor: Any?
    @State private var titlebarInteraction = TitlebarInteractionController()
    @State private var workspaceWindowIdentity = WorkspaceWindowIdentity()
    @AppStorage("backgroundBlur") private var backgroundBlur: Bool = false

    init(appState: AppState = AppState()) {
        _appState = StateObject(wrappedValue: appState)
        _tabState = ObservedObject(wrappedValue: appState.tabState)
        _uiState = ObservedObject(wrappedValue: appState.uiState)
        _themeState = ObservedObject(wrappedValue: appState.themeState)
        _inventoryState = ObservedObject(wrappedValue: appState.inventoryState)
        _toolState = ObservedObject(wrappedValue: appState.toolState)
        _broadcastState = ObservedObject(wrappedValue: appState.broadcastState)
    }

    var body: some View {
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
        }
        .sheet(isPresented: Binding(
            get: { uiState.cgDialogOpen },
            set: { if !$0 { appState.closeCgDialog() } }
        )) {
            CredentialGroupDialog(appState: appState)
                .environmentObject(appState.inventoryState)
        }
        .sheet(isPresented: Binding(
            get: { batchExecutionVisible },
            set: { batchExecutionVisible = $0 }
        )) {
            BatchExecutionView(appState: appState)
                .environmentObject(appState.inventoryState)
        }
        .sheet(isPresented: Binding(
            get: { appState.databaseConnectionDialogOpen },
            set: { if !$0 { appState.closeDatabaseConnectionDialog() } }
        )) {
            DatabaseConnectionDialog(appState: appState)
                .environmentObject(appState.inventoryState)
        }
        .sheet(isPresented: Binding(
            get: { uiState.sshConfigImportOpen },
            set: { uiState.sshConfigImportOpen = $0 }
        )) {
            SshConfigImportSheet(appState: appState)
                .environmentObject(appState.inventoryState)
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
            titlebarInteraction.install { workspaceWindowIdentity.windowNumber }
            configureAgentGateway()
            if inventoryState.servers.isEmpty { appState.loadServers() }
            if inventoryState.credentialGroups.isEmpty { appState.loadCredentialGroups() }
            if inventoryState.databaseConnections.isEmpty { appState.loadDatabaseConnections() }
        }
        .onDisappear {
            removeWorkspaceKeyMonitor()
            titlebarInteraction.uninstall()
        }

        return base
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
            globalBar
                .zIndex(20)
            Divider()
            workspaceLayout
                .zIndex(0)
        }
    }

    private var globalBar: some View {
        ViewThatFits(in: .horizontal) {
            globalBarContent(showTitle: true, minimumInputWidth: 500)
            globalBarContent(showTitle: false, minimumInputWidth: 500)
            globalBarContent(showTitle: false, minimumInputWidth: 280)
        }
        .frame(height: 40)
        .background(Color(NSColor.controlBackgroundColor))
    }

    private func globalBarContent(
        showTitle: Bool,
        minimumInputWidth: CGFloat
    ) -> some View {
        HStack(spacing: 10) {
            if showTitle {
                Text("Hostwren")
                    .font(.system(size: 12.5, weight: .semibold))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .fixedSize()
                    .contentShape(Rectangle())
                    .onTapGesture(count: 2) {
                        performHeaderDoubleClickAction()
                    }
            }

            headerFlexibleSpace

            ServerQuickConnectView(appState: appState)
                .frame(minWidth: minimumInputWidth, idealWidth: 500, maxWidth: 500)
                .layoutPriority(2)

            headerFlexibleSpace

            Menu {
                Button("快速连接") { appState.openWorkspaceEntry(.quickConnect) }
                Button("本地终端") { appState.addLocalTerminalTab() }
                Divider()
                Button("添加服务器") { appState.openDialog() }
                Button("新建凭据组") { appState.openCgDialog() }
            } label: {
                Image(systemName: "plus")
                    .frame(width: 28, height: 28)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("新增")
            .accessibilityLabel("新增")

            Button {
                SettingsWindowController.shared.open(with: appState)
            } label: {
                Image(systemName: "gearshape")
                    .frame(width: 28, height: 28)
            }
            .buttonStyle(.plain)
            .help("设置")
            .accessibilityLabel("设置")
        }
        .padding(.horizontal, 10)
    }

    /// Empty stretches of the global bar behave like the title bar, matching
    /// the drag/zoom area above it without stealing clicks from the controls.
    private var headerFlexibleSpace: some View {
        Color.clear
            .contentShape(Rectangle())
            .onTapGesture(count: 2) {
                performHeaderDoubleClickAction()
            }
    }

    private func performHeaderDoubleClickAction() {
        let window = NSApp.windows.first {
            $0.windowNumber == workspaceWindowIdentity.windowNumber
        } ?? NSApp.keyWindow
        TitlebarInteractionController.performDoubleClickAction(on: window)
    }

    private var workspaceLayout: some View {
        HStack(spacing: 0) {
            AssetTreeView(appState: appState)
                .frame(width: SidebarPresentation(
                    collapsed: uiState.assetTreeCollapsed,
                    width: uiState.assetTreeWidth
                ).displayWidth)

            if !uiState.assetTreeCollapsed {
                resizeHandle
            }

            Divider()

            VStack(spacing: 0) {
                TabBarView(appState: appState)
                ZStack(alignment: .topTrailing) {
                    contentArea
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                        .contentShape(Rectangle())
                        .onTapGesture {
                            appState.closeOverlayTool(onlyFloating: true)
                        }

                    SessionToolOverlayView(appState: appState, mode: .floating)
                }
                if broadcastState.commandBarVisible && !appState.allBroadcastTargets.isEmpty {
                    Divider()
                    BroadcastCommandBarView(appState: appState)
                }
                StatusBarView(appState: appState)
            }

            if let activeTool = toolState.activeTool,
               activeTool.tool != .ai,
               activeTool.presentation == .pinned {
                Divider()
                SessionToolOverlayView(appState: appState, mode: .pinned)
            }

            if toolState.aiPanelOpen {
                Divider()
                AIChatView(appState: appState)
            }

            Divider()
            SessionToolDockView(appState: appState)
        }
        .background(WindowBackdrop(color: themeWindowColor, blurEnabled: backgroundBlur))
        .preferredColorScheme(themeColorScheme)
    }

    private var resizeHandle: some View {
        Rectangle()
            .fill(Color.primary.opacity(0.0))
            .frame(width: 5)
            .contentShape(Rectangle())
            .onHover { hovering in
                if hovering {
                    NSCursor.resizeLeftRight.set()
                } else {
                    NSCursor.arrow.set()
                }
            }
            .gesture(
                DragGesture()
                    .onChanged { value in
                        if assetTreeDragStartWidth == nil {
                            assetTreeDragStartWidth = uiState.assetTreeWidth
                        }
                        let startWidth = assetTreeDragStartWidth ?? uiState.assetTreeWidth
                        uiState.assetTreeWidth = SidebarPresentation.clampedWidth(
                            startWidth + value.translation.width
                        )
                    }
                    .onEnded { _ in
                        assetTreeDragStartWidth = nil
                        appState.saveAssetTreePresentation()
                    }
            )
    }

    private var themeWindowColor: Color {
        let tc = ThemeColors.colors(for: themeState.theme)
        return Color(red: tc.windowBg.red, green: tc.windowBg.green, blue: tc.windowBg.blue)
    }

    private var themeColorScheme: ColorScheme {
        let tc = ThemeColors.colors(for: themeState.theme)
        let luminance = 0.299 * tc.foreground.red + 0.587 * tc.foreground.green + 0.114 * tc.foreground.blue
        return luminance > 0.5 ? .dark : .light
    }

    @ViewBuilder
    private var contentArea: some View {
        if let activeTab = tabState.tabs.first(where: { $0.id == tabState.activeTabId }) {
            if let tree = activeTab.paneTree {
                ZStack(alignment: .bottomTrailing) {
                    SplitPaneView(
                        node: tree,
                        connectionTarget: activeTab.connectionTarget,
                        tabId: activeTab.id,
                        appState: appState
                    )
                    if activeTab.id == tabState.activeTabId {
                        tabBanners(activeTab)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                tabContent(activeTab)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        } else {
            emptyState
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
    private func tabContent(_ tab: TabItem) -> some View {
        switch tab.type {
        case .terminal:
            ZStack(alignment: .bottomTrailing) {
                TerminalView(
                    channelId: tab.sessionId,
                    connectionTarget: tab.connectionTarget,
                    tabId: tab.id,
                    sessionGeneration: tab.sessionGeneration,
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
                .background(.ultraThinMaterial)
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
                .background(.ultraThinMaterial)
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
        if enabled {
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

            let input = WorkspaceKeyboardInput(
                key: KeyBinding.token(
                    keyCode: event.keyCode,
                    characters: event.charactersIgnoringModifiers
                ) ?? "",
                modifiers: KeyBinding.Modifiers(
                    flags: event.modifierFlags.intersection(.deviceIndependentFlagsMask)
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
            WindowTransparencyConfigurator(transparent: blurEnabled)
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
        window.isOpaque = !transparent
        window.backgroundColor = transparent ? .clear : .windowBackgroundColor
    }
}
