import Darwin
import XCTest
@testable import AgentKit

final class AgentProtocolTests: XCTestCase {
    func testAgentRequestRoundTripsThroughJSON() throws {
        let request = AgentRequest(
            id: "1",
            op: .call,
            sessionId: "s",
            token: "t",
            tool: AgentToolName.listServers,
            args: .object(["server": .string("192.0.2.10")])
        )
        let data = try JSONEncoder().encode(request)
        XCTAssertEqual(try JSONDecoder().decode(AgentRequest.self, from: data), request)
    }

    func testJSONValueSupportsNestedObjects() throws {
        let value = AgentJSONValue.object([
            "a": .array([.number(1), .bool(true), .null])
        ])
        let data = try JSONEncoder().encode(value)
        XCTAssertEqual(try JSONDecoder().decode(AgentJSONValue.self, from: data), value)
    }

    func testAgentPathsUseApplicationSupport() {
        let hostwrenKey = "HOSTWREN_AGENT_SUPPORT_DIR"
        let legacyKey = "ORBIT_AGENT_SUPPORT_DIR"
        let previousHostwren = getenv(hostwrenKey).map { String(cString: $0) }
        let previousLegacy = getenv(legacyKey).map { String(cString: $0) }
        unsetenv(hostwrenKey)
        unsetenv(legacyKey)
        defer {
            if let previousHostwren {
                setenv(hostwrenKey, previousHostwren, 1)
            } else {
                unsetenv(hostwrenKey)
            }
            if let previousLegacy {
                setenv(legacyKey, previousLegacy, 1)
            } else {
                unsetenv(legacyKey)
            }
        }
        XCTAssertTrue(AgentPaths.socketPath.hasSuffix("/Hostwren/agent/agent.sock"))
        XCTAssertTrue(AgentPaths.socketPath.contains("Library/Application Support/Hostwren"))
    }

    func testAgentNumericClampsAgentSuppliedValues() {
        XCTAssertEqual(
            AgentNumeric.uint32(1e12, default: 30_000, range: 1...300_000),
            300_000
        )
        XCTAssertEqual(
            AgentNumeric.uint32(-5, default: 30_000, range: 1...300_000),
            1
        )
        XCTAssertEqual(
            AgentNumeric.uint32(.nan, default: 30_000, range: 1...300_000),
            30_000
        )
        XCTAssertEqual(AgentNumeric.int32(1e12, default: 0), Int32.max)
        XCTAssertEqual(AgentNumeric.int32(.infinity, default: 7), 7)
        XCTAssertEqual(AgentNumeric.int(-5, default: 0, range: 0...100), 0)
        XCTAssertEqual(AgentNumeric.int(1.9, default: 0, range: 0...100), 1)
    }

    func testAgentSupportDirectoryHonorsEnvironmentOverride() {
        let hostwrenKey = "HOSTWREN_AGENT_SUPPORT_DIR"
        let legacyKey = "ORBIT_AGENT_SUPPORT_DIR"
        let previousHostwren = getenv(hostwrenKey).map { String(cString: $0) }
        let previousLegacy = getenv(legacyKey).map { String(cString: $0) }
        defer {
            if let previousHostwren {
                setenv(hostwrenKey, previousHostwren, 1)
            } else {
                unsetenv(hostwrenKey)
            }
            if let previousLegacy {
                setenv(legacyKey, previousLegacy, 1)
            } else {
                unsetenv(legacyKey)
            }
        }

        unsetenv(hostwrenKey)
        setenv(legacyKey, "/tmp/orbit-agent-paths-legacy", 1)
        XCTAssertEqual(AgentPaths.supportDirectory.path, "/tmp/orbit-agent-paths-legacy")
        XCTAssertEqual(AgentPaths.socketPath, "/tmp/orbit-agent-paths-legacy/agent.sock")

        setenv(hostwrenKey, "/tmp/hostwren-agent-paths-test", 1)
        XCTAssertEqual(AgentPaths.supportDirectory.path, "/tmp/hostwren-agent-paths-test")
        XCTAssertEqual(AgentPaths.socketPath, "/tmp/hostwren-agent-paths-test/agent.sock")
    }

    func testLegacyMigrationPreservesActiveSocket() throws {
        let root = URL(fileURLWithPath: "/tmp/hw-ap-\(UUID().uuidString.prefix(8))", isDirectory: true)
        let legacyDir = root.appendingPathComponent("legacy", isDirectory: true)
        let targetDir = root.appendingPathComponent("target", isDirectory: true)
        try FileManager.default.createDirectory(at: legacyDir, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: targetDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        let socketPath = legacyDir.appendingPathComponent("agent.sock").path
        let server = AgentSocketServer(socketPath: socketPath)
        try server.start()
        defer { server.stop() }

        AgentPaths.migrateLegacyAgentDirectory(from: legacyDir, to: targetDir)
        XCTAssertTrue(FileManager.default.fileExists(atPath: socketPath))
    }

    func testLegacyMigrationUnlinksStaleSocketAndMigratesCliSessionsWithoutOverwrite() throws {
        let root = URL(fileURLWithPath: "/tmp/hw-ap-\(UUID().uuidString.prefix(8))", isDirectory: true)
        let legacyDir = root.appendingPathComponent("legacy", isDirectory: true)
        let targetDir = root.appendingPathComponent("target", isDirectory: true)
        let legacySessions = legacyDir.appendingPathComponent("cli-sessions", isDirectory: true)
        try FileManager.default.createDirectory(at: legacySessions, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: targetDir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }

        // Create a stale Unix socket (bind + close without listening or unlinking).
        let socketPath = legacyDir.appendingPathComponent("agent.sock").path
        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        XCTAssertGreaterThanOrEqual(fd, 0)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(socketPath.utf8)
        withUnsafeMutableBytes(of: &address.sun_path) { raw in
            raw.copyBytes(from: pathBytes)
        }
        let bindRes = withUnsafePointer(to: &address) { ptr in
            ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) {
                Darwin.bind(fd, $0, socklen_t(MemoryLayout<sockaddr_un>.size))
            }
        }
        XCTAssertEqual(bindRes, 0)
        Darwin.close(fd)
        XCTAssertTrue(FileManager.default.fileExists(atPath: socketPath))

        let legacyAudit = legacyDir.appendingPathComponent("audit.log")
        try Data("{\"event\":\"legacy\"}\n".utf8).write(to: legacyAudit)
        let legacySessionFile = legacySessions.appendingPathComponent("s1.json")
        try Data("{\"sessionId\":\"s1\"}".utf8).write(to: legacySessionFile)

        AgentPaths.migrateLegacyAgentDirectory(from: legacyDir, to: targetDir)

        XCTAssertFalse(FileManager.default.fileExists(atPath: socketPath))
        let targetAudit = targetDir.appendingPathComponent("audit.log")
        let targetSessions = targetDir.appendingPathComponent("cli-sessions", isDirectory: true)
        let targetSessionFile = targetSessions.appendingPathComponent("s1.json")
        XCTAssertTrue(FileManager.default.fileExists(atPath: targetAudit.path))
        XCTAssertTrue(FileManager.default.fileExists(atPath: targetSessionFile.path))
        XCTAssertEqual(
            (try FileManager.default.attributesOfItem(atPath: targetAudit.path)[.posixPermissions] as? NSNumber)?.intValue,
            0o600
        )
        XCTAssertEqual(
            (try FileManager.default.attributesOfItem(atPath: targetSessions.path)[.posixPermissions] as? NSNumber)?.intValue,
            0o700
        )
        XCTAssertEqual(
            (try FileManager.default.attributesOfItem(atPath: targetSessionFile.path)[.posixPermissions] as? NSNumber)?.intValue,
            0o600
        )

        // Ensure existing target cli-sessions directory is not overwritten.
        try Data("{\"sessionId\":\"s1-new\"}".utf8).write(to: targetSessionFile)
        AgentPaths.migrateLegacyAgentDirectory(from: legacyDir, to: targetDir)
        XCTAssertEqual(try String(contentsOf: targetSessionFile, encoding: .utf8), "{\"sessionId\":\"s1-new\"}")
    }
}
