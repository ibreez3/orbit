import AgentKit
import Foundation

final class AgentGateway {
    static let shared = AgentGateway()

    private struct PendingAdmission {
        var status: AgentApprovalState
        var session: AgentSessionCredential?
        var error: AgentErrorBody?
    }

    private struct PendingWrite {
        let sessionId: String
        var status: AgentApprovalState
        var error: AgentErrorBody?
    }

    private enum WriteApprovalOutcome {
        case approved
        case pending(requestId: String)
        case denied(AgentErrorBody)
    }

    private let lock = NSLock()
    let sessions: AgentSessionStore
    private let approvalWait: TimeInterval
    private let socketPath: String
    private var execService: AgentCommandExecuting?
    private var approval: AgentApprovalPresenting?
    private var audit: AgentAuditRecording?
    private var shellManager: AgentShellManaging?
    private var socketServer: AgentSocketServer?
    private var pendingAdmissions: [String: PendingAdmission] = [:]
    private var pendingWrites: [String: PendingWrite] = [:]
    private var oneTimePluginGrants: [String: Set<String>] = [:]
    private var jobOwners: [String: String] = [:]
    private var jobServers: [String: String] = [:]
    private var disabledServers: Set<String> = []
    private var serverGenerations: [String: UInt64] = [:]
    private var gatewayGeneration: UInt64 = 0

    private init() {
        self.sessions = AgentSessionStore()
        self.approvalWait = 5
        self.socketPath = AgentPaths.socketPath
    }

    init(
        execService: AgentCommandExecuting,
        approval: AgentApprovalPresenting,
        sessions: AgentSessionStore = AgentSessionStore(),
        audit: AgentAuditRecording,
        approvalWait: TimeInterval = 5,
        socketPath: String = AgentPaths.socketPath,
        shellManager: AgentShellManaging? = nil
    ) {
        self.execService = execService
        self.approval = approval
        self.sessions = sessions
        self.audit = audit
        self.approvalWait = approvalWait
        self.socketPath = socketPath
        self.shellManager = shellManager
    }

    func configure(
        execService: AgentCommandExecuting,
        approval: AgentApprovalPresenting,
        audit: AgentAuditRecording,
        shellManager: AgentShellManaging? = nil
    ) {
        lock.lock()
        self.execService = execService
        self.approval = approval
        self.audit = audit
        let previous = self.shellManager
        let manager = shellManager
            ?? previous
            ?? AgentShellManager(transport: OrbitBridge.shared, sessions: sessions)
        self.shellManager = manager
        lock.unlock()
        if let previous, previous !== manager {
            Task { await previous.closeAll() }
        }
    }

    static func shouldAutoStart(
        environment: [String: String] = ProcessInfo.processInfo.environment,
        enabled: Bool
    ) -> Bool {
        guard enabled else { return false }
        if environment["XCTestConfigurationFilePath"] != nil {
            let hasOverride = !(environment["HOSTWREN_AGENT_SUPPORT_DIR"] ?? "").isEmpty
                || !(environment["ORBIT_AGENT_SUPPORT_DIR"] ?? "").isEmpty
            return hasOverride
        }
        return true
    }

    var isRunning: Bool {
        lock.lock()
        defer { lock.unlock() }
        return socketServer != nil
    }

    var isSocketHealthy: Bool {
        lock.lock()
        let server = socketServer
        lock.unlock()
        return server?.isSocketHealthy ?? false
    }

    var hasActiveSessions: Bool {
        sessions.hasActiveSessions
    }

    var activeSessions: [AgentActiveSession] {
        sessions.activeSessions()
    }

    func start() throws {
        lock.lock()
        if socketServer != nil {
            lock.unlock()
            return
        }
        guard execService != nil, approval != nil, audit != nil else {
            lock.unlock()
            throw AgentGatewayError.notConfigured
        }
        lock.unlock()

        if socketPath == AgentPaths.socketPath {
            try AgentPaths.ensureSupportDirectory()
        }
        let server = AgentSocketServer(socketPath: socketPath)
        server.onRequest = { [weak self] request, respond in
            guard let self else { return }
            Task {
                respond(await self.handle(request))
            }
        }
        try server.start()
        lock.lock()
        socketServer = server
        gatewayGeneration &+= 1
        lock.unlock()
    }

    func stop() {
        lock.lock()
        gatewayGeneration &+= 1
        let server = socketServer
        let exec = execService
        let shells = shellManager
        let jobs = Array(jobOwners.keys)
        socketServer = nil
        pendingAdmissions.removeAll()
        pendingWrites.removeAll()
        oneTimePluginGrants.removeAll()
        jobOwners.removeAll()
        jobServers.removeAll()
        lock.unlock()
        server?.stop()
        sessions.revokeAll()
        cancelJobs(jobs, using: exec)
        Task { await shells?.closeAll() }
    }

    func restart() throws {
        stop()
        try start()
    }

    func applyServerExposureChange(serverId: String, enabled: Bool) {
        applyServerExposureChange(serverIds: [serverId], enabled: enabled)
    }

    func applyServerExposureChange(serverIds: [String], enabled: Bool) {
        let uniqueIds = Set(serverIds)
        guard !uniqueIds.isEmpty else { return }
        lock.lock()
        for serverId in uniqueIds {
            if enabled {
                disabledServers.remove(serverId)
            } else {
                disabledServers.insert(serverId)
            }
            serverGenerations[serverId, default: 0] &+= 1
        }
        let exec = execService
        let shells = shellManager
        let jobs = jobServers
            .filter { uniqueIds.contains($0.value) }
            .map(\.key)
        for jobId in jobs {
            jobOwners.removeValue(forKey: jobId)
            jobServers.removeValue(forKey: jobId)
        }
        lock.unlock()

        for serverId in uniqueIds {
            sessions.revokeServer(serverId: serverId)
        }
        if !enabled {
            cancelJobs(jobs, using: exec)
            for serverId in uniqueIds {
                Task { await shells?.closeAll(serverId: serverId) }
            }
        }
    }

    func revokeSession(_ sessionId: String) {
        lock.lock()
        let exec = execService
        let shells = shellManager
        oneTimePluginGrants.removeValue(forKey: sessionId)
        let jobs = jobOwners
            .filter { $0.value == sessionId }
            .map(\.key)
        for jobId in jobs {
            jobOwners.removeValue(forKey: jobId)
            jobServers.removeValue(forKey: jobId)
        }
        lock.unlock()
        sessions.revoke(sessionId: sessionId)
        cancelJobs(jobs, using: exec)
        Task { await shells?.closeAll(sessionId: sessionId) }
    }

    private func cancelJobs(_ jobs: [String], using exec: AgentCommandExecuting?) {
        guard let exec, !jobs.isEmpty else { return }
        Task {
            for jobId in jobs {
                try? await exec.jobCancel(jobId: jobId)
            }
        }
    }

    func applyPluginTargetPolicyChange(pluginId: String, targetId: String, allowWrite: Bool) {
        let grantKey = "plugin:\(pluginId):\(targetId)"
        if !allowWrite {
            sessions.revokeServer(serverId: grantKey)
            lock.lock()
            oneTimePluginGrants.removeAll()
            lock.unlock()
        }
    }

    func handle(_ request: AgentRequest) async -> AgentResponse {
        switch request.op {
        case .hello:
            return await handleHello(request)
        case .admissionStatus:
            return handleAdmissionStatus(request)
        case .listTools:
            return await handleListTools(request)
        case .call:
            return await handleCall(request)
        case .ping:
            return ok(request.id, .object([
                "alive": .bool(true),
                "sessionExpired": .bool(false)
            ]))
        case .revoke:
            return handleRevoke(request)
        }
    }

    private func handleListTools(_ request: AgentRequest) async -> AgentResponse {
        guard isRunning else {
            return ok(request.id, .object(["tools": .array([])]))
        }
        do {
            let response = try await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_mcp_tools",
                arguments: [:],
                as: PluginAgentMcpToolsResponse.self
            )
            let encoded = try AgentJSONValue.encoding(response.tools.map {
                MCPToolDefinition(
                    name: $0.name,
                    description: $0.description,
                    inputSchema: (try? AgentJSONValue.encoding($0.inputSchema)) ?? .object([:])
                )
            })
            return ok(request.id, .object(["tools": encoded]))
        } catch {
            return ok(request.id, .object(["tools": .array([])]))
        }
    }

    private func handleHello(_ request: AgentRequest) async -> AgentResponse {
        let args = request.args?.objectValue ?? [:]
        let agentName = args["clientName"]?.stringValue?.trimmingCharacters(in: .whitespacesAndNewlines)
        let name = (agentName?.isEmpty == false ? agentName! : "Unknown Agent")
        let clientVersion = args["clientVersion"]?.stringValue ?? ""
        let bridgeVersion = args["bridgeVersion"]?.stringValue ?? ""
        let parentPath = args["parentPath"]?.stringValue ?? ""
        let parentPid = AgentNumeric.int32(args["parentPid"]?.numberValue, default: 0)
        let requestId = UUID().uuidString
        let admission = AgentAdmissionRequest(
            requestId: requestId,
            agentName: name,
            clientVersion: clientVersion,
            parentPath: parentPath,
            parentPid: parentPid
        )

        lock.lock()
        guard let approval else {
            lock.unlock()
            return errorResponse(request.id, .orbitUnavailable, "Hostwren agent gateway is not configured")
        }
        pendingAdmissions[requestId] = PendingAdmission(status: .pending)
        let generation = gatewayGeneration
        lock.unlock()

        Task { [weak self] in
            guard let self else { return }
            let approved = await approval.requestAdmission(admission)
            guard self.isCurrentGeneration(generation) else {
                let body = AgentErrorBody(
                    code: .admissionDenied,
                    message: "Hostwren stopped the agent gateway before approval completed"
                )
                self.setAdmission(
                    requestId,
                    status: .denied,
                    session: nil,
                    error: body
                )
                self.record(AgentAuditEvent(
                    type: "agent.admission.denied",
                    agent: name,
                    result: "denied"
                ))
                return
            }
            if approved {
                let credential = self.sessions.createSession(agentName: name)
                self.setAdmission(
                    requestId,
                    status: .approved,
                    session: credential,
                    error: nil
                )
                self.record(AgentAuditEvent(
                    type: "agent.admission.approved",
                    sessionId: credential.sessionId,
                    agent: name,
                    result: "approved"
                ))
            } else {
                let body = AgentErrorBody(
                    code: .admissionDenied,
                    message: "The user denied the agent connection"
                )
                self.setAdmission(
                    requestId,
                    status: .denied,
                    session: nil,
                    error: body
                )
                self.record(AgentAuditEvent(
                    type: "agent.admission.denied",
                    agent: name,
                    result: "denied"
                ))
            }
        }

        let deadline = Date().addingTimeInterval(approvalWait)
        while Date() < deadline {
            if let snapshot = admissionSnapshot(requestId), snapshot.status != .pending {
                return admissionResponse(request.id, requestId: requestId, snapshot: snapshot)
            }
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        return pendingAdmissionResponse(request.id, requestId: requestId)
    }

    private func handleAdmissionStatus(_ request: AgentRequest) -> AgentResponse {
        let requestId = request.args?.objectValue?["requestId"]?.stringValue
        guard let requestId, let snapshot = admissionSnapshot(requestId) else {
            return errorResponse(request.id, .invalidRequest, "Unknown admission request")
        }
        return admissionResponse(request.id, requestId: requestId, snapshot: snapshot)
    }

    private func admissionResponse(
        _ responseId: String,
        requestId: String,
        snapshot: PendingAdmission
    ) -> AgentResponse {
        switch snapshot.status {
        case .pending:
            return pendingAdmissionResponse(responseId, requestId: requestId)
        case .approved:
            guard let session = snapshot.session else {
                return errorResponse(responseId, .admissionDenied, "Missing session credential")
            }
            return ok(responseId, .object([
                "status": .string("approved"),
                "sessionId": .string(session.sessionId),
                "token": .string(session.token)
            ]))
        case .denied, .expired:
            let body = snapshot.error ?? AgentErrorBody(
                code: .admissionDenied,
                message: "The user denied the agent connection"
            )
            return AgentResponse(id: responseId, ok: false, result: nil, error: body)
        }
    }

    private func pendingAdmissionResponse(_ responseId: String, requestId: String) -> AgentResponse {
        ok(responseId, .object([
            "status": .string("pending_approval"),
            "requestId": .string(requestId)
        ]))
    }

    private func handleCall(_ request: AgentRequest) async -> AgentResponse {
        guard let sessionId = request.sessionId,
              let token = request.token else {
            return errorResponse(request.id, .unauthorized, "Missing agent token")
        }
        guard let tool = request.tool else {
            return errorResponse(request.id, .invalidRequest, "Missing agent tool")
        }
        let credential = AgentSessionCredential(sessionId: sessionId, token: token)
        switch sessions.validate(credential) {
        case .valid:
            break
        case .unauthorized:
            return errorResponse(request.id, .unauthorized, "Invalid agent session token")
        case .expired:
            let shells = currentShellManager()
            lock.lock()
            let exec = execService
            let jobs = jobOwners
                .filter { $0.value == sessionId }
                .map(\.key)
            for jobId in jobs {
                jobOwners.removeValue(forKey: jobId)
                jobServers.removeValue(forKey: jobId)
            }
            lock.unlock()
            cancelJobs(jobs, using: exec)
            Task { await shells?.closeAll(sessionId: sessionId) }
            return errorResponse(request.id, .sessionExpired, "The agent session expired")
        }
        sessions.touch(sessionId)

        guard let execService else {
            return errorResponse(request.id, .orbitUnavailable, "Hostwren agent gateway is not configured")
        }

        switch tool {
        case AgentToolName.dbList, AgentToolName.dbSchema, AgentToolName.dbQuery:
            return await handleDatabase(request, tool: tool, credential: credential)
        case AgentToolName.listServers:
            do {
                lock.lock()
                let disabled = disabledServers
                lock.unlock()
                let servers = execService.listServers().filter { !disabled.contains($0.id) }
                let value = try AgentJSONValue.encoding(servers)
                record(AgentAuditEvent(
                    type: "agent.tool.call",
                    sessionId: sessionId,
                    tool: tool,
                    result: "ok"
                ))
                return ok(request.id, .object(["servers": value]))
            } catch {
                return errorResponse(request.id, .invalidRequest, error.localizedDescription)
            }
        case AgentToolName.exec:
            return await handleExec(request, execService: execService, sessionId: sessionId)
        case AgentToolName.shellOpen:
            return await handleShellOpen(request, execService: execService, sessionId: sessionId)
        case AgentToolName.shellExec:
            return await handleShellExec(request, sessionId: sessionId)
        case AgentToolName.shellClose:
            return await handleShellClose(request, sessionId: sessionId)
        case AgentToolName.approvalStatus:
            return handleWriteApprovalStatus(request, sessionId: sessionId)
        case AgentToolName.jobStatus:
            return await handleJobStatus(request, execService: execService, sessionId: sessionId)
        case AgentToolName.jobOutput:
            return await handleJobOutput(request, execService: execService, sessionId: sessionId)
        case AgentToolName.jobCancel:
            return await handleJobCancel(request, execService: execService, sessionId: sessionId)
        default:
            return await handlePluginTool(request, tool: tool, credential: credential)
        }
    }

    private func handlePluginTool(
        _ request: AgentRequest,
        tool: String,
        credential: AgentSessionCredential
    ) async -> AgentResponse {
        let sessionId = credential.sessionId
        let rawArgs = (request.args?.jsonString?.data(using: .utf8))
            .flatMap { try? JSONSerialization.jsonObject(with: $0) as? [String: Any] } ?? [:]
        let evaluation: PluginAgentEvaluationResponse
        do {
            evaluation = try await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_evaluate_call",
                arguments: ["tool": tool, "args": rawArgs],
                as: PluginAgentEvaluationResponse.self
            )
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
        guard evaluation.matched else {
            return errorResponse(request.id, .invalidRequest, "Unsupported agent tool: \(tool)")
        }
        guard evaluation.allowed == true, let detail = evaluation.evaluation else {
            let codeRaw = evaluation.code ?? "invalid_request"
            let message = evaluation.message ?? "Plugin tool call denied by policy"
            record(AgentAuditEvent(
                type: "agent.plugin.denied",
                sessionId: sessionId,
                agent: sessions.agentName(sessionId: sessionId),
                tool: tool,
                command: "\(codeRaw): \(message)",
                result: "denied"
            ))
            let mappedCode: AgentErrorCode
            switch codeRaw {
            case "target_not_exposed":
                mappedCode = .serverNotExposed
            case "read_only_policy", "tool_disabled", "resource_denied", "namespace_out_of_scope":
                mappedCode = .writeDenied
            default:
                mappedCode = .invalidRequest
            }
            return errorResponse(request.id, mappedCode, message)
        }

        let generation = currentGeneration()
        if detail.approval == "sessionWrite" && !sessions.hasWriteGrant(sessionId: sessionId, serverId: detail.grantKey) {
            switch await requestPluginApproval(sessionId: sessionId, detail: detail, highRisk: false, generation: generation) {
            case .approved:
                break
            case .pending(let requestId):
                return ok(request.id, .object([
                    "status": .string("pending_approval"),
                    "requestId": .string(requestId),
                    "message": .string("Approve this plugin write action in Hostwren, then retry the same call.")
                ]))
            case .denied(let error):
                return AgentResponse(id: request.id, ok: false, result: nil, error: error)
            }
        } else if detail.approval == "perCallHighRisk" && !consumeOneTimePluginGrant(sessionId: sessionId, fingerprint: detail.fingerprint) {
            switch await requestPluginApproval(sessionId: sessionId, detail: detail, highRisk: true, generation: generation) {
            case .approved:
                break
            case .pending(let requestId):
                return ok(request.id, .object([
                    "status": .string("pending_approval"),
                    "requestId": .string(requestId),
                    "message": .string("Approve this high-risk action in Hostwren (one-time only), then retry the same call.")
                ]))
            case .denied(let error):
                return AgentResponse(id: request.id, ok: false, result: nil, error: error)
            }
        }

        guard isCurrentGeneration(generation), sessions.validate(credential) == .valid else {
            return errorResponse(request.id, .sessionExpired, "The agent session ended")
        }

        do {
            let execution = try await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_execute_call",
                arguments: ["tool": tool, "args": rawArgs],
                as: PluginAgentExecutionResponse.self
            )
            let count = (execution.redactionCount ?? 0) > 0 ? execution.redactionCount : nil
            record(AgentAuditEvent(
                type: "agent.plugin",
                sessionId: sessionId,
                agent: sessions.agentName(sessionId: sessionId),
                serverId: execution.targetId ?? detail.targetId,
                tool: tool,
                command: execution.summary ?? detail.summary,
                mode: execution.mode ?? detail.mode,
                result: "ok",
                redactionCount: count
            ))
            let resultValue = (try? AgentJSONValue.encoding(execution.result)) ?? .object([:])
            return ok(request.id, resultValue)
        } catch {
            record(AgentAuditEvent(
                type: "agent.plugin",
                sessionId: sessionId,
                agent: sessions.agentName(sessionId: sessionId),
                serverId: detail.targetId,
                tool: tool,
                command: detail.summary,
                mode: detail.mode,
                result: "failed"
            ))
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func consumeOneTimePluginGrant(sessionId: String, fingerprint: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        guard var grants = oneTimePluginGrants[sessionId], grants.remove(fingerprint) != nil else {
            return false
        }
        oneTimePluginGrants[sessionId] = grants
        return true
    }

    private func storeOneTimePluginGrant(sessionId: String, fingerprint: String) {
        lock.lock()
        oneTimePluginGrants[sessionId, default: []].insert(fingerprint)
        lock.unlock()
    }

    private func requestPluginApproval(
        sessionId: String,
        detail: PluginAgentEvaluationDetail,
        highRisk: Bool,
        generation: UInt64
    ) async -> WriteApprovalOutcome {
        let requestId = UUID().uuidString
        lock.lock()
        guard let approval else {
            lock.unlock()
            return .denied(AgentErrorBody(
                code: .orbitUnavailable,
                message: "Hostwren agent gateway is not configured"
            ))
        }
        pendingWrites[requestId] = PendingWrite(sessionId: sessionId, status: .pending, error: nil)
        lock.unlock()

        let agentName = sessions.agentName(sessionId: sessionId) ?? "AI Agent"
        let writeRequest = AgentWriteRequest(
            requestId: requestId,
            agentName: agentName,
            serverId: detail.grantKey,
            serverName: detail.targetName,
            command: detail.summary,
            highRisk: highRisk,
            targetLabel: detail.targetName
        )
        Task { [weak self] in
            guard let self else { return }
            let approved = await approval.requestWrite(writeRequest)
            let status = try? await OrbitBridge.shared.pluginAgentRequestAsync(
                "plugins.agent_is_target_exposed",
                arguments: ["pluginId": detail.pluginId, "targetId": detail.targetId],
                as: PluginAgentExposureStatus.self
            )
            let stillAllowed = self.isCurrentGeneration(generation)
                && self.sessions.agentName(sessionId: sessionId) != nil
                && (status?.exposed == true)
                && (status?.allowWrite == true)
            guard stillAllowed else {
                let body = AgentErrorBody(
                    code: .writeDenied,
                    message: "Plugin target policy changed before approval completed"
                )
                self.setWriteApproval(requestId, status: .denied, error: body)
                self.record(AgentAuditEvent(
                    type: "agent.plugin.denied",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: detail.targetId,
                    tool: detail.mcpName,
                    command: detail.summary,
                    result: "denied"
                ))
                return
            }
            if approved {
                if !highRisk {
                    self.sessions.grantWrite(sessionId: sessionId, serverId: detail.grantKey)
                }
                self.setWriteApproval(requestId, status: .approved, error: nil)
                self.record(AgentAuditEvent(
                    type: highRisk ? "agent.plugin.high_risk_approved" : "agent.plugin.write_granted",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: detail.targetId,
                    tool: detail.mcpName,
                    command: detail.summary,
                    result: "approved"
                ))
            } else {
                let body = AgentErrorBody(
                    code: .writeDenied,
                    message: "The user denied the plugin operation"
                )
                self.setWriteApproval(requestId, status: .denied, error: body)
                self.record(AgentAuditEvent(
                    type: "agent.plugin.denied",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: detail.targetId,
                    tool: detail.mcpName,
                    command: detail.summary,
                    result: "denied"
                ))
            }
        }

        let deadline = Date().addingTimeInterval(approvalWait)
        while Date() < deadline {
            if let snapshot = writeApprovalSnapshot(requestId), snapshot.status != .pending {
                switch snapshot.status {
                case .approved:
                    return .approved
                case .denied, .expired:
                    return .denied(snapshot.error ?? AgentErrorBody(
                        code: .writeDenied,
                        message: "The user denied the plugin operation"
                    ))
                case .pending:
                    break
                }
            }
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        if highRisk {
            let fp = detail.fingerprint
            Task { [weak self] in
                let lateDeadline = Date().addingTimeInterval(130)
                while Date() < lateDeadline {
                    if let snapshot = self?.writeApprovalSnapshot(requestId), snapshot.status != .pending {
                        if snapshot.status == .approved {
                            self?.storeOneTimePluginGrant(sessionId: sessionId, fingerprint: fp)
                        }
                        break
                    }
                    try? await Task.sleep(nanoseconds: 50_000_000)
                }
            }
        }
        return .pending(requestId: requestId)
    }

    private struct DatabaseSummary: Codable {
        let id: String
        let name: String
        let engine: String
        let database: String
    }

    private func handleDatabase(_ request: AgentRequest, tool: String, credential: AgentSessionCredential) async -> AgentResponse {
        let sessionId = credential.sessionId
        let bridge = OrbitBridge.shared
        let exposure = AgentExposureStore.shared
        let args = request.args?.objectValue ?? [:]
        let db = args["db"]?.stringValue ?? ""
        var target: String?
        var outcome = "failed"
        var redactionCount: Int?
        defer {
            record(AgentAuditEvent(type: "agent.database", sessionId: sessionId,
                                   agent: sessions.agentName(sessionId: sessionId), tool: tool,
                                   command: target, mode: "read", result: outcome,
                                   redactionCount: redactionCount))
        }
        do {
            if tool != AgentToolName.dbList && !exposure.isEnabled(databaseId: db) {
                return errorResponse(request.id, .databaseAccessDenied, "This agent does not have access to this database connection.")
            }
            let connections = try await bridge.databaseRequestAsync("database.agent_list", arguments: [:], as: [DatabaseSummary].self)
            if tool == AgentToolName.dbList {
                let items = connections.filter { exposure.isEnabled(databaseId: $0.id) }
                outcome = "ok"
                return ok(request.id, .object(["connections": try .encoding(items)]))
            }
            guard let connection = connections.first(where: { $0.id == db }), exposure.isEnabled(databaseId: db) else {
                return errorResponse(request.id, .databaseAccessDenied, "This agent does not have access to this database connection.")
            }
            target = connection.name
            let catalog = args["catalog"]?.stringValue
            let result: AgentJSONValue
            if tool == AgentToolName.dbSchema {
                if connection.engine == "mysql", connection.database.isEmpty, catalog == nil {
                    let catalogs = try await bridge.listDatabaseCatalogsAsync(connectionId: db)
                    result = .object(["catalogs": try .encoding(catalogs)])
                } else {
                    let schema = try await bridge.databaseRequestAsync("database.agent_schema", arguments: [
                        "id": db, "database_name": catalog ?? ""
                    ], as: DatabaseSchema.self)
                    if let table = args["table"]?.stringValue {
                        let matches = schema.tables.filter { $0.id == table || $0.name == table }
                        guard matches.count == 1, let match = matches.first else {
                            return errorResponse(request.id, .invalidRequest, "Unknown or ambiguous table. Use its listed id.")
                        }
                        result = try .encoding(match)
                    } else {
                        result = .object(["tables": .array(schema.tables.map {
                            .object(["id": .string($0.id), "name": .string($0.displayName)])
                        })])
                    }
                }
            } else {
                guard let sql = args["sql"]?.stringValue, !sql.isEmpty else {
                    return errorResponse(request.id, .invalidRequest, "Expected a read-only SQL query")
                }
                let redactSecrets = UserDefaults.standard.object(forKey: "agentRedactSecrets") as? Bool ?? true
                result = try await bridge.databaseRequestAsync("database.agent_query", arguments: [
                    "id": db, "database_name": catalog ?? "", "sql": sql, "redact_secrets": redactSecrets
                ], as: AgentJSONValue.self)
                if let count = result.objectValue?["redactionCount"]?.numberValue {
                    redactionCount = Int(count)
                }
            }
            guard sessions.validate(credential) == .valid else {
                return errorResponse(request.id, .sessionExpired, "The agent session ended")
            }
            guard exposure.isEnabled(databaseId: db) else {
                return errorResponse(request.id, .databaseAccessDenied, "This agent does not have access to this database connection.")
            }
            outcome = "ok"
            return ok(request.id, result)
        } catch {
            return errorResponse(request.id, .invalidRequest, "Database request failed. Check the connection, catalog, and read-only SQL.")
        }
    }

    private func handleExec(
        _ request: AgentRequest,
        execService: AgentCommandExecuting,
        sessionId: String
    ) async -> AgentResponse {
        guard let parsed = parseExecRequest(request.args) else {
            return errorResponse(request.id, .invalidRequest, "Invalid orbit_exec arguments")
        }

        let server: AgentServerSummary
        switch resolveServer(parsed.serverQuery, execService: execService) {
        case .success(let resolved):
            server = resolved
        case .failure(let error):
            return AgentResponse(id: request.id, ok: false, result: nil, error: error)
        }

        if isServerDisabled(server.id) {
            return errorResponse(request.id, .serverNotExposed, "Server is not exposed to AI agents")
        }
        let generation = currentGeneration()
        let serverGeneration = currentServerGeneration(server.id)

        var requiresWrite = parsed.mode == .write
        var escalated = false
        if case .requireWrite = AgentCommandGuard.evaluate(
            command: parsed.command,
            declaredMode: parsed.mode
        ) {
            requiresWrite = true
            escalated = parsed.mode == .read
        }

        if requiresWrite && !sessions.hasWriteGrant(sessionId: sessionId, serverId: server.id) {
            switch await requestWriteApproval(
                sessionId: sessionId,
                server: server,
                command: parsed.command
            ) {
            case .approved:
                break
            case .pending(let requestId):
                return ok(request.id, .object([
                    "status": .string("pending_approval"),
                    "requestId": .string(requestId),
                    "message": .string("Approve the write operation in Hostwren, then retry the same call.")
                ]))
            case .denied(let error):
                return AgentResponse(id: request.id, ok: false, result: nil, error: error)
            }
        }

        guard isCurrentGeneration(generation),
              isCurrentServerGeneration(serverGeneration, serverId: server.id),
              !isServerDisabled(server.id) else {
            let code: AgentErrorCode = isCurrentGeneration(generation)
                ? .serverNotExposed
                : .orbitUnavailable
            return errorResponse(
                request.id,
                code,
                "The server is no longer available to AI agents"
            )
        }

        var execRequest = parsed
        execRequest.sessionId = sessionId
        execRequest.escalated = escalated
        do {
            let result = try await execService.exec(execRequest)
            let allowed: Bool
            lock.lock()
            allowed = gatewayGeneration == generation
                && serverGenerations[server.id, default: 0] == serverGeneration
                && !disabledServers.contains(server.id)
            if allowed, let jobId = result.jobId {
                jobOwners[jobId] = sessionId
                jobServers[jobId] = server.id
            }
            lock.unlock()

            guard allowed else {
                if let jobId = result.jobId {
                    try? await execService.jobCancel(jobId: jobId)
                }
                let code: AgentErrorCode = isCurrentGeneration(generation)
                    ? .serverNotExposed
                    : .orbitUnavailable
                return errorResponse(
                    request.id,
                    code,
                    "The server is no longer available to AI agents"
                )
            }
            if let jobId = result.jobId, result.status == .running {
                sessions.markJobActive(sessionId: sessionId, jobId: jobId)
            }
            record(AgentAuditEvent(
                type: "agent.tool.call",
                sessionId: sessionId,
                serverId: result.serverId,
                tool: AgentToolName.exec,
                command: parsed.command,
                mode: result.mode.rawValue,
                exitCode: result.exitCode,
                durationMs: result.durationMs,
                stdoutBytes: result.stdoutBytes,
                stderrBytes: result.stderrBytes,
                result: result.escalated ? "escalated" : result.status.rawValue,
                redactionCount: result.redactionCount
            ))
            let value = try AgentJSONValue.encoding(result)
            return ok(request.id, value)
        } catch let serviceError as AgentServiceError {
            return errorResponse(request.id, serviceError.code, serviceError.message)
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func handleShellOpen(
        _ request: AgentRequest,
        execService: AgentCommandExecuting,
        sessionId: String
    ) async -> AgentResponse {
        guard let manager = currentShellManager() else {
            return errorResponse(request.id, .orbitUnavailable, "Hostwren agent gateway is not configured")
        }
        guard let serverQuery = request.args?.objectValue?["server"]?.stringValue,
              !serverQuery.isEmpty else {
            return errorResponse(request.id, .invalidRequest, "orbit_shell_open requires a server")
        }

        let server: AgentServerSummary
        switch resolveServer(serverQuery, execService: execService) {
        case .success(let resolved):
            server = resolved
        case .failure(let error):
            return AgentResponse(id: request.id, ok: false, result: nil, error: error)
        }
        if isServerDisabled(server.id) {
            return errorResponse(request.id, .serverNotExposed, "Server is not exposed to AI agents")
        }
        let generation = currentGeneration()
        let serverGeneration = currentServerGeneration(server.id)

        if !sessions.hasWriteGrant(sessionId: sessionId, serverId: server.id) {
            switch await requestWriteApproval(
                sessionId: sessionId,
                server: server,
                command: "open shell"
            ) {
            case .approved:
                break
            case .pending(let requestId):
                return ok(request.id, .object([
                    "status": .string("pending_approval"),
                    "requestId": .string(requestId),
                    "message": .string("Approve shell access in Hostwren, then retry the same call.")
                ]))
            case .denied(let error):
                return AgentResponse(id: request.id, ok: false, result: nil, error: error)
            }
        }

        guard isCurrentGeneration(generation),
              isCurrentServerGeneration(serverGeneration, serverId: server.id),
              !isServerDisabled(server.id),
              isServerExposed(server.id) else {
            let code: AgentErrorCode = isCurrentGeneration(generation)
                ? .serverNotExposed
                : .orbitUnavailable
            return errorResponse(
                request.id,
                code,
                "The server is no longer available to AI agents"
            )
        }

        do {
            let shellId = try await manager.open(serverId: server.id, sessionId: sessionId)
            guard isCurrentGeneration(generation),
                  isCurrentServerGeneration(serverGeneration, serverId: server.id),
                  !isServerDisabled(server.id),
                  isServerExposed(server.id) else {
                await manager.close(shellId: shellId)
                let code: AgentErrorCode = isCurrentGeneration(generation)
                    ? .serverNotExposed
                    : .orbitUnavailable
                return errorResponse(
                    request.id,
                    code,
                    "The server is no longer available to AI agents"
                )
            }
            record(AgentAuditEvent(
                type: "agent.shell.opened",
                sessionId: sessionId,
                agent: sessions.agentName(sessionId: sessionId),
                serverId: server.id,
                command: "open shell",
                mode: "write",
                result: "opened"
            ))
            return ok(request.id, .object([
                "shellId": .string(shellId),
                "serverId": .string(server.id),
                "serverName": .string(server.name)
            ]))
        } catch let shellError as AgentShellError {
            return errorResponse(request.id, shellError.code, shellError.errorDescription ?? "Shell error")
        } catch {
            return errorResponse(request.id, .orbitUnavailable, error.localizedDescription)
        }
    }

    private func handleShellExec(
        _ request: AgentRequest,
        sessionId: String
    ) async -> AgentResponse {
        guard let manager = currentShellManager() else {
            return errorResponse(request.id, .orbitUnavailable, "Hostwren agent gateway is not configured")
        }
        guard let object = request.args?.objectValue,
              let shellId = object["shellId"]?.stringValue,
              let command = object["command"]?.stringValue,
              !command.isEmpty else {
            return errorResponse(request.id, .invalidRequest, "orbit_shell_exec requires shellId and command")
        }
        guard let owner = manager.owner(shellId: shellId),
              owner.sessionId == sessionId else {
            return errorResponse(request.id, .unauthorized, "Unknown shell for this session")
        }
        guard sessions.hasWriteGrant(sessionId: sessionId, serverId: owner.serverId) else {
            return errorResponse(request.id, .writeGrantRequired, "Write access for this server was revoked")
        }

        let timeoutMs = AgentNumeric.uint32(
            object["timeoutMs"]?.numberValue,
            default: 50_000,
            range: 1...50_000
        )
        let timeout = Double(timeoutMs) / 1000
        do {
            let result = try await manager.exec(
                shellId: shellId,
                command: command,
                timeout: timeout
            )
            let redactEnabled = UserDefaults.standard.object(forKey: "agentRedactSecrets") as? Bool ?? true
            let redacted = redactEnabled ? OrbitBridge.shared.redactText(result.output) : nil
            let outputText = redacted?.text ?? result.output
            let redactionCount = (redacted?.summary.count ?? 0) > 0 ? redacted?.summary.count : nil
            record(AgentAuditEvent(
                type: "agent.shell.exec",
                sessionId: sessionId,
                serverId: owner.serverId,
                tool: AgentToolName.shellExec,
                command: command,
                mode: "write",
                exitCode: result.exitCode,
                result: "completed",
                redactionCount: redactionCount
            ))
            var responseObj: [String: AgentJSONValue] = [
                "output": .string(outputText),
                "exitCode": .number(Double(result.exitCode)),
                "truncated": .bool(result.truncated)
            ]
            if let redactionCount {
                responseObj["redactionCount"] = .number(Double(redactionCount))
            }
            return ok(request.id, .object(responseObj))
        } catch let shellError as AgentShellError {
            return errorResponse(request.id, shellError.code, shellError.errorDescription ?? "Shell error")
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func handleShellClose(
        _ request: AgentRequest,
        sessionId: String
    ) async -> AgentResponse {
        guard let manager = currentShellManager() else {
            return errorResponse(request.id, .orbitUnavailable, "Hostwren agent gateway is not configured")
        }
        guard let shellId = request.args?.objectValue?["shellId"]?.stringValue else {
            return errorResponse(request.id, .invalidRequest, "orbit_shell_close requires shellId")
        }
        guard let owner = manager.owner(shellId: shellId),
              owner.sessionId == sessionId else {
            return errorResponse(request.id, .unauthorized, "Unknown shell for this session")
        }

        await manager.close(shellId: shellId)
        record(AgentAuditEvent(
            type: "agent.shell.closed",
            sessionId: sessionId,
            serverId: owner.serverId,
            command: "close shell",
            mode: "write",
            result: "closed"
        ))
        return ok(request.id, .object(["status": .string("closed")]))
    }

    private func resolveServer(
        _ query: String,
        execService: AgentCommandExecuting
    ) -> Result<AgentServerSummary, AgentErrorBody> {
        let directory = AgentServerDirectory(servers: execService.listServers())
        switch directory.resolve(query) {
        case .resolved(let server):
            return .success(server)
        case .notFound:
            return .failure(AgentErrorBody(
                code: .serverNotFound,
                message: "Server not found: \(query)"
            ))
        case .notExposed:
            return .failure(AgentErrorBody(
                code: .serverNotExposed,
                message: "Server is not exposed to AI agents"
            ))
        case .ambiguous:
            return .failure(AgentErrorBody(
                code: .invalidRequest,
                message: "Server name is ambiguous; use the server id"
            ))
        }
    }

    private func isServerDisabled(_ serverId: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return disabledServers.contains(serverId)
    }

    private func isServerExposed(_ serverId: String) -> Bool {
        lock.lock()
        let exec = execService
        let disabled = disabledServers.contains(serverId)
        lock.unlock()
        guard !disabled, let exec else { return false }
        return exec.listServers().contains { $0.id == serverId }
    }

    private func currentGeneration() -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        return gatewayGeneration
    }

    private func currentServerGeneration(_ serverId: String) -> UInt64 {
        lock.lock()
        defer { lock.unlock() }
        return serverGenerations[serverId, default: 0]
    }

    private func isCurrentGeneration(_ generation: UInt64) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return gatewayGeneration == generation
    }

    private func isCurrentServerGeneration(_ generation: UInt64, serverId: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return serverGenerations[serverId, default: 0] == generation
    }

    private func currentShellManager() -> AgentShellManaging? {
        lock.lock()
        defer { lock.unlock() }
        return shellManager
    }

    private func requestWriteApproval(
        sessionId: String,
        server: AgentServerSummary,
        command: String
    ) async -> WriteApprovalOutcome {
        let requestId = UUID().uuidString
        lock.lock()
        guard let approval else {
            lock.unlock()
            return .denied(AgentErrorBody(
                code: .orbitUnavailable,
                message: "Hostwren agent gateway is not configured"
            ))
        }
        pendingWrites[requestId] = PendingWrite(
            sessionId: sessionId,
            status: .pending,
            error: nil
        )
        let generation = gatewayGeneration
        lock.unlock()

        let agentName = sessions.agentName(sessionId: sessionId) ?? "AI Agent"
        let writeRequest = AgentWriteRequest(
            requestId: requestId,
            agentName: agentName,
            serverId: server.id,
            serverName: server.name,
            command: command
        )
        Task { [weak self] in
            guard let self else { return }
            let approved = await approval.requestWrite(writeRequest)
            guard self.isCurrentGeneration(generation),
                  self.sessions.agentName(sessionId: sessionId) != nil,
                  self.isServerExposed(server.id) else {
                let body = AgentErrorBody(
                    code: .writeDenied,
                    message: "Write approval was revoked before it was granted"
                )
                self.setWriteApproval(requestId, status: .denied, error: body)
                self.record(AgentAuditEvent(
                    type: "agent.write.denied",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: server.id,
                    command: command,
                    result: "denied"
                ))
                return
            }
            if approved {
                self.sessions.grantWrite(sessionId: sessionId, serverId: server.id)
                self.setWriteApproval(requestId, status: .approved, error: nil)
                self.record(AgentAuditEvent(
                    type: "agent.write.granted",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: server.id,
                    command: command,
                    result: "approved"
                ))
            } else {
                let body = AgentErrorBody(
                    code: .writeDenied,
                    message: "The user denied write access for this server"
                )
                self.setWriteApproval(requestId, status: .denied, error: body)
                self.record(AgentAuditEvent(
                    type: "agent.write.denied",
                    sessionId: sessionId,
                    agent: agentName,
                    serverId: server.id,
                    command: command,
                    result: "denied"
                ))
            }
        }

        let deadline = Date().addingTimeInterval(approvalWait)
        while Date() < deadline {
            if let snapshot = writeApprovalSnapshot(requestId), snapshot.status != .pending {
                switch snapshot.status {
                case .approved:
                    return .approved
                case .denied, .expired:
                    return .denied(snapshot.error ?? AgentErrorBody(
                        code: .writeDenied,
                        message: "The user denied write access"
                    ))
                case .pending:
                    break
                }
            }
            try? await Task.sleep(nanoseconds: 10_000_000)
        }
        return .pending(requestId: requestId)
    }

    private func handleWriteApprovalStatus(
        _ request: AgentRequest,
        sessionId: String
    ) -> AgentResponse {
        guard let requestId = request.args?.objectValue?["requestId"]?.stringValue,
              let snapshot = writeApprovalSnapshot(requestId) else {
            return errorResponse(request.id, .invalidRequest, "Unknown approval request")
        }
        guard snapshot.sessionId == sessionId else {
            return errorResponse(request.id, .unauthorized, "Approval belongs to another session")
        }
        switch snapshot.status {
        case .pending:
            return ok(request.id, .object([
                "status": .string("pending"),
                "requestId": .string(requestId)
            ]))
        case .approved:
            return ok(request.id, .object([
                "status": .string("approved"),
                "requestId": .string(requestId)
            ]))
        case .denied, .expired:
            return AgentResponse(
                id: request.id,
                ok: false,
                result: nil,
                error: snapshot.error ?? AgentErrorBody(
                    code: .writeDenied,
                    message: "Write approval was denied"
                )
            )
        }
    }

    private func setWriteApproval(
        _ requestId: String,
        status: AgentApprovalState,
        error: AgentErrorBody?
    ) {
        lock.lock()
        if var pending = pendingWrites[requestId] {
            pending.status = status
            pending.error = error
            pendingWrites[requestId] = pending
        }
        lock.unlock()
    }

    private func writeApprovalSnapshot(_ requestId: String) -> PendingWrite? {
        lock.lock()
        defer { lock.unlock() }
        return pendingWrites[requestId]
    }

    private func handleJobStatus(
        _ request: AgentRequest,
        execService: AgentCommandExecuting,
        sessionId: String
    ) async -> AgentResponse {
        guard let jobId = request.args?.objectValue?["jobId"]?.stringValue,
              jobBelongs(jobId, to: sessionId) else {
            return errorResponse(request.id, .unauthorized, "Unknown job for this session")
        }
        do {
            let status = try await execService.jobStatus(jobId: jobId)
            if status.status != .running {
                sessions.markJobFinished(sessionId: sessionId, jobId: jobId)
            }
            return ok(request.id, try AgentJSONValue.encoding(status))
        } catch let serviceError as AgentServiceError {
            return errorResponse(request.id, serviceError.code, serviceError.message)
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func handleJobOutput(
        _ request: AgentRequest,
        execService: AgentCommandExecuting,
        sessionId: String
    ) async -> AgentResponse {
        guard let object = request.args?.objectValue,
              let jobId = object["jobId"]?.stringValue,
              jobBelongs(jobId, to: sessionId) else {
            return errorResponse(request.id, .unauthorized, "Unknown job for this session")
        }
        let cursor = AgentNumeric.int(
            object["cursor"]?.numberValue,
            default: 0,
            range: 0...Int.max
        )
        do {
            let output = try await execService.jobOutput(jobId: jobId, cursor: cursor)
            if output.eof {
                sessions.markJobFinished(sessionId: sessionId, jobId: jobId)
            }
            return ok(request.id, try AgentJSONValue.encoding(output))
        } catch let serviceError as AgentServiceError {
            return errorResponse(request.id, serviceError.code, serviceError.message)
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func handleJobCancel(
        _ request: AgentRequest,
        execService: AgentCommandExecuting,
        sessionId: String
    ) async -> AgentResponse {
        guard let jobId = request.args?.objectValue?["jobId"]?.stringValue,
              jobBelongs(jobId, to: sessionId) else {
            return errorResponse(request.id, .unauthorized, "Unknown job for this session")
        }
        do {
            try await execService.jobCancel(jobId: jobId)
            lock.lock()
            jobOwners.removeValue(forKey: jobId)
            jobServers.removeValue(forKey: jobId)
            lock.unlock()
            sessions.markJobFinished(sessionId: sessionId, jobId: jobId)
            return ok(request.id, .object(["status": .string("cancelled")]))
        } catch let serviceError as AgentServiceError {
            return errorResponse(request.id, serviceError.code, serviceError.message)
        } catch {
            return errorResponse(request.id, .invalidRequest, error.localizedDescription)
        }
    }

    private func jobBelongs(_ jobId: String, to sessionId: String) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        return jobOwners[jobId] == sessionId
    }

    private func handleRevoke(_ request: AgentRequest) -> AgentResponse {
        guard let sessionId = request.sessionId,
              let token = request.token else {
            return errorResponse(request.id, .invalidRequest, "Missing session")
        }
        let credential = AgentSessionCredential(sessionId: sessionId, token: token)
        guard sessions.validate(credential) == .valid else {
            return errorResponse(request.id, .unauthorized, "Invalid agent session token")
        }
        let shells = currentShellManager()
        sessions.revoke(sessionId: sessionId)
        lock.lock()
        jobOwners = jobOwners.filter { $0.value != sessionId }
        lock.unlock()
        Task { await shells?.closeAll(sessionId: sessionId) }
        record(AgentAuditEvent(
            type: "agent.session.revoked",
            sessionId: sessionId,
            result: "revoked"
        ))
        return ok(request.id, .object(["status": .string("revoked")]))
    }

    private func parseExecRequest(_ args: AgentJSONValue?) -> AgentExecRequest? {
        guard let object = args?.objectValue,
              let server = object["server"]?.stringValue,
              let command = object["command"]?.stringValue,
              !server.isEmpty,
              !command.isEmpty else {
            return nil
        }
        let mode = object["mode"]?.stringValue.flatMap(AgentExecMode.init(rawValue:)) ?? .read
        let timeout = AgentNumeric.uint32(
            object["timeoutMs"]?.numberValue,
            default: 30_000,
            range: 1...300_000
        )
        let wait = AgentNumeric.uint32(
            object["waitMs"]?.numberValue,
            default: 30_000,
            range: 1...50_000
        )
        let maxBytes = AgentNumeric.uint32(
            object["maxOutputBytes"]?.numberValue,
            default: 262_144,
            range: 1...1_048_576
        )
        return AgentExecRequest(
            serverQuery: server,
            command: command,
            mode: mode,
            timeoutMs: timeout,
            waitMs: wait,
            maxOutputBytes: maxBytes,
            idempotencyKey: object["idempotencyKey"]?.stringValue
        )
    }

    private func setAdmission(
        _ requestId: String,
        status: AgentApprovalState,
        session: AgentSessionCredential?,
        error: AgentErrorBody?
    ) {
        lock.lock()
        pendingAdmissions[requestId] = PendingAdmission(
            status: status,
            session: session,
            error: error
        )
        lock.unlock()
    }

    private func admissionSnapshot(_ requestId: String) -> PendingAdmission? {
        lock.lock()
        defer { lock.unlock() }
        return pendingAdmissions[requestId]
    }

    private func record(_ event: AgentAuditEvent) {
        audit?.record(event)
    }

    private func ok(_ id: String, _ result: AgentJSONValue) -> AgentResponse {
        AgentResponse(id: id, ok: true, result: result, error: nil)
    }

    private func errorResponse(_ id: String, _ code: AgentErrorCode, _ message: String) -> AgentResponse {
        AgentResponse(
            id: id,
            ok: false,
            result: nil,
            error: AgentErrorBody(code: code, message: message)
        )
    }
}

enum AgentGatewayError: LocalizedError {
    case notConfigured

    var errorDescription: String? {
        switch self {
        case .notConfigured:
            return "Hostwren agent gateway is not configured"
        }
    }
}

private extension AgentShellError {
    var code: AgentErrorCode {
        switch self {
        case .writeRequired:
            return .writeGrantRequired
        case .shellNotFound:
            return .shellNotFound
        case .busy:
            return .invalidRequest
        case .timeout:
            return .shellTimeout
        case .closed:
            return .shellNotFound
        case .transport:
            return .orbitUnavailable
        }
    }
}
