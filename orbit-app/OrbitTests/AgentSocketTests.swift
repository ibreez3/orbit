import Darwin
import XCTest
@testable import AgentKit

final class AgentSocketTests: XCTestCase {
    func testPingRoundTripAndSocketPermissions() throws {
        let path = NSTemporaryDirectory() + "orbit-agent-\(UUID().uuidString).sock"
        let server = AgentSocketServer(socketPath: path)
        server.onRequest = { request, respond in
            respond(AgentResponse(
                id: request.id,
                ok: true,
                result: .object(["pong": .bool(true)]),
                error: nil
            ))
        }
        try server.start()
        defer { server.stop() }

        let attrs = try FileManager.default.attributesOfItem(atPath: path)
        XCTAssertEqual((attrs[.posixPermissions] as? NSNumber)?.intValue, 0o600)

        let client = AgentSocketClient(socketPath: path)
        try client.connect(timeout: 2)
        defer { client.close() }
        let response = try client.send(
            AgentRequest(id: "1", op: .ping),
            timeout: 2
        )
        XCTAssertEqual(response.result, .object(["pong": .bool(true)]))
    }

    func testSkipsResponsesForOtherRequestIds() throws {
        let path = NSTemporaryDirectory() + "orbit-agent-\(UUID().uuidString).sock"
        let server = AgentSocketServer(socketPath: path)
        server.onRequest = { request, respond in
            respond(AgentResponse(
                id: "another-request",
                ok: true,
                result: .object(["pong": .bool(false)]),
                error: nil
            ))
            respond(AgentResponse(
                id: request.id,
                ok: true,
                result: .object(["pong": .bool(true)]),
                error: nil
            ))
        }
        try server.start()
        defer { server.stop() }

        let client = AgentSocketClient(socketPath: path)
        try client.connect(timeout: 2)
        defer { client.close() }
        let response = try client.send(
            AgentRequest(id: "wanted", op: .ping),
            timeout: 2
        )
        XCTAssertEqual(response.id, "wanted")
        XCTAssertEqual(response.result, .object(["pong": .bool(true)]))
    }

    func testReconnectsAfterServerRestart() throws {
        let path = NSTemporaryDirectory() + "orbit-agent-\(UUID().uuidString).sock"
        let first = AgentSocketServer(socketPath: path)
        first.onRequest = { request, respond in
            respond(AgentResponse(id: request.id, ok: true, result: .object([:]), error: nil))
        }
        try first.start()

        let client = AgentSocketClient(socketPath: path)
        try client.connect(timeout: 2)
        defer { client.close() }
        _ = try client.send(AgentRequest(id: "1", op: .ping), timeout: 2)

        first.stop()
        XCTAssertThrowsError(try client.send(AgentRequest(id: "2", op: .ping), timeout: 1))

        let second = AgentSocketServer(socketPath: path)
        second.onRequest = { request, respond in
            respond(AgentResponse(id: request.id, ok: true, result: .object([:]), error: nil))
        }
        try second.start()
        defer { second.stop() }
        let response = try client.send(AgentRequest(id: "3", op: .ping), timeout: 2)
        XCTAssertEqual(response.id, "3")
    }

    func testRejectsSocketPathLongerThanSockaddrLimit() {
        let path = NSTemporaryDirectory()
            + String(repeating: "x", count: 200)
            + ".sock"
        let server = AgentSocketServer(socketPath: path)
        XCTAssertThrowsError(try server.start()) { error in
            guard case AgentSocketError.pathTooLong = error else {
                return XCTFail("unexpected error: \(error)")
            }
        }
    }

    func testStartRefusesToOverwriteActiveSocket() throws {
        let path = "/tmp/hw-as-\(UUID().uuidString.prefix(8)).sock"
        let first = AgentSocketServer(socketPath: path)
        first.onRequest = { request, respond in
            respond(AgentResponse(id: request.id, ok: true, result: .object(["pong": .bool(true)]), error: nil))
        }
        try first.start()
        defer { first.stop() }

        let second = AgentSocketServer(socketPath: path)
        XCTAssertThrowsError(try second.start()) { error in
            guard case AgentSocketError.alreadyInUse(let busyPath) = error else {
                return XCTFail("unexpected error: \(error)")
            }
            XCTAssertEqual(busyPath, path)
        }

        XCTAssertTrue(first.isSocketHealthy)
        let client = AgentSocketClient(socketPath: path)
        try client.connect(timeout: 2)
        defer { client.close() }
        let response = try client.send(AgentRequest(id: "ping-1", op: .ping), timeout: 2)
        XCTAssertEqual(response.result, .object(["pong": .bool(true)]))
    }

    func testStartReplacesStaleSocket() throws {
        let path = "/tmp/hw-as-\(UUID().uuidString.prefix(8)).sock"
        defer { Darwin.unlink(path) }

        let fd = Darwin.socket(AF_UNIX, SOCK_STREAM, 0)
        XCTAssertGreaterThanOrEqual(fd, 0)
        var address = sockaddr_un()
        address.sun_family = sa_family_t(AF_UNIX)
        let pathBytes = Array(path.utf8)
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

        let server = AgentSocketServer(socketPath: path)
        server.onRequest = { request, respond in
            respond(AgentResponse(id: request.id, ok: true, result: .object(["pong": .bool(true)]), error: nil))
        }
        try server.start()
        defer { server.stop() }

        XCTAssertTrue(server.isSocketHealthy)
        let client = AgentSocketClient(socketPath: path)
        try client.connect(timeout: 2)
        defer { client.close() }
        let response = try client.send(AgentRequest(id: "ping-stale", op: .ping), timeout: 2)
        XCTAssertEqual(response.result, .object(["pong": .bool(true)]))
    }

    func testIsSocketHealthyDetectsReplacementAndStopPreservesForeignSocket() throws {
        let path = "/tmp/hw-as-\(UUID().uuidString.prefix(8)).sock"
        defer { Darwin.unlink(path) }

        let server = AgentSocketServer(socketPath: path)
        try server.start()
        XCTAssertTrue(server.isSocketHealthy)

        XCTAssertEqual(Darwin.unlink(path), 0)
        try Data("foreign".utf8).write(to: URL(fileURLWithPath: path))
        XCTAssertFalse(server.isSocketHealthy)

        server.stop()
        XCTAssertTrue(FileManager.default.fileExists(atPath: path))
        XCTAssertEqual(try String(contentsOfFile: path, encoding: .utf8), "foreign")
    }
}
