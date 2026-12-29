import AgentKit
import Foundation
import AppKit

@_cdecl("orbitDataCallback")
private func orbitDataCallback(sessionId: UnsafePointer<CChar>?, data: UnsafePointer<UInt8>?, len: Int, userdata: UnsafeMutableRawPointer?) {
    guard let userdata = userdata, let sessionId = sessionId, let data = data else { return }
    let manager = Unmanaged<OrbitBridge>.fromOpaque(userdata).takeUnretainedValue()
    let sid = String(cString: sessionId)
    let bytes = Data(bytes: data, count: len)
    manager.handleSSHData(sessionId: sid, data: bytes)
}

@_cdecl("orbitClosedCallback")
private func orbitClosedCallback(sessionId: UnsafePointer<CChar>?, userdata: UnsafeMutableRawPointer?) {
    guard let userdata = userdata, let sessionId = sessionId else { return }
    let manager = Unmanaged<OrbitBridge>.fromOpaque(userdata).takeUnretainedValue()
    let sid = String(cString: sessionId)
    manager.handleSSHClosed(sessionId: sid)
}

@_cdecl("orbitProgressCallback")
private func orbitProgressCallback(serverId: UnsafePointer<CChar>?, transferred: UInt64, total: UInt64, userdata: UnsafeMutableRawPointer?) {
    guard let userdata = userdata, let serverId = serverId else { return }
    let manager = Unmanaged<OrbitBridge>.fromOpaque(userdata).takeUnretainedValue()
    let sid = String(cString: serverId)
    manager.handleProgress(serverId: sid, transferred: transferred, total: total)
}

@_cdecl("orbitHostKeyCallback")
private func orbitHostKeyCallback(json: UnsafePointer<CChar>?) {
    guard let json,
          let request = try? JSONDecoder().decode(SSHHostKeyRequest.self, from: Data(String(cString: json).utf8)) else { return }
    DispatchQueue.main.async {
        SSHHostKeyVerification.shared.enqueue(request)
    }
}

class OrbitBridge: SftpTransferClient {
    static let shared = OrbitBridge()
    private static let decoder = JSONDecoder()
    private static let encoder = JSONEncoder()
    private static let maxPendingSSHSessions = 32
    private static let maxPendingSSHEventsPerSession = 256
    private static let maxPendingSSHDataBytesPerSession = 2 * 1024 * 1024
    private static let maxClosedSSHSessions = 64
    private static let maxIgnoredSSHSessions = 64

    private enum PendingSSHEvent {
        case data(Data)
        case closed
    }

    private struct PendingSSHEventBuffer {
        var events: [PendingSSHEvent] = []
        var dataBytes = 0
        var hasClosed = false
    }

    private final class SSHHandlerGeneration {
        var cancelled = false
    }

    private final class WeakViewBox {
        weak var view: NSView?

        init(_ view: NSView) {
            self.view = view
        }
    }

    private var app: OpaquePointer?
    private let initLock = NSLock()
    let handlersLock = NSLock()
    var sshDataHandlers: [String: (Data) -> Void] = [:]
    var sshClosedHandlers: [String: () -> Void] = [:]
    var progressHandlers: [String: (UInt64, UInt64) -> Void] = [:]
    private var terminalViewCache: [String: WeakViewBox] = [:]
    private var pendingSSHEvents: [String: PendingSSHEventBuffer] = [:]
    private var pendingSSHSessionOrder: [String] = []
    private var drainingSSHSessionIds: Set<String> = []
    private var sshHandlerGenerations: [String: SSHHandlerGeneration] = [:]
    private var closedSSHSessionIds: Set<String> = []
    private var closedSSHSessionOrder: [String] = []
    private var ignoredSSHSessionIds: Set<String> = []
    private var ignoredSSHSessionOrder: [String] = []

    private init() {}

    private static func decodeJSON<T: Decodable>(_ type: T.Type, from json: UnsafePointer<CChar>) throws -> T {
        let data = Data(
            bytesNoCopy: UnsafeMutableRawPointer(mutating: json),
            count: strlen(json),
            deallocator: .none
        )
        return try decoder.decode(type, from: data)
    }

    private static func encodeJSONString<T: Encodable>(_ value: T) throws -> String {
        let data = try encoder.encode(value)
        return String(data: data, encoding: .utf8)!
    }

    func ensureInitialized() throws {
        initLock.lock()
        defer { initLock.unlock() }
        if app != nil { return }
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        let databaseURL = Self.databaseURL(
            applicationSupportDirectory: appSupport,
            temporaryDirectory: FileManager.default.temporaryDirectory,
            environment: ProcessInfo.processInfo.environment,
            processIdentifier: ProcessInfo.processInfo.processIdentifier
        )
        try FileManager.default.createDirectory(
            at: databaseURL.deletingLastPathComponent(),
            withIntermediateDirectories: true
        )
        let dbPath = databaseURL.path
        var initializationError: UnsafeMutablePointer<CChar>?
        app = dbPath.withCString { path in
            orbit_app_new_with_error(path, &initializationError)
        }
        if let initializationError {
            defer { orbit_free_string(initializationError) }
            throw OrbitError.apiErrorWithMessage(-1, String(cString: initializationError))
        }
        guard app != nil else { throw OrbitError.initializationFailed }
        _ = orbit_set_host_key_callback(app, orbitHostKeyCallback)
        applyConnectionPreferencesUnlocked()
    }

    /// Pushes the SSH settings from UserDefaults into the Rust core. Also
    /// updates keepalive on sessions that are already connected.
    func applyConnectionPreferences() {
        guard (try? ensureInitialized()) != nil else { return }
        initLock.lock()
        defer { initLock.unlock() }
        applyConnectionPreferencesUnlocked()
    }

    private func applyConnectionPreferencesUnlocked() {
        guard let app else { return }
        let defaults = UserDefaults.standard
        let timeout = defaults.object(forKey: "sshTimeout") as? Double ?? 10
        let keepalive = defaults.object(forKey: "sshKeepaliveInterval") as? Double ?? 30
        let clampedTimeout = UInt32(max(1, min(300, timeout.rounded())))
        let clampedKeepalive = UInt32(max(0, min(3600, keepalive.rounded())))
        _ = orbit_set_connection_settings(app, clampedTimeout, clampedKeepalive)
        let redactSecrets = defaults.object(forKey: "agentRedactSecrets") as? Bool ?? true
        _ = orbit_set_agent_redact_secrets(app, redactSecrets)
    }

    struct SecretRedactSummary: Codable, Equatable {
        let redacted: Bool
        let count: Int
        let kinds: [String]
    }

    struct SecretRedactOutput: Codable, Equatable {
        let text: String
        let summary: SecretRedactSummary
    }

    func redactText(_ text: String) -> SecretRedactOutput {
        guard !text.isEmpty else {
            return SecretRedactOutput(text: text, summary: SecretRedactSummary(redacted: false, count: 0, kinds: []))
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = text.withCString { ptr in
            orbit_redact_text(ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            return SecretRedactOutput(text: text, summary: SecretRedactSummary(redacted: false, count: 0, kinds: []))
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        if let decoded = try? JSONDecoder().decode(SecretRedactOutput.self, from: data) {
            return decoded
        }
        return SecretRedactOutput(text: text, summary: SecretRedactSummary(redacted: false, count: 0, kinds: []))
    }

    func setAgentRedactSecrets(_ enabled: Bool) {
        guard (try? ensureInitialized()) != nil else { return }
        initLock.lock()
        defer { initLock.unlock() }
        guard let app else { return }
        _ = orbit_set_agent_redact_secrets(app, enabled)
    }

    func previewSshConfig(path: String? = nil) throws -> SshImportPreview {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc: Int32
        if let path, !path.isEmpty {
            rc = path.withCString { ptr in
                orbit_preview_ssh_config(app, ptr, &outJSON)
            }
        } else {
            rc = orbit_preview_ssh_config(app, nil, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "无法解析 SSH 配置文件 (code: \(rc))")
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try JSONDecoder().decode(SshImportPreview.self, from: data)
    }

    func applySshConfigImport(_ request: SshImportApplyRequest) throws -> SshImportApplyResult {
        try ensureInitialized()
        let encoded = try JSONEncoder().encode(request)
        guard let jsonString = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码导入请求失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { ptr in
            orbit_apply_ssh_import(app, ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "导入 SSH 配置失败 (code: \(rc))")
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try JSONDecoder().decode(SshImportApplyResult.self, from: data)
    }

    func previewXshellImport(path: String? = nil) throws -> SshImportPreview {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc: Int32
        if let path, !path.isEmpty {
            rc = path.withCString { ptr in
                orbit_preview_xshell_import(app, ptr, &outJSON)
            }
        } else {
            rc = orbit_preview_xshell_import(app, nil, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "无法解析 Xshell 会话配置 (code: \(rc))")
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try JSONDecoder().decode(SshImportPreview.self, from: data)
    }

    func applyXshellImport(_ request: SshImportApplyRequest) throws -> SshImportApplyResult {
        try ensureInitialized()
        let encoded = try JSONEncoder().encode(request)
        guard let jsonString = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码导入请求失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { ptr in
            orbit_apply_xshell_import(app, ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "导入 Xshell 会话失败 (code: \(rc))")
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try JSONDecoder().decode(SshImportApplyResult.self, from: data)
    }

    static func databaseURL(
        applicationSupportDirectory: URL,
        temporaryDirectory: URL,
        environment: [String: String],
        processIdentifier: Int32
    ) -> URL {
        if let override = environment["ORBIT_DB_PATH"],
           !override.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            return URL(fileURLWithPath: override)
        }
        if environment["XCTestConfigurationFilePath"] != nil {
            return temporaryDirectory
                .appendingPathComponent("orbit-tests-\(processIdentifier)", isDirectory: true)
                .appendingPathComponent("orbit.db")
        }
        return applicationSupportDirectory
            .appendingPathComponent("orbit", isDirectory: true)
            .appendingPathComponent("orbit.db")
    }

    deinit {
        if let app = app {
            orbit_app_free(app)
        }
    }

    func handleSSHData(sessionId: String, data: Data) {
        handlersLock.lock()
        guard !ignoredSSHSessionIds.contains(sessionId),
              !closedSSHSessionIds.contains(sessionId) else {
            handlersLock.unlock()
            return
        }
        if drainingSSHSessionIds.contains(sessionId) || sshDataHandlers[sessionId] == nil {
            bufferSSHEventLocked(.data(data), sessionId: sessionId)
            handlersLock.unlock()
            return
        }
        let handler = sshDataHandlers[sessionId]
        handlersLock.unlock()
        handler?(data)
    }

    func handleSSHClosed(sessionId: String) {
        handlersLock.lock()
        guard !ignoredSSHSessionIds.contains(sessionId),
              recordSSHClosedLocked(sessionId) else {
            handlersLock.unlock()
            return
        }
        if drainingSSHSessionIds.contains(sessionId) || sshClosedHandlers[sessionId] == nil {
            bufferSSHEventLocked(.closed, sessionId: sessionId)
            handlersLock.unlock()
            return
        }
        let handler = sshClosedHandlers[sessionId]
        handlersLock.unlock()
        handler?()
    }

    private func recordSSHClosedLocked(_ sessionId: String) -> Bool {
        guard closedSSHSessionIds.insert(sessionId).inserted else { return false }
        closedSSHSessionOrder.append(sessionId)
        if closedSSHSessionOrder.count > Self.maxClosedSSHSessions {
            let staleSessionId = closedSSHSessionOrder.removeFirst()
            closedSSHSessionIds.remove(staleSessionId)
        }
        return true
    }

    private func bufferSSHEventLocked(_ event: PendingSSHEvent, sessionId: String) {
        if pendingSSHEvents[sessionId] == nil {
            if pendingSSHEvents.count >= Self.maxPendingSSHSessions,
               let staleSessionId = pendingSSHSessionOrder.first(where: {
                   !drainingSSHSessionIds.contains($0)
               }) ?? pendingSSHSessionOrder.first {
                pendingSSHEvents.removeValue(forKey: staleSessionId)
                pendingSSHSessionOrder.removeAll { $0 == staleSessionId }
            }
            pendingSSHEvents[sessionId] = PendingSSHEventBuffer()
            pendingSSHSessionOrder.append(sessionId)
        }

        guard var buffer = pendingSSHEvents[sessionId] else { return }
        switch event {
        case .data(let data):
            guard buffer.events.count < Self.maxPendingSSHEventsPerSession else { return }
            let availableBytes = Self.maxPendingSSHDataBytesPerSession - buffer.dataBytes
            guard availableBytes > 0 else { return }
            let boundedData = data.count <= availableBytes ? data : Data(data.prefix(availableBytes))
            buffer.events.append(.data(boundedData))
            buffer.dataBytes += boundedData.count
        case .closed:
            guard !buffer.hasClosed else { return }
            if buffer.events.count >= Self.maxPendingSSHEventsPerSession,
               let lastDataIndex = buffer.events.lastIndex(where: {
                   if case .data = $0 { return true }
                   return false
               }) {
                if case .data(let data) = buffer.events.remove(at: lastDataIndex) {
                    buffer.dataBytes -= data.count
                }
            }
            buffer.events.append(.closed)
            buffer.hasClosed = true
        }
        pendingSSHEvents[sessionId] = buffer
    }

    func handleProgress(serverId: String, transferred: UInt64, total: UInt64) {
        handlersLock.lock()
        let handler = progressHandlers[serverId]
        handlersLock.unlock()
        handler?(transferred, total)
    }

    func removeSSHHandlers(sessionId: String) {
        handlersLock.lock()
        if let generation = sshHandlerGenerations.removeValue(forKey: sessionId) {
            generation.cancelled = true
        }
        sshDataHandlers.removeValue(forKey: sessionId)
        sshClosedHandlers.removeValue(forKey: sessionId)
        pendingSSHEvents.removeValue(forKey: sessionId)
        pendingSSHSessionOrder.removeAll { $0 == sessionId }
        drainingSSHSessionIds.remove(sessionId)
        closedSSHSessionIds.remove(sessionId)
        closedSSHSessionOrder.removeAll { $0 == sessionId }
        if ignoredSSHSessionIds.insert(sessionId).inserted {
            ignoredSSHSessionOrder.append(sessionId)
            if ignoredSSHSessionOrder.count > Self.maxIgnoredSSHSessions {
                let staleSessionId = ignoredSSHSessionOrder.removeFirst()
                ignoredSSHSessionIds.remove(staleSessionId)
            }
        }
        handlersLock.unlock()
    }

    func removeTerminalView(sessionId: String) {
        handlersLock.lock()
        let removed = terminalViewCache.removeValue(forKey: sessionId)
        handlersLock.unlock()
        guard let view = removed?.view as? OrbitTerminalView else { return }
        Task { @MainActor in
            Self.closeTerminalView(view)
        }
    }

    /// SwiftTerm requires `updateUiClosed()` before a terminal view is
    /// permanently released; retry while pending GPU work keeps it false.
    @MainActor
    private static func closeTerminalView(_ view: OrbitTerminalView, attempt: Int = 0) {
        if view.updateUiClosed() { return }
        guard attempt < 20 else { return }
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.05) {
            Task { @MainActor in
                closeTerminalView(view, attempt: attempt + 1)
            }
        }
    }

    func terminalView(for sessionId: String) -> NSView? {
        handlersLock.lock()
        defer { handlersLock.unlock() }
        guard let box = terminalViewCache[sessionId] else { return nil }
        if let view = box.view {
            return view
        }
        terminalViewCache.removeValue(forKey: sessionId)
        return nil
    }

    func cacheTerminalView(_ view: NSView, sessionId: String) {
        handlersLock.lock()
        terminalViewCache[sessionId] = WeakViewBox(view)
        handlersLock.unlock()
    }

    func setSSHHandlers(sessionId: String, dataHandler: @escaping (Data) -> Void, closedHandler: @escaping () -> Void) {
        handlersLock.lock()
        ignoredSSHSessionIds.remove(sessionId)
        ignoredSSHSessionOrder.removeAll { $0 == sessionId }
        let generation: SSHHandlerGeneration
        if let currentGeneration = sshHandlerGenerations[sessionId],
           !currentGeneration.cancelled {
            generation = currentGeneration
        } else {
            generation = SSHHandlerGeneration()
            sshHandlerGenerations[sessionId] = generation
        }
        sshDataHandlers[sessionId] = dataHandler
        sshClosedHandlers[sessionId] = closedHandler
        let shouldDrain = pendingSSHEvents[sessionId] != nil
            && !drainingSSHSessionIds.contains(sessionId)
        if shouldDrain {
            drainingSSHSessionIds.insert(sessionId)
        }
        handlersLock.unlock()
        if shouldDrain {
            drainPendingSSHEvents(sessionId: sessionId, generation: generation)
        }
    }

    private func drainPendingSSHEvents(sessionId: String, generation: SSHHandlerGeneration) {
        while true {
            handlersLock.lock()
            guard let currentGeneration = sshHandlerGenerations[sessionId],
                  currentGeneration === generation,
                  !generation.cancelled,
                  sshDataHandlers[sessionId] != nil,
                  sshClosedHandlers[sessionId] != nil else {
                pendingSSHEvents.removeValue(forKey: sessionId)
                pendingSSHSessionOrder.removeAll { $0 == sessionId }
                if sshHandlerGenerations[sessionId] == nil
                    || sshHandlerGenerations[sessionId] === generation {
                    drainingSSHSessionIds.remove(sessionId)
                }
                handlersLock.unlock()
                return
            }
            guard let buffer = pendingSSHEvents.removeValue(forKey: sessionId),
                  !buffer.events.isEmpty else {
                pendingSSHSessionOrder.removeAll { $0 == sessionId }
                drainingSSHSessionIds.remove(sessionId)
                handlersLock.unlock()
                return
            }
            pendingSSHSessionOrder.removeAll { $0 == sessionId }
            handlersLock.unlock()

            for event in buffer.events {
                handlersLock.lock()
                guard let currentGeneration = sshHandlerGenerations[sessionId],
                      currentGeneration === generation,
                      !generation.cancelled else {
                    handlersLock.unlock()
                    return
                }
                switch event {
                case .data(let data):
                    let handler = sshDataHandlers[sessionId]
                    handlersLock.unlock()
                    guard let handler else { return }
                    handler(data)
                case .closed:
                    let handler = sshClosedHandlers[sessionId]
                    handlersLock.unlock()
                    guard let handler else { return }
                    handler()
                }
            }
        }
    }

    // MARK: - Server CRUD

    func listServers() throws -> [Server] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_list_servers(app, &outJson)
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON([Server].self, from: json)
    }

    func addServer(input: ServerInput) throws -> Server {
        try ensureInitialized()
        let jsonData = try Self.encoder.encode(input)
        let jsonString = String(data: jsonData, encoding: .utf8)!
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_add_server(app, inputPtr, &outJson)
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(Server.self, from: json)
    }

    func updateServer(id: String, input: ServerInput) throws -> Server {
        try ensureInitialized()
        let jsonData = try Self.encoder.encode(input)
        let jsonString = String(data: jsonData, encoding: .utf8)!
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_update_server(app, idPtr, inputPtr, &outJson)
            }
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(Server.self, from: json)
    }

    func deleteServer(id: String) throws {
        try ensureInitialized()
        let rc = id.withCString { idPtr in
            orbit_delete_server(app, idPtr)
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func listServerOrganizationAsync() async throws -> ServerOrganizationSnapshot {
        try await runOffThread { try self.listServerOrganization() }
    }

    func listServerOrganization() throws -> ServerOrganizationSnapshot {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_list_server_organization(app, &outJson)
        return try decodeWorkspaceResponse(
            ServerOrganizationSnapshot.self,
            rc: rc,
            outJson: outJson
        )
    }

    func createServerFolderAsync(input: FolderInput) async throws -> ServerFolder {
        try await runOffThread { try self.createServerFolder(input: input) }
    }

    func createServerFolder(input: FolderInput) throws -> ServerFolder {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_create_server_folder(app, inputPtr, &outJson)
        }
        return try decodeWorkspaceResponse(ServerFolder.self, rc: rc, outJson: outJson)
    }

    func renameServerFolderAsync(id: String, input: FolderInput) async throws -> ServerFolder {
        try await runOffThread { try self.renameServerFolder(id: id, input: input) }
    }

    func renameServerFolder(id: String, input: FolderInput) throws -> ServerFolder {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_rename_server_folder(app, idPtr, inputPtr, &outJson)
            }
        }
        return try decodeWorkspaceResponse(ServerFolder.self, rc: rc, outJson: outJson)
    }

    func moveServerFolderAsync(id: String, input: FolderMoveInput) async throws -> ServerFolder {
        try await runOffThread { try self.moveServerFolder(id: id, input: input) }
    }

    func moveServerFolder(id: String, input: FolderMoveInput) throws -> ServerFolder {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_move_server_folder(app, idPtr, inputPtr, &outJson)
            }
        }
        return try decodeWorkspaceResponse(ServerFolder.self, rc: rc, outJson: outJson)
    }

    func deleteServerFolderAsync(id: String, input: FolderDeleteInput) async throws {
        try await runOffThread { try self.deleteServerFolder(id: id, input: input) }
    }

    func deleteServerFolder(id: String, input: FolderDeleteInput) throws {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_delete_server_folder(app, idPtr, inputPtr)
            }
        }
        try checkWorkspaceResult(rc)
    }

    func createServerTagAsync(name: String) async throws -> ServerTag {
        try await runOffThread { try self.createServerTag(name: name) }
    }

    func createServerTag(name: String) throws -> ServerTag {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(name)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_create_server_tag(app, inputPtr, &outJson)
        }
        return try decodeWorkspaceResponse(ServerTag.self, rc: rc, outJson: outJson)
    }

    func deleteServerTagAsync(id: String) async throws {
        try await runOffThread { try self.deleteServerTag(id: id) }
    }

    func deleteServerTag(id: String) throws {
        try ensureInitialized()
        let rc = id.withCString { idPtr in
            orbit_delete_server_tag(app, idPtr)
        }
        try checkWorkspaceResult(rc)
    }

    func setServerTagsAsync(serverId: String, tagIds: [String]) async throws {
        try await runOffThread { try self.setServerTags(serverId: serverId, tagIds: tagIds) }
    }

    func setServerTags(serverId: String, tagIds: [String]) throws {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(ServerTagsInput(tag_ids: tagIds))
        let rc = serverId.withCString { serverIdPtr in
            jsonString.withCString { inputPtr in
                orbit_set_server_tags(app, serverIdPtr, inputPtr)
            }
        }
        try checkWorkspaceResult(rc)
    }

    func batchUpdateServerTagsAsync(
        serverIds: [String],
        addTagIds: [String],
        removeTagIds: [String]
    ) async throws {
        try await runOffThread {
            try self.batchUpdateServerTags(
                serverIds: serverIds,
                addTagIds: addTagIds,
                removeTagIds: removeTagIds
            )
        }
    }

    func batchUpdateServerTags(
        serverIds: [String],
        addTagIds: [String],
        removeTagIds: [String]
    ) throws {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(
            BatchServerTagsInput(
                server_ids: serverIds,
                add_tag_ids: addTagIds,
                remove_tag_ids: removeTagIds
            )
        )
        let rc = jsonString.withCString { inputPtr in
            orbit_batch_update_server_tags(app, inputPtr)
        }
        try checkWorkspaceResult(rc)
    }

    func moveServerAsync(serverId: String, folderId: String?) async throws {
        try await runOffThread { try self.moveServer(serverId: serverId, folderId: folderId) }
    }

    func moveServer(serverId: String, folderId: String?) throws {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(ServerMoveInput(folder_id: folderId))
        let rc = serverId.withCString { serverIdPtr in
            jsonString.withCString { inputPtr in
                orbit_move_server(app, serverIdPtr, inputPtr)
            }
        }
        try checkWorkspaceResult(rc)
    }

    func setServerPinAsync(
        serverId: String,
        isPinned: Bool,
        pinOrder: Int64?
    ) async throws -> Server {
        try await runOffThread {
            try self.setServerPin(serverId: serverId, isPinned: isPinned, pinOrder: pinOrder)
        }
    }

    func setServerPin(serverId: String, isPinned: Bool, pinOrder: Int64?) throws -> Server {
        try ensureInitialized()
        let input = ServerPinInput(is_pinned: isPinned, pin_order: pinOrder)
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { serverIdPtr in
            jsonString.withCString { inputPtr in
                orbit_set_server_pin(app, serverIdPtr, inputPtr, &outJson)
            }
        }
        return try decodeWorkspaceResponse(Server.self, rc: rc, outJson: outJson)
    }

    func transformCredential(_ value: String, encrypt: Bool) throws -> String {
        try ensureInitialized()
        var output: UnsafeMutablePointer<CChar>?
        let rc = value.withCString { orbit_credential_transform(app, $0, encrypt, &output) }
        guard rc == 0, let output else { throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage()) }
        defer { orbit_free_string(output) }
        return try Self.decodeJSON(String.self, from: output)
    }

    func resolveHostKey(id: String, trust: Bool) throws {
        try ensureInitialized()
        let rc = id.withCString { orbit_resolve_host_key(app, $0, trust) }
        guard rc == 0 else { throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage()) }
    }

    func testConnection(input: ServerInput) throws -> Bool {
        try ensureInitialized()
        let jsonData = try Self.encoder.encode(input)
        let jsonString = String(data: jsonData, encoding: .utf8)!
        let rc = jsonString.withCString { inputPtr in
            orbit_test_connection(app, inputPtr)
        }
        if rc != 1, let message = lastErrorMessage() {
            throw OrbitError.apiErrorWithMessage(rc, message)
        }
        return rc == 1
    }

    // MARK: - Credential Group CRUD

    func listCredentialGroups() throws -> [CredentialGroup] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_list_credential_groups(app, &outJson)
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON([CredentialGroup].self, from: json)
    }

    func addCredentialGroup(input: CredentialGroupInput) throws -> CredentialGroup {
        try ensureInitialized()
        let jsonData = try Self.encoder.encode(input)
        let jsonString = String(data: jsonData, encoding: .utf8)!
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_add_credential_group(app, inputPtr, &outJson)
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(CredentialGroup.self, from: json)
    }

    func updateCredentialGroup(id: String, input: CredentialGroupInput) throws -> CredentialGroup {
        try ensureInitialized()
        let jsonData = try Self.encoder.encode(input)
        let jsonString = String(data: jsonData, encoding: .utf8)!
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_update_credential_group(app, idPtr, inputPtr, &outJson)
            }
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(CredentialGroup.self, from: json)
    }

    func deleteCredentialGroup(id: String) throws {
        try ensureInitialized()
        let rc = id.withCString { idPtr in
            orbit_delete_credential_group(app, idPtr)
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    private func runOffThread<T>(_ block: @escaping () throws -> T) async throws -> T {
        try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let result = try block()
                    continuation.resume(returning: result)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }
    }

    private func decodeWorkspaceResponse<T: Decodable>(
        _ type: T.Type,
        rc: Int32,
        outJson: UnsafeMutablePointer<CChar>?
    ) throws -> T {
        guard rc == 0, let json = outJson else {
            if let outJson {
                orbit_free_string(outJson)
            }
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(type, from: json)
    }

    private func checkWorkspaceResult(_ rc: Int32) throws {
        guard rc == 0 else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
    }

    private func decodeDatabaseResponse<T: Decodable>(_ type: T.Type, rc: Int32, outJson: UnsafeMutablePointer<CChar>?) throws -> T {
        guard rc == 0 else {
            if let outJson {
                orbit_free_string(outJson)
            }
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        guard let json = outJson else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(type, from: json)
    }

    private func checkDatabaseResult(_ rc: Int32) throws {
        guard rc == 0 else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
    }

    // MARK: - Database

    func listDatabaseConnectionsAsync() async throws -> [DatabaseConnection] {
        try await runOffThread { try self.listDatabaseConnections() }
    }

    func listDatabaseConnections() throws -> [DatabaseConnection] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_db_list_connections(app, &outJson)
        return try decodeDatabaseResponse([DatabaseConnection].self, rc: rc, outJson: outJson)
    }

    func addDatabaseConnectionAsync(input: DatabaseConnectionInput) async throws -> DatabaseConnection {
        try await runOffThread { try self.addDatabaseConnection(input: input) }
    }

    func addDatabaseConnection(input: DatabaseConnectionInput) throws -> DatabaseConnection {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_db_add_connection(app, inputPtr, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseConnection.self, rc: rc, outJson: outJson)
    }

    func updateDatabaseConnectionAsync(id: String, input: DatabaseConnectionInput) async throws -> DatabaseConnection {
        try await runOffThread { try self.updateDatabaseConnection(id: id, input: input) }
    }

    func updateDatabaseConnection(id: String, input: DatabaseConnectionInput) throws -> DatabaseConnection {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            jsonString.withCString { inputPtr in
                orbit_db_update_connection(app, idPtr, inputPtr, &outJson)
            }
        }
        return try decodeDatabaseResponse(DatabaseConnection.self, rc: rc, outJson: outJson)
    }

    func deleteDatabaseConnectionAsync(id: String) async throws {
        try await runOffThread { try self.deleteDatabaseConnection(id: id) }
    }

    func deleteDatabaseConnection(id: String) throws {
        try ensureInitialized()
        let rc = id.withCString { idPtr in
            orbit_db_delete_connection(app, idPtr)
        }
        try checkDatabaseResult(rc)
        AgentExposureStore.shared.setEnabled(false, databaseId: id)
    }

    func testDatabaseConnectionAsync(id: String, installSqlite: Bool) async throws -> DatabaseOperationResult {
        try await runOffThread { try self.testDatabaseConnection(id: id, installSqlite: installSqlite) }
    }

    func testDatabaseConnection(id: String, installSqlite: Bool) throws -> DatabaseOperationResult {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = id.withCString { idPtr in
            orbit_db_test_connection(app, idPtr, installSqlite, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseOperationResult.self, rc: rc, outJson: outJson)
    }

    func testDatabaseConnectionInputAsync(id: String?, input: DatabaseConnectionInput, installSqlite: Bool = false) async throws -> DatabaseOperationResult {
        let encoded = try JSONSerialization.jsonObject(with: JSONEncoder().encode(input))
        var args: [String: Any] = ["input": encoded, "install_sqlite": installSqlite]
        if let id, !id.isEmpty { args["id"] = id }
        return try await databaseRequestAsync("database.test_input", arguments: args, as: DatabaseOperationResult.self)
    }

    func databaseRequestAsync<T: Decodable>(_ action: String, arguments: [String: Any], as type: T.Type) async throws -> T {
        let data = try JSONSerialization.data(withJSONObject: arguments)
        let json = String(decoding: data, as: UTF8.self)
        return try await runOffThread {
            try self.ensureInitialized()
            var output: UnsafeMutablePointer<CChar>?
            let rc = action.withCString { actionPointer in
                json.withCString { argumentPointer in
                    orbit_db_request(self.app, actionPointer, argumentPointer, &output)
                }
            }
            return try self.decodeDatabaseResponse(type, rc: rc, outJson: output)
        }
    }

    func listDatabaseCatalogsAsync(connectionId: String) async throws -> [String] {
        try await databaseRequestAsync("database.catalogs", arguments: ["id": connectionId], as: [String].self)
    }

    func listDatabaseSchemaAsync(connectionId: String, databaseName: String? = nil) async throws -> DatabaseSchema {
        try await databaseRequestAsync("database.schema", arguments: ["id": connectionId, "database_name": databaseName ?? ""], as: DatabaseSchema.self)
    }

    func listDatabaseSchema(connectionId: String) throws -> DatabaseSchema {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = connectionId.withCString { connectionIdPtr in
            orbit_db_list_schema(app, connectionIdPtr, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseSchema.self, rc: rc, outJson: outJson)
    }

    func executeDatabaseQueryAsync(connectionId: String, request: DatabaseQueryRequest, databaseName: String? = nil) async throws -> DatabaseQueryResult {
        try await databaseRequestAsync("database.query", arguments: ["id": connectionId, "database_name": databaseName ?? "", "input": try JSONSerialization.jsonObject(with: JSONEncoder().encode(request))], as: DatabaseQueryResult.self)
    }

    func executeDatabaseQuery(connectionId: String, request: DatabaseQueryRequest) throws -> DatabaseQueryResult {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(request)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = connectionId.withCString { connectionIdPtr in
            jsonString.withCString { requestPtr in
                orbit_db_execute(app, connectionIdPtr, requestPtr, &outJson)
            }
        }
        return try decodeDatabaseResponse(DatabaseQueryResult.self, rc: rc, outJson: outJson)
    }

    func exportDatabaseTable(connectionId: String, databaseName: String, table: DatabaseTableSchema, data: Bool, destination: URL) async throws {
        let pending = destination.deletingLastPathComponent().appendingPathComponent(".orbit-" + UUID().uuidString + ".sql")
        let _: Bool = try await databaseRequestAsync("database.export_table", arguments: [
            "id": connectionId, "database_name": databaseName, "namespace": table.namespace ?? "public",
            "table": table.name, "data": data, "path": pending.path
        ], as: Bool.self)
        defer { try? FileManager.default.removeItem(at: pending) }
        if FileManager.default.fileExists(atPath: destination.path) {
            _ = try FileManager.default.replaceItemAt(destination, withItemAt: pending)
        } else {
            try FileManager.default.moveItem(at: pending, to: destination)
        }
    }

    func backupDatabaseAsync(connectionId: String, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        try await databaseRequestAsync("database.backup", arguments: ["id": connectionId, "database_name": databaseName ?? ""], as: DatabaseOperationResult.self)
    }

    func backupDatabase(connectionId: String) throws -> DatabaseOperationResult {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = connectionId.withCString { connectionIdPtr in
            orbit_db_backup(app, connectionIdPtr, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseOperationResult.self, rc: rc, outJson: outJson)
    }

    func listDatabaseBackupRecordsAsync() async throws -> [DatabaseBackupRecord] {
        try await runOffThread { try self.listDatabaseBackupRecords() }
    }

    func listDatabaseBackupRecords() throws -> [DatabaseBackupRecord] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_db_list_backup_records(app, &outJson)
        return try decodeDatabaseResponse([DatabaseBackupRecord].self, rc: rc, outJson: outJson)
    }

    func restoreDatabaseAsync(request: DatabaseRestoreRequest, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        try await databaseRequestAsync("database.restore", arguments: ["database_name": databaseName ?? "", "input": try JSONSerialization.jsonObject(with: JSONEncoder().encode(request))], as: DatabaseOperationResult.self)
    }

    func restoreDatabase(request: DatabaseRestoreRequest) throws -> DatabaseOperationResult {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(request)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { requestPtr in
            orbit_db_restore(app, requestPtr, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseOperationResult.self, rc: rc, outJson: outJson)
    }

    func prepareDatabaseImportAsync(backupPath: String, targetConnectionId: String, mode: String, databaseName: String? = nil) async throws -> DatabaseImportPlan {
        try await databaseRequestAsync("database.prepare_import", arguments: ["id": targetConnectionId, "backup_path": backupPath, "mode": mode, "database_name": databaseName ?? ""], as: DatabaseImportPlan.self)
    }

    func prepareDatabaseImport(backupPath: String, targetConnectionId: String, mode: String) throws -> DatabaseImportPlan {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = backupPath.withCString { backupPathPtr in
            targetConnectionId.withCString { targetConnectionIdPtr in
                mode.withCString { modePtr in
                    orbit_db_prepare_import(app, backupPathPtr, targetConnectionIdPtr, modePtr, &outJson)
                }
            }
        }
        return try decodeDatabaseResponse(DatabaseImportPlan.self, rc: rc, outJson: outJson)
    }

    func runDatabaseImportAsync(request: DatabaseImportRequest, databaseName: String? = nil) async throws -> DatabaseOperationResult {
        try await databaseRequestAsync("database.import", arguments: ["database_name": databaseName ?? "", "input": try JSONSerialization.jsonObject(with: JSONEncoder().encode(request))], as: DatabaseOperationResult.self)
    }

    func runDatabaseImport(request: DatabaseImportRequest) throws -> DatabaseOperationResult {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(request)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { requestPtr in
            orbit_db_run_import(app, requestPtr, &outJson)
        }
        return try decodeDatabaseResponse(DatabaseOperationResult.self, rc: rc, outJson: outJson)
    }

    // MARK: - SSH

    func connectSSHAsync(serverId: String) async throws -> String {
        try await runOffThread { try self.connectSSH(serverId: serverId) }
    }

    func connectTemporarySSHAsync(input: TemporaryConnectionInput) async throws -> String {
        try await runOffThread { try self.connectTemporarySSH(input: input) }
    }

    func spawnChannelAsync(existingSessionId: String) async throws -> String {
        try await runOffThread { try self.spawnChannel(existingSessionId: existingSessionId) }
    }

    func connectSSH(serverId: String) throws -> String {
        try ensureInitialized()
        applyConnectionPreferencesUnlocked()
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        var outSessionId: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_connect_ssh(app, sidPtr, orbitDataCallback, orbitClosedCallback, selfPtr, &outSessionId)
        }
        guard rc == 0, let sessionId = outSessionId else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(sessionId) }
        return String(cString: sessionId)
    }

    func connectTemporarySSH(input: TemporaryConnectionInput) throws -> String {
        try ensureInitialized()
        applyConnectionPreferencesUnlocked()
        let jsonString = try Self.encodeJSONString(input)
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        var outSessionId: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { inputPtr in
            orbit_connect_ssh_temporary(
                app,
                inputPtr,
                orbitDataCallback,
                orbitClosedCallback,
                selfPtr,
                &outSessionId
            )
        }
        guard rc == 0, let sessionId = outSessionId else {
            if let outSessionId {
                orbit_free_string(outSessionId)
            }
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(sessionId) }
        return String(cString: sessionId)
    }

    func promoteTemporaryServerAsync(
        sessionId: String,
        input: PromoteTemporaryServerInput
    ) async throws -> Server {
        try await runOffThread {
            try self.promoteTemporaryServer(sessionId: sessionId, input: input)
        }
    }

    func promoteTemporaryServer(
        sessionId: String,
        input: PromoteTemporaryServerInput
    ) throws -> Server {
        try ensureInitialized()
        let jsonString = try Self.encodeJSONString(input)
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = sessionId.withCString { sessionIdPtr in
            jsonString.withCString { inputPtr in
                orbit_promote_temporary_server(app, sessionIdPtr, inputPtr, &outJson)
            }
        }
        return try decodeWorkspaceResponse(Server.self, rc: rc, outJson: outJson)
    }

    func lastErrorMessage() -> String? {
        guard let app = app else { return nil }
        var outError: UnsafeMutablePointer<CChar>?
        let rc = orbit_get_last_error(app, &outError)
        guard rc == 0, let error = outError else { return nil }
        defer { orbit_free_string(error) }
        let message = String(cString: error)
        return message.isEmpty ? nil : message
    }

    func spawnChannel(existingSessionId: String) throws -> String {
        try ensureInitialized()
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        var outChannelId: UnsafeMutablePointer<CChar>?
        let rc = existingSessionId.withCString { sidPtr in
            orbit_spawn_channel(app, sidPtr, orbitDataCallback, orbitClosedCallback, selfPtr, &outChannelId)
        }
        guard rc == 0, let channelId = outChannelId else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(channelId) }
        return String(cString: channelId)
    }
    
    func writeSSH(sessionId: String, data: Data) throws {
        try ensureInitialized()
        let rc = data.withUnsafeBytes { buf in
            sessionId.withCString { sidPtr in
                orbit_write_ssh(app, sidPtr, buf.baseAddress?.assumingMemoryBound(to: UInt8.self), buf.count)
            }
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func resizeSSH(sessionId: String, cols: UInt32, rows: UInt32) throws {
        try ensureInitialized()
        let rc = sessionId.withCString { sidPtr in
            orbit_resize_ssh(app, sidPtr, cols, rows)
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func disconnectSSH(sessionId: String) throws {
        try ensureInitialized()
        let rc = sessionId.withCString { sidPtr in
            orbit_disconnect_ssh(app, sidPtr)
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func disconnectSSHAsync(sessionId: String) async throws {
        try await runOffThread { try self.disconnectSSH(sessionId: sessionId) }
    }

    func shutdownPool() {
        guard let app = self.app else { return }
        orbit_shutdown_pool(app)
    }

    func getSSHTraffic(sessionId: String) throws -> (read: UInt64, written: UInt64) {
        try ensureInitialized()
        var bytesRead: UInt64 = 0
        var bytesWritten: UInt64 = 0
        let rc = sessionId.withCString { sidPtr in
            orbit_get_ssh_traffic(app, sidPtr, &bytesRead, &bytesWritten)
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
        return (bytesRead, bytesWritten)
    }

    // MARK: - SFTP

    func sftpListFull(serverId: String, path: String) throws -> [FileEntry] {
        try ensureInitialized()
        print("[OrbitBridge] sftpListFull serverId=\(serverId) path=\(path)")
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_list_full(app, sidPtr, pathPtr, &outJson)
            }
        }
        guard rc == 0, let json = outJson else {
            print("[OrbitBridge] sftpListFull FAILED rc=\(rc)")
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(json) }
        let result = try Self.decodeJSON([FileEntry].self, from: json)
        print("[OrbitBridge] sftpListFull OK path=\(path) entries=\(result.count)")
        return result
    }

    func reserveSftpTransfer() throws -> String {
        try ensureInitialized()
        var output: UnsafeMutablePointer<CChar>?
        let rc = orbit_sftp_reserve_transfer(app, &output)
        guard rc == 0, let output else { throw SftpTransferError.failed("无法创建传输任务") }
        defer { orbit_free_string(output) }
        return try Self.decodeJSON(String.self, from: output)
    }

    func cancelSftpTransfer(_ id: String) {
        guard let app else { return }
        _ = id.withCString { orbit_sftp_cancel_transfer(app, $0) }
    }

    func runSftpTransfer(_ request: SftpTransferRequest, progress: @escaping (UInt64, UInt64) -> Void) throws {
        try ensureInitialized()
        final class ProgressContext {
            let callback: (UInt64, UInt64) -> Void
            init(_ callback: @escaping (UInt64, UInt64) -> Void) { self.callback = callback }
        }
        let context = Unmanaged.passRetained(ProgressContext(progress))
        defer { context.release() }
        let json = String(decoding: try JSONEncoder().encode(request), as: UTF8.self)
        var error: UnsafeMutablePointer<CChar>?
        let rc = json.withCString {
            orbit_sftp_transfer(app, $0, { _, done, total, userdata in
                guard let userdata else { return }
                Unmanaged<ProgressContext>.fromOpaque(userdata).takeUnretainedValue().callback(done, total)
            }, context.toOpaque(), &error)
        }
        let message = error.map { String(cString: $0) }
        if let error { orbit_free_string(error) }
        switch rc {
        case 0: return
        case -5: throw SftpTransferError.conflict
        case -6: throw SftpTransferError.cancelled
        default: throw SftpTransferError.failed(message ?? "文件传输失败")
        }
    }

    func sftpDownload(serverId: String, remotePath: String, localPath: String) throws {
        try ensureInitialized()
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        let rc = serverId.withCString { sidPtr in
            remotePath.withCString { remotePtr in
                localPath.withCString { localPtr in
                    orbit_sftp_download(app, sidPtr, remotePtr, localPtr, orbitProgressCallback, selfPtr)
                }
            }
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func sftpUpload(serverId: String, localPath: String, remotePath: String) throws {
        try ensureInitialized()
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        let rc = serverId.withCString { sidPtr in
            localPath.withCString { localPtr in
                remotePath.withCString { remotePtr in
                    orbit_sftp_upload(app, sidPtr, localPtr, remotePtr, orbitProgressCallback, selfPtr)
                }
            }
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func sftpUploadWithProgress(serverId: String, localPath: String, remotePath: String, progress: @escaping (UInt64, UInt64) -> Void) throws {
        try ensureInitialized()

        class ProgressContext {
            let callback: (UInt64, UInt64) -> Void
            init(callback: @escaping (UInt64, UInt64) -> Void) { self.callback = callback }
        }
        let ctx = ProgressContext(callback: progress)
        let ctxPtr = Unmanaged.passRetained(ctx).toOpaque()

        let rc = serverId.withCString { sidPtr in
            localPath.withCString { localPtr in
                remotePath.withCString { remotePtr in
                    orbit_sftp_upload(app, sidPtr, localPtr, remotePtr, { sidPtr, transferred, total, userdata in
                        guard let userdata = userdata else { return }
                        let ctx = Unmanaged<ProgressContext>.fromOpaque(userdata).takeUnretainedValue()
                        ctx.callback(transferred, total)
                    }, ctxPtr)
                }
            }
        }
        Unmanaged<ProgressContext>.fromOpaque(ctxPtr).release()
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func runSftpPackedDirectoryUpload(serverId: String, localDir: String, remoteParentDir: String, progress: @escaping (UInt64, UInt64) -> Void) throws {
        try ensureInitialized()
        final class ProgressContext {
            let callback: (UInt64, UInt64) -> Void
            init(_ callback: @escaping (UInt64, UInt64) -> Void) { self.callback = callback }
        }
        let context = Unmanaged.passRetained(ProgressContext(progress))
        defer { context.release() }
        var error: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            localDir.withCString { localPtr in
                remoteParentDir.withCString { remotePtr in
                    orbit_sftp_upload_dir_packed(app, sidPtr, localPtr, remotePtr, { _, done, total, userdata in
                        guard let userdata else { return }
                        Unmanaged<ProgressContext>.fromOpaque(userdata).takeUnretainedValue().callback(done, total)
                    }, context.toOpaque(), &error)
                }
            }
        }
        let message = error.map { String(cString: $0) }
        if let error { orbit_free_string(error) }
        guard rc == 0 else { throw SftpTransferError.failed(message ?? "打包上传目录失败") }
    }

    func runSftpPackedDirectoryDownload(serverId: String, remoteDir: String, localParentDir: String, progress: @escaping (UInt64, UInt64) -> Void) throws {
        try ensureInitialized()
        final class ProgressContext {
            let callback: (UInt64, UInt64) -> Void
            init(_ callback: @escaping (UInt64, UInt64) -> Void) { self.callback = callback }
        }
        let context = Unmanaged.passRetained(ProgressContext(progress))
        defer { context.release() }
        var error: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            remoteDir.withCString { remotePtr in
                localParentDir.withCString { localPtr in
                    orbit_sftp_download_dir_packed(app, sidPtr, remotePtr, localPtr, { _, done, total, userdata in
                        guard let userdata else { return }
                        Unmanaged<ProgressContext>.fromOpaque(userdata).takeUnretainedValue().callback(done, total)
                    }, context.toOpaque(), &error)
                }
            }
        }
        let message = error.map { String(cString: $0) }
        if let error { orbit_free_string(error) }
        guard rc == 0 else { throw SftpTransferError.failed(message ?? "打包下载目录失败") }
    }

    func sftpReadTail(serverId: String, path: String, maxBytes: UInt64 = 256 * 1024) throws -> RemoteTextDocument {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        var outError: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_read_tail(app, sidPtr, pathPtr, maxBytes, &outJSON, &outError)
            }
        }
        let errMessage = outError.map { String(cString: $0) }
        if let outError { orbit_free_string(outError) }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, errMessage ?? lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(RemoteTextDocument.self, from: Data(String(cString: outJSON).utf8))
    }

    func sftpMkdir(serverId: String, path: String) throws {
        try ensureInitialized()
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_mkdir(app, sidPtr, pathPtr)
            }
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    func sftpRemove(serverId: String, path: String, isDir: Bool) throws {
        try ensureInitialized()
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_remove(app, sidPtr, pathPtr, isDir)
            }
        }
        guard rc == 0 else { throw OrbitError.apiError(rc) }
    }

    struct RemoteTextDocument: Codable, Equatable {
        let path: String
        let content: String
        let sha256: String
        let size: UInt64
        let permissions: UInt32?
        let mtime: UInt64?
    }

    struct SaveRemoteTextRequest: Codable, Equatable {
        let path: String
        let content: String
        let expectedSha256: String?
        let allowInPlaceFallback: Bool
    }

    enum SaveRemoteTextOutcome: Equatable {
        case saved(sha256: String, size: UInt64, mtime: UInt64?)
        case conflict(remoteSha256: String, remoteSize: UInt64, remoteMtime: UInt64?)

        private struct Wire: Decodable {
            let status: String
            let sha256: String?
            let size: UInt64?
            let mtime: UInt64?
            let remote_sha256: String?
            let remote_size: UInt64?
            let remote_mtime: UInt64?
        }

        static func decode(from data: Data) throws -> SaveRemoteTextOutcome {
            let wire = try JSONDecoder().decode(Wire.self, from: data)
            switch wire.status {
            case "saved":
                return .saved(
                    sha256: wire.sha256 ?? "",
                    size: wire.size ?? 0,
                    mtime: wire.mtime
                )
            case "conflict":
                return .conflict(
                    remoteSha256: wire.remote_sha256 ?? "",
                    remoteSize: wire.remote_size ?? 0,
                    remoteMtime: wire.remote_mtime
                )
            default:
                throw OrbitError.apiErrorWithMessage(-4, "未知保存状态: \(wire.status)")
            }
        }
    }

    func sftpReadDocument(serverId: String, path: String, maxSize: UInt64 = 2 * 1024 * 1024) throws -> RemoteTextDocument {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_read_document(app, sidPtr, pathPtr, maxSize, &outJSON)
            }
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try JSONDecoder().decode(RemoteTextDocument.self, from: data)
    }

    func sftpSaveDocument(serverId: String, request: SaveRemoteTextRequest) throws -> SaveRemoteTextOutcome {
        try ensureInitialized()
        let encoded = try JSONEncoder().encode(request)
        guard let jsonString = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码保存请求失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            jsonString.withCString { reqPtr in
                orbit_sftp_save_document(app, sidPtr, reqPtr, &outJSON)
            }
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        let data = Data(String(cString: outJSON).utf8)
        return try SaveRemoteTextOutcome.decode(from: data)
    }

    func sftpReadTextFile(serverId: String, path: String, maxSize: UInt64 = 2 * 1024 * 1024) throws -> String {
        try ensureInitialized()
        print("[OrbitBridge] sftpReadTextFile serverId=\(serverId) path=\(path) maxSize=\(maxSize)")
        var outContent: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                orbit_sftp_read_text_file(app, sidPtr, pathPtr, maxSize, &outContent)
            }
        }
        guard rc == 0, let content = outContent else {
            print("[OrbitBridge] sftpReadTextFile FAILED rc=\(rc)")
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(content) }
        let result = String(cString: content)
        print("[OrbitBridge] sftpReadTextFile OK path=\(path) contentLen=\(result.count)")
        return result
    }

    func sftpWriteTextFile(serverId: String, path: String, content: String) throws {
        try ensureInitialized()
        print("[OrbitBridge] sftpWriteTextFile serverId=\(serverId) path=\(path) contentLen=\(content.count)")
        let rc = serverId.withCString { sidPtr in
            path.withCString { pathPtr in
                content.withCString { contentPtr in
                    orbit_sftp_write_text_file(app, sidPtr, pathPtr, contentPtr)
                }
            }
        }
        if rc != 0 {
            print("[OrbitBridge] sftpWriteTextFile FAILED rc=\(rc)")
            throw OrbitError.apiError(rc)
        }
        print("[OrbitBridge] sftpWriteTextFile OK path=\(path)")
    }

    func sftpRename(serverId: String, oldPath: String, newPath: String) throws {
        try ensureInitialized()
        print("[OrbitBridge] sftpRename serverId=\(serverId) old=\(oldPath) new=\(newPath)")
        let rc = serverId.withCString { sidPtr in
            oldPath.withCString { oldPtr in
                newPath.withCString { newPtr in
                    orbit_sftp_rename(app, sidPtr, oldPtr, newPtr)
                }
            }
        }
        if rc != 0 {
            print("[OrbitBridge] sftpRename FAILED rc=\(rc)")
            throw OrbitError.apiError(rc)
        }
        print("[OrbitBridge] sftpRename OK old=\(oldPath)")
    }

    // MARK: - Monitor

    func getServerStatsAsync(serverId: String) async throws -> ServerStats {
        try await runOffThread { try self.getServerStats(serverId: serverId) }
    }

    func getServerStats(serverId: String) throws -> ServerStats {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_get_server_stats(app, sidPtr, &outJson)
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON(ServerStats.self, from: json)
    }

    func getServerHome(serverId: String) throws -> String {
        try ensureInitialized()
        var outHome: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_get_server_home(app, sidPtr, &outHome)
        }
        guard rc == 0, let home = outHome else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(home) }
        return String(cString: home)
    }

    func getServerProcessesAsync(serverId: String) async throws -> [ServerProcess] {
        try await runOffThread { try self.getServerProcesses(serverId: serverId) }
    }

    func getServerProcesses(serverId: String) throws -> [ServerProcess] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_get_server_processes(app, sidPtr, &outJson)
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON([ServerProcess].self, from: json)
    }

    func getServerPortsAsync(serverId: String) async throws -> [ListeningPortInfo] {
        try await runOffThread { try self.getServerPorts(serverId: serverId) }
    }

    func getServerPorts(serverId: String) throws -> [ListeningPortInfo] {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_get_server_ports(app, sidPtr, &outJson)
        }
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return try Self.decodeJSON([ListeningPortInfo].self, from: json)
    }

    func killServerProcessAsync(serverId: String, pid: UInt32, force: Bool) async throws {
        try await runOffThread { try self.killServerProcess(serverId: serverId, pid: pid, force: force) }
    }

    func killServerProcess(serverId: String, pid: UInt32, force: Bool) throws {
        try ensureInitialized()
        var outError: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            orbit_kill_server_process(app, sidPtr, pid, force, &outError)
        }
        let errMessage = outError.map { String(cString: $0) }
        if let outError { orbit_free_string(outError) }
        guard rc == 0 else {
            throw OrbitError.apiErrorWithMessage(rc, errMessage ?? "终止进程失败")
        }
    }

    func exportConfig(includeSecrets: Bool = false) throws -> String {
        try ensureInitialized()
        var outJson: UnsafeMutablePointer<CChar>?
        let rc = orbit_export_config_with_options(app, includeSecrets, &outJson)
        guard rc == 0, let json = outJson else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(json) }
        return String(cString: json)
    }

    func importConfig(jsonContent: String, strategy: Int32) throws -> Int32 {
        try ensureInitialized()
        var importedCount: Int32 = 0
        let rc = jsonContent.withCString { jsonPtr in
            orbit_import_config(app, jsonPtr, strategy, &importedCount)
        }
        guard rc == 0 else {
            throw OrbitError.apiError(rc)
        }
        return importedCount
    }

    @discardableResult
    func execCommand(serverId: String, command: String, timeoutMs: UInt32 = 30000) throws -> String {
        try ensureInitialized()
        var outOutput: UnsafeMutablePointer<CChar>?
        let rc = serverId.withCString { sidPtr in
            command.withCString { cmdPtr in
                orbit_exec_command(app, sidPtr, cmdPtr, timeoutMs, &outOutput)
            }
        }
        guard rc == 0, let output = outOutput else {
            throw OrbitError.apiError(rc)
        }
        defer { orbit_free_string(output) }
        return String(cString: output)
    }

    func agentExec(
        serverId: String,
        command: String,
        timeoutMs: UInt32,
        waitMs: UInt32,
        maxOutputBytes: UInt32
    ) async throws -> AgentExecResult {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = serverId.withCString { serverPtr in
                command.withCString { commandPtr in
                    orbit_agent_exec(
                        self.app,
                        serverPtr,
                        commandPtr,
                        timeoutMs,
                        waitMs,
                        maxOutputBytes,
                        &outJSON
                    )
                }
            }
            guard rc == 0, let outJSON else {
                throw OrbitError.apiError(rc)
            }
            defer { orbit_free_string(outJSON) }
            let data = Data(String(cString: outJSON).utf8)
            return try JSONDecoder().decode(AgentExecResult.self, from: data)
        }
    }

    func agentJobStatus(jobId: String) async throws -> AgentJobStatus {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = jobId.withCString { jobPtr in
                orbit_agent_job_status(self.app, jobPtr, &outJSON)
            }
            guard rc == 0, let outJSON else {
                throw OrbitError.apiError(rc)
            }
            defer { orbit_free_string(outJSON) }
            let data = Data(String(cString: outJSON).utf8)
            return try JSONDecoder().decode(AgentJobStatus.self, from: data)
        }
    }

    func agentJobOutput(jobId: String, cursor: Int?) async throws -> AgentJobOutput {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = jobId.withCString { jobPtr in
                orbit_agent_job_output(
                    self.app,
                    jobPtr,
                    UInt64(max(0, cursor ?? 0)),
                    &outJSON
                )
            }
            guard rc == 0, let outJSON else {
                throw OrbitError.apiError(rc)
            }
            defer { orbit_free_string(outJSON) }
            let data = Data(String(cString: outJSON).utf8)
            return try JSONDecoder().decode(AgentJobOutput.self, from: data)
        }
    }

    func agentJobCancel(jobId: String) async throws {
        try await runOffThread {
            try self.ensureInitialized()
            let rc = jobId.withCString { jobPtr in
                orbit_agent_job_cancel(self.app, jobPtr)
            }
            guard rc == 0 else {
                throw OrbitError.apiError(rc)
            }
        }
    }

    struct SyncEndpointConfig: Codable, Equatable {
        var provider: String
        var endpointUrl: String
        var remotePath: String
        var username: String
        var passwordOrSecret: String
        var accessKey: String
        var region: String
        var bucket: String
        var allowInsecureHttp: Bool
    }

    struct SyncHttpRequestSpec: Codable, Equatable {
        let method: String
        let url: String
        let headers: [[String]]
        let bodyB64: String?
    }

    struct SyncMergeReport: Codable, Equatable {
        let appliedUpserts: Int
        let appliedDeletes: Int
        let localNewerCount: Int
        let needsPush: Bool
        let mergedAt: String
        let warnings: [String]
    }

    struct SyncRunSummary: Equatable {
        let report: SyncMergeReport
        let pushed: Bool
        let retries: Int
        let remoteEtag: String?
    }

    private struct SyncApplyPullResult: Decodable {
        let report: SyncMergeReport
        let pushRequest: SyncHttpRequestSpec?
    }

    private final class NoRedirectDelegate: NSObject, URLSessionTaskDelegate {
        func urlSession(
            _ session: URLSession,
            task: URLSessionTask,
            willPerformHTTPRedirection response: HTTPURLResponse,
            newRequest request: URLRequest,
            completionHandler: @escaping (URLRequest?) -> Void
        ) {
            completionHandler(nil)
        }
    }

    func exportEncryptedBackup(path: String, passphrase: String) throws -> Int {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = path.withCString { pPtr in
            passphrase.withCString { passPtr in
                orbit_sync_export_backup(app, pPtr, passPtr, &outJSON)
            }
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "导出加密备份失败")
        }
        defer { orbit_free_string(outJSON) }
        struct Res: Decodable { let exportedCount: Int }
        let decoded = try JSONDecoder().decode(Res.self, from: Data(String(cString: outJSON).utf8))
        return decoded.exportedCount
    }

    func importEncryptedBackup(path: String, passphrase: String) throws -> SyncMergeReport {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = path.withCString { pPtr in
            passphrase.withCString { passPtr in
                orbit_sync_import_backup(app, pPtr, passPtr, &outJSON)
            }
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "恢复加密备份失败")
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(SyncMergeReport.self, from: Data(String(cString: outJSON).utf8))
    }

    func runRemoteSync(config: SyncEndpointConfig, passphrase: String) async throws -> SyncRunSummary {
        let session = URLSession(configuration: .ephemeral, delegate: NoRedirectDelegate(), delegateQueue: nil)
        defer { session.invalidateAndCancel() }

        var retries = 0
        for attempt in 0..<2 {
            let pullSpec = try await runOffThread { try self.syncPreparePull(config: config) }
            let (pullStatus, pullEtag, pullBody) = try await executeSyncHTTP(session: session, spec: pullSpec)
            let applyRes = try await runOffThread {
                try self.syncApplyAndPreparePush(
                    config: config,
                    passphrase: passphrase,
                    remoteStatus: pullStatus,
                    remoteBody: pullBody,
                    remoteEtag: pullEtag
                )
            }
            guard let pushSpec = applyRes.pushRequest else {
                return SyncRunSummary(report: applyRes.report, pushed: false, retries: retries, remoteEtag: pullEtag)
            }
            let (pushStatus, pushEtag, _) = try await executeSyncHTTP(session: session, spec: pushSpec)
            if (200...299).contains(pushStatus) {
                return SyncRunSummary(report: applyRes.report, pushed: true, retries: retries, remoteEtag: pushEtag ?? pullEtag)
            }
            if pushStatus == 412 && attempt == 0 {
                retries += 1
                continue
            }
            throw OrbitError.apiErrorWithMessage(-4, "上传远端加密同步包失败 (HTTP \(pushStatus))")
        }
        throw OrbitError.apiErrorWithMessage(-4, "远端同步包并发冲突，请稍后重试")
    }

    private func syncPreparePull(config: SyncEndpointConfig) throws -> SyncHttpRequestSpec {
        try ensureInitialized()
        let encoded = try JSONEncoder().encode(config)
        guard let jsonStr = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码同步配置失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = jsonStr.withCString { ptr in
            orbit_sync_prepare_pull(app, ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "构造同步拉取请求失败")
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(SyncHttpRequestSpec.self, from: Data(String(cString: outJSON).utf8))
    }

    private func syncApplyAndPreparePush(
        config: SyncEndpointConfig,
        passphrase: String,
        remoteStatus: Int,
        remoteBody: Data,
        remoteEtag: String?
    ) throws -> SyncApplyPullResult {
        try ensureInitialized()
        struct Req: Encodable {
            let config: SyncEndpointConfig
            let passphrase: String
            let remoteStatus: Int
            let remoteBodyB64: String
            let remoteEtag: String?
        }
        let encoded = try JSONEncoder().encode(Req(
            config: config,
            passphrase: passphrase,
            remoteStatus: remoteStatus,
            remoteBodyB64: remoteBody.base64EncodedString(),
            remoteEtag: remoteEtag
        ))
        guard let jsonStr = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码合并请求失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = jsonStr.withCString { ptr in
            orbit_sync_apply_and_prepare_push(app, ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage() ?? "合并同步数据失败")
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(SyncApplyPullResult.self, from: Data(String(cString: outJSON).utf8))
    }

    private func executeSyncHTTP(session: URLSession, spec: SyncHttpRequestSpec) async throws -> (Int, String?, Data) {
        guard let url = URL(string: spec.url) else {
            throw OrbitError.apiErrorWithMessage(-2, "无效的同步 URL: \(spec.url)")
        }
        var req = URLRequest(url: url)
        req.httpMethod = spec.method
        req.timeoutInterval = 30
        for pair in spec.headers where pair.count == 2 {
            req.setValue(pair[1], forHTTPHeaderField: pair[0])
        }
        if let b64 = spec.bodyB64, let bodyData = Data(base64Encoded: b64) {
            req.httpBody = bodyData
        }
        let (data, response) = try await session.data(for: req)
        guard let http = response as? HTTPURLResponse else {
            throw OrbitError.apiErrorWithMessage(-4, "无效的 HTTP 响应")
        }
        let etag = http.value(forHTTPHeaderField: "ETag")
        return (http.statusCode, etag, data)
    }

    struct TunnelRule: Codable, Equatable, Identifiable {
        let id: String
        let name: String
        let serverId: String
        let kind: String
        let bindHost: String
        let bindPort: UInt16
        let targetHost: String
        let targetPort: UInt16
        let lifecycle: String
        let createdAt: String
        let updatedAt: String
    }

    struct TunnelRuleInput: Codable, Equatable {
        let id: String?
        let name: String
        let serverId: String
        let kind: String
        let bindHost: String?
        let bindPort: UInt16
        let targetHost: String?
        let targetPort: UInt16?
        let lifecycle: String?
    }

    struct TunnelRuntimeStatus: Codable, Equatable, Identifiable {
        let id: String
        let serverId: String
        let ownerSession: String?
        let kind: String
        let bindHost: String
        let actualBindPort: UInt16
        let targetHost: String
        let targetPort: UInt16
        let lifecycle: String
        let activeConnections: Int
        let bytesIn: UInt64
        let bytesOut: UInt64
        let lastError: String?
    }

    func listTunnelRules(serverId: String? = nil) throws -> [TunnelRule] {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc: Int32
        if let serverId, !serverId.isEmpty {
            rc = serverId.withCString { sidPtr in
                orbit_tunnel_list_rules(app, sidPtr, &outJSON)
            }
        } else {
            rc = orbit_tunnel_list_rules(app, nil, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode([TunnelRule].self, from: Data(String(cString: outJSON).utf8))
    }

    func saveTunnelRule(_ input: TunnelRuleInput) throws -> TunnelRule {
        try ensureInitialized()
        let encoded = try JSONEncoder().encode(input)
        guard let jsonString = String(data: encoded, encoding: .utf8) else {
            throw OrbitError.apiErrorWithMessage(-2, "编码隧道规则失败")
        }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = jsonString.withCString { ptr in
            orbit_tunnel_save_rule(app, ptr, &outJSON)
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(TunnelRule.self, from: Data(String(cString: outJSON).utf8))
    }

    func deleteTunnelRule(id: String) throws {
        try ensureInitialized()
        let rc = id.withCString { ptr in
            orbit_tunnel_delete_rule(app, ptr)
        }
        guard rc == 0 else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
    }

    func startTunnel(ruleId: String, ownerSession: String? = nil) throws -> TunnelRuntimeStatus {
        try ensureInitialized()
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc: Int32 = ruleId.withCString { idPtr in
            if let ownerSession, !ownerSession.isEmpty {
                return ownerSession.withCString { sessPtr in
                    orbit_tunnel_start(app, idPtr, sessPtr, &outJSON)
                }
            } else {
                return orbit_tunnel_start(app, idPtr, nil, &outJSON)
            }
        }
        guard rc == 0, let outJSON else {
            throw OrbitError.apiErrorWithMessage(rc, lastErrorMessage())
        }
        defer { orbit_free_string(outJSON) }
        return try JSONDecoder().decode(TunnelRuntimeStatus.self, from: Data(String(cString: outJSON).utf8))
    }

    func stopTunnel(ruleId: String) {
        guard (try? ensureInitialized()) != nil else { return }
        _ = ruleId.withCString { ptr in
            orbit_tunnel_stop(app, ptr)
        }
    }

    @discardableResult
    func stopTunnelsForSession(_ ownerSession: String) -> Int {
        guard (try? ensureInitialized()) != nil else { return 0 }
        let count = ownerSession.withCString { ptr in
            orbit_tunnel_stop_for_session(app, ptr)
        }
        return max(0, Int(count))
    }

    func listActiveTunnels() -> [TunnelRuntimeStatus] {
        guard (try? ensureInitialized()) != nil else { return [] }
        var outJSON: UnsafeMutablePointer<CChar>?
        let rc = orbit_tunnel_list_active(app, &outJSON)
        guard rc == 0, let outJSON else { return [] }
        defer { orbit_free_string(outJSON) }
        return (try? JSONDecoder().decode([TunnelRuntimeStatus].self, from: Data(String(cString: outJSON).utf8))) ?? []
    }

    @discardableResult
    func migrateLegacyPortForwardRulesIfNeeded(defaults: UserDefaults = .standard) -> Int {
        let markerKey = "tunnelRulesMigratedV1"
        guard !defaults.bool(forKey: markerKey) else { return 0 }
        guard let data = defaults.data(forKey: "portForwardRules"),
              let legacy = try? JSONDecoder().decode([PortForwardRule].self, from: data) else {
            defaults.set(true, forKey: markerKey)
            return 0
        }
        var migrated = 0
        for rule in legacy {
            let input = TunnelRuleInput(
                id: rule.id,
                name: "本地转发 :\(rule.localPort) → \(rule.remoteHost):\(rule.remotePort)",
                serverId: rule.serverId,
                kind: "local",
                bindHost: "127.0.0.1",
                bindPort: rule.localPort,
                targetHost: rule.remoteHost,
                targetPort: rule.remotePort,
                lifecycle: "manual"
            )
            if (try? saveTunnelRule(input)) != nil {
                migrated += 1
            }
        }
        defaults.set(true, forKey: markerKey)
        return migrated
    }

    @discardableResult
    func startPortForward(forwardingId: String, serverId: String, localPort: UInt16, remoteHost: String, remotePort: UInt16) throws -> UInt16 {
        try ensureInitialized()
        var actualPort: UInt16 = 0
        let rc = forwardingId.withCString { fidPtr in
            serverId.withCString { sidPtr in
                remoteHost.withCString { rhostPtr in
                    orbit_start_port_forward(app, fidPtr, sidPtr, localPort, rhostPtr, remotePort, &actualPort)
                }
            }
        }
        guard rc == 0 else {
            throw OrbitError.apiError(rc)
        }
        return actualPort
    }

    func stopPortForward(forwardingId: String) throws {
        try ensureInitialized()
        let rc = forwardingId.withCString { fidPtr in
            orbit_stop_port_forward(app, fidPtr)
        }
        guard rc == 0 else {
            throw OrbitError.apiError(rc)
        }
    }

    @discardableResult
    func startPortForwardAsync(forwardingId: String, serverId: String, localPort: UInt16, remoteHost: String, remotePort: UInt16) async throws -> UInt16 {
        try await runOffThread { try self.startPortForward(forwardingId: forwardingId, serverId: serverId, localPort: localPort, remoteHost: remoteHost, remotePort: remotePort) }
    }

    func stopPortForwardAsync(forwardingId: String) async throws {
        try await runOffThread { try self.stopPortForward(forwardingId: forwardingId) }
    }

    private func pluginError(_ rc: Int32) -> OrbitError {
        let msg = lastErrorMessage()
        return .apiErrorWithMessage(rc, msg)
    }

    func listPlugins() async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = orbit_plugins_list(self.app, &outJSON)
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func setPluginState(pluginId: String, enabled: Bool, pinned: Bool) async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                orbit_plugins_set_state(self.app, pidPtr, enabled, pinned, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func savePluginConfig(pluginId: String, config: JSONValue, secrets: [String: String]) async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            let configStr = String(data: try JSONEncoder().encode(config), encoding: .utf8) ?? "{}"
            let secretsStr = String(data: try JSONEncoder().encode(secrets), encoding: .utf8) ?? "{}"
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                configStr.withCString { cfgPtr in
                    secretsStr.withCString { secPtr in
                        orbit_plugins_save_config(self.app, pidPtr, cfgPtr, secPtr, &outJSON)
                    }
                }
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func uninstallPlugin(_ pluginId: String) async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                orbit_plugins_uninstall(self.app, pidPtr, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func callPlugin(pluginId: String, method: String, params: [String: Any]) async throws -> PluginRpcOutcome {
        let paramsData = try JSONSerialization.data(withJSONObject: params)
        let paramsStr = String(data: paramsData, encoding: .utf8) ?? "{}"
        return try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                method.withCString { methodPtr in
                    paramsStr.withCString { paramsPtr in
                        orbit_plugins_call(self.app, pidPtr, methodPtr, paramsPtr, &outJSON)
                    }
                }
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginRpcOutcome.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func syncPluginInventory(pluginId: String) async throws -> PluginInventorySyncSummary {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                orbit_plugins_sync_inventory(self.app, pidPtr, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginInventorySyncSummary.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func pluginLogs(pluginId: String) async throws -> [String] {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = pluginId.withCString { pidPtr in
                orbit_plugins_logs(self.app, pidPtr, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode([String].self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func fetchPluginRegistry() async throws -> PluginRegistryResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = orbit_plugins_fetch_registry(self.app, &outJSON)
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginRegistryResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func installRemotePlugin(url: String, sha256: String?) async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc: Int32 = url.withCString { urlPtr in
                if let sha256, !sha256.isEmpty {
                    return sha256.withCString { shaPtr in
                        orbit_plugins_install_remote(self.app, urlPtr, shaPtr, &outJSON)
                    }
                }
                return orbit_plugins_install_remote(self.app, urlPtr, nil, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func installLocalPlugin(path: String) async throws -> PluginCatalogResponse {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = path.withCString { pathPtr in
                orbit_plugins_install_local(self.app, pathPtr, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(PluginCatalogResponse.self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func addPluginRegistrySource(name: String, url: String) async throws -> [PluginRegistrySource] {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = name.withCString { namePtr in
                url.withCString { urlPtr in
                    orbit_plugins_add_registry(self.app, namePtr, urlPtr, &outJSON)
                }
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode([PluginRegistrySource].self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func removePluginRegistrySource(url: String) async throws -> [PluginRegistrySource] {
        try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = url.withCString { urlPtr in
                orbit_plugins_remove_registry(self.app, urlPtr, &outJSON)
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode([PluginRegistrySource].self, from: Data(String(cString: outJSON).utf8))
        }
    }

    func pluginAgentRequestAsync<T: Decodable>(_ action: String, arguments: [String: Any], as type: T.Type) async throws -> T {
        let data = try JSONSerialization.data(withJSONObject: arguments)
        let json = String(decoding: data, as: UTF8.self)
        return try await runOffThread {
            try self.ensureInitialized()
            var outJSON: UnsafeMutablePointer<CChar>?
            let rc = action.withCString { actPtr in
                json.withCString { argsPtr in
                    orbit_plugins_agent_request(self.app, actPtr, argsPtr, &outJSON)
                }
            }
            guard rc == 0, let outJSON else { throw self.pluginError(rc) }
            defer { orbit_free_string(outJSON) }
            return try JSONDecoder().decode(type, from: Data(String(cString: outJSON).utf8))
        }
    }
}

extension OrbitBridge: ServerWorkspaceBridge {}

enum OrbitError: LocalizedError {
    case notInitialized
    case initializationFailed
    case apiError(Int32)
    case apiErrorWithMessage(Int32, String?)

    var errorDescription: String? {
        switch self {
        case .notInitialized: return "OrbitApp not initialized"
        case .initializationFailed: return "Failed to initialize OrbitApp"
        case .apiError(let rc): return "API error: code \(rc)"
        case .apiErrorWithMessage(let rc, let message):
            if let message, !message.isEmpty {
                return message
            }
            return "API error: code \(rc)"
        }
    }
}
