import WebKit
import XCTest
@testable import Orbit

private final class StubNavigationAction: WKNavigationAction {
    private let stubRequest: URLRequest

    init(url: URL) {
        self.stubRequest = URLRequest(url: url)
        super.init()
    }

    override var request: URLRequest {
        stubRequest
    }
}

private final class StubURLSchemeTask: NSObject, WKURLSchemeTask {
    let request: URLRequest
    var receivedResponse: URLResponse?
    var receivedData = Data()
    var didFinishCalled = false
    var failedError: Error?

    init(url: URL) {
        self.request = URLRequest(url: url)
        super.init()
    }

    func didReceive(_ response: URLResponse) {
        receivedResponse = response
    }

    func didReceive(_ data: Data) {
        receivedData.append(data)
    }

    func didFinish() {
        didFinishCalled = true
    }

    func didFailWithError(_ error: Error) {
        failedError = error
    }
}

final class PluginWorkspaceTabTests: XCTestCase {
    func testDecodesOppV11ManifestFields() throws {
        let json = """
        {
          "apiVersion": "orbit.plugin/v1.1",
          "id": "com.orbit.testing",
          "name": "测试工作台",
          "version": "0.1.0",
          "author": "Orbit",
          "description": "Testing plugin",
          "runtime": {
            "type": "process",
            "lifecycle": "daemon",
            "command": "bin/orbit-testing-engine",
            "args": [],
            "timeoutMs": 60000
          },
          "configSchema": [],
          "secrets": [],
          "permissions": ["panel.render", "ssh.tunnel"],
          "contributes": {
            "panels": [{
              "id": "testing-workbench",
              "title": "测试工作台",
              "icon": "flask",
              "location": "workspace_tab",
              "renderer": "webview",
              "entry": "ui/index.html",
              "scope": "any"
            }],
            "commands": [],
            "sftpActions": [],
            "aiTools": [],
            "highlights": [],
            "snippets": []
          }
        }
        """
        let manifest = try JSONDecoder().decode(PluginManifest.self, from: Data(json.utf8))
        XCTAssertEqual(manifest.runtime.lifecycle, "daemon")
        XCTAssertEqual(manifest.contributes.panels.first?.isWorkspaceTab, true)
        XCTAssertEqual(manifest.contributes.panels.first?.isWebView, true)
        XCTAssertEqual(manifest.contributes.panels.first?.entry, "ui/index.html")
    }

    @MainActor
    func testOpenPluginWorkspaceTabDeduplicatesAndClosesOnDisable() {
        let appState = AppState()
        appState.openPluginWorkspaceTab(
            pluginId: "com.orbit.testing",
            panelId: "testing-workbench",
            title: "测试工作台",
            icon: "flask"
        )
        appState.openPluginWorkspaceTab(
            pluginId: "com.orbit.testing",
            panelId: "testing-workbench",
            title: "测试工作台",
            icon: "flask"
        )
        let pluginTabs = appState.tabs.filter { $0.type == .plugin }
        XCTAssertEqual(pluginTabs.count, 1)
        XCTAssertEqual(appState.activeTabId, pluginTabs.first?.id)

        appState.closePluginWorkspaceTabs(pluginId: "com.orbit.testing")
        XCTAssertTrue(appState.tabs.filter { $0.type == .plugin }.isEmpty)
    }

    @MainActor
    func testNavigationPolicyCancelsHttpsAndRestrictsToPluginOrigin() {
        var openedURLs: [URL] = []
        let coordinator = PluginWKWebViewRepresentable.Coordinator(
            pluginId: "com.orbit.testing",
            resolvePluginDir: { _ in nil },
            openExternalURL: { openedURLs.append($0) }
        )
        let webView = WKWebView()

        func policy(for urlString: String) -> WKNavigationActionPolicy {
            var decided: WKNavigationActionPolicy?
            let action = StubNavigationAction(url: URL(string: urlString)!)
            coordinator.webView(webView, decidePolicyFor: action) { decided = $0 }
            return decided!
        }

        let httpsURL = URL(string: "https://example.com/docs")!
        XCTAssertEqual(policy(for: httpsURL.absoluteString), .cancel)
        XCTAssertEqual(openedURLs, [httpsURL])

        let httpURL = URL(string: "http://example.com/status")!
        XCTAssertEqual(policy(for: httpURL.absoluteString), .cancel)
        XCTAssertEqual(openedURLs, [httpsURL, httpURL])

        XCTAssertEqual(policy(for: "orbit-plugin://com.orbit.testing/ui/index.html"), .allow)
        XCTAssertEqual(openedURLs.count, 2)

        XCTAssertEqual(policy(for: "orbit-plugin://com.orbit.other/ui/index.html"), .cancel)
        XCTAssertEqual(policy(for: "file:///etc/passwd"), .cancel)
        XCTAssertEqual(policy(for: "javascript:alert(1)"), .cancel)
        XCTAssertEqual(openedURLs.count, 2)
    }

    @MainActor
    func testCrossHostRequestIsRejectedAndCspIsNarrowed() throws {
        let tempDir = FileManager.default.temporaryDirectory
            .appendingPathComponent("orbit-plugin-scheme-\(UUID().uuidString)", isDirectory: true)
        let uiDir = tempDir.appendingPathComponent("ui", isDirectory: true)
        try FileManager.default.createDirectory(at: uiDir, withIntermediateDirectories: true)
        try Data("<h1>ok</h1>".utf8).write(to: uiDir.appendingPathComponent("index.html"))
        defer { try? FileManager.default.removeItem(at: tempDir) }

        var resolvedIds: [String] = []
        let handler = OrbitPluginSchemeHandler(allowedPluginId: "com.orbit.testing") { pid in
            resolvedIds.append(pid)
            return pid == "com.orbit.testing" ? tempDir.path : nil
        }
        let webView = WKWebView()

        let crossHostTask = StubURLSchemeTask(url: URL(string: "orbit-plugin://com.orbit.other/ui/index.html")!)
        handler.webView(webView, start: crossHostTask)
        XCTAssertEqual((crossHostTask.receivedResponse as? HTTPURLResponse)?.statusCode, 403)
        XCTAssertTrue(crossHostTask.didFinishCalled)
        XCTAssertTrue(resolvedIds.isEmpty)

        let sameHostTask = StubURLSchemeTask(url: URL(string: "orbit-plugin://com.orbit.testing/ui/index.html")!)
        handler.webView(webView, start: sameHostTask)
        let okResponse = sameHostTask.receivedResponse as? HTTPURLResponse
        XCTAssertEqual(okResponse?.statusCode, 200)
        XCTAssertTrue(sameHostTask.didFinishCalled)
        let csp = okResponse?.value(forHTTPHeaderField: "Content-Security-Policy") ?? ""
        XCTAssertTrue(csp.contains("orbit-plugin://com.orbit.testing"))
        XCTAssertTrue(csp.contains("form-action 'none'"))
        XCTAssertTrue(csp.contains("base-uri 'none'"))
        XCTAssertTrue(csp.contains("frame-src 'none'"))
        XCTAssertFalse(csp.contains("orbit-plugin:;"))
        XCTAssertFalse(csp.contains("orbit-plugin: '"))

        var resolvedBridge: [(String, Bool, String)] = []
        let coordinator = PluginWKWebViewRepresentable.Coordinator(
            pluginId: "com.orbit.testing",
            permissions: ["clipboard.read"],
            resolvePluginDir: { _ in tempDir.path },
            readClipboard: { "secret" }
        )
        coordinator.onBridgeResolve = { id, ok, payload in
            resolvedBridge.append((id, ok, payload))
        }
        let body: [String: Any] = ["id": "p-1", "kind": "clipboard_read"]
        coordinator.handleBridgeMessage(
            body: body,
            isMainFrame: true,
            originProtocol: "orbit-plugin",
            originHost: "com.orbit.other"
        )
        coordinator.handleBridgeMessage(
            body: body,
            isMainFrame: false,
            originProtocol: "orbit-plugin",
            originHost: "com.orbit.testing"
        )
        coordinator.handleBridgeMessage(
            body: body,
            isMainFrame: true,
            originProtocol: "https",
            originHost: "com.orbit.testing"
        )
        XCTAssertTrue(resolvedBridge.isEmpty)
    }

    @MainActor
    func testCoordinatorDeallocatesWithoutRetainCycle() {
        weak var probe: PluginWKWebViewRepresentable.Coordinator?
        var resolveCalledAfterDisconnect = false
        autoreleasepool {
            let coordinator = PluginWKWebViewRepresentable.Coordinator(
                pluginId: "com.orbit.testing",
                resolvePluginDir: { _ in
                    resolveCalledAfterDisconnect = true
                    return "/tmp"
                }
            )
            probe = coordinator
            let handler = coordinator.schemeHandler!
            let controller = WKUserContentController()
            controller.add(coordinator, name: "orbitRpc")
            let config = WKWebViewConfiguration()
            config.userContentController = controller
            config.setURLSchemeHandler(handler, forURLScheme: "orbit-plugin")
            let webView = WKWebView(frame: .zero, configuration: config)
            webView.navigationDelegate = coordinator
            coordinator.webView = webView

            PluginWKWebViewRepresentable.dismantleNSView(webView, coordinator: coordinator)
            XCTAssertNil(webView.navigationDelegate)
            XCTAssertNil(coordinator.webView)

            let task = StubURLSchemeTask(url: URL(string: "orbit-plugin://com.orbit.testing/ui/index.html")!)
            handler.webView(webView, start: task)
            XCTAssertFalse(resolveCalledAfterDisconnect)
            XCTAssertNotNil(task.failedError)
        }
        XCTAssertNil(probe)
    }

    @MainActor
    func testClipboardReadRejectedWithoutPermission() {
        var readCount = 0
        var writeCount = 0
        var results: [(String, Bool, String)] = []

        let coordinator = PluginWKWebViewRepresentable.Coordinator(
            pluginId: "com.orbit.testing",
            permissions: ["panel.render", "clipboard.write"],
            resolvePluginDir: { _ in nil },
            readClipboard: {
                readCount += 1
                return "copied-value"
            },
            writeClipboard: { _ in
                writeCount += 1
            }
        )
        coordinator.onBridgeResolve = { id, ok, payload in
            results.append((id, ok, payload))
        }

        coordinator.handleBridgeMessage(
            body: ["id": "p-1", "kind": "clipboard_read"],
            isMainFrame: true,
            originProtocol: "orbit-plugin",
            originHost: "com.orbit.testing"
        )
        XCTAssertEqual(readCount, 0)
        XCTAssertEqual(results.count, 1)
        XCTAssertEqual(results[0].0, "p-1")
        XCTAssertEqual(results[0].1, false)

        coordinator.permissions = ["panel.render"]
        coordinator.handleBridgeMessage(
            body: ["id": "c-1", "kind": "clipboard_write", "text": "hello"],
            isMainFrame: true,
            originProtocol: "orbit-plugin",
            originHost: "com.orbit.testing"
        )
        XCTAssertEqual(writeCount, 0)
        XCTAssertEqual(results.count, 2)
        XCTAssertEqual(results[1].0, "c-1")
        XCTAssertEqual(results[1].1, false)

        coordinator.permissions = ["clipboard.read"]
        coordinator.handleBridgeMessage(
            body: ["id": "p-2", "kind": "clipboard_read"],
            isMainFrame: true,
            originProtocol: "orbit-plugin",
            originHost: "com.orbit.testing"
        )
        XCTAssertEqual(readCount, 1)
        XCTAssertEqual(results.count, 3)
        XCTAssertEqual(results[2].0, "p-2")
        XCTAssertEqual(results[2].1, true)
        XCTAssertEqual(results[2].2, "\"copied-value\"")
    }
}
