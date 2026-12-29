import SwiftUI

struct ServerTreeSection: View {
    @ObservedObject var appState: AppState
    @EnvironmentObject private var inventoryState: InventoryState
    @EnvironmentObject private var uiState: UIState
    @Environment(\.orbitThemeChrome) private var chrome

    var searchQuery = ""
    var showsHeader = true

    @State private var expandedFolderIds: Set<String> = []
    @State private var allExpanded = true
    @State private var folderEditor: FolderEditor?
    @State private var folderName = ""
    @State private var folderParentId: String? = nil
    @State private var emptyDeletion: ServerFolder?
    @State private var populatedDeletion: ServerFolder?
    @State private var batchTagSheetTarget: BatchTagSheetTarget?
    @State private var tagPendingDeletion: ServerTag?

    var body: some View {
        VStack(spacing: 0) {
            if showsHeader { header }

            if searchQuery.isEmpty {
                systemViews
                tagFilters
            } else {
                searchResults
            }

            if showsHeader {
                Divider().padding(.leading, 12)
            }
        }
        .onChange(of: uiState.selectedServerSystemView) { view in
            if view == .all {
                allExpanded = true
            }
        }
        .sheet(item: $folderEditor) { editor in
            FolderEditorSheet(
                title: editor.title,
                isCreating: editor.isCreating,
                confirmLabel: editor.isCreating ? "创建" : "保存",
                folderName: $folderName,
                parentId: $folderParentId,
                parentOptions: creatableParentFolders(),
                onCommit: commitFolderEditor,
                onCancel: { folderEditor = nil }
            )
            .applyOrbitThemeChrome(chrome)
        }
        .alert("删除空目录", isPresented: Binding(
            get: { emptyDeletion != nil },
            set: { if !$0 { emptyDeletion = nil } }
        )) {
            Button("删除", role: .destructive) {
                guard let folder = emptyDeletion else { return }
                appState.deleteServerFolder(folder, destinationFolderId: nil, deleteServers: false)
                emptyDeletion = nil
            }
            Button("取消", role: .cancel) { emptyDeletion = nil }
        } message: {
            Text("此目录为空，确认删除？")
        }
        .confirmationDialog("删除非空目录", isPresented: Binding(
            get: { populatedDeletion != nil },
            set: { if !$0 { populatedDeletion = nil } }
        ), titleVisibility: .visible) {
            if let folder = populatedDeletion {
                ForEach(deletionDestinations(for: folder)) { destination in
                    Button("移动服务器到 \(folderPath(destination))") {
                        appState.deleteServerFolder(
                            folder,
                            destinationFolderId: destination.id,
                            deleteServers: false
                        )
                        populatedDeletion = nil
                    }
                }
                Button("连同服务器删除", role: .destructive) {
                    appState.deleteServerFolder(folder, destinationFolderId: nil, deleteServers: true)
                    populatedDeletion = nil
                }
            }
            Button("取消", role: .cancel) { populatedDeletion = nil }
        } message: {
            Text("请选择服务器的目标目录，或连同服务器一起删除。")
        }
        .sheet(item: $batchTagSheetTarget) { target in
            BatchTagServersSheet(appState: appState, initialFolderId: target.folderId)
                .environmentObject(inventoryState)
                .applyOrbitThemeChrome(chrome)
        }
        .alert("删除标签", isPresented: Binding(
            get: { tagPendingDeletion != nil },
            set: { if !$0 { tagPendingDeletion = nil } }
        )) {
            Button("删除", role: .destructive) {
                if let tag = tagPendingDeletion {
                    appState.deleteServerTag(tag)
                }
                tagPendingDeletion = nil
            }
            Button("取消", role: .cancel) { tagPendingDeletion = nil }
        } message: {
            Text("确定删除标签「\(tagPendingDeletion?.name ?? "")」？此操作不会删除主机。")
        }
    }

    private var projection: ServerTreeProjection {
        ServerTreeProjection(
            snapshot: appState.serverOrganization,
            servers: inventoryState.servers,
            legacyRecentIds: uiState.recentServers
        )
    }

    private var header: some View {
        HStack(spacing: 6) {
            Image(systemName: "desktopcomputer")
                .font(.system(size: 11))
                .foregroundStyle(.blue)
            Text("服务器")
                .font(.system(size: 12, weight: .semibold))
                .lineLimit(1)
            Spacer(minLength: 4)
            HStack(spacing: 2) {
                Button {
                    appState.openDialog()
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 11, weight: .medium))
                        .frame(width: 20, height: 22)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("添加服务器")
                .accessibilityLabel("添加服务器")
                Button {
                    beginCreatingFolder(parentId: nil)
                } label: {
                    Image(systemName: "folder.badge.plus")
                        .font(.system(size: 11))
                        .frame(width: 20, height: 22)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("新建目录")
                .accessibilityLabel("新建目录")
                Button {
                    batchTagSheetTarget = BatchTagSheetTarget(folderId: nil)
                } label: {
                    Image(systemName: "tag")
                        .font(.system(size: 11))
                        .frame(width: 20, height: 22)
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("批量打标签")
                .accessibilityLabel("批量打标签")
            }
            Text("\(inventoryState.servers.count)")
                .font(.system(size: 10))
                .foregroundStyle(.tertiary)
                .lineLimit(1)
        }
        .padding(.leading, 12)
        .padding(.trailing, 8)
        .frame(height: 34)
        .contentShape(Rectangle())
        .dropDestination(for: String.self) { items, _ in
            handleDrop(items.first, parentId: nil)
        }
    }

    private var systemViews: some View {
        VStack(spacing: 0) {
            ForEach(projection.quickSystemViews, id: \.rawValue) { view in
                let isSelected = uiState.selectedServerSystemView == view && uiState.selectedServerTagId == nil
                Button {
                    if isSelected {
                        uiState.homeShowingAllServers = true
                        allExpanded = true
                        appState.selectServerSystemView(.all)
                    } else {
                        uiState.homeShowingAllServers = false
                        appState.selectServerSystemView(view)
                    }
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 8, weight: .bold))
                            .foregroundStyle(.tertiary)
                            .rotationEffect(.degrees(isSelected ? 90 : 0))
                            .frame(width: 14, height: 28)
                        Image(systemName: icon(for: view))
                            .font(.system(size: 10))
                            .frame(width: 14)
                        Text(title(for: view))
                            .font(.system(size: 11))
                            .lineLimit(1)
                        Spacer(minLength: 4)
                        Text("\(projection.servers(for: view).count)")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                    }
                    .padding(.leading, 10)
                    .padding(.trailing, 12)
                    .frame(height: 28)
                    .contentShape(Rectangle())
                    .background(isSelected ? Color.accentColor.opacity(0.12) : Color.clear)
                }
                .buttonStyle(.plain)

                if isSelected {
                    ForEach(projection.servers(for: view)) { server in
                        ServerNodeRow(server: server, appState: appState, indent: 30)
                            .draggable("server:\(server.id)")
                    }
                }
            }

            allServersRoot
        }
    }

    @ViewBuilder
    private var allServersRoot: some View {
        let isAllSelected = uiState.selectedServerSystemView == .all && uiState.selectedServerTagId == nil
        let isAllExpanded = isAllSelected && allExpanded

        Button {
            if isAllSelected {
                allExpanded.toggle()
            } else {
                uiState.homeShowingAllServers = true
                allExpanded = true
                appState.selectServerSystemView(.all)
            }
        } label: {
            HStack(spacing: 6) {
                Image(systemName: "chevron.right")
                    .font(.system(size: 8, weight: .bold))
                    .foregroundStyle(.tertiary)
                    .rotationEffect(.degrees(isAllExpanded ? 90 : 0))
                    .frame(width: 14, height: 28)
                Image(systemName: icon(for: .all))
                    .font(.system(size: 10))
                    .frame(width: 14)
                Text(title(for: .all))
                    .font(.system(size: 11))
                    .lineLimit(1)
                Spacer(minLength: 4)
                Text("\(projection.servers(for: .all).count)")
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
            }
            .padding(.leading, 10)
            .padding(.trailing, 12)
            .frame(height: 28)
            .contentShape(Rectangle())
            .background(isAllSelected ? Color.accentColor.opacity(0.12) : Color.clear)
        }
        .buttonStyle(.plain)
        .dropDestination(for: String.self) { items, _ in
            handleDrop(items.first, parentId: nil)
        }

        if isAllExpanded {
            folderTree
            ForEach(projection.servers(for: .uncategorized)) { server in
                ServerNodeRow(server: server, appState: appState, indent: 30)
                    .draggable("server:\(server.id)")
            }
        }
    }

    private var folderTree: some View {
        VStack(spacing: 0) {
            ForEach(projection.roots) { node in
                folderNode(node)
            }
        }
    }

    private func folderNode(_ node: ServerFolderNode) -> AnyView {
        let isExpanded = expandedFolderIds.contains(node.id)
        return AnyView(VStack(spacing: 0) {
            Button {
                if isExpanded { expandedFolderIds.remove(node.id) }
                else { expandedFolderIds.insert(node.id) }
            } label: {
                HStack(spacing: 6) {
                    Image(systemName: "chevron.right")
                        .font(.system(size: 8, weight: .bold))
                        .foregroundStyle(.tertiary)
                        .rotationEffect(.degrees(isExpanded ? 90 : 0))
                        .frame(width: 14, height: 28)
                    Image(systemName: isExpanded ? "folder.fill" : "folder")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                    Text(node.folder.name)
                        .font(.system(size: 11, weight: .medium))
                        .lineLimit(1)
                        .help(node.path)
                    Spacer()
                    Text("\(node.servers.count)")
                        .font(.system(size: 10))
                        .foregroundStyle(.tertiary)
                }
                .padding(.leading, CGFloat(24 + (node.depth - 1) * 14))
                .padding(.trailing, 12)
                .frame(height: 28)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .draggable("folder:\(node.id)")
            .dropDestination(for: String.self) { items, _ in
                handleDrop(items.first, parentId: node.id)
            }
            .contextMenu {
                if projection.canCreateChild(in: node.id) {
                    Button("新建子目录") { beginCreatingFolder(parentId: node.id) }
                }
                Button("重命名") { beginRenamingFolder(node.folder) }
                let subtreeServerIds = folderSubtreeServerIds(of: node.id)
                Menu("批量打标签") {
                    if subtreeServerIds.isEmpty {
                        Text("此目录暂无主机")
                    } else {
                        ForEach(projection.tags) { tag in
                            let taggedSet = Set(projection.servers(tagged: tag.id).map(\.id))
                            let count = subtreeServerIds.filter { taggedSet.contains($0) }.count
                            let allHave = count == subtreeServerIds.count
                            Button {
                                appState.batchApplyTagToServers(
                                    serverIds: subtreeServerIds,
                                    tagId: tag.id,
                                    attach: !allHave
                                )
                            } label: {
                                if allHave {
                                    Label("\(tag.name) (\(count)/\(subtreeServerIds.count))", systemImage: "checkmark")
                                } else {
                                    Text("\(tag.name) (\(count)/\(subtreeServerIds.count))")
                                }
                            }
                        }
                        if !projection.tags.isEmpty {
                            Divider()
                        }
                    }
                    Button("批量管理此目录标签…") {
                        batchTagSheetTarget = BatchTagSheetTarget(folderId: node.id)
                    }
                }
                Divider()
                Button("上移") { appState.reorderServerFolder(node.folder, direction: -1) }
                Button("下移") { appState.reorderServerFolder(node.folder, direction: 1) }
                Divider()
                Button("删除", role: .destructive) { requestDeletion(node.folder) }
            }

            if isExpanded {
                ForEach(node.children) { child in
                    folderNode(child)
                }
                ForEach(node.servers) { server in
                    ServerNodeRow(
                        server: server,
                        appState: appState,
                        indent: CGFloat(30 + node.depth * 14)
                    )
                    .draggable("server:\(server.id)")
                }
            }
        })
    }

    @ViewBuilder
    private var tagFilters: some View {
        if !projection.tags.isEmpty {
            HStack {
                Text("标签")
                    .font(.system(size: 10, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
            }
            .padding(.horizontal, 12)
            .padding(.top, 8)
            .padding(.bottom, 3)

            ForEach(projection.tags) { tag in
                Button {
                    uiState.selectedServerTagId = uiState.selectedServerTagId == tag.id ? nil : tag.id
                } label: {
                    HStack(spacing: 6) {
                        Image(systemName: "chevron.right")
                            .font(.system(size: 8, weight: .bold))
                            .foregroundStyle(.tertiary)
                            .rotationEffect(.degrees(uiState.selectedServerTagId == tag.id ? 90 : 0))
                            .frame(width: 14, height: 28)
                        Image(systemName: "tag")
                            .font(.system(size: 10))
                        Text(tag.name)
                            .font(.system(size: 11))
                            .lineLimit(1)
                        Spacer()
                        Text("\(projection.servers(tagged: tag.id).count)")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                    }
                    .padding(.leading, 10)
                    .padding(.trailing, 12)
                    .frame(height: 28)
                    .contentShape(Rectangle())
                    .background(uiState.selectedServerTagId == tag.id ? Color.accentColor.opacity(0.12) : Color.clear)
                }
                .buttonStyle(.plain)
                .contextMenu {
                    Button("批量打标签…") {
                        batchTagSheetTarget = BatchTagSheetTarget(folderId: nil)
                    }
                    Divider()
                    Button("删除标签", role: .destructive) {
                        tagPendingDeletion = tag
                    }
                }

                if uiState.selectedServerTagId == tag.id {
                    ForEach(projection.servers(tagged: tag.id)) { server in
                        ServerNodeRow(server: server, appState: appState, indent: 30)
                            .draggable("server:\(server.id)")
                    }
                }
            }
        }
    }

    private var searchResults: some View {
        VStack(spacing: 0) {
            ForEach(projection.search(searchQuery)) { result in
                VStack(alignment: .leading, spacing: 2) {
                    ServerNodeRow(server: result.server, appState: appState, indent: 12)
                    let context = ([result.path] + result.tags.map { Optional($0.name) }).compactMap { $0 }
                    if !context.isEmpty {
                        Text(context.joined(separator: " · "))
                            .font(.system(size: 9))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                            .padding(.leading, 26)
                            .help(context.joined(separator: " · "))
                    }
                }
            }
        }
    }

    private func beginCreatingFolder(parentId: String?) {
        folderName = ""
        folderParentId = parentId
        folderEditor = .create(parentId: parentId)
    }

    private func beginRenamingFolder(_ folder: ServerFolder) {
        folderName = folder.name
        folderParentId = folder.parent_id
        folderEditor = .rename(folder)
    }

    private func commitFolderEditor() {
        let name = folderName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, let editor = folderEditor else { return }
        switch editor {
        case .create:
            appState.createServerFolder(name: name, parentId: folderParentId)
        case .rename(let folder):
            appState.renameServerFolder(folder, name: name)
        }
        folderEditor = nil
    }

    private func creatableParentFolders() -> [(id: String, path: String)] {
        appState.serverOrganization.folders
            .filter { projection.canCreateChild(in: $0.id) }
            .map { (id: $0.id, path: folderPath($0)) }
            .sorted { $0.path.localizedCaseInsensitiveCompare($1.path) == .orderedAscending }
    }

    private func handleDrop(_ payload: String?, parentId: String?) -> Bool {
        guard let payload else { return false }
        if payload.hasPrefix("server:"),
           let server = inventoryState.servers.first(where: { $0.id == String(payload.dropFirst(7)) }),
           projection.canMoveServer(toFolderId: parentId) {
            appState.moveServer(server, toFolderId: parentId)
            return true
        }
        if payload.hasPrefix("folder:"),
           let folder = appState.serverOrganization.folders.first(where: { $0.id == String(payload.dropFirst(7)) }),
           projection.canMoveFolder(folder.id, toParentId: parentId) {
            appState.moveServerFolder(folder, toParentId: parentId)
            return true
        }
        return false
    }

    private func requestDeletion(_ folder: ServerFolder) {
        if folderHasContent(folder) { populatedDeletion = folder }
        else { emptyDeletion = folder }
    }

    private func folderHasContent(_ folder: ServerFolder) -> Bool {
        let subtree = subtreeIds(of: folder.id)
        return subtree.count > 1 || inventoryState.servers.contains { server in
            server.folder_id.map(subtree.contains) == true
        }
    }

    private func deletionDestinations(for folder: ServerFolder) -> [ServerFolder] {
        let excluded = subtreeIds(of: folder.id)
        return appState.serverOrganization.folders
            .filter { !excluded.contains($0.id) }
            .sorted {
                folderPath($0).localizedCaseInsensitiveCompare(folderPath($1)) == .orderedAscending
            }
    }

    private func subtreeIds(of folderId: String) -> Set<String> {
        var result: Set<String> = [folderId]
        var pending = [folderId]
        while let current = pending.popLast() {
            for child in appState.serverOrganization.folders where child.parent_id == current {
                if result.insert(child.id).inserted { pending.append(child.id) }
            }
        }
        return result
    }

    private func folderPath(_ folder: ServerFolder) -> String {
        projection.path(forFolderId: folder.id) ?? folder.name
    }

    private func folderSubtreeServerIds(of folderId: String) -> [String] {
        let ids = subtreeIds(of: folderId)
        return inventoryState.servers
            .filter { server in server.folder_id.map(ids.contains) == true }
            .map(\.id)
    }

    private func title(for view: ServerSystemView) -> String {
        switch view {
        case .all: return "全部服务器"
        case .pinned: return "置顶"
        case .recent: return "最近连接"
        case .uncategorized: return "未分类"
        }
    }

    private func icon(for view: ServerSystemView) -> String {
        switch view {
        case .all: return "rectangle.stack"
        case .pinned: return "pin"
        case .recent: return "clock"
        case .uncategorized: return "tray"
        }
    }
}

private struct BatchTagSheetTarget: Identifiable {
    let id = UUID()
    let folderId: String?
}

private enum FolderEditor: Identifiable {
    case create(parentId: String?)
    case rename(ServerFolder)

    var id: String {
        switch self {
        case .create(let parentId): return "create:\(parentId ?? "root")"
        case .rename(let folder): return "rename:\(folder.id)"
        }
    }

    var isCreating: Bool {
        if case .create = self { return true }
        return false
    }

    var title: String {
        switch self {
        case .create: return "新建目录"
        case .rename: return "重命名目录"
        }
    }
}

private struct FolderEditorSheet: View {
    let title: String
    let isCreating: Bool
    let confirmLabel: String
    @Binding var folderName: String
    @Binding var parentId: String?
    let parentOptions: [(id: String, path: String)]
    let onCommit: () -> Void
    let onCancel: () -> Void
    @FocusState private var nameFocused: Bool

    private var trimmedName: String {
        folderName.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(title)
                .font(.system(size: 14, weight: .semibold))

            VStack(alignment: .leading, spacing: 6) {
                Text("目录名称")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                TextField("请输入目录名称", text: $folderName)
                    .textFieldStyle(.roundedBorder)
                    .focused($nameFocused)
                    .onSubmit {
                        if !trimmedName.isEmpty { onCommit() }
                    }
            }

            if isCreating {
                VStack(alignment: .leading, spacing: 6) {
                    Text("上级目录")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    Picker("上级目录", selection: $parentId) {
                        Text("根目录（一级目录）").tag(Optional<String>.none)
                        ForEach(parentOptions, id: \.id) { option in
                            Text(option.path).tag(Optional(option.id))
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }

            HStack {
                Spacer()
                Button("取消") { onCancel() }
                    .keyboardShortcut(.cancelAction)
                Button(confirmLabel) { onCommit() }
                    .keyboardShortcut(.defaultAction)
                    .buttonStyle(.borderedProminent)
                    .disabled(trimmedName.isEmpty)
            }
        }
        .padding(18)
        .frame(width: 360)
        .onAppear {
            DispatchQueue.main.async { nameFocused = true }
        }
    }
}
