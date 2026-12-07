import SwiftUI

/// Isolated state for the SFTP drawer to prevent drag events from triggering
/// full view-tree re-evaluation in AppState.
class SftpDrawerState: ObservableObject {
    static let followDirectoryDefaultsKey = "sftpFollowTerminalDirectory"

    @Published var tabId: String? = nil
    @Published var height: CGFloat = 420
    @Published var followTerminalDirectory: Bool {
        didSet {
            defaults.set(followTerminalDirectory, forKey: Self.followDirectoryDefaultsKey)
        }
    }
    @Published private(set) var terminalDirectories: [String: String] = [:]

    private let defaults: UserDefaults
    private var debounceTasks: [String: DispatchWorkItem] = [:]

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.followTerminalDirectory = defaults.object(forKey: Self.followDirectoryDefaultsKey) as? Bool ?? true
    }

    func toggle(for tab: String) {
        if tabId == tab {
            tabId = nil
        } else {
            tabId = tab
        }
    }

    func close() {
        tabId = nil
    }

    func updateTerminalDirectory(
        tabId: String,
        rawDirectory: String?,
        isLocal: Bool,
        isFocusedPane: Bool,
        debounceInterval: TimeInterval = 0.25
    ) {
        guard !isLocal, isFocusedPane else { return }
        guard let parsed = Osc7DirectoryParser.parse(rawDirectory) else { return }
        if terminalDirectories[tabId] == parsed { return }

        debounceTasks[tabId]?.cancel()
        if debounceInterval <= 0 {
            terminalDirectories[tabId] = parsed
            return
        }
        let work = DispatchWorkItem { [weak self] in
            self?.terminalDirectories[tabId] = parsed
            self?.debounceTasks.removeValue(forKey: tabId)
        }
        debounceTasks[tabId] = work
        DispatchQueue.main.asyncAfter(deadline: .now() + debounceInterval, execute: work)
    }

    func clearTerminalDirectory(for tabId: String) {
        debounceTasks[tabId]?.cancel()
        debounceTasks.removeValue(forKey: tabId)
        terminalDirectories.removeValue(forKey: tabId)
    }
}
