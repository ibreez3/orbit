import SwiftUI

enum SftpDockPlacement: String {
    case right
    case bottom
}

class SftpDrawerState: ObservableObject {
    static let followDirectoryDefaultsKey = "sftpFollowTerminalDirectory"
    static let dockPlacementDefaultsKey = "sftpDockPlacement"
    static let bottomHeightDefaultsKey = "sftpBottomDockHeight"

    struct CachedDirectory {
        let entries: [FileEntry]
        let cachedAt: Date
    }

    @Published var tabId: String? = nil
    @Published var height: CGFloat = 420
    @Published var bottomHeight: CGFloat {
        didSet {
            defaults.set(Double(bottomHeight), forKey: Self.bottomHeightDefaultsKey)
        }
    }
    @Published var dockPlacement: SftpDockPlacement {
        didSet {
            defaults.set(dockPlacement.rawValue, forKey: Self.dockPlacementDefaultsKey)
        }
    }
    @Published var followTerminalDirectory: Bool {
        didSet {
            defaults.set(followTerminalDirectory, forKey: Self.followDirectoryDefaultsKey)
        }
    }
    @Published private(set) var terminalDirectories: [String: String] = [:]
    @Published private(set) var directoryCacheVersion: Int = 0

    private let defaults: UserDefaults
    private var debounceTasks: [String: DispatchWorkItem] = [:]
    private var directoryCache: [String: CachedDirectory] = [:]
    private var lastPathByServer: [String: String] = [:]

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.followTerminalDirectory = defaults.object(forKey: Self.followDirectoryDefaultsKey) as? Bool ?? true
        let savedPlacement = defaults.string(forKey: Self.dockPlacementDefaultsKey)
        self.dockPlacement = SftpDockPlacement(rawValue: savedPlacement ?? "") ?? .right
        let savedBottom = defaults.double(forKey: Self.bottomHeightDefaultsKey)
        self.bottomHeight = savedBottom >= 180 && savedBottom <= 560 ? CGFloat(savedBottom) : 280
    }

    func toggleDockPlacement() {
        dockPlacement = dockPlacement == .right ? .bottom : .right
    }

    private func cacheKey(serverId: String, path: String) -> String {
        "\(serverId)::\(path)"
    }

    func cachedEntries(serverId: String, path: String, maxAge: TimeInterval = 300) -> [FileEntry]? {
        guard let item = directoryCache[cacheKey(serverId: serverId, path: path)] else { return nil }
        if Date().timeIntervalSince(item.cachedAt) > maxAge {
            directoryCache.removeValue(forKey: cacheKey(serverId: serverId, path: path))
            return nil
        }
        return item.entries
    }

    func cacheEntries(_ entries: [FileEntry], serverId: String, path: String) {
        if directoryCache.count >= 64 {
            let oldestKey = directoryCache.min { $0.value.cachedAt < $1.value.cachedAt }?.key
            if let oldestKey { directoryCache.removeValue(forKey: oldestKey) }
        }
        directoryCache[cacheKey(serverId: serverId, path: path)] = CachedDirectory(entries: entries, cachedAt: Date())
        lastPathByServer[serverId] = path
        directoryCacheVersion &+= 1
    }

    func invalidateCache(serverId: String, path: String? = nil) {
        if let path {
            directoryCache.removeValue(forKey: cacheKey(serverId: serverId, path: path))
        } else {
            let prefix = "\(serverId)::"
            directoryCache = directoryCache.filter { !$0.key.hasPrefix(prefix) }
        }
    }

    func latestEntries(forServerId serverId: String, preferredPath: String? = nil) -> (path: String, entries: [FileEntry])? {
        if let preferredPath, let entries = cachedEntries(serverId: serverId, path: preferredPath) {
            return (preferredPath, entries)
        }
        if let lastPath = lastPathByServer[serverId],
           let entries = cachedEntries(serverId: serverId, path: lastPath) {
            return (lastPath, entries)
        }
        return nil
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
