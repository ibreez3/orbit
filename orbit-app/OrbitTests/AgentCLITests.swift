import XCTest
@testable import AgentKit

final class AgentCLITests: XCTestCase {
    func testServersPrintsJSONAfterAuth() throws {
        let client = FakeGatewayClient(admission: .approved(.init(sessionId: "s", token: "t")))
        let directory = URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("cli-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let sessions = AgentSessionFileStore(directory: directory)
        var output: [String] = []

        try AgentCLI.run(
            arguments: ["auth", "--client", "Claude Code"],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )
        try AgentCLI.run(
            arguments: ["servers", "--session", "s"],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )

        XCTAssertTrue(output.joined().contains("servers"))
        let attributes = try FileManager.default.attributesOfItem(
            atPath: directory.appendingPathComponent("s.json").path
        )
        XCTAssertEqual((attributes[.posixPermissions] as? NSNumber)?.intValue, 0o600)
    }

    func testDatabaseCommandsForwardConnectionAndReadArguments() throws {
        let client = FakeGatewayClient()
        let sessions = try makeSessions()
        try saveSession(sessions)
        for (arguments, tool, expected) in [
            (["list"], AgentToolName.dbList, [:]),
            (["schema", "--db", "d", "--table", "orders"], AgentToolName.dbSchema, ["db": "d", "table": "orders"]),
            (["query", "--db", "d", "--catalog", "app", "--sql", "SELECT 1"],
             AgentToolName.dbQuery, ["db": "d", "catalog": "app", "sql": "SELECT 1"])
        ] {
            try AgentCLI.run(arguments: ["db"] + arguments + ["--session", "s"], client: client,
                             sessions: sessions, stdout: { _ in }, stderr: { _ in })
            XCTAssertEqual(client.lastTool, tool)
            XCTAssertEqual(client.lastArgs, .object(expected.mapValues(AgentJSONValue.string)))
        }
    }

    func testExecRequiresASession() throws {
        let directory = URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("cli-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let sessions = AgentSessionFileStore(directory: directory)
        XCTAssertThrowsError(try AgentCLI.run(
            arguments: ["exec", "--server", "srv", "--", "ls"],
            client: FakeGatewayClient(),
            sessions: sessions,
            stdout: { _ in },
            stderr: { _ in }
        ))
    }

    func testJobStatusUsesTheJobToolAndPrintsResult() throws {
        let client = FakeGatewayClient()
        let sessions = try makeSessions()
        try saveSession(sessions)
        var output: [String] = []

        try AgentCLI.run(
            arguments: ["job", "status", "--session", "s", "--job", "j"],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )

        XCTAssertEqual(client.lastTool, AgentToolName.jobStatus)
        XCTAssertEqual(client.lastArgs?.objectValue?["jobId"]?.stringValue, "j")
        XCTAssertTrue(output.joined().contains("running"))
    }

    func testJobOutputPassesTheCursor() throws {
        let client = FakeGatewayClient()
        let sessions = try makeSessions()
        try saveSession(sessions)

        try AgentCLI.run(
            arguments: ["job", "output", "--session", "s", "--job", "j", "--cursor", "5"],
            client: client,
            sessions: sessions,
            stdout: { _ in },
            stderr: { _ in }
        )

        XCTAssertEqual(client.lastTool, AgentToolName.jobOutput)
        XCTAssertEqual(client.lastArgs?.objectValue?["cursor"]?.numberValue, 5)
    }

    func testJobCancelUsesTheJobCancelTool() throws {
        let client = FakeGatewayClient()
        let sessions = try makeSessions()
        try saveSession(sessions)

        try AgentCLI.run(
            arguments: ["job", "cancel", "--session", "s", "--job", "j"],
            client: client,
            sessions: sessions,
            stdout: { _ in },
            stderr: { _ in }
        )

        XCTAssertEqual(client.lastTool, AgentToolName.jobCancel)
        XCTAssertEqual(client.lastArgs?.objectValue?["jobId"]?.stringValue, "j")
    }

    func testShellOpenExecCloseWritesJSON() throws {
        let client = FakeGatewayClient()
        let sessions = try makeSessions()
        try saveSession(sessions)
        var output: [String] = []

        try AgentCLI.run(
            arguments: ["shell", "open", "--server", "srv", "--session", "s"],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )
        XCTAssertTrue(output.joined().contains("shellId"))
        XCTAssertEqual(client.lastTool, AgentToolName.shellOpen)
        XCTAssertEqual(client.lastArgs?.objectValue?["server"]?.stringValue, "srv")

        output.removeAll()
        try AgentCLI.run(
            arguments: [
                "shell", "exec", "--shell", "shell-1", "--session", "s", "--", "echo", "hi"
            ],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )
        XCTAssertTrue(output.joined().contains("output"))
        XCTAssertEqual(client.lastTool, AgentToolName.shellExec)
        XCTAssertEqual(client.lastArgs?.objectValue?["shellId"]?.stringValue, "shell-1")
        XCTAssertEqual(client.lastArgs?.objectValue?["command"]?.stringValue, "echo hi")

        output.removeAll()
        try AgentCLI.run(
            arguments: ["shell", "close", "--shell", "shell-1", "--session", "s"],
            client: client,
            sessions: sessions,
            stdout: { output.append($0) },
            stderr: { _ in }
        )
        XCTAssertEqual(client.lastTool, AgentToolName.shellClose)
        XCTAssertEqual(client.lastArgs?.objectValue?["shellId"]?.stringValue, "shell-1")
    }

    func testHelpFlagsReturnUsageWithoutCallingGateway() throws {
        let sessions = try makeSessions()
        let client = FailOnCallGatewayClient()
        let helpCases: [[String]] = [
            [],
            ["--help"],
            ["-h"],
            ["help"],
            ["exec", "--help"]
        ]
        for args in helpCases {
            XCTAssertTrue(AgentCLI.isHelpRequest(args), "expected help for \(args)")
            var output: [String] = []
            try AgentCLI.run(
                arguments: args,
                client: client,
                sessions: sessions,
                stdout: { output.append($0) },
                stderr: { _ in }
            )
            XCTAssertEqual(output, [AgentCLI.helpText])
        }
        XCTAssertEqual(client.callCount, 0)
        XCTAssertFalse(AgentCLI.isHelpRequest(["exec", "--server", "srv", "--", "ls", "--help"]))
    }

    private func makeSessions() throws -> AgentSessionFileStore {
        let directory = URL(fileURLWithPath: NSTemporaryDirectory())
            .appendingPathComponent("cli-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        addTeardownBlock { try? FileManager.default.removeItem(at: directory) }
        return AgentSessionFileStore(directory: directory)
    }

    private func saveSession(_ sessions: AgentSessionFileStore) throws {
        _ = try sessions.save(
            AgentSessionCredential(sessionId: "s", token: "t"),
            clientName: "test"
        )
    }
}

private final class FailOnCallGatewayClient: AgentGatewayCalling {
    private(set) var callCount = 0

    func hello(_ hello: AgentHello) throws -> AgentAdmissionResult {
        callCount += 1
        XCTFail("hello should not be called for help")
        return .denied(AgentErrorBody(code: .admissionDenied, message: "unexpected"))
    }

    func approvalStatus(requestId: String) throws -> AgentApprovalStatus {
        callCount += 1
        XCTFail("approvalStatus should not be called for help")
        return AgentApprovalStatus(requestId: requestId, status: .denied)
    }

    func call(tool: String, args: AgentJSONValue, session: AgentSessionCredential) throws -> AgentJSONValue {
        callCount += 1
        XCTFail("call should not be called for help")
        return .null
    }

    func listTools() throws -> [MCPToolDefinition] {
        callCount += 1
        XCTFail("listTools should not be called for help")
        return []
    }

    func revoke(_ session: AgentSessionCredential) throws {
        callCount += 1
        XCTFail("revoke should not be called for help")
    }
}
