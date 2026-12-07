import XCTest
@testable import Orbit

final class SyncSettingsTests: XCTestCase {
    func testEncryptedBackupRoundtripAndWrongPassphraseRejection() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("orbit-sync-swift-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let serverInput = ServerInput(
            name: "sync-srv-\(UUID().uuidString.prefix(6))",
            host: "10.20.0.5",
            port: 22,
            group_name: "",
            auth_type: "password",
            username: "ops",
            password: "vault-secret-password",
            private_key: nil,
            key_source: nil,
            key_file_path: nil,
            key_passphrase: nil,
            credential_group_id: nil,
            jump_server_id: nil,
            folder_id: nil
        )
        let created = try OrbitBridge.shared.addServer(input: serverInput)
        defer { try? OrbitBridge.shared.deleteServer(id: created.id) }

        let backupPath = dir.appendingPathComponent("vault.hostwrenbak").path
        let exportedCount = try OrbitBridge.shared.exportEncryptedBackup(path: backupPath, passphrase: "master-sync-pass")
        XCTAssertGreaterThanOrEqual(exportedCount, 1)

        XCTAssertThrowsError(
            try OrbitBridge.shared.importEncryptedBackup(path: backupPath, passphrase: "wrong-pass")
        )

        let report = try OrbitBridge.shared.importEncryptedBackup(path: backupPath, passphrase: "master-sync-pass")
        XCTAssertFalse(report.mergedAt.isEmpty)
    }
}
