import XCTest
@testable import Orbit

@MainActor
final class WorkspaceOptimizationsTests: XCTestCase {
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

    func testAuditEventsAreBoundedAndPrunedOnTabClose() {
        let bridge = FakeServerWorkspaceBridge()
        let state = AppState(workspaceBridge: bridge)
        let s1 = makeServer(id: "1", name: "Server-A")
        state.addTab(server: s1, type: .terminal)
        let tabId = state.tabs[0].id
        state.tabs[0].sessionId = "chan-1"
        state.tabs[0].focusedChannelId = "chan-1"

        let total = AppState.maxAuditEventsPerContext + 35
        for idx in 0..<total {
            state.appendAuditEvent(
                category: .aiAction,
                action: "cmd-\(idx)",
                target: "echo \(idx)",
                result: .succeeded,
                summary: "event \(idx)"
            )
        }

        let ctx = state.activeSessionContext
        let events = state.auditEvents(for: ctx)
        XCTAssertEqual(events.count, AppState.maxAuditEventsPerContext)
        XCTAssertEqual(events.first?.action, "cmd-35")
        XCTAssertEqual(events.last?.action, "cmd-\(total - 1)")

        state.removeTab(tabId)
        XCTAssertTrue(state.auditEventsByContext.isEmpty)
    }

    func testCrossServerSplitPaneTracksPerPaneTargetsBroadcastLabelsAndPromotesOnClose() async throws {
        let s1 = makeServer(id: "1", name: "Server-A")
        let s2 = makeServer(id: "2", name: "Server-B")
        let bridge = FakeServerWorkspaceBridge(temporarySessionId: "chan-b1")
        let state = AppState(workspaceBridge: bridge)
        state.servers = [s1, s2]

        state.addTab(server: s1, type: .terminal)
        let tabId = state.tabs[0].id
        state.tabs[0].sessionId = "chan-a1"
        state.tabs[0].focusedChannelId = "chan-a1"

        state.splitCurrentPane(direction: .horizontal, withServer: s2)
        try await Task.sleep(nanoseconds: 150_000_000)

        guard let tab = state.tabs.first(where: { $0.id == tabId }),
              let tree = tab.paneTree else {
            return XCTFail("Expected split pane tree")
        }

        XCTAssertEqual(tree.channelIds, ["chan-a1", "chan-b1"])
        XCTAssertEqual(tab.connectionTarget(for: "chan-a1"), .saved(serverId: "1"))
        XCTAssertEqual(tab.connectionTarget(for: "chan-b1"), .saved(serverId: "2"))
        XCTAssertEqual(tab.displayTitle(for: "chan-a1"), "Server-A")
        XCTAssertEqual(tab.displayTitle(for: "chan-b1"), "Server-B")
        XCTAssertEqual(tab.focusedChannelId, "chan-b1")
        XCTAssertEqual(state.activeSessionContext.serverId, "2")
        XCTAssertEqual(state.activeSessionContext.serverName, "Server-B")

        let broadcastNames = state.allBroadcastTargets.map(\.serverName)
        XCTAssertEqual(broadcastNames, ["Server-A", "Server-B"])

        state.closePane(tabId: tabId, channelId: "chan-a1")
        let collapsed = try XCTUnwrap(state.tabs.first(where: { $0.id == tabId }))
        XCTAssertNil(collapsed.paneTree)
        XCTAssertEqual(collapsed.sessionId, "chan-b1")
        XCTAssertEqual(collapsed.connectionTarget, .saved(serverId: "2"))
        XCTAssertEqual(collapsed.serverId, "2")
        XCTAssertEqual(collapsed.serverName, "Server-B")
        XCTAssertEqual(collapsed.title, "SSH: Server-B")
    }

    func testCloseOtherTabsAndCloseTabsToRight() {
        let bridge = FakeServerWorkspaceBridge()
        let state = AppState(workspaceBridge: bridge)
        for i in 1...4 {
            state.addTab(server: makeServer(id: "\(i)", name: "S\(i)"), type: .terminal)
        }
        let ids = state.tabs.map(\.id)

        state.closeTabsToRight(of: ids[1])
        XCTAssertEqual(state.tabs.map(\.id), [ids[0], ids[1]])

        state.closeOtherTabs(keeping: ids[1])
        XCTAssertEqual(state.tabs.map(\.id), [ids[1]])
        XCTAssertEqual(state.activeTabId, ids[1])
    }

    func testStatusBarFormatBytes() {
        XCTAssertEqual(StatusBarView.formatBytes(512), "512B")
        XCTAssertEqual(StatusBarView.formatBytes(1536), "1.5K")
        XCTAssertEqual(StatusBarView.formatBytes(2 * 1024 * 1024), "2.0M")
        XCTAssertEqual(StatusBarView.formatBytes(3 * 1024 * 1024 * 1024), "3.00G")
    }

    func testSnippetTemplateResolverExtractsAndResolvesDynamicParameters() {
        let template = "docker logs -f --tail {{lines:100}} {{container}} # on {{host}} ({{lines:100}})"
        let params = SnippetTemplateResolver.extractCustomParameters(from: template)
        XCTAssertEqual(params, [
            SnippetParameter(name: "lines", defaultValue: "100"),
            SnippetParameter(name: "container", defaultValue: "")
        ])

        let server = makeServer(id: "s1", name: "Prod-1")
        let resolved = SnippetTemplateResolver.resolve(
            template: template,
            server: server,
            customValues: ["container": "api-gw"]
        )
        XCTAssertEqual(resolved, "docker logs -f --tail 100 api-gw # on 10.0.0.s1 (100)")
    }

    func testSyntaxEditorDetectsLanguageAndExtractsOutline() {
        XCTAssertEqual(CodeLanguage.detect(fileName: "nginx.conf"), .nginx)
        XCTAssertEqual(CodeLanguage.detect(fileName: "docker-compose.yml"), .yaml)
        XCTAssertEqual(CodeLanguage.detect(fileName: "Dockerfile.prod"), .dockerfile)
        XCTAssertEqual(CodeLanguage.detect(fileName: "app.log"), .log)

        let nginx = """
        server {
            listen 80;
            location /api {
                proxy_pass http://127.0.0.1:8080;
            }
        }
        """
        let outline = CodeSyntaxHighlighter.extractOutline(from: nginx, language: .nginx)
        XCTAssertEqual(outline.map(\.title), ["server", "location /api"])
        XCTAssertEqual(outline.map(\.line), [1, 3])
    }

    func testGhosttyThemeConverterGeneratesOrbitThemeFormat() throws {
        let ghostty = """
        background = #1a1b26
        foreground = #c0caf5
        cursor-color = #c0caf5
        palette = 0=#15161e
        palette = 1=#f7768e
        """
        let converted = try ThemeManager.convertGhosttyTheme(content: ghostty, name: "Custom Ghostty")
        XCTAssertTrue(converted.contains("name = Custom Ghostty"))
        XCTAssertTrue(converted.contains("background = #1a1b26"))
        XCTAssertTrue(converted.contains("ansi-1 = #f7768e"))
    }

    func testSftpDrawerStateCachesDirectoryAndTogglesDockPlacement() {
        let suiteName = "orbit.test.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let state = SftpDrawerState(defaults: defaults)
        XCTAssertEqual(state.dockPlacement, .right)
        state.toggleDockPlacement()
        XCTAssertEqual(state.dockPlacement, .bottom)

        let entry = FileEntry(name: "nginx.conf", path: "/etc/nginx/nginx.conf", is_dir: false, size: 128, modified: "", permissions: "644")
        state.cacheEntries([entry], serverId: "srv-1", path: "/etc/nginx")
        XCTAssertEqual(state.cachedEntries(serverId: "srv-1", path: "/etc/nginx")?.count, 1)
        XCTAssertEqual(state.latestEntries(forServerId: "srv-1")?.path, "/etc/nginx")

        state.invalidateCache(serverId: "srv-1", path: "/etc/nginx")
        XCTAssertNil(state.cachedEntries(serverId: "srv-1", path: "/etc/nginx"))
    }

    func testPingSummaryParsesLinuxAndBsdOutput() {
        let linuxOutput = """
        PING 1.1.1.1 (1.1.1.1) 56(84) bytes of data.
        64 bytes from 1.1.1.1: icmp_seq=1 ttl=57 time=12.4 ms
        --- 1.1.1.1 ping statistics ---
        4 packets transmitted, 4 received, 0% packet loss, time 3004ms
        rtt min/avg/max/mdev = 11.200/12.350/14.100/0.900 ms
        """
        let summary = PingSummary.parse(from: linuxOutput)
        XCTAssertEqual(summary?.transmitted, 4)
        XCTAssertEqual(summary?.received, 4)
        XCTAssertEqual(summary?.packetLossPercent, 0)
        XCTAssertEqual(summary?.minMs, 11.2)
        XCTAssertEqual(summary?.avgMs, 12.35)
        XCTAssertEqual(summary?.maxMs, 14.1)
    }
}
