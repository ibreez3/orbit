import XCTest
@testable import Orbit

final class TunnelMigrationAndStateTests: XCTestCase {
    func testMigratesLegacyPortForwardRulesOnceAndSupportsTunnelCrud() throws {
        let serverInput = ServerInput(
            name: "tunnel-test-\(UUID().uuidString.prefix(6))",
            host: "10.0.0.99",
            port: 22,
            group_name: "",
            auth_type: "password",
            username: "ops",
            password: "pw",
            private_key: nil,
            key_source: nil,
            key_file_path: nil,
            key_passphrase: nil,
            credential_group_id: nil,
            jump_server_id: nil,
            folder_id: nil
        )
        let server = try OrbitBridge.shared.addServer(input: serverInput)
        defer { try? OrbitBridge.shared.deleteServer(id: server.id) }

        let suite = "TunnelMigrationTests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        defer { defaults.removePersistentDomain(forName: suite) }

        let legacyRule = PortForwardRule(
            id: "legacy-\(UUID().uuidString)",
            serverId: server.id,
            localPort: 15432,
            remoteHost: "127.0.0.1",
            remotePort: 5432,
            enabled: false
        )
        let encodedLegacy = try JSONEncoder().encode([legacyRule] as [PortForwardRule])
        defaults.set(encodedLegacy, forKey: "portForwardRules")

        let firstCount = OrbitBridge.shared.migrateLegacyPortForwardRulesIfNeeded(defaults: defaults)
        XCTAssertEqual(firstCount, 1)

        // Idempotent on second run
        let secondCount = OrbitBridge.shared.migrateLegacyPortForwardRulesIfNeeded(defaults: defaults)
        XCTAssertEqual(secondCount, 0)

        let rules = try OrbitBridge.shared.listTunnelRules(serverId: server.id)
        let migratedRule = rules.first { $0.id == legacyRule.id }
        XCTAssertEqual(migratedRule?.bindPort, 15432)
        XCTAssertEqual(migratedRule?.targetPort, 5432)

        let socks = try OrbitBridge.shared.saveTunnelRule(OrbitBridge.TunnelRuleInput(
            id: nil,
            name: "SOCKS5 Proxy",
            serverId: server.id,
            kind: "dynamic_socks5",
            bindHost: "127.0.0.1",
            bindPort: 1080,
            targetHost: "",
            targetPort: 0,
            lifecycle: "FollowSession"
        ))
        XCTAssertEqual(socks.kind, "dynamic_socks5")
        XCTAssertEqual(socks.lifecycle, "FollowSession")

        try OrbitBridge.shared.deleteTunnelRule(id: socks.id)
        let afterDelete = try OrbitBridge.shared.listTunnelRules(serverId: server.id)
        XCTAssertFalse(afterDelete.contains(where: { $0.id == socks.id }))
    }
}
