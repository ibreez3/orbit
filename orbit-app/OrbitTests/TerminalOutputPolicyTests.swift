import XCTest
import SwiftTerm
@testable import Orbit

@MainActor
final class TerminalOutputPolicyTests: XCTestCase {
    private func policy(_ snapshot: TerminalInputStateSnapshot?, backlog: Int = 0,
                        active: Bool = true, focused: Bool = true, keywords: Bool = true) -> TerminalOutputPolicy {
        TerminalOutputPolicy(snapshot: snapshot, backlog: backlog, isActiveTab: active,
                             isFocusedPane: focused, keywordsEnabled: keywords)
    }

    func testAlternateBufferAndEveryMouseModeDisableDecorations() throws {
        for mode in [1049, 9, 1000, 1002, 1003] {
            let view = OrbitTerminalView()
            view.feed(text: "\u{1b}[?\(mode)h")
            let result = policy(try XCTUnwrap(view.terminalInputStateSnapshot()))
            XCTAssertTrue(result.isTUI, "mode \(mode)")
            XCTAssertFalse(result.shouldInjectKeywords)
            XCTAssertFalse(result.shouldScanErrors)
            XCTAssertEqual(result.interactionMode, .tui)
        }
    }

    func testBracketedPasteAndNilSnapshotRemainNormalShell() {
        let view = OrbitTerminalView()
        view.feed(text: "\u{1b}[?2004h")
        for snapshot in [nil, view.terminalInputStateSnapshot()] {
            let result = policy(snapshot)
            XCTAssertFalse(result.isTUI)
            XCTAssertTrue(result.shouldInjectKeywords)
            XCTAssertTrue(result.shouldScanErrors)
        }
    }

    func testBacklogBoundaryKeywordToggleAndErrorOwnership() {
        XCTAssertTrue(policy(nil, backlog: 512 * 1024).shouldInjectKeywords)
        XCTAssertFalse(policy(nil, backlog: 512 * 1024 + 1).shouldInjectKeywords)
        XCTAssertFalse(policy(nil, keywords: false).shouldInjectKeywords)
        XCTAssertFalse(policy(nil, active: false).shouldScanErrors)
        XCTAssertFalse(policy(nil, focused: false).shouldScanErrors)
        XCTAssertTrue(policy(nil, active: false).shouldInjectKeywords)
    }

    func testChunkEnteringTUIForcesPolicyBeforeNextSnapshot() {
        XCTAssertTrue(TerminalOutputPolicy.chunkEntersTUI(Data("\u{1b}[?1049h".utf8)))
        XCTAssertTrue(TerminalOutputPolicy.chunkEntersTUI(Data("prefix\u{1b}[?1000h".utf8)))
        XCTAssertFalse(TerminalOutputPolicy.chunkEntersTUI(Data("plain ERROR".utf8)))

        let result = TerminalOutputPolicy(
            snapshot: nil, backlog: 0, isActiveTab: true, isFocusedPane: true,
            keywordsEnabled: true, forceTUI: true
        )
        XCTAssertTrue(result.isTUI)
        XCTAssertFalse(result.shouldInjectKeywords)
        XCTAssertFalse(result.shouldScanErrors)
    }

    func testOutputPipelineLeavesTUIBytesUndecoratedAndRestoresShellHighlighting() throws {
        let state = AppState()
        state.tabs = [TabItem(id: "tab", type: .terminal, serverId: nil, connectionTarget: .local,
                             serverName: "Local", title: "Local", sessionId: "session")]
        state.activeTabId = "tab"
        state.keywordHighlights = [KeywordHighlight(id: "error", pattern: "ERROR", colorHex: "#ff0000", enabled: true)]
        let view = OrbitTerminalView()
        let coordinator = TerminalView.Coordinator(channelId: "session", connectionTarget: .local,
                                                    tabId: "tab", sessionGeneration: 0, appState: state)
        coordinator.terminalView = view
        coordinator.sessionId = "session"
        func feed(_ text: String) { coordinator.handleOutput(Data(text.utf8), queuedBytes: 0, terminalView: view) }
        feed("\u{1b}[?1049h\u{1b}[?1000h\u{1b}[2J\u{1b}[H")
        feed("ERROR: 中文")
        let tui = try XCTUnwrap(view.terminalContentSnapshot(region: .viewport))
        XCTAssertEqual(tui.rows[0].cells[0].attribute.fg, .defaultColor)
        XCTAssertNil(state.tabState.activeTabError)

        feed("\u{1b}[?1000l\u{1b}[?1049l\u{1b}[2J\u{1b}[H")
        feed("ERROR: shell")
        let shell = try XCTUnwrap(view.terminalContentSnapshot(region: .viewport))
        XCTAssertNotEqual(shell.rows[0].cells[0].attribute.fg, .defaultColor)
    }

    func testEnteringTUIDiscardsPendingAIQuestionAndDoesNotInterceptNewQuestion() async {
        let state = AppState()
        let view = OrbitTerminalView()
        let coordinator = TerminalView.Coordinator(channelId: nil, connectionTarget: .local,
                                                    tabId: "tab", sessionGeneration: 0, appState: state)
        coordinator.terminalView = view
        let unexpected = expectation(forNotification: .askAI, object: nil)
        unexpected.isInverted = true
        coordinator.send(source: view, data: Array("! pending".utf8)[...])
        coordinator.handleOutput(Data("\u{1b}[?1049h".utf8), queuedBytes: 0, terminalView: view)
        coordinator.send(source: view, data: Array("! agent command\r".utf8)[...])
        coordinator.handleOutput(Data("\u{1b}[?1049l".utf8), queuedBytes: 0, terminalView: view)
        coordinator.send(source: view, data: [0x0d][...])
        await fulfillment(of: [unexpected], timeout: 0.1)
    }
}

@MainActor
final class KeywordHighlightTests: XCTestCase {
    private func makeIsolatedDefaults() -> (UserDefaults, String) {
        let suite = "KeywordHighlightTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suite)!
        return (defaults, suite)
    }

    func testDefaultRulesAreUniqueAndValid() {
        let ids = KeywordHighlight.defaults.map(\.id)
        XCTAssertEqual(ids.count, Set(ids).count)
        XCTAssertEqual(KeywordHighlight.defaults.count, 15)
        for rule in KeywordHighlight.defaults {
            XCTAssertNil(KeywordHighlight.validatePattern(rule.pattern), "invalid default rule \(rule.id): \(rule.pattern)")
            XCTAssertTrue(rule.isBuiltInRule)
            XCTAssertFalse(rule.isCustomRule)
            XCTAssertFalse(rule.isPluginRule)
        }
    }

    func testPatternValidationRejectsEmptyInvalidAndEmptyMatchingRegex() {
        XCTAssertNotNil(KeywordHighlight.validatePattern(""))
        XCTAssertNotNil(KeywordHighlight.validatePattern("   \n  "))
        XCTAssertNotNil(KeywordHighlight.validatePattern("[unclosed"))
        XCTAssertNotNil(KeywordHighlight.validatePattern("ERROR|"))
        XCTAssertNotNil(KeywordHighlight.validatePattern(".*"))
        XCTAssertNotNil(KeywordHighlight.validatePattern("a*"))
        XCTAssertNil(KeywordHighlight.validatePattern(#"\bINFO\b"#))
        XCTAssertNil(KeywordHighlight.validatePattern("WARN(ING)?"))
    }

    func testLegacyMigrationSeedsNewDefaultsOnceWithoutResurrectingDeletedRules() throws {
        let (defaults, suite) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let legacySaved: [KeywordHighlight] = [
            KeywordHighlight(id: "kw-user", pattern: "MY_CUSTOM", colorHex: "#00FFAA", enabled: true),
            KeywordHighlight(id: "err", pattern: "ERROR", colorHex: "#FF4444", enabled: true),
            // intentionally omit legacy "warn" to simulate user deletion
            KeywordHighlight(id: "plugin:demo:p1", pattern: "DEMO_RULE", colorHex: "#123456", enabled: false),
        ]
        defaults.set(try JSONEncoder().encode(legacySaved), forKey: AppState.keywordHighlightsDefaultsKey)

        let state = AppState()
        state.loadKeywords(from: defaults)

        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == "kw-user" }))
        XCTAssertFalse(state.keywordHighlights.contains(where: { $0.id == "warn" }))
        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == "info" }))
        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == "ipv4" }))

        let infoIdx = try XCTUnwrap(state.keywordHighlights.firstIndex(where: { $0.id == "info" }))
        let pluginIdx = try XCTUnwrap(state.keywordHighlights.firstIndex(where: { $0.id == "plugin:demo:p1" }))
        XCTAssertLessThan(infoIdx, pluginIdx)

        // Delete a newly seeded default and reload; it must not be re-added.
        state.deleteKeyword("info", defaults: defaults)
        state.loadKeywords(from: defaults)
        XCTAssertFalse(state.keywordHighlights.contains(where: { $0.id == "info" }))
    }

    func testCRUDResetAndPluginTogglePreservation() throws {
        let (defaults, suite) = makeIsolatedDefaults()
        defer { defaults.removePersistentDomain(forName: suite) }

        let state = AppState()
        state.keywordHighlights = KeywordHighlight.defaults + [
            KeywordHighlight(id: "plugin:com.orbit.k8s:k1", pattern: "CrashLoopBackOff", colorHex: "#FF453A", enabled: true)
        ]

        // Custom rule is inserted before built-in rules
        let added = try XCTUnwrap(state.addKeyword(pattern: "  ORDER_ERR  ", colorHex: "#00ff88", defaults: defaults))
        XCTAssertEqual(added.pattern, "ORDER_ERR")
        XCTAssertEqual(added.colorHex, "#00FF88")
        XCTAssertEqual(state.keywordHighlights.first?.id, added.id)

        // Invalid custom rule is rejected
        XCTAssertNil(state.addKeyword(pattern: "ERROR|", colorHex: "#FF0000", defaults: defaults))

        // Update custom rule
        state.updateKeyword(id: added.id, pattern: "ORDER_FAIL", colorHex: "#112233", enabled: false, defaults: defaults)
        let updated = try XCTUnwrap(state.keywordHighlights.first(where: { $0.id == added.id }))
        XCTAssertEqual(updated.pattern, "ORDER_FAIL")
        XCTAssertEqual(updated.colorHex, "#112233")
        XCTAssertFalse(updated.enabled)

        // Plugin rule: only enabled can change; delete is ignored
        state.updateKeyword(id: "plugin:com.orbit.k8s:k1", pattern: "MUTATED", colorHex: "#000000", enabled: false, defaults: defaults)
        let pluginAfterUpdate = try XCTUnwrap(state.keywordHighlights.first(where: { $0.id == "plugin:com.orbit.k8s:k1" }))
        XCTAssertEqual(pluginAfterUpdate.pattern, "CrashLoopBackOff")
        XCTAssertEqual(pluginAfterUpdate.colorHex, "#FF453A")
        XCTAssertFalse(pluginAfterUpdate.enabled)

        state.deleteKeyword("plugin:com.orbit.k8s:k1", defaults: defaults)
        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == "plugin:com.orbit.k8s:k1" }))

        // Plugin contribution reload preserves disabled toggle state
        let manifest = PluginManifest(
            apiVersion: "orbit.plugin/v1",
            id: "com.orbit.k8s",
            name: "K8s",
            version: "1.0.0",
            minOrbitVersion: nil,
            author: "",
            description: "",
            homepage: nil,
            runtime: PluginRuntimeSpec(type: "declarative", command: nil, args: [], timeoutMs: 30000, lifecycle: nil),
            configSchema: [],
            secrets: [],
            permissions: [],
            contributes: PluginContributes(
                inventoryProvider: nil,
                panels: [],
                commands: [],
                sftpActions: [],
                aiPolicy: nil,
                aiTools: [],
                highlights: [PluginHighlightRule(id: "k1", pattern: "CrashLoopBackOff", colorHex: "#FF453A")],
                snippets: []
            )
        )
        let catalog = PluginCatalogResponse(
            pluginsDir: "/tmp",
            installed: [
                InstalledPluginView(
                    id: "com.orbit.k8s",
                    manifest: manifest,
                    path: "/tmp/k8s",
                    enabled: true,
                    pinned: false,
                    pinOrder: 0,
                    config: .object([:]),
                    configuredSecrets: [],
                    loadError: nil
                )
            ]
        )
        state.toolState.pluginCatalog = catalog
        state.applyDeclarativePluginContributions(from: catalog)
        XCTAssertEqual(state.keywordHighlights.first(where: { $0.id == "plugin:com.orbit.k8s:k1" })?.enabled, false)

        // Reset restores removed built-in rules while keeping custom and plugin rules
        state.deleteKeyword("err", defaults: defaults)
        state.resetKeywordsToDefaults(defaults: defaults)
        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == "err" }))
        XCTAssertTrue(state.keywordHighlights.contains(where: { $0.id == added.id }))
        XCTAssertEqual(state.keywordHighlights.first(where: { $0.id == "plugin:com.orbit.k8s:k1" })?.enabled, false)
    }

    func testKeywordInjectorHighlightsNewDefaultsSafelyAndPreservesANSI() {
        KeywordInjector.clearRegexCache()

        // Highlights new default rules
        let sample = "INFO Exception denied timeout 10.0.0.1"
        let highlighted = String(decoding: KeywordInjector.highlight(Data(sample.utf8), keywords: KeywordHighlight.defaults), as: UTF8.self)
        for token in ["INFO", "Exception", "denied", "timeout", "10.0.0.1"] {
            XCTAssertTrue(highlighted.contains("\(token)\u{1b}[0m"), "expected \(token) highlighted in \(highlighted)")
        }

        // Ignores zero-length matching regexes
        let zeroLenRules = [
            KeywordHighlight(id: "z1", pattern: "a*", colorHex: "#FF0000", enabled: true),
            KeywordHighlight(id: "z2", pattern: "ERROR|", colorHex: "#00FF00", enabled: true),
        ]
        let unchanged = String(decoding: KeywordInjector.highlight(Data("hello world".utf8), keywords: zeroLenRules), as: UTF8.self)
        XCTAssertEqual(unchanged, "hello world")

        // Does not corrupt ANSI escape sequences containing digits
        let ansiInput = "\u{1b}[38;5;200m200\u{1b}[0m"
        let numRule = [KeywordHighlight(id: "num", pattern: #"\b200\b"#, colorHex: "#00FF00", enabled: true)]
        let ansiOut = String(decoding: KeywordInjector.highlight(Data(ansiInput.utf8), keywords: numRule), as: UTF8.self)
        XCTAssertTrue(ansiOut.hasPrefix("\u{1b}[38;5;200m"))
        XCTAssertTrue(ansiOut.contains("m200\u{1b}[0m\u{1b}[0m"))

        // Word boundary matches immediately after ANSI escape code
        let boldInfo = "\u{1b}[1mINFO\u{1b}[0m ready"
        let infoOut = String(decoding: KeywordInjector.highlight(Data(boldInfo.utf8), keywords: KeywordHighlight.defaults), as: UTF8.self)
        XCTAssertTrue(infoOut.hasPrefix("\u{1b}[1m\u{1b}[38;5;"))
        XCTAssertTrue(infoOut.contains("mINFO\u{1b}[0m\u{1b}[0m"))

        // Higher-priority rule wins over overlapping lower-priority rule without nested resets
        let overlapRules = [
            KeywordHighlight(id: "custom", pattern: "ERROR_CODE", colorHex: "#00FF00", enabled: true),
            KeywordHighlight(id: "err", pattern: "ERROR", colorHex: "#FF0000", enabled: true),
        ]
        let overlapOut = String(decoding: KeywordInjector.highlight(Data("ERROR_CODE".utf8), keywords: overlapRules), as: UTF8.self)
        XCTAssertEqual(overlapOut.components(separatedBy: "\u{1b}[0m").count - 1, 1)
        XCTAssertTrue(overlapOut.contains("mERROR_CODE\u{1b}[0m"))
    }
}
