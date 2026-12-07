import XCTest
@testable import Orbit

final class TextEditorConflictTests: XCTestCase {
    private final class MockTransport: RemoteTextDocumentTransport {
        var remoteContent = "line1\nline2\n"
        var remoteSha = "sha-v1"
        var saveRequests: [OrbitBridge.SaveRemoteTextRequest] = []

        func readDocument(serverId: String, path: String, maxSize: UInt64) throws -> OrbitBridge.RemoteTextDocument {
            OrbitBridge.RemoteTextDocument(
                path: path,
                content: remoteContent,
                sha256: remoteSha,
                size: UInt64(remoteContent.utf8.count),
                permissions: 0o600,
                mtime: 1700000000
            )
        }

        func saveDocument(serverId: String, request: OrbitBridge.SaveRemoteTextRequest) throws -> OrbitBridge.SaveRemoteTextOutcome {
            saveRequests.append(request)
            if let expected = request.expectedSha256, expected != remoteSha {
                return .conflict(remoteSha256: remoteSha, remoteSize: UInt64(remoteContent.utf8.count), remoteMtime: 1700000001)
            }
            remoteContent = request.content
            remoteSha = "sha-v2"
            return .saved(sha256: remoteSha, size: UInt64(request.content.utf8.count), mtime: 1700000002)
        }
    }

    func testDetectsConflictAndAllowsForceOverwrite() {
        let mock = MockTransport()
        let state = TextEditorState(
            serverId: "srv-1",
            filePath: "/etc/app.conf",
            fileName: "app.conf",
            transport: mock,
            onClose: {}
        )

        let loadExp = expectation(description: "load")
        state.loadContent()
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { loadExp.fulfill() }
        wait(for: [loadExp], timeout: 2)

        XCTAssertEqual(state.baselineSha256, "sha-v1")
        XCTAssertEqual(state.permissionsLabel, "0600")
        XCTAssertFalse(state.isDirty)

        state.content = "line1\nmodified\n"
        XCTAssertTrue(state.isDirty)

        // Simulate concurrent remote edit
        mock.remoteSha = "sha-external"

        let conflictExp = expectation(description: "conflict")
        state.saveContent { saved in
            XCTAssertFalse(saved)
            conflictExp.fulfill()
        }
        wait(for: [conflictExp], timeout: 2)
        XCTAssertEqual(state.conflict?.remoteSha256, "sha-external")
        XCTAssertTrue(state.isDirty)

        let forceExp = expectation(description: "force")
        state.saveContent(forceOverwrite: true) { saved in
            XCTAssertTrue(saved)
            forceExp.fulfill()
        }
        wait(for: [forceExp], timeout: 2)
        XCTAssertNil(state.conflict)
        XCTAssertFalse(state.isDirty)
        XCTAssertEqual(state.baselineSha256, "sha-v2")
    }

    func testFindReplaceWorksCorrectly() {
        let state = TextEditorState(
            serverId: "srv-1",
            filePath: "/tmp/a.txt",
            fileName: "a.txt",
            transport: MockTransport(),
            onClose: {}
        )
        state.content = "foo bar foo baz"
        state.findQuery = "foo"
        state.replaceQuery = "qux"
        XCTAssertEqual(state.findMatchCount(), 2)
        XCTAssertEqual(state.replaceAll(), 2)
        XCTAssertEqual(state.content, "qux bar qux baz")
    }
}
