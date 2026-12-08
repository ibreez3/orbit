import Foundation

enum BroadcastScope: String, Codable, CaseIterable, Equatable, Identifiable {
    case currentTab
    case allSessions
    case custom

    var id: String { rawValue }

    var shortTitle: String {
        switch self {
        case .currentTab: return "当前分屏"
        case .allSessions: return "全部会话"
        case .custom: return "手动勾选"
        }
    }
}

struct BroadcastTarget: Identifiable, Equatable {
    let channelId: String
    let tabId: String
    let serverName: String
    let tabTitle: String
    let paneIndex: Int?
    let paneCount: Int
    let isLocal: Bool
    let isActiveTab: Bool
    let isFocusedPane: Bool

    var id: String { channelId }

    var displayLabel: String {
        if paneCount > 1, let paneIndex {
            return "\(tabTitle) · 窗格 \(paneIndex)"
        }
        return tabTitle
    }
}

struct BroadcastTargetFailure: Equatable {
    let channelId: String
    let label: String
    let reason: String
}

struct BroadcastDispatchResult: Equatable {
    let succeededChannelIds: [String]
    let failedTargets: [BroadcastTargetFailure]

    var totalCount: Int {
        succeededChannelIds.count + failedTargets.count
    }

    var isAllSucceeded: Bool {
        !succeededChannelIds.isEmpty && failedTargets.isEmpty
    }
}
