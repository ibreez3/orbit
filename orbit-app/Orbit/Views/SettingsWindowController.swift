import SwiftUI
import AppKit

private struct SettingsWindowRoot: View {
    let appState: AppState
    @ObservedObject var themeState: ThemeState
    weak var window: NSWindow?

    var body: some View {
        let chrome = ThemeChrome.chrome(for: themeState.theme)
        SettingsView(appState: appState)
            .applyOrbitThemeChrome(chrome)
            .onAppear { applyWindowChrome(chrome) }
            .onChange(of: themeState.theme) { newTheme in
                applyWindowChrome(ThemeChrome.chrome(for: newTheme))
            }
    }

    private func applyWindowChrome(_ chrome: ThemeChrome) {
        guard let window else { return }
        window.appearance = NSAppearance(named: chrome.colorScheme == .light ? .aqua : .darkAqua)
        window.backgroundColor = chrome.nsWindowBg
    }
}

class SettingsWindowController: NSObject, NSWindowDelegate {
    static let shared = SettingsWindowController()

    private var windowController: NSWindowController?
    private weak var appState: AppState?

    private override init() {
        super.init()
    }

    func open(with appState: AppState) {
        self.appState = appState

        if let wc = windowController, let w = wc.window {
            let chrome = ThemeChrome.chrome(for: appState.themeState.theme)
            w.appearance = NSAppearance(named: chrome.colorScheme == .light ? .aqua : .darkAqua)
            w.backgroundColor = chrome.nsWindowBg
            w.makeKeyAndOrderFront(nil)
            return
        }

        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 780, height: 560),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )

        let rootView = SettingsWindowRoot(
            appState: appState,
            themeState: appState.themeState,
            window: window
        )
        .environmentObject(appState.tabState)
        .environmentObject(appState.uiState)
        .environmentObject(appState.themeState)
        .environmentObject(appState.inventoryState)
        .environmentObject(appState.snippetState)
        .environmentObject(appState.toolState)
        .environmentObject(appState.aiState)
        .frame(minWidth: 680, minHeight: 460)

        let hc = NSHostingController(rootView: rootView)
        window.contentViewController = hc
        window.title = "设置"
        window.setContentSize(NSSize(width: 780, height: 560))
        window.minSize = NSSize(width: 680, height: 460)
        window.center()
        window.isReleasedWhenClosed = false
        window.titlebarAppearsTransparent = false
        window.delegate = self

        let wc = NSWindowController(window: window)
        windowController = wc
        wc.showWindow(nil)
    }

    func windowWillClose(_ notification: Notification) {
        appState?.saveAIConfig()
    }

    func close() {
        appState?.saveAIConfig()
        windowController?.close()
        windowController = nil
        appState = nil
    }
}
