import SwiftUI

struct RecentConnectionsView: View {
    @ObservedObject var appState: AppState
    @EnvironmentObject var inventoryState: InventoryState
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var uiState: UIState
    @Environment(\.orbitThemeChrome) private var chrome

    var body: some View {
        let items = displayedRows

        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text(sectionTitle)
                    .font(.system(size: 13, weight: .semibold))

                Spacer()

                if uiState.selectedServerTagId != nil {
                    Button("清除筛选") {
                        uiState.selectedServerTagId = nil
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11))
                    .foregroundStyle(Color.accentColor)
                } else if uiState.homeShowingAllServers {
                    Button("返回最近连接") {
                        uiState.homeShowingAllServers = false
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11))
                    .foregroundStyle(Color.accentColor)
                } else if !inventoryState.servers.isEmpty {
                    Button("查看全部 (\(inventoryState.servers.count))") {
                        uiState.homeShowingAllServers = true
                        appState.selectServerSystemView(.all)
                    }
                    .buttonStyle(.plain)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                }
            }
            .frame(height: 24)

            if items.isEmpty {
                Text(emptyMessage)
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 88)
                    .background(chrome.cardBg)
                    .clipShape(RoundedRectangle(cornerRadius: 8))
            } else {
                VStack(spacing: 0) {
                    ForEach(Array(items.enumerated()), id: \.element.id) { index, row in
                        RecentConnectionRowView(
                            row: row,
                            label: organizationLabel(for: row.server),
                            folders: appState.serverOrganization.folders,
                            appState: appState
                        )

                        if index < items.count - 1 {
                            Divider()
                                .padding(.leading, 34)
                        }
                    }
                }
                .background(chrome.cardBg)
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var activeTag: ServerTag? {
        guard let tagId = uiState.selectedServerTagId else { return nil }
        return appState.serverOrganization.tags.first(where: { $0.id == tagId })
    }

    private var sectionTitle: String {
        if let tag = activeTag {
            return "标签：\(tag.name)"
        }
        if uiState.homeShowingAllServers {
            return "全部服务器 (\(inventoryState.servers.count))"
        }
        return "最近连接"
    }

    private var emptyMessage: String {
        if activeTag != nil { return "该标签下暂无服务器" }
        if uiState.homeShowingAllServers { return "暂无服务器，点击下方「添加服务器」开始" }
        return "暂无连接记录"
    }

    private var displayedRows: [RecentConnectionRow] {
        if let tag = activeTag {
            let serverIds = Set(
                appState.serverOrganization.tag_links
                    .filter { $0.tag_id == tag.id }
                    .map(\.server_id)
            )
            let filtered = inventoryState.servers.filter { serverIds.contains($0.id) }
            return allServerRows(from: filtered)
        }
        if uiState.homeShowingAllServers {
            return allServerRows(from: inventoryState.servers)
        }
        return Array(rows.prefix(8))
    }

    private func allServerRows(from servers: [Server]) -> [RecentConnectionRow] {
        let sorted = servers.sorted { lhs, rhs in
            if lhs.is_pinned != rhs.is_pinned { return lhs.is_pinned && !rhs.is_pinned }
            return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
        }
        return sorted.map { server in
            RecentConnectionProjector.row(
                server: server,
                activeServerIds: activeServerIds,
                isLegacy: server.last_attempted_at == nil
            )
        }
    }

    private var rows: [RecentConnectionRow] {
        RecentConnectionProjector.rows(
            servers: inventoryState.servers,
            activeServerIds: activeServerIds,
            legacyIds: uiState.recentServers
        )
    }

    private var activeServerIds: Set<String> {
        Set(tabState.tabs.compactMap { tab in
            guard tab.type == .terminal,
                  tab.sessionId != nil,
                  case .saved(let serverId) = tab.connectionTarget else {
                return nil
            }
            return serverId
        })
    }

    private func organizationLabel(for server: Server) -> String? {
        if let folderId = server.folder_id,
           let folder = appState.serverOrganization.folders.first(where: { $0.id == folderId }) {
            return folder.name
        }

        let tagIds = Set(
            appState.serverOrganization.tag_links
                .filter { $0.server_id == server.id }
                .map(\.tag_id)
        )
        return appState.serverOrganization.tags
            .filter { tagIds.contains($0.id) }
            .sorted { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
            .first?
            .name
    }
}

private struct RecentConnectionRowView: View {
    let row: RecentConnectionRow
    let label: String?
    let folders: [ServerFolder]
    let appState: AppState

    @State private var isHovered = false

    var body: some View {
        Button {
            appState.addTab(server: row.server, type: .terminal)
        } label: {
            HStack(spacing: 10) {
                Circle()
                    .fill(statusColor)
                    .frame(width: 8, height: 8)
                    .help(row.statusLabel)
                    .accessibilityLabel(row.statusLabel)

                VStack(alignment: .leading, spacing: 3) {
                    HStack(spacing: 6) {
                        if row.server.is_pinned {
                            Image(systemName: "pin.fill")
                                .font(.system(size: 8))
                                .foregroundStyle(.secondary)
                        }

                        Text(row.server.name)
                            .font(.system(size: 12, weight: .medium))
                            .lineLimit(1)

                        if let label {
                            Text(label)
                                .font(.system(size: 9))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                                .padding(.horizontal, 5)
                                .padding(.vertical, 2)
                                .background(Color.primary.opacity(0.05))
                                .clipShape(Capsule())
                        }
                    }

                    Text("\(row.server.host):\(row.server.port)")
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }

                Spacer(minLength: 12)

                if row.status == .failed {
                    Text("上次连接失败")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(.red)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.red.opacity(0.1))
                        .clipShape(Capsule())
                } else if row.status == .active {
                    Text("已连接")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(.green)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.green.opacity(0.12))
                        .clipShape(Capsule())
                }

                Text(row.relativeTime)
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)

                Color.clear
                    .frame(width: 28, height: 28)
            }
            .padding(.leading, 14)
            .padding(.trailing, 10)
            .frame(height: 56)
            .contentShape(Rectangle())
            .background(isHovered ? Color.primary.opacity(0.05) : Color.clear)
        }
        .buttonStyle(.plain)
        .overlay(alignment: .trailing) {
            if isHovered {
                actionMenu
                    .padding(.trailing, 10)
            }
        }
        .onHover { isHovered = $0 }
        .accessibilityLabel("\(row.server.name)，\(row.server.host):\(row.server.port)，\(row.statusLabel)，\(row.relativeTime)")
    }

    private var actionMenu: some View {
        Menu {
            Button("连接") {
                appState.addTab(server: row.server, type: .terminal)
            }

            Button("编辑") {
                appState.openDialog(server: row.server)
            }

            Button(row.server.is_pinned ? "取消置顶" : "置顶") {
                appState.setServerPinned(row.server, isPinned: !row.server.is_pinned)
            }

            Menu("移动到") {
                Button("未分类") {
                    appState.moveServer(row.server, toFolderId: nil)
                }

                if !folders.isEmpty {
                    Divider()
                }

                ForEach(folders.sorted(by: folderOrder)) { folder in
                    Button(folderPath(folder)) {
                        appState.moveServer(row.server, toFolderId: folder.id)
                    }
                }
            }

            Divider()

            Button("删除", role: .destructive) {
                appState.deleteServer(row.server.id)
            }
        } label: {
            Image(systemName: "ellipsis")
                .font(.system(size: 11, weight: .semibold))
                .frame(width: 28, height: 28)
                .contentShape(Rectangle())
        }
        .menuStyle(.borderlessButton)
        .fixedSize()
        .help("更多操作")
        .accessibilityLabel("\(row.server.name) 更多操作")
    }

    private var statusColor: Color {
        switch row.status {
        case .active:
            return .green
        case .failed:
            return .red
        case .unknown:
            return .gray
        }
    }

    private func folderOrder(_ lhs: ServerFolder, _ rhs: ServerFolder) -> Bool {
        if lhs.sort_order != rhs.sort_order {
            return lhs.sort_order < rhs.sort_order
        }
        return lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
    }

    private func folderPath(_ folder: ServerFolder) -> String {
        ServerTreeProjection(
            snapshot: .init(folders: folders, tags: [], tag_links: []),
            servers: []
        ).path(forFolderId: folder.id) ?? folder.name
    }
}
