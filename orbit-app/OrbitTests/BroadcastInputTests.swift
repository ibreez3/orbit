import XCTest
@testable import Orbit

@MainActor
final class BroadcastInputTests: XCTestCase {
    private func makeServer(id: String, name: String) -> Server {
        Server(
            id: id,
            name: name,
            host: "10.0.0.\(id)",
            port: 22,
            group_name: "",
            auth_type: "password",
            username: "root",
            password: "",
            private_key: "",
            key_source: "inline",
            key_file_path: "",
            key_passphrase: "",
            credential_group_id: "",
            jump_server_id: "",
            folder_id: nil,
            is_pinned: false,
            pin_order: nil,
            last_connected_at: nil,
            last_attempted_at: nil,
            last_connection_result: nil,
            last_connection_error: nil,
            created_at: "",
            updated_at: ""
        )
    }

    private func makeStateWithTwoTabsAndSplit() -> (AppState, FakeServerWorkspaceBridge, String, String) {
        let bridge = FakeServerWorkspaceBridge()
        let state = AppState(workspaceBridge: bridge)
        let s1 = makeServer(id: "1", name: "Server-A")
        let s2 = makeServer(id: "2", name: "Server-B")
        state.addTab(server: s1, type: .terminal)
        let tab1Id = state.tabs[0].id
        state.tabs[0].sessionId = "chan-a1"
        state.tabs[0].focusedChannelId = "chan-a1"
        state.tabs[0].paneTree = .split(
            id: "split-1",
            direction: .horizontal,
            ratio: 0.5,
            first: .leaf(channelId: "chan-a1"),
            second: .leaf(channelId: "chan-a2")
        )

        state.addTab(server: s2, type: .terminal)
        let tab2Id = state.tabs[1].id
        state.tabs[1].sessionId = "chan-b1"
        state.tabs[1].focusedChannelId = "chan-b1"

        state.activeTabId = tab1Id
        return (state, bridge, tab1Id, tab2Id)
    }

    func testRecommendedScopePrefersCurrentTabForSplitPanesAndAllSessionsForMultiTab() {
        let splitScope = BroadcastState.recommendedScope(
            activeTabPaneCount: 2,
            totalSessionCount: 3,
            currentScope: .currentTab,
            hasUserChosenScope: false,
            validCustomSelectionCount: 0
        )
        XCTAssertEqual(splitScope, .currentTab)

        let multiTabScope = BroadcastState.recommendedScope(
            activeTabPaneCount: 1,
            totalSessionCount: 3,
            currentScope: .currentTab,
            hasUserChosenScope: false,
            validCustomSelectionCount: 0
        )
        XCTAssertEqual(multiTabScope, .allSessions)
    }

    func testToggleBroadcastUsesSmartDefaultScopeAndIgnoresWhenEmpty() {
        let bridge = FakeServerWorkspaceBridge()
        let state = AppState(workspaceBridge: bridge)

        state.toggleBroadcastSyncInput()
        XCTAssertFalse(state.broadcastState.syncInputEnabled)

        state.toggleBroadcastCommandBar()
        XCTAssertFalse(state.broadcastState.commandBarVisible)

        let (richState, _, _, tab2Id) = makeStateWithTwoTabsAndSplit()
        richState.toggleBroadcastSyncInput()
        XCTAssertTrue(richState.broadcastState.syncInputEnabled)
        XCTAssertEqual(richState.broadcastState.scope, .currentTab)
        XCTAssertEqual(richState.resolvedBroadcastTargets.map(\.channelId), ["chan-a1", "chan-a2"])

        richState.toggleBroadcastSyncInput()
        richState.activeTabId = tab2Id
        richState.toggleBroadcastSyncInput()
        XCTAssertEqual(richState.broadcastState.scope, .allSessions)
        XCTAssertEqual(richState.resolvedBroadcastTargets.map(\.channelId), ["chan-a1", "chan-a2", "chan-b1"])
    }

    func testRealTimeSyncInputBroadcastsToCurrentTabPanes() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.setBroadcastScope(.currentTab)
        state.setBroadcastSyncInput(true)

        let payload = Data("ls -la\r".utf8)
        let written = state.dispatchTerminalInput(
            fromChannelId: "chan-a1",
            isLocal: false,
            localShell: nil,
            data: payload
        )

        XCTAssertEqual(written, ["chan-a1", "chan-a2"])
        XCTAssertEqual(bridge.writtenSSHPayloads.map(\.sessionId), ["chan-a1", "chan-a2"])
        XCTAssertEqual(bridge.writtenSSHPayloads.map(\.data), [payload, payload])
    }

    func testRealTimeSyncInputBroadcastsAcrossAllTabs() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.setBroadcastScope(.allSessions)
        state.setBroadcastSyncInput(true)

        let payload = Data("uptime\r".utf8)
        let written = state.dispatchTerminalInput(
            fromChannelId: "chan-a1",
            isLocal: false,
            localShell: nil,
            data: payload
        )

        XCTAssertEqual(written, ["chan-a1", "chan-a2", "chan-b1"])
        XCTAssertEqual(bridge.writtenSSHPayloads.map(\.sessionId), ["chan-a1", "chan-a2", "chan-b1"])
    }

    func testCustomScopeExcludesUnselectedPaneAndAllowsIndependentTyping() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.selectAllCustomBroadcastTargets(sshOnly: false)
        state.toggleCustomBroadcastTarget("chan-a2")
        state.setBroadcastSyncInput(true)

        XCTAssertEqual(state.resolvedBroadcastTargets.map(\.channelId), ["chan-a1", "chan-b1"])
        XCTAssertTrue(state.isChannelBroadcastTargeted("chan-a1"))
        XCTAssertFalse(state.isChannelBroadcastTargeted("chan-a2"))

        let broadcastPayload = Data("df -h\r".utf8)
        _ = state.dispatchTerminalInput(
            fromChannelId: "chan-a1",
            isLocal: false,
            localShell: nil,
            data: broadcastPayload
        )
        XCTAssertEqual(bridge.writtenSSHPayloads.map(\.sessionId), ["chan-a1", "chan-b1"])

        let soloPayload = Data("pwd\r".utf8)
        let soloWritten = state.dispatchTerminalInput(
            fromChannelId: "chan-a2",
            isLocal: false,
            localShell: nil,
            data: soloPayload
        )
        XCTAssertEqual(soloWritten, ["chan-a2"])
        XCTAssertEqual(bridge.writtenSSHPayloads.last?.sessionId, "chan-a2")
        XCTAssertEqual(bridge.writtenSSHPayloads.last?.data, soloPayload)
    }

    func testSendBroadcastCommandAppendsCarriageReturnAndRecordsHistory() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.setBroadcastScope(.allSessions)
        state.broadcastState.commandText = "whoami"
        state.broadcastState.appendNewline = true

        let result = state.sendBroadcastCommand()

        XCTAssertTrue(result.isAllSucceeded)
        XCTAssertEqual(result.succeededChannelIds, ["chan-a1", "chan-a2", "chan-b1"])
        XCTAssertEqual(state.broadcastState.commandText, "")
        XCTAssertEqual(state.broadcastState.commandHistory, ["whoami"])
        XCTAssertEqual(
            bridge.writtenSSHPayloads.map(\.data),
            Array(repeating: Data("whoami\r".utf8), count: 3)
        )
    }

    func testSendBroadcastCommandWithoutNewlineOmitsCarriageReturn() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.setBroadcastScope(.currentTab)
        state.broadcastState.commandText = "rm -rf /tmp/test"
        state.broadcastState.appendNewline = false

        let result = state.sendBroadcastCommand()

        XCTAssertTrue(result.isAllSucceeded)
        XCTAssertEqual(
            bridge.writtenSSHPayloads.map(\.data),
            Array(repeating: Data("rm -rf /tmp/test".utf8), count: 2)
        )
    }

    func testSendBroadcastCommandReportsPartialFailures() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        bridge.failingWriteSessionIds = ["chan-a2"]
        state.setBroadcastScope(.allSessions)

        let result = state.sendBroadcastCommand("hostname", appendNewline: true)

        XCTAssertEqual(result.succeededChannelIds, ["chan-a1", "chan-b1"])
        XCTAssertEqual(result.failedTargets.map(\.channelId), ["chan-a2"])
        XCTAssertTrue(state.broadcastState.lastDispatchHasError)
        XCTAssertNotNil(state.broadcastState.lastDispatchStatus)
    }

    func testSendBroadcastControlSignalSendsCtrlC() {
        let (state, bridge, _, _) = makeStateWithTwoTabsAndSplit()
        state.setBroadcastScope(.currentTab)

        let result = state.sendBroadcastControlSignal(Data([0x03]), label: "^C")

        XCTAssertEqual(result.succeededChannelIds, ["chan-a1", "chan-a2"])
        XCTAssertEqual(bridge.writtenSSHPayloads.map(\.data), [Data([0x03]), Data([0x03])])
    }

    func testReconcilePrunesClosedChannelsAndDisablesBroadcastWhenEmpty() {
        let (state, _, tab1Id, tab2Id) = makeStateWithTwoTabsAndSplit()
        state.selectAllCustomBroadcastTargets(sshOnly: false)
        state.setBroadcastSyncInput(true)
        state.toggleBroadcastCommandBar()

        state.handleChannelClosed(channelId: "chan-a2")
        XCTAssertFalse(state.broadcastState.customSelectedChannelIds.contains("chan-a2"))
        XCTAssertTrue(state.broadcastState.syncInputEnabled)

        state.removeTab(tab1Id)
        state.removeTab(tab2Id)
        XCTAssertFalse(state.broadcastState.syncInputEnabled)
        XCTAssertFalse(state.broadcastState.commandBarVisible)
        XCTAssertTrue(state.broadcastState.customSelectedChannelIds.isEmpty)
        state.cancelAutoReconnects()
    }

    func testBroadcastKeyBindingsExistInDefaults() {
        XCTAssertEqual(KeyBindings.defaultBindings["toggleBroadcastInput"]?.displayString, "⌥⌘I")
        XCTAssertEqual(KeyBindings.defaultBindings["toggleBroadcastBar"]?.displayString, "⇧⌘B")
        XCTAssertTrue(KeyBindings.actionNames.contains("toggleBroadcastInput"))
        XCTAssertTrue(KeyBindings.actionNames.contains("toggleBroadcastBar"))
    }
}
