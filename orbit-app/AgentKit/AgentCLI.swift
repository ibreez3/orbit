import Darwin
import Foundation

public enum AgentCLIError: LocalizedError {
    case usage(String)
    case missingSession
    case denied(String)

    public var errorDescription: String? {
        switch self {
        case .usage(let message):
            return message
        case .missingSession:
            return "No agent session. Run `orbit-cli auth --client <name>` first."
        case .denied(let message):
            return message
        }
    }
}

public enum AgentCLI {
    public static let helpText = """
        Usage: orbit-cli <command> [options]

        Commands:
          auth [--client <name>]                  Authenticate and save a local agent session
          servers [--session <id>]                List exposed SSH servers
          exec --server <id> [--mode read|write] [--timeout-ms <ms>] [--wait-ms <ms>] [--max-output-bytes <n>] [--idempotency-key <key>] -- <command>
                                                  Execute an SSH command
          job <status|output|cancel> --job <id> [--cursor <n>] [--session <id>]
                                                  Inspect or cancel a background exec job
          shell <open|exec|close> ...             Manage a persistent remote shell
          db <list|schema|query> ...              Query exposed read-only database connections
          tools                                   List available MCP/Agent tools
          call <tool> [jsonArgs] [--session <id>] Invoke a tool directly with JSON arguments
          help, -h, --help                        Show this help message without connecting

        Environment:
          ORBIT_AGENT_SESSION                     Default session ID for authenticated commands
          HOSTWREN_AGENT_SUPPORT_DIR              Override the local Agent support directory
        """

    public static func isHelpRequest(_ arguments: [String]) -> Bool {
        if arguments.isEmpty || arguments.first == "help" {
            return true
        }
        return arguments.prefix { $0 != "--" }.contains { $0 == "--help" || $0 == "-h" }
    }

    public static func run(
        arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void,
        stderr: (String) -> Void
    ) throws {
        if isHelpRequest(arguments) {
            stdout(helpText)
            return
        }
        guard let command = arguments.first else {
            throw AgentCLIError.usage("Usage: orbit-cli <auth|servers|exec|job|shell|db|tools|call> ...")
        }
        let rest = Array(arguments.dropFirst())
        switch command {
        case "auth":
            try runAuth(rest, client: client, sessions: sessions, stdout: stdout)
        case "tools":
            try runTools(client: client, stdout: stdout)
        case "call":
            try runCall(rest, client: client, sessions: sessions, stdout: stdout)
        case "db":
            try runDatabase(rest, client: client, sessions: sessions, stdout: stdout)
        case "servers":
            try runServers(rest, client: client, sessions: sessions, stdout: stdout)
        case "exec":
            try runExec(rest, client: client, sessions: sessions, stdout: stdout)
        case "job":
            try runJob(rest, client: client, sessions: sessions, stdout: stdout)
        case "shell":
            try runShell(rest, client: client, sessions: sessions, stdout: stdout)
        default:
            throw AgentCLIError.usage("Unknown command: \(command)")
        }
    }

    private static func runAuth(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        let parsed = parse(arguments)
        let clientName = parsed.options["--client"] ?? "AI Agent"
        let parent = parentProcess()
        let hello = AgentHello(
            clientName: clientName,
            clientVersion: "orbit-cli",
            bridgeVersion: "0.1.0",
            parentPid: parent.pid,
            parentPath: parent.path
        )

        var credential: AgentSessionCredential?
        switch try client.hello(hello) {
        case .approved(let value):
            credential = value
        case .denied(let error):
            throw AgentCLIError.denied(error.message)
        case .pending(let requestId):
            credential = try waitForApproval(
                requestId: requestId,
                client: client
            )
        }

        guard let credential else {
            throw AgentCLIError.denied("Hostwren did not issue an agent session")
        }
        let record = try sessions.save(credential, clientName: clientName)
        let payload: [String: String] = [
            "sessionId": record.sessionId,
            "client": record.clientName
        ]
        if let data = try? JSONSerialization.data(withJSONObject: payload, options: [.sortedKeys]),
           let text = String(data: data, encoding: .utf8) {
            stdout(text)
        }
        stdout("export ORBIT_AGENT_SESSION=\(record.sessionId)")
    }

    private static func waitForApproval(
        requestId: String,
        client: AgentGatewayCalling
    ) throws -> AgentSessionCredential {
        let deadline = Date().addingTimeInterval(120)
        while Date() < deadline {
            let status = try client.approvalStatus(requestId: requestId)
            switch status.status {
            case .approved:
                guard let session = status.session else {
                    throw AgentCLIError.denied("Hostwren approved without a session credential")
                }
                return session
            case .denied, .expired:
                throw AgentCLIError.denied(
                    status.error?.message ?? "Hostwren denied the agent connection"
                )
            case .pending:
                Thread.sleep(forTimeInterval: 1)
            }
        }
        throw AgentCLIError.denied("Timed out waiting for Hostwren approval")
    }

    private static func runTools(
        client: AgentGatewayCalling,
        stdout: (String) -> Void
    ) throws {
        var merged = AgentToolCatalog.phase1Tools
        var seen = Set(merged.map(\.name))
        if let dynamic = try? client.listTools() {
            for tool in dynamic where !seen.contains(tool.name) {
                seen.insert(tool.name)
                merged.append(tool)
            }
        }
        let encoded = (try? AgentJSONValue.encoding(merged)) ?? .array([])
        stdout(AgentJSONValue.object(["tools": encoded]).jsonString ?? "{\"tools\":[]}")
    }

    private static func runCall(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        guard let toolName = arguments.first, !toolName.isEmpty else {
            throw AgentCLIError.usage("Usage: orbit-cli call <tool> [jsonArgs]")
        }
        let rest = Array(arguments.dropFirst())
        let rawArgs = rest.first.flatMap { $0.hasPrefix("--") ? nil : $0 } ?? "{}"
        let parsed = parse(rest.first == rawArgs ? Array(rest.dropFirst()) : rest)
        let session = try resolveSession(parsed, sessions: sessions)
        guard let data = rawArgs.data(using: .utf8),
              let decodedArgs = try? JSONDecoder().decode(AgentJSONValue.self, from: data) else {
            throw AgentCLIError.usage("Invalid JSON arguments")
        }
        let result = try client.call(tool: toolName, args: decodedArgs, session: session)
        stdout(result.jsonString ?? "{}")
    }

    private static func runServers(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        let parsed = parse(arguments)
        let session = try resolveSession(parsed, sessions: sessions)
        let result = try client.call(
            tool: AgentToolName.listServers,
            args: .object([:]),
            session: session
        )
        stdout(result.jsonString ?? "{}")
    }

    private static func runDatabase(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        let parsed = parse(Array(arguments.dropFirst()))
        let tool: String
        var args: [String: AgentJSONValue] = [:]
        switch arguments.first {
        case "list":
            tool = AgentToolName.dbList
        case "schema", "query":
            guard let db = parsed.options["--db"], !db.isEmpty else {
                throw AgentCLIError.usage("db schema/query requires --db <connection id>")
            }
            args["db"] = .string(db)
            if let catalog = parsed.options["--catalog"] { args["catalog"] = .string(catalog) }
            if arguments.first == "query" {
                guard let sql = parsed.options["--sql"], !sql.isEmpty else {
                    throw AgentCLIError.usage("db query requires --sql")
                }
                args["sql"] = .string(sql)
                tool = AgentToolName.dbQuery
            } else {
                if let table = parsed.options["--table"] { args["table"] = .string(table) }
                tool = AgentToolName.dbSchema
            }
        default:
            throw AgentCLIError.usage("Usage: orbit-cli db <list|schema|query>")
        }
        let session = try resolveSession(parsed, sessions: sessions)
        let result = try client.call(tool: tool, args: .object(args), session: session)
        stdout(result.jsonString ?? "{}")
    }

    private static func runExec(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        let parsed = parse(arguments)
        let session = try resolveSession(parsed, sessions: sessions)
        guard let server = parsed.options["--server"], !server.isEmpty else {
            throw AgentCLIError.usage("exec requires --server")
        }
        let command = parsed.positional.joined(separator: " ")
        guard !command.isEmpty else {
            throw AgentCLIError.usage("exec requires a command after --")
        }
        let mode = parsed.options["--mode"] ?? "read"
        guard mode == "read" || mode == "write" else {
            throw AgentCLIError.usage("--mode must be read or write")
        }

        var argumentsObject: [String: AgentJSONValue] = [
            "server": .string(server),
            "command": .string(command),
            "mode": .string(mode)
        ]
        if let value = parsed.options["--timeout-ms"], let number = Double(value) {
            argumentsObject["timeoutMs"] = .number(number)
        }
        if let value = parsed.options["--wait-ms"], let number = Double(value) {
            argumentsObject["waitMs"] = .number(number)
        }
        if let value = parsed.options["--max-output-bytes"], let number = Double(value) {
            argumentsObject["maxOutputBytes"] = .number(number)
        }
        if let value = parsed.options["--idempotency-key"] {
            argumentsObject["idempotencyKey"] = .string(value)
        }

        let result = try client.call(
            tool: AgentToolName.exec,
            args: .object(argumentsObject),
            session: session
        )
        stdout(result.jsonString ?? "{}")
    }

    private static func runShell(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        guard let subcommand = arguments.first else {
            throw AgentCLIError.usage("Usage: orbit-cli shell <open|exec|close> ...")
        }
        let parsed = parse(Array(arguments.dropFirst()))

        var argumentsObject: [String: AgentJSONValue] = [:]
        let tool: String
        switch subcommand {
        case "open":
            guard let server = parsed.options["--server"], !server.isEmpty else {
                throw AgentCLIError.usage("shell open requires --server")
            }
            argumentsObject["server"] = .string(server)
            tool = AgentToolName.shellOpen
        case "exec":
            guard let shellId = parsed.options["--shell"], !shellId.isEmpty else {
                throw AgentCLIError.usage("shell exec requires --shell <id>")
            }
            let command = parsed.positional.joined(separator: " ")
            guard !command.isEmpty else {
                throw AgentCLIError.usage("shell exec requires a command after --")
            }
            argumentsObject["shellId"] = .string(shellId)
            argumentsObject["command"] = .string(command)
            if let value = parsed.options["--timeout-ms"], let number = Double(value) {
                argumentsObject["timeoutMs"] = .number(number)
            }
            tool = AgentToolName.shellExec
        case "close":
            guard let shellId = parsed.options["--shell"], !shellId.isEmpty else {
                throw AgentCLIError.usage("shell close requires --shell <id>")
            }
            argumentsObject["shellId"] = .string(shellId)
            tool = AgentToolName.shellClose
        default:
            throw AgentCLIError.usage("Unknown shell command: \(subcommand)")
        }

        let session = try resolveSession(parsed, sessions: sessions)
        let result = try client.call(
            tool: tool,
            args: .object(argumentsObject),
            session: session
        )
        stdout(result.jsonString ?? "{}")
    }

    private static func runJob(
        _ arguments: [String],
        client: AgentGatewayCalling,
        sessions: AgentSessionFileStore,
        stdout: (String) -> Void
    ) throws {
        guard let subcommand = arguments.first else {
            throw AgentCLIError.usage("Usage: orbit-cli job <status|output|cancel> --job <id> ...")
        }
        let parsed = parse(Array(arguments.dropFirst()))
        guard let jobId = parsed.options["--job"] ?? parsed.positional.first,
              !jobId.isEmpty else {
            throw AgentCLIError.usage("job requires --job <id>")
        }
        let session = try resolveSession(parsed, sessions: sessions)

        var argumentsObject: [String: AgentJSONValue] = ["jobId": .string(jobId)]
        let tool: String
        switch subcommand {
        case "status":
            tool = AgentToolName.jobStatus
        case "output":
            tool = AgentToolName.jobOutput
            if let rawCursor = parsed.options["--cursor"] {
                guard let cursor = Int(rawCursor), cursor >= 0 else {
                    throw AgentCLIError.usage("--cursor must be a non-negative integer")
                }
                argumentsObject["cursor"] = .number(Double(cursor))
            }
        case "cancel":
            tool = AgentToolName.jobCancel
        default:
            throw AgentCLIError.usage("Unknown job command: \(subcommand)")
        }

        let result = try client.call(
            tool: tool,
            args: .object(argumentsObject),
            session: session
        )
        stdout(result.jsonString ?? "{}")
    }

    private static func resolveSession(
        _ parsed: ParsedArguments,
        sessions: AgentSessionFileStore
    ) throws -> AgentSessionCredential {
        let sessionId = parsed.options["--session"]
            ?? ProcessInfo.processInfo.environment["ORBIT_AGENT_SESSION"]
        let clientName = parsed.options["--client"]
        guard let session = sessions.load(clientName: clientName, sessionId: sessionId) else {
            throw AgentCLIError.missingSession
        }
        return session
    }

    private struct ParsedArguments {
        var options: [String: String]
        var positional: [String]
    }

    private static func parse(_ arguments: [String]) -> ParsedArguments {
        var options: [String: String] = [:]
        var positional: [String] = []
        var afterSeparator = false
        var index = 0
        while index < arguments.count {
            let argument = arguments[index]
            if afterSeparator {
                positional.append(argument)
                index += 1
            } else if argument == "--" {
                afterSeparator = true
                index += 1
            } else if argument.hasPrefix("--") {
                if index + 1 < arguments.count {
                    options[argument] = arguments[index + 1]
                    index += 2
                } else {
                    options[argument] = ""
                    index += 1
                }
            } else {
                positional.append(argument)
                index += 1
            }
        }
        return ParsedArguments(options: options, positional: positional)
    }

    private static func parentProcess() -> (pid: Int32, path: String) {
        let pid = getppid()
        var buffer = [CChar](repeating: 0, count: 4096)
        let length = proc_pidpath(pid, &buffer, UInt32(buffer.count))
        let path = length > 0 ? String(cString: buffer) : ""
        return (pid, path)
    }
}
