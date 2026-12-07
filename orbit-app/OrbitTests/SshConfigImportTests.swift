import XCTest
@testable import Orbit

final class SshConfigImportTests: XCTestCase {
    func testPreviewAndApplyThroughBridgeLinksProxyJump() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("orbit-ssh-import-swift-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let configURL = dir.appendingPathComponent("config")
        let aliasBastion = "bastion-\(UUID().uuidString.prefix(6))"
        let aliasApp = "app-\(UUID().uuidString.prefix(6))"
        let configText = """
        Host \(aliasBastion)
          HostName 192.0.2.10
          User ops
          Port 2222

        Host \(aliasApp)
          HostName 10.10.0.8
          User deploy
          ProxyJump \(aliasBastion)
        """
        try configText.write(to: configURL, atomically: true, encoding: .utf8)

        let preview = try OrbitBridge.shared.previewSshConfig(path: configURL.path)
        XCTAssertEqual(preview.candidates.count, 2)
        let appCand = try XCTUnwrap(preview.candidates.first(where: { $0.alias == aliasApp }))
        XCTAssertEqual(appCand.proxyJumpDisplay, aliasBastion)
        XCTAssertEqual(appCand.status, .new)

        let req = SshImportApplyRequest(
            sourcePath: preview.sourcePath,
            selections: [
                SshImportSelectionItem(
                    candidateKey: appCand.candidateKey,
                    selected: true,
                    conflictAction: .skip
                )
            ],
            folderId: nil,
            createFolderName: "SSH Import Test",
            tagName: "ssh-config"
        )
        let applied = try OrbitBridge.shared.applySshConfigImport(req)
        XCTAssertEqual(applied.importedCount, 2)
        XCTAssertEqual(applied.createdServerIds.count, 2)

        for id in applied.createdServerIds {
            try? OrbitBridge.shared.deleteServer(id: id)
        }
    }
}
