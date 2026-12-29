import AppKit
import SwiftUI

class AppState: ObservableObject {
    private static let decoder = JSONDecoder()
    private static let encoder = JSONEncoder()

    let tabState = TabState()
    let uiState: UIState
    let themeState = ThemeState()
    let inventoryState: InventoryState
    let snippetState = SnippetState()
    let toolState = ToolState()
    let aiState = AIState()
    let broadcastState = BroadcastState()

    let sftpDrawer = SftpDrawerState()
    private var sftpQueues: [String: SftpTransferQueue] = [:]

    func sftpQueue(for tab: TabItem) -> SftpTransferQueue {
        if let queue = sftpQueues[tab.id] { return queue }
        let queue = SftpTransferQueue(serverId: tab.serverId ?? "", client: bridge)
        queue.activityChanged = { [weak self] active in self?.setSftpTransferActive(active, for: tab.id) }
        sftpQueues[tab.id] = queue
        return queue
    }

    private var pendingQuitTabId: String? = nil
    private var autoReconnectTasks: [String: Task<Void, Never>] = [:]

    @Published var databaseConnectionDialogOpen: Bool = false
    @Published private var databasePanelInvalidationTokens: [String: Int] = [:]
    @Published private(set) var serverOrganization = ServerOrganizationSnapshot.empty

    var tabs: [TabItem] {
        get { tabState.tabs }
        set { tabState.tabs = newValue }
    }

    var activeTabId: String? {
        get { tabState.activeTabId }
        set { tabState.activeTabId = newValue }
    }

    @discardableResult
    func setActiveTabError(_ message: String, tabId: String, sessionId: String) -> UUID? {
        guard activeTabId == tabId, let tab = tabState.tab(id: tabId),
              (tab.focusedChannelId ?? tab.sessionId) == sessionId else { return nil }
        let generation = UUID()
        tabState.activeTabError = ActiveTabError(
            tabId: tabId, sessionId: sessionId, message: message, generation: generation
        )
        return generation
    }

    func clearActiveTabError(matchingGeneration generation: UUID) {
        guard tabState.activeTabError?.generation == generation else { return }
        tabState.activeTabError = nil
    }

    var spotlightOpen: Bool {
        get { uiState.spotlightOpen }
        set { uiState.spotlightOpen = newValue }
    }

    var spotlightQuery: String {
        get { uiState.spotlightQuery }
        set { uiState.spotlightQuery = newValue }
    }

    var dialogOpen: Bool {
        get { uiState.dialogOpen }
        set { uiState.dialogOpen = newValue }
    }

    var cgDialogOpen: Bool {
        get { uiState.cgDialogOpen }
        set { uiState.cgDialogOpen = newValue }
    }

    var showQuitConfirmation: Bool {
        get { uiState.showQuitConfirmation }
        set { uiState.showQuitConfirmation = newValue }
    }

    var pendingCloseTabId: String? {
        get { uiState.pendingCloseTabId }
        set { uiState.pendingCloseTabId = newValue }
    }

    var assetTreeWidth: CGFloat {
        get { uiState.assetTreeWidth }
        set { uiState.assetTreeWidth = newValue }
    }

    var assetTreeCollapsed: Bool {
        get { uiState.assetTreeCollapsed }
        set { uiState.assetTreeCollapsed = newValue }
    }

    var assetTreeSearchQuery: String {
        get { uiState.assetTreeSearchQuery }
        set { uiState.assetTreeSearchQuery = newValue }
    }

    var recentServers: [String] {
        get { uiState.recentServers }
        set { uiState.recentServers = newValue }
    }

    var theme: AppTheme {
        get { themeState.theme }
        set { themeState.theme = newValue }
    }

    var keywordHighlights: [KeywordHighlight] {
        get { themeState.keywordHighlights }
        set { themeState.keywordHighlights = newValue }
    }

    var showAlert: Binding<Bool> { uiState.showAlert }

    var alertMessage: String? {
        get { uiState.alertMessage }
        set { uiState.alertMessage = newValue }
    }
    var alertTitle: String {
        get { uiState.alertTitle }
        set { uiState.alertTitle = newValue }
    }

    let bridge = OrbitBridge.shared
    let workspaceBridge: any ServerWorkspaceBridge
    private let sidebarDefaults: UserDefaults
    let textEditorWC = TextEditorWindowController()

    // MARK: - Inventory forwarding

    var servers: [Server] {
        get { inventoryState.servers }
        set { inventoryState.servers = newValue }
    }
    var credentialGroups: [CredentialGroup] {
        get { inventoryState.credentialGroups }
        set { inventoryState.credentialGroups = newValue }
    }
    var databaseConnections: [DatabaseConnection] {
        get { inventoryState.databaseConnections }
        set { inventoryState.databaseConnections = newValue }
    }
    var databaseBackupRecords: [DatabaseBackupRecord] {
        get { inventoryState.databaseBackupRecords }
        set { inventoryState.databaseBackupRecords = newValue }
    }
    var portForwardRules: [PortForwardRule] {
        get { inventoryState.portForwardRules }
        set { inventoryState.portForwardRules = newValue }
    }
    var editingServer: Server? {
        get { inventoryState.editingServer }
        set { inventoryState.editingServer = newValue }
    }
    var dialogDefaults: ServerInput? {
        get { inventoryState.dialogDefaults }
        set { inventoryState.dialogDefaults = newValue }
    }
    var editingCg: CredentialGroup? {
        get { inventoryState.editingCg }
        set { inventoryState.editingCg = newValue }
    }
    var editingDatabaseConnection: DatabaseConnection? {
        get { inventoryState.editingDatabaseConnection }
        set { inventoryState.editingDatabaseConnection = newValue }
    }
    var databaseOperationLoading: Bool {
        get { inventoryState.databaseOperationLoading }
        set { inventoryState.databaseOperationLoading = newValue }
    }
    var databasePanelSnapshots: [String: DatabasePanelSnapshot] {
        get { toolState.databasePanelSnapshots }
        set { toolState.databasePanelSnapshots = newValue }
    }

    // MARK: - Snippet forwarding

    var snippets: [CommandSnippet] {
        get { snippetState.snippets }
        set { snippetState.snippets = newValue }
    }
    var snippetEditorOpen: Bool {
        get { snippetState.snippetEditorOpen }
        set { snippetState.snippetEditorOpen = newValue }
    }
    var editingSnippet: CommandSnippet? {
        get { snippetState.editingSnippet }
        set { snippetState.editingSnippet = newValue }
    }

    // MARK: - Tool forwarding

    var activeTool: BoundToolState? {
        get { toolState.activeTool }
        set { toolState.activeTool = newValue }
    }
    var floatingToolWidth: CGFloat {
        get { toolState.floatingToolWidth }
        set { toolState.floatingToolWidth = newValue }
    }
    var floatingToolHeight: CGFloat {
        get { toolState.floatingToolHeight }
        set { toolState.floatingToolHeight = newValue }
    }
    var pendingContextSwitchTabId: String? {
        get { toolState.pendingContextSwitchTabId }
        set { toolState.pendingContextSwitchTabId = newValue }
    }
    var pendingContextSwitchMessage: String? {
        get { toolState.pendingContextSwitchMessage }
        set { toolState.pendingContextSwitchMessage = newValue }
    }
    var activeSftpTransferTabIds: Set<String> {
        get { toolState.activeSftpTransferTabIds }
        set { toolState.activeSftpTransferTabIds = newValue }
    }
    var aiPanelOpen: Bool {
        get { toolState.aiPanelOpen }
        set { toolState.aiPanelOpen = newValue }
    }

    // MARK: - AI forwarding

    var aiConfig: AIConfig {
        get { aiState.aiConfig }
        set { aiState.aiConfig = newValue }
    }
    var aiSessions: [String: [AISession]] {
        get { aiState.aiSessions }
        set { aiState.aiSessions = newValue }
    }
    var activeAISessionId: [String: String] {
        get { aiState.activeAISessionId }
        set { aiState.activeAISessionId = newValue }
    }
    var aiLoading: Bool {
        get { aiState.aiLoading }
        set { aiState.aiLoading = newValue }
    }
    var aiPanelWidth: CGFloat {
        get { aiState.aiPanelWidth }
        set { aiState.aiPanelWidth = newValue }
    }
    var aiPendingConfirmation: PendingAICommand? {
        get { aiState.aiPendingConfirmation }
        set { aiState.aiPendingConfirmation = newValue }
    }
    var databaseAIContexts: [String: DatabaseAIContext] {
        get { aiState.databaseAIContexts }
        set { aiState.databaseAIContexts = newValue }
    }
    var auditEventsByContext: [String: [AuditEvent]] {
        get { aiState.auditEventsByContext }
        set { aiState.auditEventsByContext = newValue }
    }

    var activeSessionContext: ActiveSessionContext {
        guard let activeTabId,
              let tab = tabs.first(where: { $0.id == activeTabId }) else {
            return .empty
        }

        let focusedSessionId = tab.focusedChannelId ?? tab.sessionId

        if tab.type == .database {
            return ActiveSessionContext(
                kind: .database,
                tabId: tab.id,
                paneId: nil,
                sessionId: nil,
                serverId: tab.serverId,
                serverName: tab.serverName,
                host: nil,
                username: nil,
                port: nil,
                connectionStatus: .connected,
                workingDirectory: nil,
                capabilities: [.ai, .logs]
            )
        }

        let effectiveTarget = focusedSessionId.map { tab.connectionTarget(for: $0) } ?? tab.connectionTarget
        let effectiveServerName = focusedSessionId.map { tab.displayTitle(for: $0) } ?? tab.serverName

        if case .local = effectiveTarget {
            return ActiveSessionContext(
                kind: .localShell,
                tabId: tab.id,
                paneId: focusedSessionId,
                sessionId: focusedSessionId,
                serverId: nil,
                serverName: effectiveServerName,
                host: nil,
                username: NSUserName(),
                port: nil,
                connectionStatus: focusedSessionId == nil ? .disconnected : .connected,
                workingDirectory: nil,
                capabilities: [.ai, .logs, .snippets]
            )
        }

        if case .temporary(let tempTabId) = effectiveTarget {
            let draft = temporaryDraft(for: tempTabId)
            return ActiveSessionContext(
                kind: .terminal,
                tabId: tab.id,
                paneId: focusedSessionId,
                sessionId: focusedSessionId,
                serverId: nil,
                serverName: effectiveServerName,
                host: draft?.host,
                username: draft?.username,
                port: draft?.port,
                connectionStatus: focusedSessionId == nil ? .connecting : .connected,
                workingDirectory: sftpDrawer.terminalDirectories[tab.id],
                capabilities: [.ai, .logs, .snippets]
            )
        }

        let effectiveServerId: String?
        if case .saved(let sid) = effectiveTarget {
            effectiveServerId = sid
        } else {
            effectiveServerId = tab.serverId
        }
        let server = servers.first(where: { $0.id == effectiveServerId })
        let status: ConnectionStatus
        if focusedSessionId != nil {
            status = .connected
        } else if tab.type == .terminal {
            status = .connecting
        } else {
            status = .disconnected
        }

        return ActiveSessionContext(
            kind: tab.type == .terminal ? .terminal : .none,
            tabId: tab.id,
            paneId: focusedSessionId,
            sessionId: focusedSessionId,
            serverId: effectiveServerId,
            serverName: effectiveServerName,
            host: server?.host,
            username: server?.username,
            port: server?.port,
            connectionStatus: status,
            workingDirectory: sftpDrawer.terminalDirectories[tab.id],
            capabilities: tab.type == .terminal ? [.ai, .sftp, .monitor, .logs, .snippets] : [.logs]
        )
    }

    init(
        workspaceBridge: any ServerWorkspaceBridge = OrbitBridge.shared,
        sidebarDefaults: UserDefaults = .standard
    ) {
        self.workspaceBridge = workspaceBridge
        self.sidebarDefaults = sidebarDefaults
        self.uiState = UIState(defaults: sidebarDefaults)
        self.inventoryState = InventoryState(bridge: workspaceBridge)
        ThemeManager.shared.loadThemes()
        loadServers()
        loadServerOrganization()
        loadCredentialGroups()
        loadDatabaseConnections()
        loadDatabaseBackupRecords()
        loadSnippets()
        loadKeywords()
        loadAIConfig()
        loadAIPanelWidth()
        loadAssetTreeWidth()
        loadRecentServers()
        loadPortForwardRules()
        loadPlugins()
    }

    func loadServers() {
        Task {
            do {
                let result = try workspaceBridge.listServers()
                await MainActor.run { self.servers = result }
            } catch {
                await MainActor.run {
                    alertTitle = "加载失败"
                    alertMessage = "无法加载服务器列表: \(error.localizedDescription)"
                }
            }
        }
    }

    func loadServerOrganization() {
        Task {
            do {
                let result = try await workspaceBridge.listServerOrganizationAsync()
                await MainActor.run { self.serverOrganization = result }
            } catch {
                await MainActor.run {
                    alertTitle = "加载失败"
                    alertMessage = "无法加载服务器目录与标签: \(error.localizedDescription)"
                }
            }
        }
    }

    func loadCredentialGroups() {
        Task {
            do {
                let result = try bridge.listCredentialGroups()
                await MainActor.run { self.credentialGroups = result }
            } catch {
                await MainActor.run {
                    alertTitle = "加载失败"
                    alertMessage = "无法加载凭据分组: \(error.localizedDescription)"
                }
            }
        }
    }

    func addServer(_ input: ServerInput) {
        Task {
            do {
                let server = try workspaceBridge.addServer(input: input)
                await MainActor.run { servers.append(server) }
            } catch {
                await MainActor.run {
                    alertTitle = "添加失败"
                    alertMessage = "无法添加服务器: \(error.localizedDescription)"
                }
            }
        }
    }

    func updateServer(id: String, input: ServerInput) {
        Task {
            do {
                let server = try workspaceBridge.updateServer(id: id, input: input)
                await MainActor.run { servers = servers.map { $0.id == id ? server : $0 } }
            } catch {
                await MainActor.run {
                    alertTitle = "更新失败"
                    alertMessage = "无法更新服务器: \(error.localizedDescription)"
                }
            }
        }
    }

    func deleteServer(_ id: String) {
        Task {
            do {
                try bridge.deleteServer(id: id)
                await MainActor.run {
                    let tabsToRemove = tabs.filter { $0.serverId == id }
                    for tab in tabsToRemove {
                        sftpQueues.removeValue(forKey: tab.id)?.cancelAll()
                        disconnectAllChannels(tab: tab)
                    }
                    servers.removeAll { $0.id == id }
                    tabs.removeAll { $0.serverId == id }
                    if let active = activeTabId, !tabs.contains(where: { $0.id == active }) {
                        closeSessionScopedTools()
                        activeTabId = tabs.last?.id
                    }
                }
            } catch {
                await MainActor.run {
                    alertTitle = "删除失败"
                    alertMessage = "无法删除服务器: \(error.localizedDescription)"
                }
            }
        }
    }

    func setServerPinned(_ server: Server, isPinned: Bool) {
        Task {
            do {
                let updated = try await workspaceBridge.setServerPinAsync(
                    serverId: server.id,
                    isPinned: isPinned,
                    pinOrder: nil
                )
                await MainActor.run {
                    servers = servers.map { $0.id == updated.id ? updated : $0 }
                }
            } catch {
                await MainActor.run {
                    alertTitle = "更新失败"
                    alertMessage = "无法更新服务器置顶状态: \(error.localizedDescription)"
                }
            }
        }
    }

    func moveServer(_ server: Server, toFolderId folderId: String?) {
        let projection = ServerTreeProjection(snapshot: serverOrganization, servers: servers)
        guard projection.canMoveServer(toFolderId: folderId) else {
            alertTitle = "移动失败"
            alertMessage = "目标目录不存在或层级无效"
            return
        }
        Task {
            do {
                try await workspaceBridge.moveServerAsync(serverId: server.id, folderId: folderId)
                loadServers()
                loadServerOrganization()
            } catch {
                await MainActor.run {
                    alertTitle = "移动失败"
                    alertMessage = "无法移动服务器: \(error.localizedDescription)"
                }
            }
        }
    }

    func createServerFolder(name: String, parentId: String?) {
        Task {
            do {
                _ = try await workspaceBridge.createServerFolderAsync(
                    input: FolderInput(name: name, parent_id: parentId, sort_order: nil)
                )
                loadServerOrganization()
            } catch {
                await showServerOrganizationError(title: "创建失败", error: error)
            }
        }
    }

    func renameServerFolder(_ folder: ServerFolder, name: String) {
        Task {
            do {
                _ = try await workspaceBridge.renameServerFolderAsync(
                    id: folder.id,
                    input: FolderInput(name: name, parent_id: folder.parent_id, sort_order: folder.sort_order)
                )
                loadServerOrganization()
            } catch {
                await showServerOrganizationError(title: "重命名失败", error: error)
            }
        }
    }

    func moveServerFolder(_ folder: ServerFolder, toParentId parentId: String?) {
        let projection = ServerTreeProjection(snapshot: serverOrganization, servers: servers)
        guard projection.canMoveFolder(folder.id, toParentId: parentId) else {
            alertTitle = "移动失败"
            alertMessage = "不能移动到自身、后代目录，或生成超过三级的目录"
            return
        }
        let siblingOrder = serverOrganization.folders
            .filter { $0.parent_id == parentId && $0.id != folder.id }
            .map(\.sort_order)
            .max()
            .map { $0 + 1 } ?? 0
        Task {
            do {
                _ = try await workspaceBridge.moveServerFolderAsync(
                    id: folder.id,
                    input: FolderMoveInput(parent_id: parentId, sort_order: siblingOrder)
                )
                loadServerOrganization()
            } catch {
                await showServerOrganizationError(title: "移动失败", error: error)
            }
        }
    }

    func reorderServerFolder(_ folder: ServerFolder, direction: Int) {
        let siblings = serverOrganization.folders
            .filter { $0.parent_id == folder.parent_id }
        let moves = ServerFolderOrdering.reorderedMoves(
            folders: siblings,
            movingId: folder.id,
            direction: direction
        )
        guard !moves.isEmpty else { return }
        Task {
            do {
                for move in moves {
                    _ = try await workspaceBridge.moveServerFolderAsync(
                        id: move.folderId,
                        input: FolderMoveInput(parent_id: move.parentId, sort_order: move.sortOrder)
                    )
                }
                loadServerOrganization()
            } catch {
                loadServerOrganization()
                await showServerOrganizationError(title: "排序失败", error: error)
            }
        }
    }

    func deleteServerFolder(_ folder: ServerFolder, destinationFolderId: String?, deleteServers: Bool) {
        Task {
            do {
                try await workspaceBridge.deleteServerFolderAsync(
                    id: folder.id,
                    input: FolderDeleteInput(
                        destination_folder_id: destinationFolderId,
                        delete_servers: deleteServers
                    )
                )
                loadServers()
                loadServerOrganization()
            } catch {
                await showServerOrganizationError(title: "删除失败", error: error)
            }
        }
    }

    func createServerTag(name: String) async throws -> ServerTag {
        let tag = try await workspaceBridge.createServerTagAsync(name: name)
        let snapshot = try await workspaceBridge.listServerOrganizationAsync()
        await MainActor.run { serverOrganization = snapshot }
        return tag
    }

    func deleteServerTag(_ tag: ServerTag) {
        Task {
            do {
                try await bridge.deleteServerTagAsync(id: tag.id)
                let snapshot = try await workspaceBridge.listServerOrganizationAsync()
                await MainActor.run {
                    if uiState.selectedServerTagId == tag.id {
                        uiState.selectedServerTagId = nil
                    }
                    serverOrganization = snapshot
                }
            } catch {
                await showServerOrganizationError(title: "删除标签失败", error: error)
            }
        }
    }

    func batchUpdateServerTags(
        serverIds: [String],
        addTagIds: [String],
        removeTagIds: [String]
    ) async throws {
        try await workspaceBridge.batchUpdateServerTagsAsync(
            serverIds: serverIds,
            addTagIds: addTagIds,
            removeTagIds: removeTagIds
        )
        let snapshot = try await workspaceBridge.listServerOrganizationAsync()
        await MainActor.run { serverOrganization = snapshot }
    }

    func toggleServerTag(serverId: String, tagId: String) {
        let hasTag = serverOrganization.tag_links.contains {
            $0.server_id == serverId && $0.tag_id == tagId
        }
        Task {
            do {
                try await batchUpdateServerTags(
                    serverIds: [serverId],
                    addTagIds: hasTag ? [] : [tagId],
                    removeTagIds: hasTag ? [tagId] : []
                )
            } catch {
                await showServerOrganizationError(title: "更新标签失败", error: error)
            }
        }
    }

    func batchApplyTagToServers(serverIds: [String], tagId: String, attach: Bool) {
        guard !serverIds.isEmpty else { return }
        Task {
            do {
                try await batchUpdateServerTags(
                    serverIds: serverIds,
                    addTagIds: attach ? [tagId] : [],
                    removeTagIds: attach ? [] : [tagId]
                )
            } catch {
                await showServerOrganizationError(title: "批量更新标签失败", error: error)
            }
        }
    }

    func saveServer(_ input: ServerInput, tagIds: [String], editingId: String?) async throws -> Server {
        let saved: Server
        if let editingId {
            saved = try workspaceBridge.updateServer(id: editingId, input: input)
        } else {
            saved = try workspaceBridge.addServer(input: input)
        }

        do {
            try await workspaceBridge.moveServerAsync(serverId: saved.id, folderId: input.folder_id)
            try await workspaceBridge.setServerTagsAsync(serverId: saved.id, tagIds: tagIds)
            let refreshedServers = try workspaceBridge.listServers()
            let snapshot = try await workspaceBridge.listServerOrganizationAsync()
            await MainActor.run {
                servers = refreshedServers
                serverOrganization = snapshot
            }
            return refreshedServers.first(where: { $0.id == saved.id }) ?? saved
        } catch {
            let refreshedServers = try? workspaceBridge.listServers()
            let refreshedOrganization = try? await workspaceBridge.listServerOrganizationAsync()
            await MainActor.run {
                if let refreshedServers { servers = refreshedServers }
                if let refreshedOrganization { serverOrganization = refreshedOrganization }
            }
            throw ServerSaveFailure(serverId: saved.id, message: error.localizedDescription)
        }
    }

    @MainActor
    private func showServerOrganizationError(title: String, error: Error) {
        alertTitle = title
        alertMessage = error.localizedDescription
    }

    func selectServerSystemView(_ view: ServerSystemView) {
        uiState.assetTreeSearchQuery = ""
        uiState.selectedServerTagId = nil
        uiState.selectedServerSystemView = view
        uiState.assetTreeCollapsed = false
        saveAssetTreePresentation()
    }

    func addCg(_ input: CredentialGroupInput) {
        Task {
            do {
                let cg = try bridge.addCredentialGroup(input: input)
                await MainActor.run { credentialGroups.append(cg) }
            } catch {
                await MainActor.run {
                    alertTitle = "添加失败"
                    alertMessage = "无法添加凭据分组: \(error.localizedDescription)"
                }
            }
        }
    }

    func updateCg(id: String, input: CredentialGroupInput) {
        Task {
            do {
                let cg = try bridge.updateCredentialGroup(id: id, input: input)
                await MainActor.run { credentialGroups = credentialGroups.map { $0.id == id ? cg : $0 } }
            } catch {
                await MainActor.run {
                    alertTitle = "更新失败"
                    alertMessage = "无法更新凭据分组: \(error.localizedDescription)"
                }
            }
        }
    }

    func deleteCg(_ id: String) {
        Task {
            do {
                try bridge.deleteCredentialGroup(id: id)
                await MainActor.run { credentialGroups.removeAll { $0.id == id } }
            } catch {
                await MainActor.run {
                    alertTitle = "删除失败"
                    alertMessage = "无法删除凭据分组: \(error.localizedDescription)"
                }
            }
        }
    }

    func loadDatabaseConnections() {
        Task {
            do {
                let result = try await bridge.listDatabaseConnectionsAsync()
                await MainActor.run { self.databaseConnections = result }
            } catch {
                await MainActor.run {
                    alertTitle = "加载失败"
                    alertMessage = "无法加载数据库连接: \(error.localizedDescription)"
                }
            }
        }
    }

    func loadDatabaseBackupRecords() {
        Task {
            do {
                let result = try await bridge.listDatabaseBackupRecordsAsync()
                await MainActor.run { self.databaseBackupRecords = result }
            } catch {
                await MainActor.run {
                    alertTitle = "加载失败"
                    alertMessage = "无法加载数据库备份记录: \(error.localizedDescription)"
                }
            }
        }
    }

    func addDatabaseConnection(_ input: DatabaseConnectionInput) {
        Task {
            await MainActor.run { databaseOperationLoading = true }
            do {
                let connection = try await bridge.addDatabaseConnectionAsync(input: input)
                await MainActor.run {
                    databaseConnections.append(connection)
                    databaseOperationLoading = false
                }
            } catch {
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = "添加失败"
                    alertMessage = "无法添加数据库连接: \(error.localizedDescription)"
                }
            }
        }
    }

    func updateDatabaseConnection(id: String, input: DatabaseConnectionInput) {
        Task {
            await MainActor.run { databaseOperationLoading = true }
            do {
                let connection = try await bridge.updateDatabaseConnectionAsync(id: id, input: input)
                await MainActor.run {
                    databaseConnections = databaseConnections.map { $0.id == id ? connection : $0 }
                    if editingDatabaseConnection?.id == id {
                        editingDatabaseConnection = connection
                    }
                    tabs = tabs.map { tab in
                        guard tab.type == .database, tab.serverId == id else { return tab }
                        var updated = tab
                        updated.serverName = connection.name
                        updated.title = "DB: \(connection.name)"
                        return updated
                    }
                    invalidateDatabasePanels(forConnectionId: id)
                    databaseOperationLoading = false
                }
            } catch {
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = "更新失败"
                    alertMessage = "无法更新数据库连接: \(error.localizedDescription)"
                }
            }
        }
    }

    func deleteDatabaseConnection(_ id: String) {
        Task {
            await MainActor.run { databaseOperationLoading = true }
            do {
                try await bridge.deleteDatabaseConnectionAsync(id: id)
                await MainActor.run {
                    let removedTabIds = tabs.filter { $0.type == .database && $0.serverId == id }.map(\.id)
                    databaseConnections.removeAll { $0.id == id }
                    if editingDatabaseConnection?.id == id {
                        editingDatabaseConnection = nil
                    }
                    invalidateDatabasePanels(forConnectionId: id)
                    tabs.removeAll { $0.type == .database && $0.serverId == id }
                    if let active = activeTabId, removedTabIds.contains(active) {
                        closeSessionScopedTools()
                        activeTabId = tabs.last?.id
                    }
                    databaseOperationLoading = false
                }
            } catch {
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = "删除失败"
                    alertMessage = "无法删除数据库连接: \(error.localizedDescription)"
                }
            }
        }
    }

    func openDatabaseWorkspace() {
        if tabState.activeTab?.type == .database { return }

        let activeServerId: String?
        if let tab = tabState.activeTab, case .saved(let serverId) = tab.connectionTarget {
            activeServerId = serverId
        } else {
            activeServerId = nil
        }

        let connections = inventoryState.databaseConnections
        if let activeServerId,
           let matching = connections.first(where: { $0.ssh_server_id == activeServerId }) {
            openDatabaseConnection(matching)
            return
        }
        if connections.count == 1, let only = connections.first {
            openDatabaseConnection(only)
            return
        }
        openDatabaseConnectionDialog()
    }

    func openDatabaseConnectionDialog(_ connection: DatabaseConnection? = nil) {
        editingDatabaseConnection = connection
        databaseConnectionDialogOpen = true
    }

    func closeDatabaseConnectionDialog() {
        databaseConnectionDialogOpen = false
        editingDatabaseConnection = nil
    }

    func saveDatabaseConnectionFromDialog(_ input: DatabaseConnectionInput) {
        let editingId = editingDatabaseConnection?.id
        Task {
            await MainActor.run { databaseOperationLoading = true }
            do {
                if let editingId {
                    let connection = try await bridge.updateDatabaseConnectionAsync(id: editingId, input: input)
                    await MainActor.run {
                        databaseConnections = databaseConnections.map { $0.id == editingId ? connection : $0 }
                        tabs = tabs.map { tab in
                            guard tab.type == .database, tab.serverId == editingId else { return tab }
                            var updated = tab
                            updated.serverName = connection.name
                            updated.title = "DB: \(connection.name)"
                            return updated
                        }
                        invalidateDatabasePanels(forConnectionId: editingId)
                        databaseOperationLoading = false
                        closeDatabaseConnectionDialog()
                    }
                } else {
                    let connection = try await bridge.addDatabaseConnectionAsync(input: input)
                    await MainActor.run {
                        databaseConnections.append(connection)
                        databaseOperationLoading = false
                        closeDatabaseConnectionDialog()
                    }
                }
            } catch {
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = editingId == nil ? "添加失败" : "更新失败"
                    alertMessage = "无法保存数据库连接: \(error.localizedDescription)"
                }
            }
        }
    }

    func openDatabaseConnection(_ connection: DatabaseConnection) {
        if let existing = tabs.first(where: { $0.type == .database && $0.serverId == connection.id }) {
            requestActivateTab(existing.id)
            return
        }
        let id = "database-\(connection.id)-\(Int(Date().timeIntervalSince1970 * 1000))"
        let tab = TabItem(
            id: id,
            type: .database,
            serverId: connection.id,
            serverName: connection.name,
            title: "DB: \(connection.name)"
        )
        tabs.append(tab)
        requestActivateTab(id)
    }

    func testDatabaseConnection(_ connection: DatabaseConnection) {
        Task {
            await MainActor.run { databaseOperationLoading = true }
            do {
                let result = try await bridge.testDatabaseConnectionAsync(id: connection.id, installSqlite: false)
                if shouldPromptForRemoteSqliteInstall(connection: connection, result: result) {
                    let confirmed = await MainActor.run {
                        databaseOperationLoading = false
                        return confirmRemoteSqliteInstall(message: result.message)
                    }
                    guard confirmed else {
                        await MainActor.run {
                            alertTitle = "连接测试失败"
                            alertMessage = result.message
                        }
                        return
                    }
                    await MainActor.run { databaseOperationLoading = true }
                    let installResult = try await bridge.testDatabaseConnectionAsync(id: connection.id, installSqlite: true)
                    await MainActor.run {
                        databaseOperationLoading = false
                        alertTitle = installResult.ok ? "连接测试成功" : "连接测试失败"
                        alertMessage = installResult.message
                    }
                    return
                }
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = result.ok ? "连接测试成功" : "连接测试失败"
                    alertMessage = result.message
                }
            } catch {
                await MainActor.run {
                    databaseOperationLoading = false
                    alertTitle = "连接测试失败"
                    alertMessage = error.localizedDescription
                }
            }
        }
    }

    private func shouldPromptForRemoteSqliteInstall(connection: DatabaseConnection, result: DatabaseOperationResult) -> Bool {
        connection.engine == "remote_sqlite"
            && result.code == "sqlite_missing"
            && result.message.contains("Suggested command:")
    }

    @MainActor
    private func confirmRemoteSqliteInstall(message: String) -> Bool {
        let alert = NSAlert()
        alert.messageText = "远端缺少 sqlite3"
        alert.informativeText = "\(message)\n\n是否在远端服务器执行上述安装命令？"
        alert.alertStyle = .warning
        alert.addButton(withTitle: "安装并重新测试")
        alert.addButton(withTitle: "取消")
        return alert.runModal() == .alertFirstButtonReturn
    }

    func backupDatabaseConnection(_ connection: DatabaseConnection) {
        Task {
            do {
                let result = try await backupDatabaseConnectionResult(connection)
                await MainActor.run {
                    alertTitle = result.ok ? "备份完成" : "备份失败"
                    alertMessage = databaseOperationMessage(result)
                }
            } catch {
                await MainActor.run {
                    alertTitle = "备份失败"
                    alertMessage = error.localizedDescription
                }
            }
        }
    }

    @MainActor
    func backupDatabaseConnectionResult(_ connection: DatabaseConnection, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        databaseOperationLoading = true
        defer { databaseOperationLoading = false }
        let result = try await bridge.backupDatabaseAsync(connectionId: connection.id, databaseName: databaseName)
        if let records = try? await bridge.listDatabaseBackupRecordsAsync() {
            databaseBackupRecords = records
        }
        return result
    }

    @MainActor
    func restoreDatabaseBackup(request: DatabaseRestoreRequest, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        databaseOperationLoading = true
        defer { databaseOperationLoading = false }
        let result = try await bridge.restoreDatabaseAsync(request: request, databaseName: databaseName)
        if let records = try? await bridge.listDatabaseBackupRecordsAsync() {
            databaseBackupRecords = records
        }
        invalidateDatabasePanels(forConnectionId: request.target_connection_id)
        return result
    }

    @MainActor
    func prepareDatabaseImport(backupPath: String, targetConnectionId: String, mode: String, databaseName: String? = nil) async throws -> DatabaseImportPlan {
        databaseOperationLoading = true
        defer { databaseOperationLoading = false }
        return try await bridge.prepareDatabaseImportAsync(
            backupPath: backupPath,
            targetConnectionId: targetConnectionId,
            mode: mode,
            databaseName: databaseName
        )
    }

    @MainActor
    func runDatabaseImport(request: DatabaseImportRequest, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        databaseOperationLoading = true
        defer { databaseOperationLoading = false }
        let result = try await bridge.runDatabaseImportAsync(request: request, databaseName: databaseName)
        if let records = try? await bridge.listDatabaseBackupRecordsAsync() {
            databaseBackupRecords = records
        }
        invalidateDatabasePanels(forConnectionId: request.plan.target_connection_id)
        return result
    }

    func databaseOperationMessage(_ result: DatabaseOperationResult) -> String {
        var parts = [result.message]
        if let artifactPath = result.artifact_path, !artifactPath.isEmpty {
            parts.append("路径: \(artifactPath)")
        }
        if let affectedRows = result.affected_rows {
            parts.append("行数: \(affectedRows)")
        }
        return parts.filter { !$0.isEmpty }.joined(separator: "\n")
    }

    func addLocalTerminalTab() {
        let id = "local-\(Int(Date().timeIntervalSince1970 * 1000))"
        let tab = TabItem(
            id: id,
            type: .terminal,
            serverId: nil,
            connectionTarget: .local,
            serverName: "本地",
            title: "本地终端"
        )
        tabs.append(tab)
        requestActivateTab(id)
    }

    @discardableResult
    func addTemporaryTerminalTab(
        draft: TemporaryConnectionDraft,
        sessionId: String? = nil
    ) -> String {
        let id = "temporary-\(UUID().uuidString)"
        let name = draft.displayName.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayName = name.isEmpty ? draft.host : name
        let tab = TabItem(
            id: id,
            type: .terminal,
            serverId: nil,
            connectionTarget: .temporary(tabId: id),
            serverName: displayName,
            title: "SSH: \(displayName)",
            sessionId: sessionId,
            focusedChannelId: sessionId
        )
        tabState.temporaryDrafts[id] = draft
        tabState.temporaryTabTokens[id] = UUID()
        tabs.append(tab)
        requestActivateTab(id)
        return id
    }

    func temporaryDraft(for tabId: String) -> TemporaryConnectionDraft? {
        tabState.temporaryDrafts[tabId]
    }

    func temporaryPromotionFailure(for tabId: String) -> TemporaryPromotionFailure? {
        tabState.temporaryPromotionFailures[tabId]
    }

    @MainActor
    @discardableResult
    func promoteTemporaryTab(
        tabId: String,
        sessionId: String
    ) async throws -> TemporaryPromotionOutcome {
        guard !tabState.temporaryPromotionTabIds.contains(tabId) else {
            throw WorkspaceError.promotionInProgress
        }
        guard let draft = temporaryDraft(for: tabId),
              let tabToken = tabState.temporaryTabTokens[tabId],
              let tab = tabState.tab(id: tabId),
              tab.connectionTarget == .temporary(tabId: tabId) else {
            throw WorkspaceError.missingTemporaryDraft
        }
        guard tab.sessionId == sessionId else {
            throw WorkspaceError.staleTemporarySession
        }

        tabState.temporaryPromotionTabIds.insert(tabId)
        defer { tabState.temporaryPromotionTabIds.remove(tabId) }

        let server = try await workspaceBridge.promoteTemporaryServerAsync(
            sessionId: sessionId,
            input: draft.promotionInput
        )

        refreshServerInventory(with: server)

        guard tabState.temporaryTabTokens[tabId] == tabToken else {
            return .persistedAfterTabClosed(serverId: server.id)
        }
        guard let tabIndex = tabs.firstIndex(where: { $0.id == tabId }),
              tabs[tabIndex].connectionTarget == .temporary(tabId: tabId),
              tabs[tabIndex].sessionId == sessionId,
              temporaryDraft(for: tabId) == draft else {
            return .persistedWithoutRebinding(serverId: server.id)
        }
        tabs[tabIndex].serverId = server.id
        tabs[tabIndex].connectionTarget = .saved(serverId: server.id)
        tabs[tabIndex].serverName = server.name
        tabs[tabIndex].title = "SSH: \(server.name)"
        clearTemporaryDraft(tabId: tabId)
        return .promoted(serverId: server.id)
    }

    @MainActor
    func retryTemporaryPromotion(tabId: String) async {
        guard var failure = temporaryPromotionFailure(for: tabId),
              !failure.isRetrying,
              let tab = tabState.tab(id: tabId),
              tab.connectionTarget == .temporary(tabId: tabId),
              tab.sessionId == failure.sessionId,
              temporaryDraft(for: tabId) != nil else {
            return
        }

        failure.isRetrying = true
        tabState.temporaryPromotionFailures[tabId] = failure
        do {
            let outcome = try await promoteTemporaryTab(
                tabId: tabId,
                sessionId: failure.sessionId
            )
            switch outcome {
            case .promoted:
                tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
            case .persistedAfterTabClosed:
                tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
            case .persistedWithoutRebinding:
                tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
            }
        } catch {
            recordTemporaryPromotionFailure(
                error,
                tabId: tabId,
                sessionId: failure.sessionId
            )
        }
    }

    func dismissTemporaryPromotionFailure(tabId: String) {
        tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
    }

    private func refreshServerInventory(with server: Server) {
        if let serverIndex = servers.firstIndex(where: { $0.id == server.id }) {
            servers[serverIndex] = server
        } else {
            servers.append(server)
        }
        loadServers()
        loadServerOrganization()
    }

    @discardableResult
    func openWorkspaceEntry(_ entry: WorkspaceEntryPoint) -> Bool {
        guard uiState.temporaryConnectionDraft == nil else { return false }

        switch entry {
        case .quickConnect:
            uiState.spotlightOpen = false
            uiState.spotlightQuery = ""
            uiState.serverQuickConnectInputFocused = true
            uiState.serverQuickConnectResultsVisible = !uiState.serverQuickConnectQuery.isEmpty
        case .commandPalette:
            uiState.serverQuickConnectResultsVisible = false
            uiState.serverQuickConnectInputFocused = false
            uiState.spotlightQuery = ""
            uiState.spotlightOpen = true
        }
        return true
    }

    func focusServerQuickConnect() {
        openWorkspaceEntry(.quickConnect)
    }

    func closeServerQuickConnect(clearQuery: Bool = true) {
        uiState.serverQuickConnectResultsVisible = false
        uiState.serverQuickConnectInputFocused = false
        if clearQuery {
            uiState.serverQuickConnectQuery = ""
        }
        restoreActiveTerminalFocus()
    }

    func presentTemporaryConnectionPanel(address: ParsedServerAddress) {
        uiState.spotlightOpen = false
        uiState.spotlightQuery = ""
        uiState.temporaryConnectionToken = UUID()
        uiState.temporaryConnectionDraft = TemporaryConnectionDraft(
            host: address.host,
            port: address.port,
            username: address.username ?? "",
            authType: "password"
        )
        uiState.serverQuickConnectResultsVisible = false
        uiState.serverQuickConnectInputFocused = false
    }

    func dismissTemporaryConnectionPanel(returnToSearch: Bool = true) {
        uiState.temporaryConnectionToken = nil
        if var draft = uiState.temporaryConnectionDraft {
            draft.clearSecrets()
            uiState.temporaryConnectionDraft = draft
        }
        uiState.temporaryConnectionDraft = nil
        uiState.serverQuickConnectResultsVisible = returnToSearch
            && !uiState.serverQuickConnectQuery.isEmpty
        uiState.serverQuickConnectInputFocused = returnToSearch
        if !returnToSearch {
            uiState.serverQuickConnectQuery = ""
            restoreActiveTerminalFocus()
        }
    }

    @MainActor
    @discardableResult
    func submitTemporaryConnection() -> Task<Void, Never>? {
        guard let token = uiState.temporaryConnectionToken,
              var draft = uiState.temporaryConnectionDraft,
              !draft.isConnecting else { return nil }

        if let validationError = temporaryConnectionValidationError(draft) {
            draft.validationError = validationError
            draft.connectionError = nil
            uiState.temporaryConnectionDraft = draft
            return nil
        }

        draft.validationError = nil
        draft.connectionError = nil
        draft.isConnecting = true
        uiState.temporaryConnectionDraft = draft
        let submittedDraft = draft

        return Task {
            do {
                let sessionId = try await workspaceBridge.connectTemporarySSHAsync(
                    input: submittedDraft.connectionInput
                )
                guard uiState.temporaryConnectionToken == token,
                      uiState.temporaryConnectionDraft != nil else {
                    await discardSSHSession(sessionId)
                    return
                }

                var tabDraft = submittedDraft
                tabDraft.isConnecting = false
                tabDraft.validationError = nil
                tabDraft.connectionError = nil
                let tabId = addTemporaryTerminalTab(
                    draft: tabDraft,
                    sessionId: sessionId
                )
                dismissTemporaryConnectionPanel(returnToSearch: false)
                restoreActiveTerminalFocus()

                if tabDraft.saveToAssets {
                    do {
                        _ = try await promoteTemporaryTab(
                            tabId: tabId,
                            sessionId: sessionId
                        )
                    } catch {
                        recordTemporaryPromotionFailure(
                            error,
                            tabId: tabId,
                            sessionId: sessionId
                        )
                    }
                }

            } catch {
                guard uiState.temporaryConnectionToken == token,
                      var currentDraft = uiState.temporaryConnectionDraft else { return }
                currentDraft.isConnecting = false
                currentDraft.connectionError = error.localizedDescription
                uiState.temporaryConnectionDraft = currentDraft
            }
        }
    }

    @MainActor
    private func recordTemporaryPromotionFailure(
        _ error: Error,
        tabId: String,
        sessionId: String
    ) {
        guard let tab = tabState.tab(id: tabId),
              tab.connectionTarget == .temporary(tabId: tabId),
              tab.sessionId == sessionId,
              temporaryDraft(for: tabId) != nil else {
            tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
            return
        }
        tabState.temporaryPromotionFailures[tabId] = TemporaryPromotionFailure(
            sessionId: sessionId,
            message: "服务器已连接，但保存失败: \(error.localizedDescription)"
        )
    }

    var workspacePresentationState: WorkspacePresentationState {
        WorkspacePresentationState(
            commandPaletteOpen: uiState.spotlightOpen,
            temporaryConnectionOpen: uiState.temporaryConnectionDraft != nil,
            quickConnectResultsVisible: uiState.serverQuickConnectResultsVisible,
            quickConnectFocused: uiState.serverQuickConnectInputFocused,
            toolOverlayOpen: activeTool != nil && activeTool?.tool != .ai
        )
    }

    @discardableResult
    func dismissHighestWorkspaceLayer() -> WorkspacePresentationLayer? {
        guard let layer = workspacePresentationState.highestLayer else { return nil }

        switch layer {
        case .commandPalette:
            closeSpotlight()
        case .temporaryConnection:
            dismissTemporaryConnectionPanel()
        case .quickConnectResults:
            uiState.serverQuickConnectResultsVisible = false
        case .quickConnectFocus:
            uiState.serverQuickConnectInputFocused = false
            restoreActiveTerminalFocus()
        case .toolOverlay:
            closeOverlayTool()
        }
        return layer
    }

    @discardableResult
    func handleEscape() -> Bool {
        dismissHighestWorkspaceLayer() != nil
    }

    func restoreActiveTerminalFocus() {
        guard let activeTabId,
              let tab = tabs.first(where: { $0.id == activeTabId }),
              tab.type == .terminal,
              let sessionId = tab.focusedChannelId ?? tab.sessionId,
              let terminalView = OrbitBridge.shared.terminalView(for: sessionId) as? OrbitTerminalView else {
            return
        }
        terminalView.window?.makeFirstResponder(terminalView)
    }

    private func temporaryConnectionValidationError(_ draft: TemporaryConnectionDraft) -> String? {
        if draft.host.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "请输入主机地址"
        }
        if draft.port == 0 {
            return "端口必须在 1 到 65535 之间"
        }
        if draft.username.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "请输入用户名"
        }
        if draft.credentialGroupId == nil {
            if draft.authType == "password",
               draft.password.isEmpty {
                return "请输入密码"
            }
            if draft.authType == "key" {
                if draft.keySource == "file", draft.keyFilePath.isEmpty {
                    return "请选择私钥文件"
                }
                if draft.keySource != "file", draft.privateKey.isEmpty {
                    return "请输入私钥内容"
                }
            }
        }
        if draft.saveToAssets,
           draft.displayName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return "请输入服务器名称"
        }
        return nil
    }

    func addTab(server: Server, type: TabType) {
        if type == .monitor {
            if let existing = tabs.first(where: { $0.type == type && $0.serverId == server.id }) {
                requestActivateTab(existing.id)
                return
            }
        }
        let id = "\(type.rawValue)-\(server.id)-\(Int(Date().timeIntervalSince1970 * 1000))"
        let titles: [TabType: String] = [
            .terminal: "SSH: \(server.name)",
            .sftp: "SFTP: \(server.name)",
            .monitor: "Monitor: \(server.name)",
            .database: "Database: \(server.name)",
            .plugin: server.name,
        ]
        var tab = TabItem(id: id, type: type, serverId: server.id, serverName: server.name, title: titles[type] ?? "")
        if type == .terminal {
            tab.paneTree = nil
        }
        tabs.append(tab)
        requestActivateTab(id)
    }

    func addTerminalTab(server: Server, title: String? = nil, initialCommand: String? = nil) {
        let id = "terminal-\(server.id)-\(Int(Date().timeIntervalSince1970 * 1000))"
        var tab = TabItem(
            id: id,
            type: .terminal,
            serverId: server.id,
            serverName: server.name,
            title: title ?? "SSH: \(server.name)",
            initialCommand: initialCommand
        )
        tab.paneTree = nil
        tabs.append(tab)
        requestActivateTab(id)
    }

    func consumeInitialCommand(tabId: String) -> String? {
        guard let idx = tabs.firstIndex(where: { $0.id == tabId }) else { return nil }
        let command = tabs[idx].initialCommand
        tabs[idx].initialCommand = nil
        return command
    }

    @discardableResult
    func requestActivateTab(_ tabId: String) -> Bool {
        guard tabId != activeTabId else { return true }
        if let currentTabId = activeTabId,
           activeSftpTransferTabIds.contains(currentTabId) {
            pendingContextSwitchTabId = tabId
            pendingContextSwitchMessage = "当前 SFTP 传输仍在进行。切换会关闭当前会话工具，确认要切换吗？"
            return false
        }
        activateTab(tabId)
        return true
    }

    private func activateTab(_ tabId: String) {
        closeSessionScopedTools()
        activeTabId = tabId
        DispatchQueue.main.async { [weak self] in
            self?.restoreActiveTerminalFocus()
        }
    }

    func confirmPendingContextSwitch() {
        guard let tabId = pendingContextSwitchTabId else { return }
        pendingContextSwitchTabId = nil
        pendingContextSwitchMessage = nil
        activateTab(tabId)
    }

    func cancelPendingContextSwitch() {
        pendingContextSwitchTabId = nil
        pendingContextSwitchMessage = nil
    }

    func requestFocusPane(tabId: String, paneId: String) {
        guard let idx = tabs.firstIndex(where: { $0.id == tabId }) else { return }
        if tabs[idx].focusedChannelId != paneId {
            closeSessionScopedTools()
        }
        tabs[idx].focusedChannelId = paneId
    }

    func closeSessionScopedTools() {
        if let pending = aiPendingConfirmation {
            appendAuditEvent(
                category: .aiAction,
                action: "command_confirmation",
                target: pending.command,
                result: .canceled,
                summary: "会话上下文切换，已取消待确认的 AI 命令"
            )
            aiPendingConfirmation = nil
        }
        if activeTool != nil {
            activeTool = nil
        }
        if aiPanelOpen {
            aiPanelOpen = false
        }
    }

    func setSftpTransferActive(_ active: Bool, for tabId: String) {
        if active {
            activeSftpTransferTabIds.insert(tabId)
        } else {
            activeSftpTransferTabIds.remove(tabId)
        }
    }

    func updateDatabaseAIContext(tabId: String, selectedTable: String?, sqlText: String, resultSummary: String) {
        databaseAIContexts[tabId] = DatabaseAIContext(
            selectedTable: selectedTable,
            sqlText: sqlText,
            resultSummary: resultSummary
        )
    }

    func saveDatabasePanelSnapshot(_ snapshot: DatabasePanelSnapshot, for tabId: String) {
        databasePanelSnapshots[tabId] = snapshot
    }

    func databasePanelSnapshot(for tabId: String) -> DatabasePanelSnapshot? {
        databasePanelSnapshots[tabId]
    }

    func removeDatabasePanelSnapshot(for tabId: String) {
        databasePanelSnapshots.removeValue(forKey: tabId)
    }

    func databasePanelInvalidationToken(for tabId: String) -> Int {
        databasePanelInvalidationTokens[tabId, default: 0]
    }

    private func invalidateDatabasePanels(forConnectionId connectionId: String) {
        let affectedTabIds = tabs
            .filter { $0.type == .database && $0.serverId == connectionId }
            .map(\.id)
        for tabId in affectedTabIds {
            databasePanelSnapshots.removeValue(forKey: tabId)
            databaseAIContexts.removeValue(forKey: tabId)
            var tokens = databasePanelInvalidationTokens
            tokens[tabId, default: 0] += 1
            databasePanelInvalidationTokens = tokens
        }
    }

    func openTool(_ tool: SessionTool, presentation: ToolPresentation? = nil) {
        let context = activeSessionContext
        guard canOpenTool(tool, in: context) == nil else { return }

        if tool == .ai {
            activeTool = BoundToolState(tool: tool, presentation: .pinned, boundContext: context)
            aiPanelOpen = true
            return
        }

        let defaultPresentation: ToolPresentation = (tool == .sftp) ? .pinned : .floating
        let resolvedPresentation = presentation
            ?? (activeTool?.tool != .ai ? activeTool?.presentation : nil)
            ?? defaultPresentation
        activeTool = BoundToolState(tool: tool, presentation: resolvedPresentation, boundContext: context)
    }

    func toggleOverlayToolPin() {
        guard var current = activeTool, current.tool != .ai else { return }
        current.presentation = current.presentation == .pinned ? .floating : .pinned
        activeTool = current
    }

    func closeOverlayTool(onlyFloating: Bool = false) {
        guard let current = activeTool, current.tool != .ai else { return }
        if onlyFloating && current.presentation == .pinned {
            return
        }
        activeTool = nil
    }

    func toggleAIDrawerForCurrentContext() {
        if aiPanelOpen {
            aiPanelOpen = false
            if activeTool?.tool == .ai {
                activeTool = nil
            }
        } else {
            openTool(.ai, presentation: .pinned)
        }
    }

    func canOpenTool(_ tool: SessionTool, in context: ActiveSessionContext? = nil) -> String? {
        let context = context ?? activeSessionContext
        if context.kind == .none {
            return "当前没有活动会话"
        }
        if tool == .sftp || tool == .monitor || tool == .tunnels {
            if context.kind != .terminal || context.sessionId == nil || context.connectionStatus != .connected {
                if tool == .tunnels {
                    return "SSH 连接建立后可用隧道"
                }
                return tool == .sftp ? "SSH 连接建立后可用 SFTP" : "SSH 连接建立后可用监控"
            }
        }
        if tool == .snippets {
            if (context.kind == .terminal || context.kind == .localShell) && context.sessionId == nil {
                return "终端会话建立后可插入片段"
            }
        }
        if tool == .ai {
            if !aiState.aiConfig.enabled {
                return "AI 助手未启用（可在设置中开启）"
            }
            if (context.kind == .terminal || context.kind == .localShell) && context.sessionId == nil {
                return "终端会话建立后可使用 AI"
            }
        }
        if !context.capabilities.contains(capability(for: tool)) {
            return disabledReason(for: tool, context: context)
        }
        return nil
    }

    var canUsePersistedServerTools: Bool {
        guard let activeTab = tabState.activeTab else { return false }
        if case .saved = activeTab.connectionTarget {
            return true
        }
        return false
    }

    private func capability(for tool: SessionTool) -> SessionCapabilities {
        switch tool {
        case .ai: return .ai
        case .sftp: return .sftp
        case .monitor: return .monitor
        case .tunnels: return .sftp
        case .logs: return .logs
        case .snippets: return .snippets
        }
    }

    private func disabledReason(for tool: SessionTool, context: ActiveSessionContext) -> String {
        switch tool {
        case .sftp:
            return context.kind == .localShell ? "本地终端不支持 SFTP" : "当前会话不支持 SFTP"
        case .monitor:
            return context.kind == .localShell ? "本地终端不支持远端监控" : "当前会话不支持监控"
        case .tunnels:
            return context.kind == .localShell ? "本地终端不支持 SSH 隧道" : "当前会话不支持 SSH 隧道"
        default:
            return "当前会话不支持该工具"
        }
    }

    func appendAuditEvent(category: AuditCategory, action: String, target: String? = nil, result: AuditResult, summary: String) {
        let context = activeSessionContext
        let event = AuditEvent(
            id: UUID().uuidString,
            timestamp: Date(),
            contextId: context.identity,
            tabId: context.tabId,
            sessionId: context.sessionId,
            serverId: context.serverId,
            category: category,
            action: action,
            target: target,
            result: result,
            summary: summary
        )
        var events = auditEventsByContext[context.identity, default: []]
        events.append(event)
        if events.count > Self.maxAuditEventsPerContext {
            events.removeFirst(events.count - Self.maxAuditEventsPerContext)
        }
        auditEventsByContext[context.identity] = events
    }

    static let maxAuditEventsPerContext = 200

    func auditEvents(for context: ActiveSessionContext) -> [AuditEvent] {
        auditEventsByContext[context.identity] ?? []
    }

    func splitCurrentPane(direction: SplitDirection) {
        guard let active = activeTabId,
              let tabIdx = tabs.firstIndex(where: { $0.id == active }),
              tabs[tabIdx].type == .terminal else { return }

        let tab = tabs[tabIdx]
        let existingChannelId: String
        if let focused = tab.focusedChannelId {
            existingChannelId = focused
        } else if let sid = tab.sessionId {
            existingChannelId = sid
        } else {
            return
        }

        let sourceTarget = tab.connectionTarget(for: existingChannelId)
        let sourceTitle = tab.displayTitle(for: existingChannelId)
        splitPane(
            tabId: tab.id,
            sourceChannelId: existingChannelId,
            direction: direction,
            withTarget: sourceTarget,
            title: sourceTitle
        )
    }

    func splitCurrentPane(direction: SplitDirection, withServer server: Server) {
        splitPane(
            direction: direction,
            withTarget: .saved(serverId: server.id),
            title: server.name
        )
    }

    func splitCurrentPaneWithLocalShell(direction: SplitDirection) {
        splitPane(
            direction: direction,
            withTarget: .local,
            title: "本地终端"
        )
    }

    func splitPane(
        tabId explicitTabId: String? = nil,
        sourceChannelId explicitSourceChannelId: String? = nil,
        direction: SplitDirection,
        withTarget target: ServerConnectionTarget,
        title: String
    ) {
        guard let targetTabId = explicitTabId ?? activeTabId,
              let tabIdx = tabs.firstIndex(where: { $0.id == targetTabId }),
              tabs[tabIdx].type == .terminal else { return }

        let tab = tabs[tabIdx]
        let existingChannelId: String
        if let explicit = explicitSourceChannelId {
            existingChannelId = explicit
        } else if let focused = tab.focusedChannelId {
            existingChannelId = focused
        } else if let sid = tab.sessionId {
            existingChannelId = sid
        } else {
            return
        }

        let sourceTarget = tab.connectionTarget(for: existingChannelId)
        let sourceTitle = tab.displayTitle(for: existingChannelId)

        if case .local = target {
            attachLocalSplit(
                tabId: tab.id,
                existingChannelId: existingChannelId,
                direction: direction,
                sourceTarget: sourceTarget,
                sourceTitle: sourceTitle,
                newTitle: title
            )
            return
        }

        let canReuseSession = sourceTarget == target
        let tabId = tab.id
        Task {
            let newChannelId: String
            do {
                if canReuseSession {
                    newChannelId = try await workspaceBridge.spawnChannelAsync(
                        existingSessionId: existingChannelId
                    )
                } else {
                    newChannelId = try await connectSSH(for: target)
                }
            } catch {
                await MainActor.run {
                    alertTitle = "分屏失败"
                    alertMessage = "无法创建新通道: \(error.localizedDescription)"
                }
                return
            }

            let attached = await MainActor.run {
                guard let idx = tabs.firstIndex(where: { $0.id == tabId }),
                      tabOwnsChannel(tabs[idx], channelId: existingChannelId) else {
                    return false
                }
                if tabs[idx].paneTargets[existingChannelId] == nil {
                    tabs[idx].paneTargets[existingChannelId] = sourceTarget
                }
                if tabs[idx].paneTitles[existingChannelId] == nil {
                    tabs[idx].paneTitles[existingChannelId] = sourceTitle
                }
                tabs[idx].paneTargets[newChannelId] = target
                tabs[idx].paneTitles[newChannelId] = title

                let newSplitId = UUID().uuidString
                let newLeaf = PaneNode.leaf(channelId: newChannelId)

                if let tree = tabs[idx].paneTree {
                    tabs[idx].paneTree = tree.replacingLeaf(channelId: existingChannelId, with:
                        .split(id: newSplitId, direction: direction, ratio: 0.5,
                               first: .leaf(channelId: existingChannelId), second: newLeaf))
                } else {
                    tabs[idx].paneTree = .split(id: newSplitId, direction: direction, ratio: 0.5,
                                                 first: .leaf(channelId: existingChannelId), second: newLeaf)
                }
                requestFocusPane(tabId: tabId, paneId: newChannelId)
                return true
            }

            guard attached else {
                await discardSSHSession(newChannelId)
                return
            }

            let cid = newChannelId
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
                if let tv = OrbitBridge.shared.terminalView(for: cid) as? OrbitTerminalView {
                    tv.window?.makeFirstResponder(tv)
                }
            }
        }
    }

    private func attachLocalSplit(
        tabId: String,
        existingChannelId: String,
        direction: SplitDirection,
        sourceTarget: ServerConnectionTarget,
        sourceTitle: String,
        newTitle: String
    ) {
        guard let idx = tabs.firstIndex(where: { $0.id == tabId }),
              tabOwnsChannel(tabs[idx], channelId: existingChannelId) else { return }

        let newChannelId = "local-\(UUID().uuidString)"
        if tabs[idx].paneTargets[existingChannelId] == nil {
            tabs[idx].paneTargets[existingChannelId] = sourceTarget
        }
        if tabs[idx].paneTitles[existingChannelId] == nil {
            tabs[idx].paneTitles[existingChannelId] = sourceTitle
        }
        tabs[idx].paneTargets[newChannelId] = .local
        tabs[idx].paneTitles[newChannelId] = newTitle

        let newSplitId = UUID().uuidString
        let newLeaf = PaneNode.leaf(channelId: newChannelId)

        if let tree = tabs[idx].paneTree {
            tabs[idx].paneTree = tree.replacingLeaf(channelId: existingChannelId, with:
                .split(id: newSplitId, direction: direction, ratio: 0.5,
                       first: .leaf(channelId: existingChannelId), second: newLeaf))
        } else {
            tabs[idx].paneTree = .split(id: newSplitId, direction: direction, ratio: 0.5,
                                         first: .leaf(channelId: existingChannelId), second: newLeaf)
        }
        requestFocusPane(tabId: tabId, paneId: newChannelId)

        DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) {
            if let tv = OrbitBridge.shared.terminalView(for: newChannelId) as? OrbitTerminalView {
                tv.window?.makeFirstResponder(tv)
            }
        }
    }

    private func promoteRemainingPaneIfNeeded(tabIdx: Int, remainingChannelId: String) {
        let remainingTarget = tabs[tabIdx].connectionTarget(for: remainingChannelId)
        let remainingTitle = tabs[tabIdx].displayTitle(for: remainingChannelId)
        if remainingTarget != tabs[tabIdx].connectionTarget {
            tabs[tabIdx].connectionTarget = remainingTarget
            switch remainingTarget {
            case .saved(let sid):
                tabs[tabIdx].serverId = sid
                tabs[tabIdx].serverName = remainingTitle
                tabs[tabIdx].title = "SSH: \(remainingTitle)"
            case .local:
                tabs[tabIdx].serverId = nil
                tabs[tabIdx].serverName = remainingTitle
                tabs[tabIdx].title = remainingTitle
            case .temporary:
                tabs[tabIdx].serverId = nil
                tabs[tabIdx].serverName = remainingTitle
            }
        }
        tabs[tabIdx].paneTargets.removeAll()
        tabs[tabIdx].paneTitles.removeAll()
    }

    private func tabOwnsChannel(_ tab: TabItem, channelId: String) -> Bool {
        if let tree = tab.paneTree {
            return tree.contains(channelId)
        }
        return tab.sessionId == channelId
    }

    func closeCurrentPane() {
        guard let active = activeTabId,
              let tab = tabs.first(where: { $0.id == active }) else { return }
        guard let channelId = tab.focusedChannelId ?? tab.sessionId else {
            removeTab(active)
            return
        }
        closePane(tabId: active, channelId: channelId)
    }

    func closePane(tabId: String, channelId: String) {
        guard let tabIdx = tabs.firstIndex(where: { $0.id == tabId }) else { return }
        let tab = tabs[tabIdx]
        guard let tree = tab.paneTree else {
            removeTab(tabId)
            return
        }
        guard tree.contains(channelId) else { return }

        let isLocal = tab.isLocalChannel(channelId)
        if isLocal {
            stopLocalShell(channelId: channelId)
        }
        bridge.removeSSHHandlers(sessionId: channelId)
        bridge.removeTerminalView(sessionId: channelId)
        if !isLocal {
            Task { try? await workspaceBridge.disconnectSSHAsync(sessionId: channelId) }
        }
        tabs[tabIdx].paneTargets.removeValue(forKey: channelId)
        tabs[tabIdx].paneTitles.removeValue(forKey: channelId)

        if let newTree = tree.removing(channelId: channelId) {
            if case .leaf(let remaining) = newTree {
                tabs[tabIdx].paneTree = nil
                if tabId == activeTabId, tabs[tabIdx].focusedChannelId != nil {
                    closeSessionScopedTools()
                }
                tabs[tabIdx].focusedChannelId = nil
                if tabs[tabIdx].sessionId == channelId {
                    tabs[tabIdx].sessionId = remaining
                }
                promoteRemainingPaneIfNeeded(tabIdx: tabIdx, remainingChannelId: remaining)
            } else {
                tabs[tabIdx].paneTree = newTree
                let nextFocused = tab.focusedChannelId == channelId
                    ? newTree.channelIds.first
                    : tab.focusedChannelId
                if tabId == activeTabId, tabs[tabIdx].focusedChannelId != nextFocused {
                    closeSessionScopedTools()
                }
                tabs[tabIdx].focusedChannelId = nextFocused
                if tabs[tabIdx].sessionId == channelId {
                    tabs[tabIdx].sessionId = newTree.channelIds.first
                }
            }
        } else {
            removeTab(tabId)
        }
        reconcileBroadcastState()
    }

    func navigatePane(forward: Bool) {
        guard let active = activeTabId,
              let tabIdx = tabs.firstIndex(where: { $0.id == active }),
              let tree = tabs[tabIdx].paneTree,
              let focused = tabs[tabIdx].focusedChannelId ?? tabs[tabIdx].sessionId,
              let next = tree.findAdjacent(channelId: focused, forward: forward) else { return }
        focusPane(tabId: active, channelId: next)
    }

    func navigatePane(direction: PaneNavigationDirection) {
        guard let active = activeTabId,
              let tabIdx = tabs.firstIndex(where: { $0.id == active }),
              let tree = tabs[tabIdx].paneTree,
              let focused = tabs[tabIdx].focusedChannelId ?? tabs[tabIdx].sessionId,
              let next = tree.neighbor(of: focused, direction: direction) else { return }
        focusPane(tabId: active, channelId: next)
    }

    private func focusPane(tabId: String, channelId: String) {
        requestFocusPane(tabId: tabId, paneId: channelId)
        if let tv = OrbitBridge.shared.terminalView(for: channelId) as? OrbitTerminalView {
            tv.window?.makeFirstResponder(tv)
        }
    }

    func resizePane(grow: Bool) {
        guard let active = activeTabId,
              let tabIdx = tabs.firstIndex(where: { $0.id == active }),
              let tree = tabs[tabIdx].paneTree,
              let focused = tabs[tabIdx].focusedChannelId ?? tabs[tabIdx].sessionId else { return }
        let delta: Double = grow ? 0.05 : -0.05
        tabs[tabIdx].paneTree = tree.adjusting(channelId: focused, delta: delta)
    }

    func updatePaneRatio(tabId: String, splitId: String, newRatio: Double) {
        guard let tabIdx = tabs.firstIndex(where: { $0.id == tabId }),
              let tree = tabs[tabIdx].paneTree else { return }
        tabs[tabIdx].paneTree = tree.updateRatio(splitId: splitId, newRatio: newRatio)
    }

    private func disconnectAllChannels(tab: TabItem) {
        let channelIds: [String]
        if let tree = tab.paneTree {
            channelIds = tree.channelIds
        } else if let sid = tab.sessionId {
            channelIds = [sid]
        } else {
            channelIds = []
        }
        var sshChannelIds: [String] = []
        for channelId in channelIds {
            if tab.isLocalChannel(channelId) {
                stopLocalShell(channelId: channelId)
            } else {
                sshChannelIds.append(channelId)
            }
            bridge.removeSSHHandlers(sessionId: channelId)
            bridge.removeTerminalView(sessionId: channelId)
        }
        guard !sshChannelIds.isEmpty else { return }
        Task.detached {
            for channelId in sshChannelIds {
                try? self.bridge.disconnectSSH(sessionId: channelId)
            }
        }
    }

    private func stopLocalShell(channelId: String) {
        guard let terminalView = bridge.terminalView(for: channelId) as? OrbitTerminalView,
              let shell = terminalView.localShell else { return }
        shell.stop()
        terminalView.localShell = nil
    }

    func removeTab(_ id: String) {
        OrbitBridge.shared.stopTunnelsForSession(id)
        sftpDrawer.clearTerminalDirectory(for: id)
        performRemoveTab(id)
    }

    func closeOtherTabs(keeping tabId: String) {
        let idsToClose = tabs.filter { $0.id != tabId }.map(\.id)
        for id in idsToClose {
            removeTab(id)
        }
        if tabs.contains(where: { $0.id == tabId }) {
            activateTab(tabId)
        }
    }

    func closeTabsToRight(of tabId: String) {
        guard let index = tabs.firstIndex(where: { $0.id == tabId }),
              index + 1 < tabs.count else { return }
        let idsToClose = tabs[(index + 1)...].map(\.id)
        for id in idsToClose {
            removeTab(id)
        }
    }

    var pendingCloseTab: TabItem? {
        guard let pendingCloseTabId else { return nil }
        return tabs.first(where: { $0.id == pendingCloseTabId })
    }

    func requestCloseTab(_ tab: TabItem) {
        if tab.type == .terminal, tab.sessionId != nil {
            pendingCloseTabId = tab.id
        } else {
            performRemoveTab(tab.id)
        }
    }

    func confirmCloseTab() {
        guard let tabId = pendingCloseTabId else { return }
        pendingCloseTabId = nil
        performRemoveTab(tabId)
    }

    func cancelCloseTab() {
        pendingCloseTabId = nil
    }

    func confirmQuit() {
        cancelAutoReconnects()
        if let tabId = pendingQuitTabId {
            performRemoveTab(tabId)
        }
        pendingQuitTabId = nil
        showQuitConfirmation = false
        NSApp.terminate(nil)
    }

    func cancelQuit() {
        pendingQuitTabId = nil
        showQuitConfirmation = false
    }

    private func performRemoveTab(_ id: String) {
        sftpQueues.removeValue(forKey: id)?.cancelAll()
        cancelAutoReconnect(tabId: id)
        let removedIndex = tabs.firstIndex(where: { $0.id == id }) ?? 0
        if let tab = tabs.first(where: { $0.id == id }) {
            disconnectAllChannels(tab: tab)
        }
        databasePanelSnapshots.removeValue(forKey: id)
        clearTemporaryDraft(tabId: id)
        pruneAuditEvents(forTabId: id)
        tabs.removeAll { $0.id == id }
        if activeTabId == id {
            closeSessionScopedTools()
            activeTabId = tabs.isEmpty ? nil : tabs[min(removedIndex, tabs.count - 1)].id
        }
        reconcileBroadcastState()
    }

    private func pruneAuditEvents(forTabId tabId: String) {
        for key in Array(auditEventsByContext.keys) {
            guard let events = auditEventsByContext[key],
                  events.contains(where: { $0.tabId == tabId }) else { continue }
            let remaining = events.filter { $0.tabId != tabId }
            if remaining.isEmpty {
                auditEventsByContext.removeValue(forKey: key)
            } else {
                auditEventsByContext[key] = remaining
            }
        }
    }

    func updateTabSessionId(_ tabId: String, sessionId: String) {
        if let idx = tabs.firstIndex(where: { $0.id == tabId }) {
            tabs[idx].sessionId = sessionId
            if tabs[idx].focusedChannelId == nil {
                if tabs[idx].id == activeTabId {
                    closeSessionScopedTools()
                }
                tabs[idx].focusedChannelId = sessionId
            }
        }
    }

    @MainActor
    @discardableResult
    func installSSHSession(
        tabId: String,
        expectedTarget: ServerConnectionTarget,
        sessionId: String,
        dataHandler: @escaping (Data) -> Void,
        closedHandler: @escaping () -> Void
    ) async -> Bool {
        guard let tab = tabState.tab(id: tabId),
              tab.type == .terminal,
              tab.connectionTarget == expectedTarget,
              tab.sessionId == nil else {
            await discardSSHSession(sessionId)
            return false
        }
        updateTabSessionId(tabId, sessionId: sessionId)
        bridge.setSSHHandlers(
            sessionId: sessionId,
            dataHandler: dataHandler,
            closedHandler: closedHandler
        )
        let installed = tabState.tab(id: tabId)?.connectionTarget == expectedTarget
            && tabState.tab(id: tabId)?.sessionId == sessionId
        if !installed {
            await discardSSHSession(sessionId)
        }
        return installed
    }

    @MainActor
    private func discardSSHSession(_ sessionId: String) async {
        bridge.removeSSHHandlers(sessionId: sessionId)
        bridge.removeTerminalView(sessionId: sessionId)
        try? await workspaceBridge.disconnectSSHAsync(sessionId: sessionId)
    }

    func connectSSH(for connectionTarget: ServerConnectionTarget) async throws -> String {
        switch connectionTarget {
        case .saved(let serverId):
            return try await workspaceBridge.connectSSHAsync(serverId: serverId)
        case .temporary(let tabId):
            guard let draft = temporaryDraft(for: tabId) else {
                throw WorkspaceError.missingTemporaryDraft
            }
            return try await workspaceBridge.connectTemporarySSHAsync(input: draft.connectionInput)
        case .local:
            throw WorkspaceError.localConnectionHandledSeparately
        }
    }

    /// Connects a saved server to an existing tab.
    /// - Returns: `true` when the session was installed on the expected tab.
    @discardableResult
    func connectSSH(
        tabId: String,
        serverId: String,
        suppressFailureAlert: Bool = false
    ) async -> Bool {
        do {
            let sessionId = try await workspaceBridge.connectSSHAsync(serverId: serverId)
            let expectedTarget = ServerConnectionTarget.saved(serverId: serverId)
            let installed = await MainActor.run {
                guard let tab = tabState.tab(id: tabId),
                      tab.type == .terminal,
                      tab.connectionTarget == expectedTarget,
                      tab.sessionId == nil else { return false }
                updateTabSessionId(tabId, sessionId: sessionId)
                return true
            }
            if !installed {
                await discardSSHSession(sessionId)
            }
            return installed
        } catch {
            if !suppressFailureAlert {
                await MainActor.run {
                    alertTitle = "连接失败"
                    alertMessage = "\(error.localizedDescription)"
                }
            }
            return false
        }
    }

    /// Connects a temporary draft to an existing tab.
    /// - Returns: `true` when the session was installed on the expected tab.
    @discardableResult
    func connectTemporarySSH(
        tabId: String,
        suppressFailureAlert: Bool = false
    ) async -> Bool {
        guard let draft = temporaryDraft(for: tabId) else { return false }
        let expectedTarget = ServerConnectionTarget.temporary(tabId: tabId)
        do {
            let sessionId = try await workspaceBridge.connectTemporarySSHAsync(
                input: draft.connectionInput
            )
            let installed = await MainActor.run {
                guard let tab = tabState.tab(id: tabId),
                      tab.type == .terminal,
                      tab.connectionTarget == expectedTarget,
                      tab.sessionId == nil else { return false }
                updateTabSessionId(tabId, sessionId: sessionId)
                return true
            }
            if !installed {
                await discardSSHSession(sessionId)
            }
            return installed
        } catch {
            if !suppressFailureAlert {
                await MainActor.run {
                    alertTitle = "连接失败"
                    alertMessage = error.localizedDescription
                }
            }
            return false
        }
    }

    private func clearTemporaryDraft(tabId: String) {
        tabState.temporaryTabTokens.removeValue(forKey: tabId)
        tabState.temporaryPromotionFailures.removeValue(forKey: tabId)
        guard var draft = tabState.temporaryDrafts[tabId] else { return }
        draft.clearSecrets()
        tabState.temporaryDrafts[tabId] = draft
        tabState.temporaryDrafts.removeValue(forKey: tabId)
    }

    func openDialog(server: Server? = nil, defaults: ServerInput? = nil) {
        editingServer = server
        dialogDefaults = defaults
        dialogOpen = true
    }

    func closeDialog() {
        dialogOpen = false
        editingServer = nil
        dialogDefaults = nil
    }

    func openCgDialog(_ cg: CredentialGroup? = nil) {
        editingCg = cg
        cgDialogOpen = true
    }

    func closeCgDialog() {
        cgDialogOpen = false
        editingCg = nil
    }

    func handleChannelClosed(channelId: String) {
        guard let tabIdx = tabs.firstIndex(where: { tab in
            if let tree = tab.paneTree {
                return tree.contains(channelId)
            }
            return tab.sessionId == channelId
        }) else { return }

        let tab = tabs[tabIdx]

        // Clean up handlers and disconnect the dead channel
        bridge.removeSSHHandlers(sessionId: channelId)
        bridge.removeTerminalView(sessionId: channelId)
        Task { try? await bridge.disconnectSSHAsync(sessionId: channelId) }

        if let tree = tab.paneTree {
            tabs[tabIdx].paneTargets.removeValue(forKey: channelId)
            tabs[tabIdx].paneTitles.removeValue(forKey: channelId)
            if let newTree = tree.removing(channelId: channelId) {
                if case .leaf(let remaining) = newTree {
                    tabs[tabIdx].paneTree = nil
                    if tab.id == activeTabId, tabs[tabIdx].focusedChannelId != nil {
                        closeSessionScopedTools()
                    }
                    tabs[tabIdx].focusedChannelId = nil
                    if tabs[tabIdx].sessionId == channelId {
                        tabs[tabIdx].sessionId = remaining
                    }
                    promoteRemainingPaneIfNeeded(tabIdx: tabIdx, remainingChannelId: remaining)
                } else {
                    tabs[tabIdx].paneTree = newTree
                    let nextFocusedChannelId = tab.focusedChannelId == channelId
                        ? newTree.channelIds.first
                        : tab.focusedChannelId
                    if tab.id == activeTabId, tabs[tabIdx].focusedChannelId != nextFocusedChannelId {
                        closeSessionScopedTools()
                    }
                    tabs[tabIdx].focusedChannelId = nextFocusedChannelId
                    if tabs[tabIdx].sessionId == channelId {
                        tabs[tabIdx].sessionId = newTree.channelIds.first
                    }
                }
            } else {
                removeTab(tab.id)
            }
        } else {
            // Single pane: keep the tab so the user keeps their scrollback,
            // then reconnect automatically when that preference is enabled.
            tabs[tabIdx].sessionId = nil
            tabs[tabIdx].focusedChannelId = nil
            tabs[tabIdx].paneTree = nil
            tabs[tabIdx].sessionGeneration &+= 1
            if tab.id == activeTabId {
                closeSessionScopedTools()
            }
            if shouldAutoReconnect(tab) {
                scheduleAutoReconnect(tabId: tab.id)
            }
        }
        reconcileBroadcastState()
    }

    // MARK: - Auto reconnect

    var isAutoReconnectEnabled: Bool {
        UserDefaults.standard.object(forKey: "sshReconnectEnabled") as? Bool ?? true
    }

    var autoReconnectInterval: TimeInterval {
        let stored = UserDefaults.standard.object(forKey: "sshReconnectInterval") as? Double ?? 3
        return max(1, min(30, stored))
    }

    private func shouldAutoReconnect(_ tab: TabItem) -> Bool {
        guard isAutoReconnectEnabled, pendingQuitTabId == nil else { return false }
        switch tab.connectionTarget {
        case .saved, .temporary:
            return true
        case .local:
            return false
        }
    }

    private func scheduleAutoReconnect(tabId: String) {
        guard autoReconnectTasks[tabId] == nil else { return }
        guard let tab = tabs.first(where: { $0.id == tabId }), shouldAutoReconnect(tab) else {
            return
        }
        let interval = autoReconnectInterval
        autoReconnectTasks[tabId] = Task { [weak self] in
            try? await Task.sleep(nanoseconds: UInt64(interval * 1_000_000_000))
            guard !Task.isCancelled, let self else { return }
            await MainActor.run {
                self.autoReconnectTasks.removeValue(forKey: tabId)
                guard let tab = self.tabs.first(where: { $0.id == tabId }),
                      self.shouldAutoReconnect(tab) else { return }
                self.reconnectTab(tabId, isAutoReconnect: true)
            }
        }
    }

    func cancelAutoReconnect(tabId: String) {
        autoReconnectTasks.removeValue(forKey: tabId)?.cancel()
    }

    func cancelAutoReconnects() {
        autoReconnectTasks.values.forEach { $0.cancel() }
        autoReconnectTasks.removeAll()
    }

    func openSpotlight() {
        openWorkspaceEntry(.commandPalette)
    }

    func closeSpotlight() {
        spotlightOpen = false
        spotlightQuery = ""
    }

    func toggleSftpDrawer(for tabId: String) {
        if requestActivateTab(tabId) {
            openTool(.sftp)
        }
    }

    func setTheme(_ newTheme: AppTheme) {
        theme = newTheme
        UserDefaults.standard.set(newTheme.rawValue, forKey: "theme")
    }

    func reconnectTab(_ tabId: String, isAutoReconnect: Bool = false) {
        guard let tabIdx = tabs.firstIndex(where: { $0.id == tabId }) else { return }
        let tab = tabs[tabIdx]
        guard tab.type == .terminal else { return }
        if !isAutoReconnect {
            cancelAutoReconnect(tabId: tabId)
        }

        var sessionIds = Set<String>()
        if let oldSid = tab.sessionId { sessionIds.insert(oldSid) }
        if let focused = tab.focusedChannelId { sessionIds.insert(focused) }
        if let paneTree = tab.paneTree { sessionIds.formUnion(paneTree.channelIds) }

        for sessionId in sessionIds {
            bridge.removeSSHHandlers(sessionId: sessionId)
            bridge.removeTerminalView(sessionId: sessionId)
        }
        if tabId == activeTabId, tabs[tabIdx].focusedChannelId != nil {
            closeSessionScopedTools()
        }
        tabs[tabIdx].sessionId = nil
        tabs[tabIdx].focusedChannelId = nil
        tabs[tabIdx].paneTree = nil
        tabs[tabIdx].sessionGeneration &+= 1

        var isLocal = false
        if case .local = tab.connectionTarget { isLocal = true }
        if !isLocal, !sessionIds.isEmpty {
            Task {
                for sessionId in sessionIds {
                    try? await workspaceBridge.disconnectSSHAsync(sessionId: sessionId)
                }
            }
        }

        let target = tab.connectionTarget
        Task { @MainActor [weak self] in
            guard let self else { return }
            let connected: Bool
            switch target {
            case .saved(let serverId):
                connected = await self.connectSSH(
                    tabId: tabId,
                    serverId: serverId,
                    suppressFailureAlert: isAutoReconnect
                )
            case .temporary:
                connected = await self.connectTemporarySSH(
                    tabId: tabId,
                    suppressFailureAlert: isAutoReconnect
                )
            case .local:
                connected = false
            }
            if isAutoReconnect {
                if connected {
                    self.cancelAutoReconnect(tabId: tabId)
                } else {
                    self.scheduleAutoReconnect(tabId: tabId)
                }
            }
        }
    }

    // MARK: - Command Snippets

    func loadSnippets() {
        guard let data = UserDefaults.standard.data(forKey: "commandSnippets") else { return }
        do {
            snippets = try Self.decoder.decode([CommandSnippet].self, from: data)
        } catch {
            print("[Orbit] Failed to load snippets: \(error)")
        }
    }

    func saveSnippets() {
        do {
            let data = try Self.encoder.encode(snippets)
            UserDefaults.standard.set(data, forKey: "commandSnippets")
        } catch {
            print("[Orbit] Failed to save snippets: \(error)")
        }
    }

    func addSnippet(_ input: CommandSnippetInput) {
        let id = "snip-\(Int(Date().timeIntervalSince1970 * 1000))"
        let now = Date()
        let snippet = CommandSnippet(
            id: id, name: input.name, command: input.command,
            description: input.description, tags: input.tags,
            serverId: input.serverId, createdAt: now, updatedAt: now
        )
        snippets.append(snippet)
        saveSnippets()
    }

    func updateSnippet(id: String, input: CommandSnippetInput) {
        if let idx = snippets.firstIndex(where: { $0.id == id }) {
            let now = Date()
            let updated = CommandSnippet(
                id: id, name: input.name, command: input.command,
                description: input.description, tags: input.tags,
                serverId: input.serverId, createdAt: snippets[idx].createdAt, updatedAt: now
            )
            snippets[idx] = updated
            saveSnippets()
        }
    }

    func deleteSnippet(_ id: String) {
        snippets.removeAll { $0.id == id }
        saveSnippets()
    }

    func openSnippetEditor(snippet: CommandSnippet? = nil) {
        editingSnippet = snippet
        snippetEditorOpen = true
    }

    func closeSnippetEditor() {
        snippetEditorOpen = false
        editingSnippet = nil
    }

    func insertSnippetCommand(_ template: String, into terminalView: OrbitTerminalView?) {
        guard let tv = terminalView else { return }
        let resolved = resolveTemplate(template)
        tv.insertInputText(resolved)
    }

    func resolveTemplate(_ template: String) -> String {
        var result = template
        var server: Server?
        if let active = activeTabId, let tab = tabs.first(where: { $0.id == active }) {
            server = servers.first(where: { $0.id == tab.serverId })
        }
        let replacements: [(String, String)] = [
            ("{{host}}", server?.host ?? ""),
            ("{{user}}", server?.username ?? ""),
            ("{{port}}", server.map { String($0.port) } ?? ""),
            ("{{server_name}}", server?.name ?? ""),
            ("{{group}}", server?.group_name ?? ""),
        ]
        for (placeholder, value) in replacements {
            result = result.replacingOccurrences(of: placeholder, with: value)
        }
        return result
    }

    func sendTerminalInput(_ input: String, sessionId: String) throws {
        if let terminalView = bridge.terminalView(for: sessionId) as? OrbitTerminalView {
            terminalView.insertInputText(input)
            return
        }
        try workspaceBridge.writeSSH(sessionId: sessionId, data: Data(input.utf8))
    }

    var allBroadcastTargets: [BroadcastTarget] {
        var result: [BroadcastTarget] = []
        for tab in tabs where tab.type == .terminal {
            let isLocal: Bool
            if case .local = tab.connectionTarget {
                isLocal = true
            } else {
                isLocal = false
            }
            let isActive = tab.id == activeTabId
            let focusedId = tab.focusedChannelId ?? tab.sessionId
            if let tree = tab.paneTree {
                let ids = tree.channelIds
                for (index, channelId) in ids.enumerated() {
                    let paneIsLocal = tab.isLocalChannel(channelId)
                    let paneTitle = tab.displayTitle(for: channelId)
                    result.append(
                        BroadcastTarget(
                            channelId: channelId,
                            tabId: tab.id,
                            serverName: paneTitle,
                            tabTitle: tab.title,
                            paneIndex: index + 1,
                            paneCount: ids.count,
                            isLocal: paneIsLocal,
                            isActiveTab: isActive,
                            isFocusedPane: isActive && focusedId == channelId
                        )
                    )
                }
            } else if let sid = tab.sessionId {
                result.append(
                    BroadcastTarget(
                        channelId: sid,
                        tabId: tab.id,
                        serverName: tab.serverName,
                        tabTitle: tab.title,
                        paneIndex: nil,
                        paneCount: 1,
                        isLocal: isLocal,
                        isActiveTab: isActive,
                        isFocusedPane: isActive && focusedId == sid
                    )
                )
            }
        }
        return result
    }

    var currentTabBroadcastTargets: [BroadcastTarget] {
        allBroadcastTargets.filter(\.isActiveTab)
    }

    var resolvedBroadcastTargets: [BroadcastTarget] {
        switch broadcastState.scope {
        case .currentTab:
            return currentTabBroadcastTargets
        case .allSessions:
            return allBroadcastTargets
        case .custom:
            let selected = broadcastState.customSelectedChannelIds
            return allBroadcastTargets.filter { selected.contains($0.channelId) }
        }
    }

    var resolvedBroadcastChannelIds: Set<String> {
        Set(resolvedBroadcastTargets.map(\.channelId))
    }

    func isChannelBroadcastTargeted(_ channelId: String?) -> Bool {
        guard broadcastState.syncInputEnabled, let channelId else { return false }
        return resolvedBroadcastChannelIds.contains(channelId)
    }

    func isTabBroadcastTargeted(_ tabId: String) -> Bool {
        guard broadcastState.syncInputEnabled else { return false }
        return resolvedBroadcastTargets.contains { $0.tabId == tabId }
    }

    func toggleBroadcastSyncInput() {
        setBroadcastSyncInput(!broadcastState.syncInputEnabled)
    }

    func setBroadcastSyncInput(_ enabled: Bool) {
        if !enabled {
            broadcastState.syncInputEnabled = false
            return
        }
        guard !allBroadcastTargets.isEmpty else { return }
        applyRecommendedBroadcastScopeIfNeeded()
        broadcastState.syncInputEnabled = true
    }

    func toggleBroadcastCommandBar() {
        if broadcastState.commandBarVisible {
            closeBroadcastCommandBar()
            return
        }
        guard !allBroadcastTargets.isEmpty else { return }
        applyRecommendedBroadcastScopeIfNeeded()
        broadcastState.commandBarVisible = true
    }

    func closeBroadcastCommandBar() {
        broadcastState.commandBarVisible = false
        restoreActiveTerminalFocus()
    }

    func setBroadcastScope(_ scope: BroadcastScope) {
        if scope == .custom, broadcastState.customSelectedChannelIds.isEmpty {
            let seed = resolvedBroadcastTargets
            let ids = seed.isEmpty ? allBroadcastTargets.map(\.channelId) : seed.map(\.channelId)
            broadcastState.customSelectedChannelIds = Set(ids)
        }
        broadcastState.hasUserChosenScope = true
        broadcastState.scope = scope
    }

    func toggleCustomBroadcastTarget(_ channelId: String) {
        if broadcastState.scope != .custom {
            broadcastState.customSelectedChannelIds = Set(resolvedBroadcastTargets.map(\.channelId))
            broadcastState.scope = .custom
            broadcastState.hasUserChosenScope = true
        }
        if broadcastState.customSelectedChannelIds.contains(channelId) {
            broadcastState.customSelectedChannelIds.remove(channelId)
        } else {
            broadcastState.customSelectedChannelIds.insert(channelId)
        }
    }

    func selectAllCustomBroadcastTargets(sshOnly: Bool = false) {
        let targets = sshOnly ? allBroadcastTargets.filter { !$0.isLocal } : allBroadcastTargets
        broadcastState.scope = .custom
        broadcastState.hasUserChosenScope = true
        broadcastState.customSelectedChannelIds = Set(targets.map(\.channelId))
    }

    func clearCustomBroadcastTargets() {
        broadcastState.scope = .custom
        broadcastState.hasUserChosenScope = true
        broadcastState.customSelectedChannelIds.removeAll()
    }

    func reconcileBroadcastState() {
        let validIds = Set(allBroadcastTargets.map(\.channelId))
        broadcastState.customSelectedChannelIds.formIntersection(validIds)
        if validIds.isEmpty {
            broadcastState.syncInputEnabled = false
            broadcastState.commandBarVisible = false
            broadcastState.lastDispatchStatus = nil
            broadcastState.lastDispatchHasError = false
        }
    }

    @discardableResult
    func dispatchTerminalInput(
        fromChannelId: String?,
        isLocal: Bool,
        localShell: LocalShell?,
        data: Data
    ) -> [String] {
        guard !data.isEmpty else { return [] }
        if broadcastState.syncInputEnabled, let sourceId = fromChannelId {
            let targets = resolvedBroadcastTargets
            if targets.contains(where: { $0.channelId == sourceId }) {
                var writtenIds: [String] = []
                for target in targets {
                    do {
                        try writeBroadcastBytes(
                            data,
                            to: target,
                            fallbackLocalShell: target.channelId == sourceId ? localShell : nil
                        )
                        writtenIds.append(target.channelId)
                    } catch {
                        print("[Orbit] broadcast write failed for session \(target.channelId): \(error)")
                    }
                }
                return writtenIds
            }
        }

        if isLocal {
            localShell?.write(data)
            return fromChannelId.map { [$0] } ?? []
        } else if let sid = fromChannelId {
            do {
                try workspaceBridge.writeSSH(sessionId: sid, data: data)
                return [sid]
            } catch {
                print("[Orbit] writeSSH failed for session \(sid): \(error)")
                return []
            }
        }
        return []
    }

    @discardableResult
    func sendBroadcastCommand(
        _ rawCommand: String? = nil,
        appendNewline: Bool? = nil
    ) -> BroadcastDispatchResult {
        let command = rawCommand ?? broadcastState.commandText
        guard !command.isEmpty else {
            return BroadcastDispatchResult(succeededChannelIds: [], failedTargets: [])
        }
        let targets = resolvedBroadcastTargets
        guard !targets.isEmpty else {
            broadcastState.lastDispatchStatus = "未选择任何目标会话"
            broadcastState.lastDispatchHasError = true
            return BroadcastDispatchResult(succeededChannelIds: [], failedTargets: [])
        }
        let shouldAppendNewline = appendNewline ?? broadcastState.appendNewline
        let normalized = command
            .replacingOccurrences(of: "\r\n", with: "\r")
            .replacingOccurrences(of: "\n", with: "\r")
        let payloadString = shouldAppendNewline ? normalized + "\r" : normalized
        let payload = Data(payloadString.utf8)

        let result = dispatchBroadcastPayload(payload, to: targets)
        broadcastState.recordCommandHistory(command)
        if rawCommand == nil {
            broadcastState.commandText = ""
        }
        updateBroadcastStatus(result: result, actionPrefix: "已发送")
        return result
    }

    @discardableResult
    func sendBroadcastControlSignal(_ bytes: Data, label: String) -> BroadcastDispatchResult {
        let targets = resolvedBroadcastTargets
        guard !targets.isEmpty else {
            broadcastState.lastDispatchStatus = "未选择任何目标会话"
            broadcastState.lastDispatchHasError = true
            return BroadcastDispatchResult(succeededChannelIds: [], failedTargets: [])
        }
        let result = dispatchBroadcastPayload(bytes, to: targets)
        updateBroadcastStatus(result: result, actionPrefix: "已发送 \(label)")
        return result
    }

    private func applyRecommendedBroadcastScopeIfNeeded() {
        let allTargets = allBroadcastTargets
        let activeCount = allTargets.filter(\.isActiveTab).count
        let validCustomCount = allTargets.filter {
            broadcastState.customSelectedChannelIds.contains($0.channelId)
        }.count
        let recommended = BroadcastState.recommendedScope(
            activeTabPaneCount: activeCount,
            totalSessionCount: allTargets.count,
            currentScope: broadcastState.scope,
            hasUserChosenScope: broadcastState.hasUserChosenScope,
            validCustomSelectionCount: validCustomCount
        )
        broadcastState.scope = recommended
        if recommended == .custom, validCustomCount == 0 {
            broadcastState.customSelectedChannelIds = Set(allTargets.map(\.channelId))
        }
    }

    private func dispatchBroadcastPayload(
        _ payload: Data,
        to targets: [BroadcastTarget]
    ) -> BroadcastDispatchResult {
        var succeeded: [String] = []
        var failed: [BroadcastTargetFailure] = []
        for target in targets {
            do {
                try writeBroadcastBytes(payload, to: target)
                succeeded.append(target.channelId)
            } catch {
                failed.append(
                    BroadcastTargetFailure(
                        channelId: target.channelId,
                        label: target.displayLabel,
                        reason: error.localizedDescription
                    )
                )
            }
        }
        return BroadcastDispatchResult(succeededChannelIds: succeeded, failedTargets: failed)
    }

    private func writeBroadcastBytes(
        _ bytes: Data,
        to target: BroadcastTarget,
        fallbackLocalShell: LocalShell? = nil
    ) throws {
        if target.isLocal {
            if let tv = bridge.terminalView(for: target.channelId) as? OrbitTerminalView,
               let shell = tv.localShell,
               shell.isRunning {
                shell.write(bytes)
                return
            }
            if let fallbackLocalShell, fallbackLocalShell.isRunning {
                fallbackLocalShell.write(bytes)
                return
            }
            throw NSError(
                domain: "OrbitBroadcast",
                code: 1,
                userInfo: [NSLocalizedDescriptionKey: "本地终端未运行"]
            )
        }
        try workspaceBridge.writeSSH(sessionId: target.channelId, data: bytes)
    }

    private func updateBroadcastStatus(result: BroadcastDispatchResult, actionPrefix: String) {
        if result.failedTargets.isEmpty {
            broadcastState.lastDispatchStatus = "\(actionPrefix)到 \(result.succeededChannelIds.count) 个会话"
            broadcastState.lastDispatchHasError = false
        } else if result.succeededChannelIds.isEmpty {
            broadcastState.lastDispatchStatus = "发送失败（\(result.failedTargets.count) 个会话）"
            broadcastState.lastDispatchHasError = true
        } else {
            broadcastState.lastDispatchStatus = "\(actionPrefix) \(result.succeededChannelIds.count)/\(result.totalCount) 个会话"
            broadcastState.lastDispatchHasError = true
        }
    }

    // MARK: - Keyword Highlighting

    static let keywordHighlightsDefaultsKey = "keywordHighlights"
    static let seededKeywordHighlightsDefaultsKey = "seededKeywordHighlightIds"

    func loadKeywords(from defaults: UserDefaults = .standard) {
        guard let data = defaults.data(forKey: Self.keywordHighlightsDefaultsKey) else {
            keywordHighlights = KeywordHighlight.defaults
            defaults.set(KeywordHighlight.defaults.map(\.id), forKey: Self.seededKeywordHighlightsDefaultsKey)
            return
        }
        do {
            let decoded = try Self.decoder.decode([KeywordHighlight].self, from: data)
            let storedSeeded = defaults.stringArray(forKey: Self.seededKeywordHighlightsDefaultsKey).map(Set.init)
            let merged = KeywordHighlight.mergeNewDefaults(into: decoded, seededIDs: storedSeeded)
            keywordHighlights = merged.highlights
            if storedSeeded == nil || merged.didChangeHighlights {
                defaults.set(Array(merged.seededIDs).sorted(), forKey: Self.seededKeywordHighlightsDefaultsKey)
                if merged.didChangeHighlights {
                    saveKeywords(to: defaults)
                }
            }
        } catch {
            print("[Orbit] Failed to load keywords: \(error)")
        }
    }

    func saveKeywords(to defaults: UserDefaults = .standard) {
        do {
            let data = try Self.encoder.encode(keywordHighlights)
            defaults.set(data, forKey: Self.keywordHighlightsDefaultsKey)
            if defaults.object(forKey: Self.seededKeywordHighlightsDefaultsKey) == nil {
                defaults.set(KeywordHighlight.defaults.map(\.id), forKey: Self.seededKeywordHighlightsDefaultsKey)
            }
        } catch {
            print("[Orbit] Failed to save keywords: \(error)")
        }
    }

    @discardableResult
    func addKeyword(pattern: String, colorHex: String, defaults: UserDefaults = .standard) -> KeywordHighlight? {
        let trimmed = pattern.trimmingCharacters(in: .whitespacesAndNewlines)
        guard KeywordHighlight.validatePattern(trimmed) == nil else { return nil }
        let rule = KeywordHighlight(
            id: "kw-\(UUID().uuidString.lowercased())",
            pattern: trimmed,
            colorHex: KeywordHighlight.normalizedHex(colorHex),
            enabled: true
        )
        let insertIndex = keywordHighlights.firstIndex(where: { !$0.isCustomRule }) ?? keywordHighlights.count
        keywordHighlights.insert(rule, at: insertIndex)
        KeywordInjector.clearRegexCache()
        saveKeywords(to: defaults)
        return rule
    }

    func updateKeyword(
        id: String,
        pattern: String,
        colorHex: String,
        enabled: Bool,
        defaults: UserDefaults = .standard
    ) {
        guard let idx = keywordHighlights.firstIndex(where: { $0.id == id }) else { return }
        if keywordHighlights[idx].isPluginRule {
            keywordHighlights[idx].enabled = enabled
            saveKeywords(to: defaults)
            return
        }
        let trimmed = pattern.trimmingCharacters(in: .whitespacesAndNewlines)
        guard KeywordHighlight.validatePattern(trimmed) == nil else { return }
        let patternChanged = keywordHighlights[idx].pattern != trimmed
        keywordHighlights[idx] = KeywordHighlight(
            id: id,
            pattern: trimmed,
            colorHex: KeywordHighlight.normalizedHex(colorHex),
            enabled: enabled
        )
        if patternChanged {
            KeywordInjector.clearRegexCache()
        }
        saveKeywords(to: defaults)
    }

    func deleteKeyword(_ id: String, defaults: UserDefaults = .standard) {
        guard let existing = keywordHighlights.first(where: { $0.id == id }), !existing.isPluginRule else { return }
        keywordHighlights.removeAll { $0.id == id }
        KeywordInjector.clearRegexCache()
        saveKeywords(to: defaults)
    }

    func resetKeywordsToDefaults(defaults: UserDefaults = .standard) {
        let customRules = keywordHighlights.filter(\.isCustomRule)
        let existingPluginRules = keywordHighlights.filter(\.isPluginRule)
        keywordHighlights = customRules + KeywordHighlight.defaults + existingPluginRules
        if let catalog = toolState.pluginCatalog {
            applyDeclarativePluginContributions(from: catalog)
        }
        defaults.set(KeywordHighlight.defaults.map(\.id), forKey: Self.seededKeywordHighlightsDefaultsKey)
        KeywordInjector.clearRegexCache()
        saveKeywords(to: defaults)
    }

    // MARK: - AI Configuration

    func loadAIConfig() {
        guard let data = UserDefaults.standard.data(forKey: "aiConfig") else { return }
        do {
            var config = try Self.decoder.decode(AIConfig.self, from: data)
            if !config.apiKey.isEmpty {
                let encrypted = try bridge.transformCredential(config.apiKey, encrypt: true)
                config.apiKey = try bridge.transformCredential(encrypted, encrypt: false)
                var persisted = config
                persisted.apiKey = encrypted
                UserDefaults.standard.set(try Self.encoder.encode(persisted), forKey: "aiConfig")
            }
            aiConfig = config
        } catch {
            aiConfig = .defaults
            alertTitle = "AI 凭据加载失败"
            alertMessage = error.localizedDescription
        }
    }

    func saveAIConfig() {
        do {
            var persisted = aiConfig
            if !persisted.apiKey.isEmpty {
                persisted.apiKey = try bridge.transformCredential(persisted.apiKey, encrypt: true)
            }
            UserDefaults.standard.set(try Self.encoder.encode(persisted), forKey: "aiConfig")
        } catch {
            alertTitle = "AI 凭据保存失败"
            alertMessage = error.localizedDescription
        }
    }

    func addMessageToCurrentSession(_ message: AIChatMessage, shouldSave: Bool = true) {
        let serverId = currentServerId
        let tabId = currentActiveTabId

        var session = ensureSession(tabId: tabId, serverId: serverId)

        if session.title.isEmpty && message.role == "user" {
            let t = message.content.trimmingCharacters(in: .whitespaces)
            session.title = String(t.prefix(30))
        }

        session.messages.append(message)
        session.updatedAt = Date()

        if let idx = aiSessions[serverId]?.firstIndex(where: { $0.id == session.id }) {
            aiSessions[serverId]?[idx] = session
        }
        if shouldSave {
            saveAISessions(serverId: serverId)
        }
    }

    func updateMessageInCurrentSession(_ message: AIChatMessage, shouldSave: Bool = false) {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        guard let sessionId = activeAISessionId[tabId],
              var sessions = aiSessions[serverId],
              let sIdx = sessions.firstIndex(where: { $0.id == sessionId }),
              let mIdx = sessions[sIdx].messages.firstIndex(where: { $0.id == message.id }) else { return }
        sessions[sIdx].messages[mIdx] = message
        sessions[sIdx].updatedAt = Date()
        aiSessions[serverId] = sessions
        if shouldSave {
            saveAISessions(serverId: serverId)
        }
    }

    func createNewAISessionForCurrentTab() {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        let session = AISession.create(serverId: serverId)
        if aiSessions[serverId] == nil {
            aiSessions[serverId] = []
        }
        aiSessions[serverId]?.insert(session, at: 0)
        activeAISessionId[tabId] = session.id
        saveAISessions(serverId: serverId)
    }

    func clearCurrentSessionMessages() {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        guard let sessionId = activeAISessionId[tabId],
              var sessions = aiSessions[serverId],
              let idx = sessions.firstIndex(where: { $0.id == sessionId }) else { return }
        sessions[idx].messages.removeAll()
        sessions[idx].updatedAt = Date()
        aiSessions[serverId] = sessions
        saveAISessions(serverId: serverId)
    }

    func toggleAIPanel() {
        if aiPanelOpen {
            toggleAIDrawerForCurrentContext()
            return
        }
        guard aiState.aiConfig.enabled else {
            alertTitle = "AI 助手未启用"
            alertMessage = "请先在 设置 > AI 助手 中启用 AI 面板。"
            return
        }
        toggleAIDrawerForCurrentContext()
    }

    /// Closes the AI drawer when the setting is turned off.
    func applyAIEnabledSetting() {
        guard !aiState.aiConfig.enabled else { return }
        aiPanelOpen = false
        if activeTool?.tool == .ai {
            activeTool = nil
        }
    }

    func submitAIQuestion(_ question: String) {
        guard aiState.aiConfig.enabled else { return }
        let serverId = currentServerId
        let tabId = currentActiveTabId

        let userMsg = AIChatMessage(
            id: UUID().uuidString,
            role: "user",
            content: question,
            timestamp: Date()
        )
        let _ = ensureSession(tabId: tabId, serverId: serverId)
        addMessageToCurrentSession(userMsg)

        if !aiPanelOpen {
            aiPanelOpen = true
        }
    }

    // MARK: - Batch Execution

    func sendToMultipleServers(command: String, serverIds: [String]) {
        for serverId in serverIds {
            Task {
                do {
                    let sessionId = try await bridge.connectSSHAsync(serverId: serverId)
                    try bridge.writeSSH(sessionId: sessionId, data: Data((command + "\r").utf8))
                } catch {
                    print("[Orbit] Batch exec to \(serverId) failed: \(error)")
                }
            }
        }
    }

    // MARK: - AI Session Helpers

    private static let standaloneServerId = "_standalone_"
    private static let standaloneTabId = "_standalone_tab_"

    var currentServerId: String {
        if let activeId = activeTabId,
           let tab = tabs.first(where: { $0.id == activeId }) {
            switch tab.connectionTarget {
            case .saved(let serverId):
                return serverId
            case .temporary(let tabId):
                return "temporary:\(tabId)"
            case .local:
                return "local"
            }
        }
        return Self.standaloneServerId
    }

    private var currentActiveTabId: String {
        activeTabId ?? Self.standaloneTabId
    }

    var currentSession: AISession? {
        let sid = currentServerId
        let tid = currentActiveTabId
        guard let sessionId = activeAISessionId[tid],
              let sessions = aiSessions[sid],
              let idx = sessions.firstIndex(where: { $0.id == sessionId }) else { return nil }
        return aiSessions[sid]?[idx]
    }

    var currentMessages: [AIChatMessage] {
        currentSession?.messages ?? []
    }

    func ensureSession(tabId: String, serverId: String) -> AISession {
        if let sessionId = activeAISessionId[tabId],
           let sessions = aiSessions[serverId],
           let idx = sessions.firstIndex(where: { $0.id == sessionId }) {
            return sessions[idx]
        }
        let session = AISession.create(serverId: serverId)
        if aiSessions[serverId] == nil {
            aiSessions[serverId] = []
        }
        aiSessions[serverId]?.insert(session, at: 0)
        activeAISessionId[tabId] = session.id
        saveAISessions(serverId: serverId)
        return session
    }

    func currentSessionTitle() -> String {
        currentSession?.title ?? ""
    }

    func loadAISessions(serverId: String) {
        guard let data = UserDefaults.standard.data(forKey: "aiSessions_\(serverId)") else { return }
        do {
            aiSessions[serverId] = try Self.decoder.decode([AISession].self, from: data)
        } catch {
            print("[Orbit] Failed to load AI sessions for \(serverId): \(error)")
        }
    }

    func saveAISessions(serverId: String) {
        guard let sessions = aiSessions[serverId] else { return }
        do {
            let data = try Self.encoder.encode(sessions)
            UserDefaults.standard.set(data, forKey: "aiSessions_\(serverId)")
        } catch {
            print("[Orbit] Failed to save AI sessions for \(serverId): \(error)")
        }
    }

    func loadAIPanelWidth() {
        let w = UserDefaults.standard.double(forKey: "aiPanelWidth")
        if w >= 300 && w <= 760 { aiPanelWidth = w }
    }

    func saveAIPanelWidth(_ width: CGFloat) {
        UserDefaults.standard.set(Double(width), forKey: "aiPanelWidth")
    }

    // MARK: - Slash Commands

    enum SlashCommandResult {
        case handled(String)
        case switchSession(String)
        case ignore
    }

    func handleSlashCommand(_ input: String) -> SlashCommandResult {
        let trimmed = input.trimmingCharacters(in: .whitespaces)

        if trimmed == "/new" { return createNewSession() }
        if trimmed == "/sessions" { return listSessions() }
        if trimmed == "/compact" { return compactCurrentSession() }

        if trimmed.hasPrefix("/load ") {
            let sessionId = String(trimmed.dropFirst(6)).trimmingCharacters(in: .whitespaces)
            return loadSession(sessionId: sessionId)
        }

        return .ignore
    }

    private func createNewSession() -> SlashCommandResult {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        saveAISessions(serverId: serverId)

        let session = AISession.create(serverId: serverId)
        if aiSessions[serverId] == nil { aiSessions[serverId] = [] }
        aiSessions[serverId]?.insert(session, at: 0)
        activeAISessionId[tabId] = session.id
        saveAISessions(serverId: serverId)
        return .handled("已创建新会话")
    }

    private func listSessions() -> SlashCommandResult {
        let serverId = currentServerId
        loadAISessions(serverId: serverId)
        let sessions = aiSessions[serverId] ?? []
        if sessions.isEmpty { return .handled("当前没有历史会话") }
        let df = aiDateFormatter
        var lines = ["📋 **历史会话** (点击加载, 或用 `/load <id>`):"]
        for s in sessions {
            let dateStr = df.string(from: s.updatedAt)
            let title = s.title.isEmpty ? "（空会话）" : s.title
            let marker = activeAISessionId[currentActiveTabId] == s.id ? " ●" : ""
            lines.append("- `\(s.id.prefix(8))` \(title) (\(s.messages.count) 条消息, \(dateStr))\(marker)")
        }
        return .handled(lines.joined(separator: "\n"))
    }

    private func loadSession(sessionId: String) -> SlashCommandResult {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        guard let sessions = aiSessions[serverId] else {
            return .handled("无法加载 session")
        }
        let match = sessions.first(where: { $0.id.hasPrefix(sessionId) })
        guard let session = match else {
            return .handled("未找到 session: \(sessionId)")
        }
        activeAISessionId[tabId] = session.id
        return .switchSession(session.id)
    }

    private func compactCurrentSession() -> SlashCommandResult {
        let serverId = currentServerId
        let tabId = currentActiveTabId
        guard let sessionId = activeAISessionId[tabId],
              var sessions = aiSessions[serverId],
              let idx = sessions.firstIndex(where: { $0.id == sessionId }) else {
            return .handled("无法压缩：无活跃会话")
        }
        let msgs = sessions[idx].messages
        guard msgs.count >= 4 else {
            return .handled("消息太少，无需压缩")
        }

        let splitIdx = max(1, Int(Double(msgs.count) * 0.7))
        let toCompress = Array(msgs[0..<splitIdx])
        let toKeep = Array(msgs[splitIdx...])

        let summaryContent = "[上下文摘要] 前 \(toCompress.count) 条消息已压缩。"
        let summaryMsg = AIChatMessage(
            id: UUID().uuidString, role: "system",
            content: summaryContent, timestamp: Date())

        sessions[idx].messages = [summaryMsg] + toKeep
        sessions[idx].updatedAt = Date()
        aiSessions[serverId] = sessions
        saveAISessions(serverId: serverId)

        return .handled("已压缩上下文：将前 \(toCompress.count) 条消息替换为摘要，保留 \(toKeep.count) 条")
    }

    private var aiDateFormatter: DateFormatter = {
        let f = DateFormatter()
        f.dateFormat = "MM-dd HH:mm"
        return f
    }()

    enum CommandClassification: Equatable {
        case safeReadOnly
        case requiresApproval(reason: String)
        case highRisk(reason: String)

        var isSafeReadOnly: Bool {
            if case .safeReadOnly = self { return true }
            return false
        }

        var isHighRisk: Bool {
            if case .highRisk = self { return true }
            return false
        }

        var reason: String? {
            switch self {
            case .safeReadOnly: return nil
            case .requiresApproval(let r), .highRisk(let r): return r
            }
        }
    }

    struct CommandSafety {
        static let safeCommandNames: Set<String> = [
            "ls", "ll", "cat", "head", "tail", "less", "more", "file", "stat", "du", "df",
            "grep", "egrep", "fgrep", "rg", "awk", "wc", "sort", "uniq", "cut", "tr", "column",
            "ps", "nproc", "lscpu", "lsblk", "lspci", "lsusb", "lsmem", "free", "uptime",
            "uname", "hostname", "hostnamectl", "whoami", "id", "pwd", "env", "printenv",
            "which", "whereis", "type", "command", "echo", "printf", "date", "cal",
            "dmesg", "last", "lastlog", "who", "w", "users", "pgrep", "pidof", "lsof",
            "ss", "netstat", "ip", "ifconfig", "route", "arp", "ping", "traceroute", "tracepath",
            "mtr", "dig", "nslookup", "host", "vmstat", "iostat", "mpstat", "pidstat", "sar",
            "journalctl", "ulimit", "sysctl", "lsmod", "modinfo", "timedatectl",
            "dpkg", "rpm", "uname", "readlink", "realpath", "basename", "dirname", "test", "[",
            "sleep", "true", "false", "seq", "expr", "bc", "md5sum", "sha256sum", "cksum",
            "zcat", "zgrep", "strings", "xxd", "hexdump", "top", "htop", "iotop",
        ]

        static let dangerousPatterns: [(pattern: String, reason: String)] = [
            ("rm ", "删除文件或目录 (rm)"),
            ("rm\t", "删除文件或目录 (rm)"),
            ("mkfs", "格式化文件系统 (mkfs)"),
            ("dd ", "底层磁盘写入 (dd)"),
            ("fdisk", "磁盘分区修改 (fdisk)"),
            ("parted", "磁盘分区修改 (parted)"),
            ("shutdown", "关机操作 (shutdown)"),
            ("reboot", "重启系统 (reboot)"),
            ("halt", "停机操作 (halt)"),
            ("poweroff", "断电操作 (poweroff)"),
            ("init 0", "系统关机 (init 0)"),
            ("init 6", "系统重启 (init 6)"),
            ("kill ", "终止进程 (kill)"),
            ("pkill", "批量终止进程 (pkill)"),
            ("killall", "批量终止进程 (killall)"),
            ("chmod ", "修改文件权限 (chmod)"),
            ("chown ", "修改文件属主 (chown)"),
            ("systemctl stop", "停止系统服务"),
            ("systemctl restart", "重启系统服务"),
            ("systemctl disable", "禁用系统服务"),
            ("systemctl mask", "屏蔽系统服务"),
            ("systemctl start", "启动系统服务"),
            ("systemctl enable", "启用系统服务"),
            ("apt install", "安装软件包"),
            ("apt remove", "卸载软件包"),
            ("apt purge", "清除软件包"),
            ("apt-get", "包管理变更 (apt-get)"),
            ("yum install", "安装软件包"),
            ("yum remove", "卸载软件包"),
            ("dnf install", "安装软件包"),
            ("dnf remove", "卸载软件包"),
            ("docker rm", "删除容器"),
            ("docker rmi", "删除镜像"),
            ("docker stop", "停止容器"),
            ("docker restart", "重启容器"),
            ("docker kill", "强制终止容器"),
            ("kubectl delete", "删除 Kubernetes 资源"),
            ("kubectl apply", "变更 Kubernetes 资源"),
            ("kubectl scale", "扩缩容 Kubernetes 资源"),
            ("iptables -f", "清空防火墙规则"),
            ("iptables -d", "删除防火墙规则"),
        ]

        static func riskReason(command: String) -> String? {
            let stripped = stripCommentsAndEmptyLines(command)
            let trimmed = stripped.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
            guard !trimmed.isEmpty else { return "空命令" }
            if hasToken(trimmed, token: "sudo") { return "包含 sudo 权限提升" }
            for item in dangerousPatterns {
                if trimmed.contains(item.pattern) {
                    return "包含高风险操作: \(item.reason)"
                }
            }
            if hasUnsafeRedirection(stripped) {
                return "包含文件写入重定向"
            }
            return nil
        }

        static func classify(command: String) -> CommandClassification {
            let stripped = stripCommentsAndEmptyLines(command)
            let trimmed = stripped.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else {
                return .requiresApproval(reason: "空命令")
            }
            if let reason = riskReason(command: stripped) {
                return .highRisk(reason: reason)
            }
            let lower = trimmed.lowercased()
            let mutationIndicators = [
                "mv ", "cp ", "mkdir ", "rmdir ", "touch ", "tee ", "sed -i",
                "truncate ", "ln ", "tar -x", "unzip ", "git push", "git reset",
                "git checkout", "npm install", "pip install", "brew install",
                "crontab -e", "crontab -r", "useradd", "userdel", "usermod", "passwd",
                "mount ", "umount ", "sysctl -w", "eval ", "source ", "bash -c", "sh -c",
            ]
            for indicator in mutationIndicators {
                if lower.contains(indicator) {
                    return .requiresApproval(reason: "可能修改系统或文件状态 (\(indicator.trimmingCharacters(in: .whitespaces)))")
                }
            }

            let segments = splitShellSegments(stripped)
            guard !segments.isEmpty else {
                return .requiresApproval(reason: "无法解析命令结构")
            }

            for rawSegment in segments {
                let seg = rawSegment.trimmingCharacters(in: .whitespacesAndNewlines)
                if seg.isEmpty { continue }
                if !isSafeReadOnlySegment(seg) {
                    let head = primaryToken(of: seg) ?? seg
                    return .requiresApproval(reason: "包含非只读白名单指令: \(head)")
                }
            }
            return .safeReadOnly
        }

        static func isSafe(command: String) -> Bool {
            classify(command: command).isSafeReadOnly
        }

        static func stripCommentsAndEmptyLines(_ command: String) -> String {
            command
                .components(separatedBy: .newlines)
                .map { $0.trimmingCharacters(in: .whitespaces) }
                .filter { !$0.isEmpty && !$0.hasPrefix("#") }
                .joined(separator: "\n")
        }

        private static func hasToken(_ lower: String, token: String) -> Bool {
            let pattern = "(^|[\\s;|&(])\(NSRegularExpression.escapedPattern(for: token))($|[\\s;|&)])"
            return lower.range(of: pattern, options: .regularExpression) != nil
        }

        private static func hasUnsafeRedirection(_ command: String) -> Bool {
            var inSingle = false
            var inDouble = false
            var escaped = false
            let chars = Array(command)
            var i = 0
            while i < chars.count {
                let c = chars[i]
                if escaped {
                    escaped = false
                    i += 1
                    continue
                }
                if c == "\\" && !inSingle {
                    escaped = true
                    i += 1
                    continue
                }
                if c == "'" && !inDouble {
                    inSingle.toggle()
                    i += 1
                    continue
                }
                if c == "\"" && !inSingle {
                    inDouble.toggle()
                    i += 1
                    continue
                }
                if !inSingle && !inDouble && c == ">" {
                    let afterStart = (i + 1 < chars.count && chars[i + 1] == ">") ? i + 2 : i + 1
                    let rest = String(chars[afterStart...]).trimmingCharacters(in: .whitespaces)
                    if rest.hasPrefix("/dev/null") || rest.hasPrefix("&1") || rest.hasPrefix("&2") {
                        i = afterStart
                        continue
                    }
                    return true
                }
                i += 1
            }
            return false
        }

        private static func splitShellSegments(_ command: String) -> [String] {
            var segments: [String] = []
            var current = ""
            var inSingle = false
            var inDouble = false
            var escaped = false
            let chars = Array(command)
            var i = 0
            while i < chars.count {
                let c = chars[i]
                if escaped {
                    current.append(c)
                    escaped = false
                    i += 1
                    continue
                }
                if c == "\\" && !inSingle {
                    escaped = true
                    current.append(c)
                    i += 1
                    continue
                }
                if c == "'" && !inDouble {
                    inSingle.toggle()
                    current.append(c)
                    i += 1
                    continue
                }
                if c == "\"" && !inSingle {
                    inDouble.toggle()
                    current.append(c)
                    i += 1
                    continue
                }
                if !inSingle && !inDouble {
                    if c == ";" || c == "\n" || c == "|" {
                        segments.append(current)
                        current = ""
                        if c == "|" && i + 1 < chars.count && chars[i + 1] == "|" {
                            i += 1
                        }
                        i += 1
                        continue
                    }
                    if c == "&" && i + 1 < chars.count && chars[i + 1] == "&" {
                        segments.append(current)
                        current = ""
                        i += 2
                        continue
                    }
                }
                current.append(c)
                i += 1
            }
            if !current.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                segments.append(current)
            }
            return segments
        }

        private static func primaryToken(of segment: String) -> String? {
            let tokens = segment.split(whereSeparator: { $0 == " " || $0 == "\t" }).map(String.init)
            var idx = 0
            let controlKeywords: Set<String> = ["if", "then", "else", "elif", "fi", "do", "done", "for", "while", "in", "!", "time"]
            while idx < tokens.count {
                let tok = tokens[idx]
                if controlKeywords.contains(tok) {
                    idx += 1
                    continue
                }
                if tok.contains("=") && !tok.hasPrefix("-") && !tok.hasPrefix("/") {
                    idx += 1
                    continue
                }
                return tok
            }
            return tokens.first
        }

        private static func isSafeReadOnlySegment(_ segment: String) -> Bool {
            let trimmed = segment.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed == "fi" || trimmed == "done" || trimmed == "else" || trimmed == "then" || trimmed == "do" || trimmed == "continue" || trimmed == "break" {
                return true
            }
            if trimmed.hasPrefix("declare ") || trimmed.hasPrefix("local ") || trimmed.hasPrefix("for ") {
                return true
            }
            if trimmed.range(of: "^[A-Za-z_][A-Za-z0-9_\\[\\]\\$]*=", options: .regularExpression) != nil {
                return true
            }
            guard let headRaw = primaryToken(of: trimmed) else { return false }
            let head = URL(fileURLWithPath: headRaw).lastPathComponent.lowercased()
            let lower = trimmed.lowercased()

            if head == "sed" {
                return !lower.contains(" -i") && !lower.contains("--in-place")
            }
            if head == "find" {
                return !lower.contains("-delete") && !lower.contains("-exec") && !lower.contains("-execdir")
            }
            if head == "curl" {
                return lower.contains(" -i") || lower.contains(" --head") || (!lower.contains(" -x ") && !lower.contains(" -d ") && !lower.contains(" --data") && !lower.contains(" -o "))
            }
            if head == "systemctl" {
                let allowed = ["status", "is-active", "is-enabled", "list-units", "list-unit-files", "show", "cat"]
                return allowed.contains(where: { lower.contains("systemctl \($0)") })
            }
            if head == "docker" || head == "podman" || head == "crictl" {
                let allowed = ["ps", "images", "inspect", "logs", "stats", "info", "version", "top", "pods"]
                return allowed.contains(where: { lower.contains("\(head) \($0)") })
            }
            if head == "kubectl" {
                let allowed = ["get", "describe", "logs", "top", "version", "cluster-info", "api-resources"]
                return allowed.contains(where: { lower.contains("kubectl \($0)") })
            }
            if head == "git" {
                let allowed = ["status", "log", "diff", "branch", "show", "rev-parse", "tag", "remote -v"]
                return allowed.contains(where: { lower.contains("git \($0)") })
            }
            if head == "service" {
                return lower.contains("status")
            }
            return safeCommandNames.contains(head)
        }
    }

    // MARK: - Asset Tree & Recent Servers

    func loadAssetTreeWidth() {
        let presentation = SidebarPresentation.restore(from: sidebarDefaults)
        assetTreeWidth = presentation.width
        assetTreeCollapsed = presentation.collapsed
    }

    func saveAssetTreeWidth(_ width: CGFloat) {
        assetTreeWidth = SidebarPresentation.clampedWidth(width)
        saveAssetTreePresentation()
    }

    func saveAssetTreePresentation() {
        SidebarPresentation(collapsed: assetTreeCollapsed, width: assetTreeWidth).save(to: sidebarDefaults)
    }

    func loadRecentServers() {
        guard let data = UserDefaults.standard.data(forKey: "recentServers") else { return }
        do {
            recentServers = try Self.decoder.decode([String].self, from: data)
        } catch {
            print("[Orbit] Failed to load recent servers: \(error)")
        }
    }

    func loadPlugins() {
        Task {
            if let catalog = try? await OrbitBridge.shared.listPlugins() {
                await MainActor.run {
                    self.toolState.pluginCatalog = catalog
                    self.applyDeclarativePluginContributions(from: catalog)
                }
            }
        }
    }

    func setPluginState(pluginId: String, enabled: Bool, pinned: Bool) async throws {
        let catalog = try await OrbitBridge.shared.setPluginState(pluginId: pluginId, enabled: enabled, pinned: pinned)
        await MainActor.run {
            self.toolState.pluginCatalog = catalog
            if !enabled && self.toolState.activePluginPanel?.pluginId == pluginId {
                self.toolState.activePluginPanel = nil
            }
            if !enabled {
                self.closePluginWorkspaceTabs(pluginId: pluginId)
            }
            self.applyDeclarativePluginContributions(from: catalog)
        }
    }

    func savePluginConfig(pluginId: String, config: JSONValue, secrets: [String: String]) async throws {
        let catalog = try await OrbitBridge.shared.savePluginConfig(pluginId: pluginId, config: config, secrets: secrets)
        await MainActor.run {
            self.toolState.pluginCatalog = catalog
        }
    }

    func refreshPluginRegistry() async throws -> PluginRegistryResponse {
        let reg = try await OrbitBridge.shared.fetchPluginRegistry()
        await MainActor.run {
            self.toolState.pluginRegistry = reg
        }
        return reg
    }

    func installRemotePlugin(url: String, sha256: String?) async throws {
        let catalog = try await OrbitBridge.shared.installRemotePlugin(url: url, sha256: sha256)
        await MainActor.run {
            self.toolState.pluginCatalog = catalog
            self.applyDeclarativePluginContributions(from: catalog)
        }
        _ = try? await refreshPluginRegistry()
    }

    func installLocalPlugin(path: String) async throws {
        let catalog = try await OrbitBridge.shared.installLocalPlugin(path: path)
        await MainActor.run {
            self.toolState.pluginCatalog = catalog
            self.applyDeclarativePluginContributions(from: catalog)
        }
        _ = try? await refreshPluginRegistry()
    }

    func addPluginRegistrySource(name: String, url: String) async throws {
        _ = try await OrbitBridge.shared.addPluginRegistrySource(name: name, url: url)
        _ = try await refreshPluginRegistry()
    }

    func removePluginRegistrySource(url: String) async throws {
        _ = try await OrbitBridge.shared.removePluginRegistrySource(url: url)
        _ = try await refreshPluginRegistry()
    }

    func uninstallPlugin(_ pluginId: String) async throws {
        let catalog = try await OrbitBridge.shared.uninstallPlugin(pluginId)
        await MainActor.run {
            self.toolState.pluginCatalog = catalog
            if self.toolState.activePluginPanel?.pluginId == pluginId {
                self.toolState.activePluginPanel = nil
            }
            self.closePluginWorkspaceTabs(pluginId: pluginId)
            self.applyDeclarativePluginContributions(from: catalog)
        }
    }

    func syncPluginInventory(pluginId: String) async throws -> PluginInventorySyncSummary {
        let summary = try await OrbitBridge.shared.syncPluginInventory(pluginId: pluginId)
        await MainActor.run {
            self.loadServers()
            self.loadServerOrganization()
        }
        return summary
    }

    struct WorkspacePluginEntry: Identifiable {
        let plugin: InstalledPluginView
        let panel: PluginPanelContribution
        var id: String { "\(plugin.id)::\(panel.id)" }
    }

    var workspaceTabPluginEntries: [WorkspacePluginEntry] {
        (toolState.pluginCatalog?.installed ?? [])
            .filter { $0.enabled && $0.loadError == nil }
            .flatMap { plugin in
                plugin.manifest.contributes.panels
                    .filter(\.isWorkspaceTab)
                    .map { WorkspacePluginEntry(plugin: plugin, panel: $0) }
            }
    }

    func openPluginWorkspaceTab(pluginId: String, panelId: String, title: String, icon: String) {
        if let existing = tabs.first(where: { $0.type == .plugin && $0.pluginId == pluginId && $0.pluginPanelId == panelId }) {
            requestActivateTab(existing.id)
            return
        }
        let tab = TabItem(
            id: "plugin-\(pluginId)-\(panelId)",
            type: .plugin,
            serverId: nil,
            connectionTarget: .local,
            serverName: title,
            title: title,
            pluginId: pluginId,
            pluginPanelId: panelId,
            pluginIcon: icon
        )
        tabs.append(tab)
        requestActivateTab(tab.id)
    }

    func closePluginWorkspaceTabs(pluginId: String) {
        let idsToRemove = tabs.filter { $0.type == .plugin && $0.pluginId == pluginId }.map(\.id)
        for id in idsToRemove {
            performRemoveTab(id)
        }
    }

    func openPluginPanel(pluginId: String, panelId: String, title: String, icon: String) {
        if let panel = toolState.pluginCatalog?.installed
            .first(where: { $0.id == pluginId })?
            .manifest.contributes.panels
            .first(where: { $0.id == panelId }),
           panel.isWorkspaceTab {
            openPluginWorkspaceTab(pluginId: pluginId, panelId: panelId, title: title, icon: icon)
            return
        }
        let target = ActivePluginPanel(pluginId: pluginId, panelId: panelId, title: title, icon: icon)
        if toolState.activePluginPanel == target {
            toolState.activePluginPanel = nil
        } else {
            toolState.aiPanelOpen = false
            toolState.activePluginPanel = target
        }
    }

    func closePluginPanel() {
        toolState.activePluginPanel = nil
    }

    func applyDeclarativePluginContributions(from catalog: PluginCatalogResponse) {
        let enabledPlugins = catalog.installed.filter { $0.enabled && $0.loadError == nil }
        let previousPluginStates = Dictionary(
            uniqueKeysWithValues: keywordHighlights.filter(\.isPluginRule).map { ($0.id, $0.enabled) }
        )
        var currentHighlights = keywordHighlights.filter { !$0.isPluginRule }
        for plugin in enabledPlugins {
            for rule in plugin.manifest.contributes.highlights {
                let ruleID = "\(KeywordHighlight.pluginIDPrefix)\(plugin.id):\(rule.id)"
                currentHighlights.append(
                    KeywordHighlight(
                        id: ruleID,
                        pattern: rule.pattern,
                        colorHex: rule.colorHex,
                        enabled: previousPluginStates[ruleID] ?? true
                    )
                )
            }
        }
        keywordHighlights = currentHighlights

        let pluginSnippetPrefix = "plugin:"
        var currentSnippets = snippets.filter { !$0.id.hasPrefix(pluginSnippetPrefix) }
        for plugin in enabledPlugins {
            for (idx, item) in plugin.manifest.contributes.snippets.enumerated() {
                currentSnippets.append(
                    CommandSnippet(
                        id: "\(pluginSnippetPrefix)\(plugin.id):\(idx)",
                        name: "[\(plugin.manifest.name)] \(item.name)",
                        command: item.command,
                        description: item.description,
                        tags: item.tags + ["plugin"],
                        serverId: nil,
                        createdAt: Date(),
                        updatedAt: Date()
                    )
                )
            }
        }
        snippets = currentSnippets
    }

    func loadPortForwardRules() {
        _ = OrbitBridge.shared.migrateLegacyPortForwardRulesIfNeeded()
        guard let data = UserDefaults.standard.data(forKey: "portForwardRules") else { return }
        do {
            portForwardRules = try Self.decoder.decode([PortForwardRule].self, from: data)
        } catch {
            print("[Orbit] Failed to load port forward rules: \(error)")
        }
    }

    func savePortForwardRules() {
        do {
            let data = try Self.encoder.encode(portForwardRules)
            UserDefaults.standard.set(data, forKey: "portForwardRules")
        } catch {
            print("[Orbit] Failed to save port forward rules: \(error)")
        }
    }

    func addPortForwardRule(serverId: String, localPort: UInt16, remoteHost: String, remotePort: UInt16) {
        let id = "pf-\(Int(Date().timeIntervalSince1970 * 1000))"
        let rule = PortForwardRule(id: id, serverId: serverId, localPort: localPort, remoteHost: remoteHost, remotePort: remotePort, enabled: false)
        portForwardRules.append(rule)
        savePortForwardRules()
    }

    func startPortForward(_ rule: PortForwardRule) {
        Task {
            do {
                let actualPort = try await bridge.startPortForwardAsync(forwardingId: rule.id, serverId: rule.serverId, localPort: rule.localPort, remoteHost: rule.remoteHost, remotePort: rule.remotePort)
                await MainActor.run {
                    if let idx = portForwardRules.firstIndex(where: { $0.id == rule.id }) {
                        portForwardRules[idx].enabled = true
                        if actualPort != rule.localPort, actualPort != 0 {
                            portForwardRules[idx] = PortForwardRule(id: rule.id, serverId: rule.serverId, localPort: actualPort, remoteHost: rule.remoteHost, remotePort: rule.remotePort, enabled: true)
                        }
                        savePortForwardRules()
                    }
                }
            } catch {
                await MainActor.run {
                    alertTitle = "端口转发失败"
                    alertMessage = error.localizedDescription
                }
            }
        }
    }

    func stopPortForward(_ rule: PortForwardRule) {
        Task {
            do {
                try await bridge.stopPortForwardAsync(forwardingId: rule.id)
            } catch { }
            await MainActor.run {
                if let idx = portForwardRules.firstIndex(where: { $0.id == rule.id }) {
                    portForwardRules[idx].enabled = false
                    savePortForwardRules()
                }
            }
        }
    }

    func removePortForwardRule(_ rule: PortForwardRule) {
        if rule.enabled {
            Task { try? await bridge.stopPortForwardAsync(forwardingId: rule.id) }
        }
        portForwardRules.removeAll { $0.id == rule.id }
        savePortForwardRules()
    }

    func updateServerGroupName(oldName: String, newName: String) {
        let targets = servers.filter { ($0.group_name.isEmpty ? "默认" : $0.group_name) == oldName }
        for server in targets {
            let input = ServerInput(
                name: server.name,
                host: server.host,
                port: server.port,
                group_name: newName,
                auth_type: server.auth_type,
                username: server.username,
                password: server.password,
                private_key: server.private_key,
                key_source: server.key_source,
                key_file_path: server.key_file_path,
                key_passphrase: server.key_passphrase,
                credential_group_id: server.credential_group_id,
                jump_server_id: server.jump_server_id
            )
            updateServer(id: server.id, input: input)
        }
    }
}

enum WorkspaceError: LocalizedError, Equatable {
    case missingTemporaryDraft
    case localConnectionHandledSeparately
    case promotionInProgress
    case staleTemporarySession

    var errorDescription: String? {
        switch self {
        case .missingTemporaryDraft:
            return "临时连接草稿不存在"
        case .localConnectionHandledSeparately:
            return "本地终端由本地 Shell 建立连接"
        case .promotionInProgress:
            return "该临时连接正在保存"
        case .staleTemporarySession:
            return "临时连接会话已变更"
        }
    }
}

enum TemporaryPromotionOutcome: Equatable {
    case promoted(serverId: String)
    case persistedAfterTabClosed(serverId: String)
    case persistedWithoutRebinding(serverId: String)
}

extension TemporaryConnectionDraft {
    var connectionInput: TemporaryConnectionInput {
        let credentialId = credentialGroupId?.nonempty
        let usesCredentialGroup = credentialId != nil
        let usesPassword = !usesCredentialGroup && authType == "password"
        let usesKey = !usesCredentialGroup && authType == "key"

        return TemporaryConnectionInput(
            host: host,
            port: port,
            username: username,
            auth_type: authType,
            password: usesPassword ? password.nonempty : nil,
            private_key: usesKey && keySource == "content" ? privateKey.nonempty : nil,
            key_source: usesKey ? keySource.nonempty : nil,
            key_file_path: usesKey && keySource == "file" ? keyFilePath.nonempty : nil,
            key_passphrase: usesKey ? keyPassphrase.nonempty : nil,
            credential_group_id: credentialId,
            jump_server_id: jumpServerId?.nonempty
        )
    }

    var promotionInput: PromoteTemporaryServerInput {
        PromoteTemporaryServerInput(
            connection: connectionInput,
            name: displayName.trimmingCharacters(in: .whitespacesAndNewlines).nonempty ?? host,
            folder_id: folderId?.nonempty,
            tag_ids: tagIds
        )
    }
}

private extension String {
    var nonempty: String? {
        isEmpty ? nil : self
    }
}
