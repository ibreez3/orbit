import Foundation

final class BroadcastState: ObservableObject {
    @Published var syncInputEnabled = false
    @Published var commandBarVisible = false
    @Published var scope: BroadcastScope = .currentTab
    @Published var customSelectedChannelIds: Set<String> = []
    @Published var commandText = ""
    @Published var appendNewline = true
    @Published var commandHistory: [String] = []
    @Published var lastDispatchStatus: String?
    @Published var lastDispatchHasError = false
    var hasUserChosenScope = false

    static let maxHistoryCount = 50

    func recordCommandHistory(_ command: String) {
        let trimmed = command.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        commandHistory.removeAll { $0 == trimmed }
        commandHistory.insert(trimmed, at: 0)
        if commandHistory.count > Self.maxHistoryCount {
            commandHistory.removeLast(commandHistory.count - Self.maxHistoryCount)
        }
    }

    static func recommendedScope(
        activeTabPaneCount: Int,
        totalSessionCount: Int,
        currentScope: BroadcastScope,
        hasUserChosenScope: Bool,
        validCustomSelectionCount: Int
    ) -> BroadcastScope {
        if hasUserChosenScope {
            if currentScope == .custom, validCustomSelectionCount == 0 {
                return activeTabPaneCount > 1 ? .currentTab : .allSessions
            }
            if currentScope == .currentTab, activeTabPaneCount <= 1, totalSessionCount > 1 {
                return .allSessions
            }
            return currentScope
        }
        if activeTabPaneCount > 1 {
            return .currentTab
        }
        if totalSessionCount > 1 {
            return .allSessions
        }
        return .currentTab
    }
}
