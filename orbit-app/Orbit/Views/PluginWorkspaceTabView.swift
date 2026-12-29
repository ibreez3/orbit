import AppKit
import SwiftUI
import WebKit

final class OrbitPluginSchemeHandler: NSObject, WKURLSchemeHandler {
    let allowedPluginId: String
    private var resolvePluginDir: ((String) -> String?)?

    init(allowedPluginId: String, resolvePluginDir: @escaping (String) -> String?) {
        self.allowedPluginId = allowedPluginId
        self.resolvePluginDir = resolvePluginDir
    }

    func disconnect() {
        resolvePluginDir = nil
    }

    static func contentSecurityPolicy(for pluginId: String) -> String {
        let origin = "orbit-plugin://\(pluginId)"
        return "default-src 'self' \(origin); script-src 'self' \(origin) 'unsafe-inline'; style-src 'self' 'unsafe-inline' \(origin); img-src 'self' data: \(origin); font-src 'self' data: \(origin); connect-src 'self' \(origin); form-action 'none'; base-uri 'none'; frame-src 'none';"
    }

    func webView(_ webView: WKWebView, start urlSchemeTask: WKURLSchemeTask) {
        guard let url = urlSchemeTask.request.url else {
            urlSchemeTask.didFailWithError(NSError(domain: "OrbitPlugin", code: 400))
            return
        }

        guard url.scheme?.lowercased() == "orbit-plugin",
              let pluginId = url.host,
              !pluginId.isEmpty,
              pluginId == allowedPluginId else {
            let response = HTTPURLResponse(
                url: url,
                statusCode: 403,
                httpVersion: "HTTP/1.1",
                headerFields: ["Content-Type": "text/plain; charset=utf-8"]
            )!
            urlSchemeTask.didReceive(response)
            urlSchemeTask.didReceive(Data("Forbidden".utf8))
            urlSchemeTask.didFinish()
            return
        }

        guard let rootPath = resolvePluginDir?(pluginId) else {
            urlSchemeTask.didFailWithError(NSError(domain: "OrbitPlugin", code: 404))
            return
        }

        let rawRelative = url.path.trimmingCharacters(in: CharacterSet(charactersIn: "/"))
        let relativePath = rawRelative.isEmpty ? "ui/index.html" : rawRelative
        let rootURL = URL(fileURLWithPath: rootPath).resolvingSymlinksInPath()
        let fileURL = rootURL.appendingPathComponent(relativePath).resolvingSymlinksInPath()

        let rootPrefix = rootURL.path.hasSuffix("/") ? rootURL.path : rootURL.path + "/"
        guard fileURL.path.hasPrefix(rootPrefix),
              let data = try? Data(contentsOf: fileURL) else {
            let response = HTTPURLResponse(
                url: url,
                statusCode: 404,
                httpVersion: "HTTP/1.1",
                headerFields: ["Content-Type": "text/plain; charset=utf-8"]
            )!
            urlSchemeTask.didReceive(response)
            urlSchemeTask.didReceive(Data("Not Found".utf8))
            urlSchemeTask.didFinish()
            return
        }

        let response = HTTPURLResponse(
            url: url,
            statusCode: 200,
            httpVersion: "HTTP/1.1",
            headerFields: [
                "Content-Type": Self.mimeType(for: fileURL.pathExtension),
                "Cache-Control": "no-cache",
                "Content-Security-Policy": Self.contentSecurityPolicy(for: allowedPluginId),
            ]
        )!
        urlSchemeTask.didReceive(response)
        urlSchemeTask.didReceive(data)
        urlSchemeTask.didFinish()
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: WKURLSchemeTask) {}

    private static func mimeType(for ext: String) -> String {
        switch ext.lowercased() {
        case "html": return "text/html; charset=utf-8"
        case "js", "mjs": return "application/javascript; charset=utf-8"
        case "css": return "text/css; charset=utf-8"
        case "json": return "application/json; charset=utf-8"
        case "svg": return "image/svg+xml"
        case "png": return "image/png"
        case "jpg", "jpeg": return "image/jpeg"
        case "woff2": return "font/woff2"
        case "woff": return "font/woff"
        case "ttf": return "font/ttf"
        default: return "application/octet-stream"
        }
    }
}

struct PluginWorkspaceTabView: View {
    @EnvironmentObject var toolState: ToolState
    @EnvironmentObject var themeState: ThemeState
    @Environment(\.orbitThemeChrome) private var chrome
    let tab: TabItem
    let isActive: Bool
    let appState: AppState

    private var installedPlugin: InstalledPluginView? {
        guard let pid = tab.pluginId else { return nil }
        return toolState.pluginCatalog?.installed.first(where: { $0.id == pid })
    }

    private var panelSpec: PluginPanelContribution? {
        guard let panelId = tab.pluginPanelId else { return installedPlugin?.manifest.contributes.panels.first }
        return installedPlugin?.manifest.contributes.panels.first(where: { $0.id == panelId })
    }

    private var entryURL: URL? {
        guard let pid = tab.pluginId,
              let entry = panelSpec?.entry?.trimmingCharacters(in: CharacterSet(charactersIn: "/")),
              !entry.isEmpty else {
            return nil
        }
        return URL(string: "orbit-plugin://\(pid)/\(entry)")
    }

    private var themePayload: [String: String] {
        let isDark = chrome.colorScheme == .dark
        return [
            "colorScheme": isDark ? "dark" : "light",
            "--orbit-bg": hexString(chrome.windowBg, fallback: isDark ? "#181825" : "#f6f7f9"),
            "--orbit-surface": hexString(chrome.sidebarBg, fallback: isDark ? "#1e1e2e" : "#ffffff"),
            "--orbit-card": hexString(chrome.cardBg, fallback: isDark ? "#242437" : "#f2f3f5"),
            "--orbit-elevated": hexString(chrome.elevatedBg, fallback: isDark ? "#2a2a40" : "#ffffff"),
            "--orbit-input": hexString(chrome.inputBg, fallback: isDark ? "#141420" : "#ffffff"),
            "--orbit-border": isDark ? "rgba(255,255,255,0.10)" : "rgba(15,23,42,0.10)",
            "--orbit-border-strong": isDark ? "rgba(255,255,255,0.18)" : "rgba(15,23,42,0.18)",
            "--orbit-accent": hexString(chrome.accentColor, fallback: isDark ? "#89b4fa" : "#2563eb"),
            "--orbit-on-accent": hexString(chrome.onAccent, fallback: isDark ? "#11111b" : "#ffffff"),
            "--orbit-text": hexString(chrome.text, fallback: isDark ? "#cdd6f4" : "#111827"),
            "--orbit-subtext": hexString(chrome.subtext, fallback: isDark ? "#9399b2" : "#6b7280"),
            "--orbit-success": hexString(chrome.success, fallback: isDark ? "#a6e3a1" : "#16a34a"),
            "--orbit-warning": hexString(chrome.warning, fallback: isDark ? "#f9e2af" : "#d97706"),
            "--orbit-danger": hexString(chrome.danger, fallback: isDark ? "#f38ba8" : "#dc2626"),
        ]
    }

    var body: some View {
        let _ = themeState.theme
        if let pid = tab.pluginId,
           let url = entryURL {
            PluginWKWebViewRepresentable(
                pluginId: pid,
                permissions: installedPlugin?.manifest.permissions ?? [],
                entryURL: url,
                themePayload: themePayload,
                resolvePluginDir: { id in
                    toolState.pluginCatalog?.installed.first(where: { $0.id == id })?.path
                }
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else {
            VStack(spacing: 10) {
                Image(systemName: "exclamationmark.triangle")
                    .font(.system(size: 26))
                    .foregroundStyle(.secondary)
                Text("无法加载插件工作台")
                    .font(.system(size: 14, weight: .semibold))
                Text("插件可能已被禁用、卸载或未声明有效的 webview 入口。")
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(chrome.windowBg)
        }
    }

    private func hexString(_ color: Color?, fallback: String) -> String {
        guard let color, let nsColor = NSColor(color).usingColorSpace(.sRGB) else {
            return fallback
        }
        let r = Int(round(max(0, min(1, nsColor.redComponent)) * 255))
        let g = Int(round(max(0, min(1, nsColor.greenComponent)) * 255))
        let b = Int(round(max(0, min(1, nsColor.blueComponent)) * 255))
        return String(format: "#%02x%02x%02x", r, g, b)
    }
}

struct PluginWKWebViewRepresentable: NSViewRepresentable {
    let pluginId: String
    let permissions: [String]
    let entryURL: URL
    let themePayload: [String: String]
    let resolvePluginDir: (String) -> String?

    func makeCoordinator() -> Coordinator {
        Coordinator(
            pluginId: pluginId,
            permissions: permissions,
            themePayload: themePayload,
            resolvePluginDir: resolvePluginDir
        )
    }

    func makeNSView(context: Context) -> WKWebView {
        let controller = WKUserContentController()
        let initialThemeJSON = context.coordinator.encodedThemeJSON()
        let bridgeScript = """
        (function() {
          const pending = new Map();
          let seq = 0;
          let currentTheme = \(initialThemeJSON);
          window.__orbitBridgeResolve = function(id, ok, payload) {
            const entry = pending.get(id);
            if (!entry) return;
            pending.delete(id);
            if (ok) entry.resolve(payload);
            else entry.reject(new Error(typeof payload === 'string' ? payload : JSON.stringify(payload)));
          };
          window.__orbitThemeUpdate = function(nextTheme) {
            currentTheme = nextTheme || currentTheme;
            window.dispatchEvent(new CustomEvent('orbit:theme', { detail: currentTheme }));
          };
          window.orbit = {
            call: function(method, params) {
              return new Promise(function(resolve, reject) {
                const id = 'r-' + (++seq);
                pending.set(id, { resolve: resolve, reject: reject });
                window.webkit.messageHandlers.orbitRpc.postMessage({
                  id: id,
                  kind: 'rpc',
                  method: String(method || ''),
                  params: params || {}
                });
              });
            },
            copyText: function(text) {
              return new Promise(function(resolve, reject) {
                const id = 'c-' + (++seq);
                pending.set(id, { resolve: resolve, reject: reject });
                window.webkit.messageHandlers.orbitRpc.postMessage({
                  id: id,
                  kind: 'clipboard_write',
                  text: String(text || '')
                });
              });
            },
            readClipboard: function() {
              return new Promise(function(resolve, reject) {
                const id = 'p-' + (++seq);
                pending.set(id, { resolve: resolve, reject: reject });
                window.webkit.messageHandlers.orbitRpc.postMessage({
                  id: id,
                  kind: 'clipboard_read'
                });
              });
            },
            getTheme: function() {
              return currentTheme;
            }
          };
        })();
        """
        controller.addUserScript(WKUserScript(source: bridgeScript, injectionTime: .atDocumentStart, forMainFrameOnly: true))
        controller.add(context.coordinator, name: "orbitRpc")

        let config = WKWebViewConfiguration()
        config.userContentController = controller
        config.setURLSchemeHandler(context.coordinator.schemeHandler, forURLScheme: "orbit-plugin")
        let webView = WKWebView(frame: .zero, configuration: config)
        webView.navigationDelegate = context.coordinator
        webView.setValue(false, forKey: "drawsBackground")
        context.coordinator.webView = webView
        webView.load(URLRequest(url: entryURL))
        return webView
    }

    func updateNSView(_ nsView: WKWebView, context: Context) {
        context.coordinator.resolvePluginDir = resolvePluginDir
        context.coordinator.permissions = permissions
        if context.coordinator.lastTheme != themePayload {
            context.coordinator.lastTheme = themePayload
            context.coordinator.pushTheme()
        }
    }

    static func dismantleNSView(_ nsView: WKWebView, coordinator: Coordinator) {
        nsView.configuration.userContentController.removeScriptMessageHandler(forName: "orbitRpc")
        nsView.configuration.userContentController.removeAllUserScripts()
        nsView.navigationDelegate = nil
        nsView.stopLoading()
        coordinator.disconnect()
    }

    final class Coordinator: NSObject, WKScriptMessageHandler, WKNavigationDelegate {
        let pluginId: String
        var permissions: [String]
        var lastTheme: [String: String]
        var resolvePluginDir: (String) -> String?
        let openExternalURL: (URL) -> Void
        let readClipboard: () -> String
        let writeClipboard: (String) -> Void
        var onBridgeResolve: ((String, Bool, String) -> Void)?
        private(set) var schemeHandler: OrbitPluginSchemeHandler!
        weak var webView: WKWebView?

        init(
            pluginId: String,
            permissions: [String] = [],
            themePayload: [String: String] = [:],
            resolvePluginDir: @escaping (String) -> String?,
            openExternalURL: @escaping (URL) -> Void = { NSWorkspace.shared.open($0) },
            readClipboard: @escaping () -> String = { NSPasteboard.general.string(forType: .string) ?? "" },
            writeClipboard: @escaping (String) -> Void = { text in
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(text, forType: .string)
            }
        ) {
            self.pluginId = pluginId
            self.permissions = permissions
            self.lastTheme = themePayload
            self.resolvePluginDir = resolvePluginDir
            self.openExternalURL = openExternalURL
            self.readClipboard = readClipboard
            self.writeClipboard = writeClipboard
            super.init()
            self.schemeHandler = OrbitPluginSchemeHandler(allowedPluginId: pluginId) { [weak self] pid in
                self?.resolvePluginDir(pid)
            }
        }

        func disconnect() {
            webView = nil
            schemeHandler.disconnect()
        }

        func hasPermission(_ required: String) -> Bool {
            permissions.contains { perm in
                let trimmed = perm.trimmingCharacters(in: .whitespacesAndNewlines)
                if trimmed == required { return true }
                if let head = trimmed.split(separator: ":", maxSplits: 1).first {
                    return head.trimmingCharacters(in: .whitespaces) == required
                }
                return false
            }
        }

        func encodedThemeJSON() -> String {
            guard let data = try? JSONSerialization.data(withJSONObject: lastTheme),
                  let text = String(data: data, encoding: .utf8) else {
                return "{}"
            }
            return text
        }

        func pushTheme() {
            let json = encodedThemeJSON()
            webView?.evaluateJavaScript("window.__orbitThemeUpdate && window.__orbitThemeUpdate(\(json));")
        }

        func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
            pushTheme()
        }

        func webView(
            _ webView: WKWebView,
            decidePolicyFor navigationAction: WKNavigationAction,
            decisionHandler: @escaping (WKNavigationActionPolicy) -> Void
        ) {
            guard let url = navigationAction.request.url,
                  let scheme = url.scheme?.lowercased() else {
                decisionHandler(.cancel)
                return
            }
            if scheme == "orbit-plugin", url.host == pluginId, !pluginId.isEmpty {
                decisionHandler(.allow)
                return
            }
            if scheme == "http" || scheme == "https" {
                openExternalURL(url)
                decisionHandler(.cancel)
                return
            }
            decisionHandler(.cancel)
        }

        func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
            let origin = message.frameInfo.securityOrigin
            handleBridgeMessage(
                body: message.body,
                isMainFrame: message.frameInfo.isMainFrame,
                originProtocol: origin.`protocol`,
                originHost: origin.host
            )
        }

        func handleBridgeMessage(
            body: Any,
            isMainFrame: Bool,
            originProtocol: String,
            originHost: String
        ) {
            guard isMainFrame,
                  originProtocol == "orbit-plugin",
                  originHost == pluginId,
                  !pluginId.isEmpty else {
                return
            }
            guard let body = body as? [String: Any],
                  let id = body["id"] as? String,
                  let kind = body["kind"] as? String else {
                return
            }

            if kind == "clipboard_write" {
                guard hasPermission("clipboard.write") else {
                    resolveBridge(id: id, ok: false, jsonPayload: encodeJSONValue("插件 \(pluginId) 未声明 clipboard.write 权限"))
                    return
                }
                let text = body["text"] as? String ?? ""
                writeClipboard(text)
                resolveBridge(id: id, ok: true, jsonPayload: "true")
                return
            }

            if kind == "clipboard_read" {
                guard hasPermission("clipboard.read") else {
                    resolveBridge(id: id, ok: false, jsonPayload: encodeJSONValue("插件 \(pluginId) 未声明 clipboard.read 权限"))
                    return
                }
                let text = readClipboard()
                let encoded = encodeJSONValue(text)
                resolveBridge(id: id, ok: true, jsonPayload: encoded)
                return
            }

            guard kind == "rpc" else {
                resolveBridge(id: id, ok: false, jsonPayload: encodeJSONValue("不支持的桥接消息类型: \(kind)"))
                return
            }

            let method = body["method"] as? String ?? ""
            let params = body["params"] as? [String: Any] ?? [:]
            let pluginId = self.pluginId
            Task { [weak self] in
                do {
                    let outcome = try await OrbitBridge.shared.callPlugin(pluginId: pluginId, method: method, params: params)
                    let encoder = JSONEncoder()
                    encoder.outputFormatting = [.sortedKeys]
                    let payloadData = try encoder.encode(outcome.result)
                    let payloadJSON = String(data: payloadData, encoding: .utf8) ?? "null"
                    await MainActor.run {
                        self?.resolveBridge(id: id, ok: true, jsonPayload: payloadJSON)
                    }
                } catch {
                    await MainActor.run {
                        guard let self else { return }
                        let errJSON = self.encodeJSONValue(error.localizedDescription)
                        self.resolveBridge(id: id, ok: false, jsonPayload: errJSON)
                    }
                }
            }
        }

        private func encodeJSONValue(_ text: String) -> String {
            guard let data = try? JSONSerialization.data(withJSONObject: [text]),
                  let arrStr = String(data: data, encoding: .utf8),
                  arrStr.count >= 2 else {
                return "\"\""
            }
            return String(arrStr.dropFirst().dropLast())
        }

        private func resolveBridge(id: String, ok: Bool, jsonPayload: String) {
            onBridgeResolve?(id, ok, jsonPayload)
            let idJSON = encodeJSONValue(id)
            let okStr = ok ? "true" : "false"
            webView?.evaluateJavaScript("window.__orbitBridgeResolve && window.__orbitBridgeResolve(\(idJSON), \(okStr), \(jsonPayload));")
        }
    }
}
