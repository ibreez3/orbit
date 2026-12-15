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

    func testPreviewAndApplyXshellThroughBridge() throws {
        let dir = FileManager.default.temporaryDirectory
            .appendingPathComponent("orbit-xshell-import-swift-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: dir) }

        let sessionName = "xshell-ops-\(UUID().uuidString.prefix(6))"
        let xshURL = dir.appendingPathComponent("\(sessionName).xsh")
        let xshText = """
        [CONNECTION]
        Protocol=SSH
        Host=10.20.30.40
        Port=2222
        [CONNECTION:AUTHENTICATION]
        UserName=ops
        """
        try xshText.write(to: xshURL, atomically: true, encoding: .utf8)

        let preview = try OrbitBridge.shared.previewXshellImport(path: dir.path)
        XCTAssertEqual(preview.candidates.count, 1)
        let cand = try XCTUnwrap(preview.candidates.first)
        XCTAssertEqual(cand.alias, sessionName)
        XCTAssertEqual(cand.host, "10.20.30.40")
        XCTAssertEqual(cand.port, 2222)
        XCTAssertEqual(cand.username, "ops")
        XCTAssertEqual(cand.status, .new)

        let req = SshImportApplyRequest(
            sourcePath: preview.sourcePath,
            selections: [
                SshImportSelectionItem(
                    candidateKey: cand.candidateKey,
                    selected: true,
                    conflictAction: .skip
                )
            ],
            folderId: nil,
            createFolderName: "Xshell Import Test",
            tagName: "xshell-import",
            preserveFolders: true
        )
        let applied = try OrbitBridge.shared.applyXshellImport(req)
        XCTAssertEqual(applied.importedCount, 1)
        XCTAssertEqual(applied.createdServerIds.count, 1)

        for id in applied.createdServerIds {
            try? OrbitBridge.shared.deleteServer(id: id)
        }
    }
}
