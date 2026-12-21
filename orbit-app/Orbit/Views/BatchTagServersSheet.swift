import SwiftUI

struct BatchTagServersSheet: View {
    @ObservedObject var appState: AppState
    let initialFolderId: String?
    @EnvironmentObject private var inventoryState: InventoryState
    @Environment(\.dismiss) private var dismiss
    @Environment(\.orbitThemeChrome) private var chrome

    @State private var folderFilter = "__all__"
    @State private var tagFilter = "__all__"
    @State private var searchQuery = ""
    @State private var selectedServerIds: Set<String> = []
    @State private var pickedTagIds: Set<String> = []
    @State private var newTagName = ""
    @State private var busy = false
    @State private var errorMessage: String?
    @State private var statusMessage: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text("批量打标签")
                        .font(.system(size: 15, weight: .semibold))
                    Text("按目录、标签或关键字筛选多台主机，一键批量添加或移除标签")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
            }

            HStack(spacing: 8) {
                Picker("目录", selection: $folderFilter) {
                    Text("全部目录").tag("__all__")
                    Text("未分类").tag("__uncategorized__")
                    ForEach(sortedFolders) { folder in
                        Text(folderPath(folder.id)).tag(folder.id)
                    }
                }
                .labelsHidden()
                .frame(width: 170)

                Picker("标签", selection: $tagFilter) {
                    Text("全部标签").tag("__all__")
                    Text("未打标").tag("__untagged__")
                    ForEach(sortedTags) { tag in
                        Text(tag.name).tag(tag.id)
                    }
                }
                .labelsHidden()
                .frame(width: 140)

                TextField("筛选主机名、地址或用户名…", text: $searchQuery)
                    .textFieldStyle(.roundedBorder)
            }

            HStack(spacing: 10) {
                Button("全选当前") {
                    selectedServerIds.formUnion(filteredServers.map(\.id))
                }
                .font(.system(size: 11))
                .disabled(filteredServers.isEmpty)

                Button("取消全选") {
                    selectedServerIds.removeAll()
                }
                .font(.system(size: 11))
                .disabled(selectedServerIds.isEmpty)

                Spacer()
                Text("已选 \(selectedServerIds.count) / \(filteredServers.count) 台")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
            }

            Group {
                if filteredServers.isEmpty {
                    Text("无匹配服务器")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else {
                    List(filteredServers) { server in
                        HStack(spacing: 8) {
                            Toggle("", isOn: Binding(
                                get: { selectedServerIds.contains(server.id) },
                                set: { checked in
                                    if checked { selectedServerIds.insert(server.id) }
                                    else { selectedServerIds.remove(server.id) }
                                }
                            ))
                            .labelsHidden()

                            VStack(alignment: .leading, spacing: 2) {
                                Text(server.name)
                                    .font(.system(size: 12, weight: .medium))
                                Text("\(server.username)@\(server.host):\(server.port)")
                                    .font(.system(size: 10, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                            Spacer()
                            HStack(spacing: 4) {
                                ForEach(tags(for: server.id)) { tag in
                                    Text(tag.name)
                                        .font(.system(size: 10))
                                        .padding(.horizontal, 6)
                                        .padding(.vertical, 2)
                                        .background(Color.accentColor.opacity(0.14))
                                        .foregroundStyle(Color.accentColor)
                                        .clipShape(Capsule())
                                }
                            }
                        }
                        .padding(.vertical, 2)
                    }
                    .listStyle(.inset)
                }
            }
            .frame(minHeight: 200, maxHeight: 260)

            VStack(alignment: .leading, spacing: 8) {
                Text("选择要批量操作的标签")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(.secondary)

                if sortedTags.isEmpty {
                    Text("暂无标签，请在下方新建")
                        .font(.system(size: 11))
                        .foregroundStyle(.tertiary)
                } else {
                    LazyVGrid(
                        columns: [GridItem(.adaptive(minimum: 96), spacing: 6)],
                        alignment: .leading,
                        spacing: 6
                    ) {
                        ForEach(sortedTags) { tag in
                            let active = pickedTagIds.contains(tag.id)
                            Button {
                                if active { pickedTagIds.remove(tag.id) }
                                else { pickedTagIds.insert(tag.id) }
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: active ? "checkmark.circle.fill" : "circle")
                                    Text(tag.name).lineLimit(1)
                                    Spacer(minLength: 0)
                                }
                                .font(.system(size: 11))
                                .padding(.horizontal, 8)
                                .frame(height: 24)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .background(active ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.05))
                                .foregroundStyle(active ? Color.accentColor : .secondary)
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }

                HStack(spacing: 8) {
                    TextField("新建标签（如：测试主机）", text: $newTagName)
                        .textFieldStyle(.roundedBorder)
                        .frame(width: 210)
                        .onSubmit { createTag() }
                    Button("新建并选中") { createTag() }
                        .disabled(busy || newTagName.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    Spacer()
                }
            }

            if let errorMessage {
                Text(errorMessage)
                    .font(.system(size: 12))
                    .foregroundStyle(.red)
            }
            if let statusMessage {
                Text(statusMessage)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.green)
            }

            HStack {
                Spacer()
                Button("批量移除标签 (\(selectedServerIds.count))") {
                    applyBatch(add: false)
                }
                .disabled(busy || selectedServerIds.isEmpty || pickedTagIds.isEmpty)

                Button("批量添加标签 (\(selectedServerIds.count))") {
                    applyBatch(add: true)
                }
                .buttonStyle(.borderedProminent)
                .disabled(busy || selectedServerIds.isEmpty || pickedTagIds.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 680, height: 540)
        .background(chrome.surfaceBg)
        .onAppear {
            if let initialFolderId {
                folderFilter = initialFolderId
                selectedServerIds = Set(filteredServers.map(\.id))
            }
        }
    }

    private var projection: ServerTreeProjection {
        ServerTreeProjection(snapshot: appState.serverOrganization, servers: inventoryState.servers)
    }

    private var sortedFolders: [ServerFolder] {
        appState.serverOrganization.folders.sorted {
            folderPath($0.id).localizedCaseInsensitiveCompare(folderPath($1.id)) == .orderedAscending
        }
    }

    private var sortedTags: [ServerTag] {
        appState.serverOrganization.tags.sorted {
            $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending
        }
    }

    private var filteredServers: [Server] {
        let query = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let subtree = (folderFilter != "__all__" && folderFilter != "__uncategorized__")
            ? subtreeIds(of: folderFilter)
            : nil
        return inventoryState.servers.filter { server in
            if folderFilter == "__uncategorized__" && server.folder_id != nil {
                return false
            }
            if let subtree {
                guard let folderId = server.folder_id, subtree.contains(folderId) else { return false }
            }
            let serverTags = tags(for: server.id)
            if tagFilter == "__untagged__" && !serverTags.isEmpty {
                return false
            }
            if tagFilter != "__all__" && tagFilter != "__untagged__" && !serverTags.contains(where: { $0.id == tagFilter }) {
                return false
            }
            if query.isEmpty { return true }
            let haystack = "\(server.name) \(server.host) \(server.username) \(serverTags.map(\.name).joined(separator: " "))".lowercased()
            return haystack.contains(query)
        }.sorted {
            $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending
        }
    }

    private func tags(for serverId: String) -> [ServerTag] {
        projection.tags(forServerId: serverId)
    }

    private func folderPath(_ folderId: String) -> String {
        projection.path(forFolderId: folderId) ?? folderId
    }

    private func subtreeIds(of rootId: String) -> Set<String> {
        var result: Set<String> = [rootId]
        var pending = [rootId]
        while let current = pending.popLast() {
            for folder in appState.serverOrganization.folders where folder.parent_id == current {
                if result.insert(folder.id).inserted {
                    pending.append(folder.id)
                }
            }
        }
        return result
    }

    private func createTag() {
        let trimmed = newTagName.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        busy = true
        errorMessage = nil
        statusMessage = nil
        Task {
            do {
                let tag = try await appState.createServerTag(name: trimmed)
                await MainActor.run {
                    pickedTagIds.insert(tag.id)
                    newTagName = ""
                    busy = false
                }
            } catch {
                await MainActor.run {
                    errorMessage = "创建标签失败：\(error.localizedDescription)"
                    busy = false
                }
            }
        }
    }

    private func applyBatch(add: Bool) {
        let serverIds = Array(selectedServerIds)
        let tagIds = Array(pickedTagIds)
        guard !serverIds.isEmpty, !tagIds.isEmpty else { return }
        busy = true
        errorMessage = nil
        statusMessage = nil
        Task {
            do {
                try await appState.batchUpdateServerTags(
                    serverIds: serverIds,
                    addTagIds: add ? tagIds : [],
                    removeTagIds: add ? [] : tagIds
                )
                await MainActor.run {
                    statusMessage = add
                        ? "已为 \(serverIds.count) 台主机添加 \(tagIds.count) 个标签"
                        : "已从 \(serverIds.count) 台主机移除 \(tagIds.count) 个标签"
                    busy = false
                }
            } catch {
                await MainActor.run {
                    errorMessage = "批量更新失败：\(error.localizedDescription)"
                    busy = false
                }
            }
        }
    }
}
