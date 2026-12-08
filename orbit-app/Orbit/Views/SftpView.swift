import SwiftUI
import AppKit
import UniformTypeIdentifiers

struct SftpView: View {
    enum SortField: String, CaseIterable {
        case name = "名称"
        case size = "大小"
        case modified = "修改时间"
    }

    let tab: TabItem
    let appState: AppState
    let compact: Bool
    let serverIdOverride: String?
    let channelIdOverride: String?

    @State private var path: String = ""
    @State private var entries: [FileEntry] = []
    @State private var loading: Bool = false
    @State private var selectedEntry: FileEntry?
    @State private var hoveredEntryPath: String?
    @State private var lastClickTime: Date = .distantPast
    @State private var lastClickPath: String = ""
    @State private var pathHistory: [String] = []
    @ObservedObject private var queue: SftpTransferQueue
    @ObservedObject private var drawerState: SftpDrawerState
    @FocusState private var isPathFieldFocused: Bool
    @State private var isEditingPath = false
    @State private var search = ""
    @State private var showHidden = true
    @State private var pathInput = ""
    @State private var sortField: SortField = .name
    @State private var sortAscending = true
    @State private var overwriteItem: SftpTransferQueue.Item?
    @State private var showMkdirAlert = false
    @State private var mkdirName = ""
    @State private var showRenameAlert = false
    @State private var renameName = ""
    @State private var errorTitle = ""
    @State private var errorMessage: String?
    @State private var dropHighlighted = false
    @State private var copiedNotice: String?

    init(
        tab: TabItem,
        appState: AppState,
        compact: Bool = false,
        serverIdOverride: String? = nil,
        channelIdOverride: String? = nil
    ) {
        self.tab = tab
        self.appState = appState
        self.compact = compact
        self.serverIdOverride = serverIdOverride
        self.channelIdOverride = channelIdOverride
        self.queue = appState.sftpQueue(for: tab)
        self.drawerState = appState.sftpDrawer
    }

    private var effectiveServerId: String? {
        serverIdOverride ?? tab.serverId
    }

    private var effectiveChannelId: String? {
        channelIdOverride ?? tab.focusedChannelId ?? tab.sessionId
    }

    private var filteredEntries: [FileEntry] {
        let matched = entries.filter {
            (showHidden || !$0.name.hasPrefix("."))
                && (search.isEmpty || $0.name.localizedCaseInsensitiveContains(search))
        }
        return matched.sorted { lhs, rhs in
            if lhs.is_dir != rhs.is_dir {
                return lhs.is_dir
            }
            let ordered: Bool
            switch sortField {
            case .name:
                ordered = lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
            case .size:
                if lhs.size == rhs.size {
                    ordered = lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
                } else {
                    ordered = lhs.size < rhs.size
                }
            case .modified:
                if lhs.modified == rhs.modified {
                    ordered = lhs.name.localizedCaseInsensitiveCompare(rhs.name) == .orderedAscending
                } else {
                    ordered = lhs.modified < rhs.modified
                }
            }
            return sortAscending ? ordered : !ordered
        }
    }

    private var breadcrumbSegments: [(label: String, fullPath: String)] {
        guard !path.isEmpty else { return [] }
        if path == "/" {
            return [("/", "/")]
        }
        let parts = path.split(separator: "/", omittingEmptySubsequences: true).map(String.init)
        var segments: [(String, String)] = [("/", "/")]
        var running = ""
        for part in parts {
            running += "/\(part)"
            segments.append((part, running))
        }
        return segments
    }

    var body: some View {
        VStack(spacing: 0) {
            if !compact {
                fullPageHeader
                Divider()
            }
            pathAndActionBar
            Divider()
            filterAndSortBar
            Divider()
            fileTable
            if !queue.items.isEmpty { progressSection }
            Divider()
            statusBar
        }
        .background(Color(nsColor: .windowBackgroundColor))
        .onAppear {
            if path.isEmpty {
                if drawerState.followTerminalDirectory,
                   let synced = drawerState.terminalDirectories[tab.id],
                   !synced.isEmpty {
                    navigateTo(synced)
                } else {
                    loadHome()
                }
            }
        }
        .onChange(of: drawerState.terminalDirectories[tab.id]) { newDir in
            guard drawerState.followTerminalDirectory,
                  let newDir,
                  !newDir.isEmpty,
                  !loading,
                  !isPathFieldFocused,
                  newDir != path else { return }
            navigateTo(newDir)
        }
        .onChange(of: queue.revision) { _ in
            if !path.isEmpty {
                if let serverId = effectiveServerId {
                    drawerState.invalidateCache(serverId: serverId, path: path)
                }
                loadDir(path, forceRefresh: true)
            }
        }
        .alert("替换已有文件？", isPresented: Binding(get: { overwriteItem != nil }, set: { if !$0 { overwriteItem = nil } })) {
            Button("取消", role: .cancel) { overwriteItem = nil }
            Button("替换", role: .destructive) {
                if let item = overwriteItem { queue.retry(item.id, overwrite: true) }
                overwriteItem = nil
            }
        } message: {
            Text("目标：\(overwriteItem?.destination ?? "")\n文件传输完成后才会替换原文件。")
        }
        .alert("重命名", isPresented: $showRenameAlert) {
            TextField("新名称", text: $renameName)
            Button("确定") { handleRename() }
            Button("取消", role: .cancel) {}
        } message: {
            Text("输入新文件名")
        }
        .alert("新建文件夹", isPresented: $showMkdirAlert) {
            TextField("文件夹名称", text: $mkdirName)
            Button("确定") { handleMkdir() }
            Button("取消", role: .cancel) {}
        } message: {
            Text("输入文件夹名称")
        }
        .alert(errorTitle, isPresented: Binding(
            get: { errorMessage != nil },
            set: { if !$0 { errorMessage = nil } }
        )) {
            Button("确定") { errorMessage = nil }
        } message: {
            Text(errorMessage ?? "")
        }
    }

    private var fullPageHeader: some View {
        HStack(spacing: 10) {
            Image(systemName: "externaldrive.connected.to.line.below")
                .font(.system(size: 15, weight: .medium))
                .foregroundStyle(Color.accentColor)
            VStack(alignment: .leading, spacing: 1) {
                Text(tab.serverName)
                    .font(.system(size: 14, weight: .semibold))
                Text("SFTP 文件管理")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(Color(nsColor: .controlBackgroundColor).opacity(0.6))
    }

    private var pathAndActionBar: some View {
        VStack(spacing: 6) {
            HStack(spacing: 4) {
                navIconButton("chevron.left", help: "后退", disabled: pathHistory.count < 2, action: goBack)
                navIconButton("arrow.up", help: "上级目录", disabled: path.isEmpty || path == "/") {
                    let parent = (path as NSString).deletingLastPathComponent
                    navigateTo(parent.isEmpty ? "/" : parent)
                }
                navIconButton("house", help: "主目录", disabled: false, action: loadHome)

                pathControl
                    .frame(maxWidth: .infinity)

                navIconButton("arrow.clockwise", help: "刷新目录", disabled: path.isEmpty || loading) {
                    loadDir(path)
                }
            }

            HStack(spacing: 6) {
                if compact {
                    Button {
                        drawerState.followTerminalDirectory.toggle()
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: drawerState.followTerminalDirectory ? "link" : "link")
                                .font(.system(size: 10, weight: .medium))
                            Text("跟随终端")
                                .font(.system(size: 11))
                        }
                        .padding(.horizontal, 7)
                        .frame(height: 22)
                        .foregroundStyle(drawerState.followTerminalDirectory ? Color.accentColor : .secondary)
                        .background(drawerState.followTerminalDirectory ? Color.accentColor.opacity(0.12) : Color.primary.opacity(0.05))
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                    .help("自动跟随当前终端的 cd 工作目录 (OSC 7)")
                }

                Button {
                    showHidden.toggle()
                } label: {
                    HStack(spacing: 4) {
                        Image(systemName: showHidden ? "eye" : "eye.slash")
                            .font(.system(size: 10))
                        Text(showHidden ? "含隐藏" : "已隐藏")
                            .font(.system(size: 11))
                    }
                    .padding(.horizontal, 7)
                    .frame(height: 22)
                    .foregroundStyle(showHidden ? .primary : .secondary)
                    .background(Color.primary.opacity(0.05))
                    .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)
                .help("切换显示以点开头的隐藏文件")

                Button {
                    mkdirName = ""
                    showMkdirAlert = true
                } label: {
                    Image(systemName: "folder.badge.plus")
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 22)
                        .background(Color.primary.opacity(0.05))
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)
                .disabled(path.isEmpty)
                .help("新建文件夹")

                if effectiveChannelId != nil, !path.isEmpty {
                    Button {
                        sendCdToTerminal(path)
                    } label: {
                        Image(systemName: "terminal")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .frame(width: 24, height: 22)
                            .background(Color.primary.opacity(0.05))
                            .clipShape(RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                    .help("在终端中 cd 到当前目录")
                }

                Spacer(minLength: 4)

                Button(action: handleUpload) {
                    HStack(spacing: 4) {
                        Image(systemName: "arrow.up.doc")
                            .font(.system(size: 10.5, weight: .medium))
                        Text("上传")
                            .font(.system(size: 11, weight: .medium))
                    }
                    .padding(.horizontal, 9)
                    .frame(height: 22)
                    .foregroundStyle(.white)
                    .background(Color.accentColor)
                    .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)
                .disabled(path.isEmpty)
                .help("上传本地文件到当前目录（也支持直接拖入文件）")
                .accessibilityIdentifier("sftpUploadButton")
            }
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 8)
        .background(Color(nsColor: .controlBackgroundColor).opacity(0.45))
    }

    @ViewBuilder
    private var pathControl: some View {
        if isEditingPath || path.isEmpty {
            HStack(spacing: 4) {
                TextField("输入远程路径，回车跳转", text: $pathInput)
                    .textFieldStyle(.plain)
                    .font(.system(size: 11.5, design: .monospaced))
                    .focused($isPathFieldFocused)
                    .onSubmit {
                        let target = pathInput.trimmingCharacters(in: .whitespacesAndNewlines)
                        isEditingPath = false
                        if !target.isEmpty {
                            navigateTo(target)
                        }
                    }
                    .onExitCommand {
                        pathInput = path
                        isEditingPath = false
                    }
                    .accessibilityIdentifier("sftpPathField")

                if !path.isEmpty {
                    Button {
                        pathInput = path
                        isEditingPath = false
                    } label: {
                        Image(systemName: "xmark.circle.fill")
                            .font(.system(size: 10.5))
                            .foregroundStyle(.tertiary)
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 7)
            .frame(height: 24)
            .background(Color(nsColor: .textBackgroundColor))
            .clipShape(RoundedRectangle(cornerRadius: 5))
            .overlay(
                RoundedRectangle(cornerRadius: 5)
                    .stroke(Color.accentColor.opacity(0.55), lineWidth: 1)
            )
            .onChange(of: isPathFieldFocused) { focused in
                if !focused && !path.isEmpty {
                    isEditingPath = false
                }
            }
        } else {
            HStack(spacing: 2) {
                ScrollViewReader { proxy in
                    ScrollView(.horizontal, showsIndicators: false) {
                        HStack(spacing: 2) {
                            ForEach(Array(breadcrumbSegments.enumerated()), id: \.offset) { index, seg in
                                if index > 0 {
                                    Image(systemName: "chevron.right")
                                        .font(.system(size: 8, weight: .semibold))
                                        .foregroundStyle(.tertiary)
                                }
                                Button {
                                    navigateTo(seg.fullPath)
                                } label: {
                                    Text(seg.label)
                                        .font(.system(size: 11.5, weight: index == breadcrumbSegments.count - 1 ? .medium : .regular, design: .monospaced))
                                        .foregroundStyle(index == breadcrumbSegments.count - 1 ? .primary : .secondary)
                                        .padding(.horizontal, 4)
                                        .padding(.vertical, 2)
                                        .background(Color.primary.opacity(index == breadcrumbSegments.count - 1 ? 0.06 : 0))
                                        .clipShape(RoundedRectangle(cornerRadius: 4))
                                }
                                .buttonStyle(.plain)
                                .id(index)
                            }
                        }
                    }
                    .onChange(of: path) { _ in
                        if let last = breadcrumbSegments.indices.last {
                            proxy.scrollTo(last, anchor: .trailing)
                        }
                    }
                }

                Spacer(minLength: 4)

                Button {
                    pathInput = path
                    isEditingPath = true
                    DispatchQueue.main.async { isPathFieldFocused = true }
                } label: {
                    Image(systemName: "pencil")
                        .font(.system(size: 9.5))
                        .foregroundStyle(.tertiary)
                        .frame(width: 18, height: 18)
                }
                .buttonStyle(.plain)
                .help("编辑路径")
            }
            .padding(.horizontal, 6)
            .frame(height: 24)
            .background(Color(nsColor: .textBackgroundColor))
            .clipShape(RoundedRectangle(cornerRadius: 5))
            .overlay(
                RoundedRectangle(cornerRadius: 5)
                    .stroke(Color.primary.opacity(0.09), lineWidth: 1)
            )
            .contentShape(Rectangle())
            .onTapGesture(count: 2) {
                pathInput = path
                isEditingPath = true
                DispatchQueue.main.async { isPathFieldFocused = true }
            }
        }
    }

    private func navIconButton(_ symbol: String, help: String, disabled: Bool, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 11, weight: .medium))
                .foregroundStyle(disabled ? Color.secondary.opacity(0.35) : .secondary)
                .frame(width: 24, height: 24)
                .background(Color.primary.opacity(0.04))
                .clipShape(RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .help(help)
    }

    private var filterAndSortBar: some View {
        HStack(spacing: 8) {
            Image(systemName: "magnifyingglass")
                .font(.system(size: 10.5))
                .foregroundStyle(.tertiary)
            TextField("筛选当前目录...", text: $search)
                .textFieldStyle(.plain)
                .font(.system(size: 11.5))
            if !search.isEmpty {
                Button { search = "" } label: {
                    Image(systemName: "xmark.circle.fill")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.tertiary)
                }
                .buttonStyle(.plain)
            }

            Divider()
                .frame(height: 12)

            Menu {
                ForEach(SortField.allCases, id: \.self) { field in
                    Button {
                        if sortField == field {
                            sortAscending.toggle()
                        } else {
                            sortField = field
                            sortAscending = field == .name
                        }
                    } label: {
                        HStack {
                            Text(field.rawValue)
                            if sortField == field {
                                Image(systemName: sortAscending ? "chevron.up" : "chevron.down")
                            }
                        }
                    }
                }
            } label: {
                HStack(spacing: 3) {
                    Text(sortField.rawValue)
                        .font(.system(size: 10.5))
                    Image(systemName: sortAscending ? "arrow.up" : "arrow.down")
                        .font(.system(size: 8.5, weight: .semibold))
                }
                .foregroundStyle(.secondary)
            }
            .menuStyle(.borderlessButton)
            .fixedSize()
            .help("排序方式")
        }
        .padding(.horizontal, 10)
        .frame(height: 28)
        .background(Color(nsColor: .textBackgroundColor).opacity(0.55))
    }

    private var fileTable: some View {
        GeometryReader { geo in
            let showModified = !compact || geo.size.width >= 430
            let showPermissions = !compact || geo.size.width >= 540

            VStack(spacing: 0) {
                HStack(spacing: 8) {
                    sortableHeader("名称", field: .name, alignment: .leading)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    sortableHeader("大小", field: .size, alignment: .trailing)
                        .frame(width: 68, alignment: .trailing)
                    if showModified {
                        sortableHeader("修改时间", field: .modified, alignment: .trailing)
                            .frame(width: 118, alignment: .trailing)
                    }
                    if showPermissions {
                        Text("权限")
                            .font(.system(size: 10.5, weight: .medium))
                            .foregroundStyle(.secondary)
                            .frame(width: 72, alignment: .trailing)
                    }
                }
                .padding(.horizontal, 10)
                .frame(height: 24)
                .background(Color(nsColor: .controlBackgroundColor).opacity(0.8))

                Divider()

                ZStack {
                    ScrollView {
                        LazyVStack(spacing: 0) {
                            ForEach(Array(filteredEntries.enumerated()), id: \.element.id) { index, entry in
                                row(
                                    for: entry,
                                    isEven: index % 2 == 1,
                                    showModified: showModified,
                                    showPermissions: showPermissions
                                )
                            }
                        }
                    }

                    if loading {
                        ProgressView()
                            .controlSize(.small)
                            .padding(12)
                            .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 8))
                    } else if filteredEntries.isEmpty {
                        VStack(spacing: 8) {
                            Image(systemName: search.isEmpty ? "folder" : "magnifyingglass")
                                .font(.system(size: 24))
                                .foregroundStyle(.tertiary)
                            Text(search.isEmpty ? "此文件夹为空" : "没有匹配的文件")
                                .font(.system(size: 12.5, weight: .medium))
                            Text(search.isEmpty ? "拖拽本地文件到此处即可上传" : "尝试其他关键词或切换隐藏文件")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                        }
                        .allowsHitTesting(false)
                    }

                    if dropHighlighted {
                        VStack(spacing: 8) {
                            Image(systemName: "arrow.up.doc.fill")
                                .font(.system(size: 26))
                                .foregroundStyle(Color.accentColor)
                            Text("松开上传到 \(path)")
                                .font(.system(size: 12, weight: .medium))
                                .lineLimit(1)
                                .truncationMode(.middle)
                        }
                        .padding(.horizontal, 20)
                        .padding(.vertical, 14)
                        .background(.ultraThinMaterial, in: RoundedRectangle(cornerRadius: 10))
                        .overlay(
                            RoundedRectangle(cornerRadius: 10)
                                .stroke(Color.accentColor, style: StrokeStyle(lineWidth: 1.5, dash: [5, 3]))
                        )
                        .allowsHitTesting(false)
                    }
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
                .background(dropHighlighted ? Color.accentColor.opacity(0.06) : Color.clear)
                .onDrop(of: [.fileURL], isTargeted: $dropHighlighted, perform: handleDrop)
            }
        }
    }

    private func sortableHeader(_ title: String, field: SortField, alignment: Alignment) -> some View {
        Button {
            if sortField == field {
                sortAscending.toggle()
            } else {
                sortField = field
                sortAscending = field == .name
            }
        } label: {
            HStack(spacing: 3) {
                if alignment == .trailing, sortField == field {
                    Image(systemName: sortAscending ? "chevron.up" : "chevron.down")
                        .font(.system(size: 8, weight: .semibold))
                }
                Text(title)
                    .font(.system(size: 10.5, weight: sortField == field ? .semibold : .medium))
                if alignment == .leading, sortField == field {
                    Image(systemName: sortAscending ? "chevron.up" : "chevron.down")
                        .font(.system(size: 8, weight: .semibold))
                }
            }
            .foregroundStyle(sortField == field ? .primary : .secondary)
        }
        .buttonStyle(.plain)
    }

    private func row(
        for entry: FileEntry,
        isEven: Bool,
        showModified: Bool,
        showPermissions: Bool
    ) -> some View {
        let isSelected = selectedEntry?.path == entry.path
        let isHovered = hoveredEntryPath == entry.path
        let isDotfile = entry.name.hasPrefix(".")

        return HStack(spacing: 8) {
            Image(systemName: entryIcon(entry))
                .foregroundStyle(entryIconColor(entry))
                .font(.system(size: 12.5))
                .frame(width: 18)

            Text(entry.name)
                .lineLimit(1)
                .truncationMode(.middle)
                .foregroundStyle(isDotfile ? .secondary : .primary)
                .frame(maxWidth: .infinity, alignment: .leading)

            if isHovered {
                HStack(spacing: 3) {
                    if entry.is_dir {
                        if effectiveChannelId != nil {
                            rowActionButton("terminal", help: "在终端中 cd 到此目录") {
                                sendCdToTerminal(entry.path)
                            }
                        }
                        rowActionButton("arrow.down.doc", help: "打包下载文件夹 (tar.gz)") {
                            selectedEntry = entry
                            downloadDirectory(entry)
                        }
                    } else {
                        if isTextFile(entry) {
                            rowActionButton("pencil", help: "编辑文件") {
                                openInEditor(entry)
                            }
                        }
                        rowActionButton("arrow.down.circle", help: "下载文件") {
                            selectedEntry = entry
                            downloadFile(entry)
                        }
                    }
                    rowActionButton("doc.on.doc", help: "复制完整路径") {
                        copyPath(entry.path)
                    }
                    rowActionButton("trash", help: "删除", tint: .red) {
                        selectedEntry = entry
                        handleDelete()
                    }
                }
            } else {
                Text(entry.is_dir ? "—" : formatSize(entry.size))
                    .foregroundStyle(.secondary)
                    .frame(width: 68, alignment: .trailing)

                if showModified {
                    Text(shortModified(entry.modified))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .frame(width: 118, alignment: .trailing)
                }

                if showPermissions {
                    Text(entry.permissions)
                        .font(.system(size: 10.5, design: .monospaced))
                        .foregroundStyle(.tertiary)
                        .frame(width: 72, alignment: .trailing)
                }
            }
        }
        .font(.system(size: 12))
        .monospacedDigit()
        .padding(.horizontal, 10)
        .frame(height: 27)
        .contentShape(Rectangle())
        .background(
            isSelected
                ? Color.accentColor.opacity(0.15)
                : (isHovered ? Color.primary.opacity(0.05) : (isEven ? Color.primary.opacity(0.015) : Color.clear))
        )
        .onHover { hovering in
            hoveredEntryPath = hovering ? entry.path : (hoveredEntryPath == entry.path ? nil : hoveredEntryPath)
        }
        .onTapGesture { selectOrNavigate(entry: entry) }
        .contextMenu { contextMenuItems(for: entry) }
        .accessibilityElement(children: .combine)
        .accessibilityLabel("\(entry.name), \(entry.is_dir ? "文件夹" : formatSize(entry.size))")
        .accessibilityAddTraits(entry.is_dir ? [] : .isButton)
    }

    private func rowActionButton(_ symbol: String, help: String, tint: Color = .secondary, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 11))
                .foregroundStyle(tint)
                .frame(width: 22, height: 20)
                .background(Color.primary.opacity(0.06))
                .clipShape(RoundedRectangle(cornerRadius: 4))
        }
        .buttonStyle(.plain)
        .help(help)
    }

    private func shortModified(_ raw: String) -> String {
        if raw.count >= 16, raw.contains("T") {
            return String(raw.prefix(16)).replacingOccurrences(of: "T", with: " ")
        }
        return raw
    }

    private func entryIcon(_ entry: FileEntry) -> String {
        if entry.is_dir { return "folder.fill" }
        let ext = (entry.name as NSString).pathExtension.lowercased()
        let archiveExts: Set<String> = ["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "war"]
        if archiveExts.contains(ext) { return "doc.zipper" }
        let scriptExts: Set<String> = ["sh", "bash", "zsh", "fish", "command"]
        if scriptExts.contains(ext) { return "terminal" }
        return isTextFile(entry) ? "doc.text" : "doc"
    }

    private func entryIconColor(_ entry: FileEntry) -> Color {
        if entry.is_dir { return Color.accentColor }
        let ext = (entry.name as NSString).pathExtension.lowercased()
        let archiveExts: Set<String> = ["zip", "tar", "gz", "tgz", "bz2", "xz", "7z", "rar", "jar", "war"]
        if archiveExts.contains(ext) { return .orange }
        let scriptExts: Set<String> = ["sh", "bash", "zsh", "fish", "command"]
        if scriptExts.contains(ext) { return .green }
        return .secondary
    }

    private func isTextFile(_ entry: FileEntry) -> Bool {
        guard !entry.is_dir else { return false }
        let ext = (entry.name as NSString).pathExtension.lowercased()
        let textExts: Set<String> = [
            "txt", "md", "json", "xml", "yaml", "yml", "toml", "ini", "cfg", "conf",
            "log", "csv", "tsv", "html", "htm", "css", "scss", "less", "js", "jsx",
            "ts", "tsx", "py", "rb", "go", "rs", "java", "c", "cpp", "cc", "h", "hpp",
            "sh", "bash", "zsh", "fish", "sql", "env", "gitignore", "gitattributes",
            "gitmodules", "dockerignore", "cmake", "gradle", "properties", "plist",
            "lock", "sum", "rss", "atom", "svg", "tex", "bib", "rst", "org",
            "bashrc", "zshrc", "zprofile", "zshenv", "profile", "vimrc", "gvimrc",
            "gitconfig", "hgrc", "npmrc", "gemrc", "cargo", "editorconfig",
            "babelrc", "eslintrc", "prettierrc", "stylelintrc", "ember-cli",
        ]
        if textExts.contains(ext) { return true }
        let nameLower = entry.name.lowercased()
        let knownTextNames: Set<String> = [
            "makefile", "dockerfile", "vagrantfile", "gemfile", "rakefile",
            "cmakelists.txt", "changelog", "contributing", "authors", "patents",
            "license", "copying", "notice", "readme",
        ]
        if knownTextNames.contains(nameLower) { return true }
        if nameLower.hasPrefix("readme") { return true }
        let startsWithDot = entry.name.hasPrefix(".")
        return startsWithDot && textExts.contains(ext)
    }

    @ViewBuilder
    private func contextMenuItems(for entry: FileEntry) -> some View {
        if entry.is_dir {
            Button("打开文件夹") { navigateTo(entry.path) }
            if effectiveChannelId != nil {
                Button("在终端中 cd 到此目录") { sendCdToTerminal(entry.path) }
            }
            Button("打包下载文件夹 (tar.gz)") {
                selectedEntry = entry
                downloadDirectory(entry)
            }
            Divider()
        } else {
            if isTextFile(entry) {
                Button("编辑") { openInEditor(entry) }
            }
            Button("下载") {
                selectedEntry = entry
                downloadFile(entry)
            }
            Divider()
        }
        Button("复制完整路径") { copyPath(entry.path) }
        Button("重命名") {
            selectedEntry = entry
            renameName = entry.name
            showRenameAlert = true
        }
        Divider()
        Button("删除", role: .destructive) {
            selectedEntry = entry
            handleDelete()
        }
    }

    private func openInEditor(_ entry: FileEntry) {
        guard let serverId = effectiveServerId else { return }
        selectedEntry = entry
        appState.textEditorWC.open(serverId: serverId, filePath: entry.path, fileName: entry.name)
    }

    private func copyPath(_ value: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(value, forType: .string)
        copiedNotice = "已复制路径"
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            if copiedNotice == "已复制路径" {
                copiedNotice = nil
            }
        }
    }

    private func sendCdToTerminal(_ dirPath: String) {
        guard let channelId = effectiveChannelId else { return }
        let escaped = dirPath.replacingOccurrences(of: "'", with: "'\\''")
        let command = "cd '\(escaped)'\r"
        if tab.isLocalChannel(channelId) {
            if let tv = OrbitBridge.shared.terminalView(for: channelId) as? OrbitTerminalView {
                tv.localShell?.write(Data(command.utf8))
            }
        } else {
            try? appState.workspaceBridge.writeSSH(sessionId: channelId, data: Data(command.utf8))
        }
    }

    private func selectOrNavigate(entry: FileEntry) {
        let now = Date()
        let isDoubleClick = now.timeIntervalSince(lastClickTime) < 0.4 && lastClickPath == entry.path
        lastClickTime = now
        lastClickPath = entry.path

        if isDoubleClick {
            if entry.is_dir {
                navigateTo(entry.path)
            } else if isTextFile(entry) {
                openInEditor(entry)
            } else {
                downloadFile(entry)
            }
            return
        }

        if selectedEntry?.path == entry.path {
            selectedEntry = nil
        } else {
            selectedEntry = entry
        }
    }

    private var progressSection: some View {
        VStack(spacing: 0) {
            Divider()
            HStack {
                Label("传输队列", systemImage: "arrow.up.arrow.down")
                    .font(.system(size: 11.5, weight: .semibold))
                Text("\(queue.items.count)")
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
                Spacer()
                Button("清除已结束", action: queue.clearFinished)
                    .buttonStyle(.plain)
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            ScrollView {
                LazyVStack(spacing: 0) {
                    ForEach(queue.items) { item in transferRow(item) }
                }
            }
            .frame(height: compact ? min(110, CGFloat(queue.items.count) * 58) : min(190, CGFloat(queue.items.count) * 76))
        }
        .background(Color(nsColor: .controlBackgroundColor).opacity(0.65))
    }

    private func transferRow(_ item: SftpTransferQueue.Item) -> some View {
        HStack(alignment: .top, spacing: 8) {
            Image(systemName: item.upload ? "arrow.up.circle.fill" : "arrow.down.circle.fill")
                .font(.system(size: 15))
                .foregroundStyle(Color.accentColor)
                .padding(.top, 2)
            VStack(alignment: .leading, spacing: 3) {
                HStack(spacing: 4) {
                    Text(item.name).font(.system(size: 11.5, weight: .medium)).lineLimit(1)
                    if item.isDirectory {
                        Text("tar.gz")
                            .font(.system(size: 9, weight: .semibold, design: .monospaced))
                            .padding(.horizontal, 4)
                            .padding(.vertical, 1)
                            .background(Color.accentColor.opacity(0.14))
                            .foregroundStyle(Color.accentColor)
                            .clipShape(RoundedRectangle(cornerRadius: 3))
                    }
                    Spacer()
                    Text(item.status.label)
                        .font(.system(size: 10))
                        .foregroundStyle(item.status == .completed ? Color.green : Color.secondary)
                        .lineLimit(1)
                }
                Text(item.destination)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if item.status == .running || item.status == .cancelling {
                    if item.total > 0 {
                        ProgressView(value: min(Double(item.transferred), Double(max(item.total, 1))), total: Double(max(item.total, 1)))
                            .progressViewStyle(.linear)
                    } else {
                        ProgressView()
                            .progressViewStyle(.linear)
                    }
                    HStack(spacing: 6) {
                        Text(item.total > 0 ? "\(formatSize(item.transferred)) / \(formatSize(item.total))" : "\(formatSize(item.transferred))")
                            .font(.system(size: 10))
                            .monospacedDigit()
                            .foregroundStyle(.secondary)
                        if item.bytesPerSecond > 0 {
                            Text("\(formatSize(UInt64(item.bytesPerSecond)))/s")
                                .font(.system(size: 10, design: .monospaced))
                                .foregroundStyle(Color.accentColor)
                        }
                    }
                }
            }
            Group {
                switch item.status {
                case .conflict:
                    Button("替换…") { overwriteItem = item }
                    Button { queue.cancel(item.id) } label: { Image(systemName: "xmark") }.help("跳过此文件")
                case .failed, .cancelled:
                    Button("重试") { queue.retry(item.id) }
                case .queued, .running:
                    Button { queue.cancel(item.id) } label: { Image(systemName: "xmark.circle") }.help("取消传输")
                case .cancelling:
                    ProgressView().controlSize(.small)
                case .completed:
                    Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                }
            }
            .buttonStyle(.borderless)
            .font(.system(size: 11))
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
    }

    private func handleDrop(providers: [NSItemProvider]) -> Bool {
        for provider in providers {
            provider.loadItem(forTypeIdentifier: UTType.fileURL.identifier, options: nil) { (item, _) in
                guard let data = item as? Data,
                      let url = URL(dataRepresentation: data, relativeTo: nil) else { return }
                DispatchQueue.main.async {
                    queueUpload(url: url)
                }
            }
        }
        return true
    }

    private func queueUpload(url: URL) {
        guard !path.isEmpty else { return }
        var directory: ObjCBool = false
        guard FileManager.default.fileExists(atPath: url.path, isDirectory: &directory) else {
            errorTitle = "无法上传"
            errorMessage = "所选本地路径不存在。"
            return
        }
        if directory.boolValue {
            queue.enqueueDirectoryUpload(localDir: url.path, remoteParent: path)
            return
        }
        let remote = path == "/" ? "/\(url.lastPathComponent)" : "\(path)/\(url.lastPathComponent)"
        queue.enqueue(local: url.path, remote: remote, upload: true)
    }

    private var statusBar: some View {
        let dirCount = filteredEntries.filter(\.is_dir).count
        return HStack(spacing: 8) {
            Text("\(filteredEntries.count) 项\(dirCount > 0 ? "（\(dirCount) 文件夹）" : "")")
                .lineLimit(1)
            if let notice = copiedNotice {
                Text(notice)
                    .foregroundStyle(Color.accentColor)
            } else if let sel = selectedEntry {
                Divider().frame(height: 10)
                Text(sel.name)
                    .lineLimit(1)
                    .truncationMode(.middle)
                if !sel.permissions.isEmpty {
                    Text(sel.permissions)
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.tertiary)
                }
            }
            Spacer()
            Text("拖入上传 · 双击打开")
                .foregroundStyle(.tertiary)
                .lineLimit(1)
        }
        .font(.system(size: 10.5))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 10)
        .frame(height: 24)
        .background(Color(nsColor: .controlBackgroundColor))
    }

    private func loadHome() {
        guard let serverId = effectiveServerId else { return }
        blockingAsync {
            do {
                let home = try self.appState.bridge.getServerHome(serverId: serverId)
                DispatchQueue.main.async {
                    self.pathHistory = [home]
                    self.loadDir(home)
                }
            } catch {
                DispatchQueue.main.async {
                    self.pathHistory = ["/"]
                    self.loadDir("/")
                }
            }
        }
    }

    private func loadDir(_ dirPath: String, forceRefresh: Bool = false) {
        guard let serverId = effectiveServerId else { return }
        path = dirPath
        pathInput = dirPath
        selectedEntry = nil
        let cached = forceRefresh ? nil : drawerState.cachedEntries(serverId: serverId, path: dirPath)
        if let cached {
            entries = cached
            loading = false
        } else {
            loading = true
        }
        let hadCache = cached != nil
        let bridge = appState.bridge
        blockingAsync {
            do {
                let result = try bridge.sftpListFull(serverId: serverId, path: dirPath)
                DispatchQueue.main.async {
                    self.drawerState.cacheEntries(result, serverId: serverId, path: dirPath)
                    guard self.path == dirPath else { return }
                    self.entries = result
                    self.loading = false
                }
            } catch {
                DispatchQueue.main.async {
                    guard self.path == dirPath else { return }
                    if !hadCache {
                        self.errorTitle = "加载目录失败"
                        self.errorMessage = error.localizedDescription
                    }
                    self.loading = false
                }
            }
        }
    }

    private func navigateTo(_ newPath: String) {
        if pathHistory.last != newPath {
            pathHistory.append(newPath)
        }
        loadDir(newPath)
    }

    private func goBack() {
        guard pathHistory.count > 1 else { return }
        pathHistory.removeLast()
        loadDir(pathHistory.last!)
    }

    private func handleDownload() {
        guard let entry = selectedEntry, !entry.is_dir else { return }
        downloadFile(entry)
    }

    private func downloadFile(_ entry: FileEntry) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.prompt = "下载到此目录"
        panel.message = "选择保存「\(entry.name)」的目录"
        panel.begin { response in
            guard response == .OK, let directory = panel.url else { return }
            queue.enqueueDownload(remote: entry.path, to: directory)
        }
    }

    private func downloadDirectory(_ entry: FileEntry) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.canCreateDirectories = true
        panel.prompt = "打包下载到此目录"
        panel.message = "选择解压保存文件夹「\(entry.name)」的本地目录"
        panel.begin { response in
            guard response == .OK, let directory = panel.url else { return }
            queue.enqueueDirectoryDownload(remoteDir: entry.path, to: directory)
        }
    }

    private func handleUpload() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = true
        panel.prompt = "上传"
        panel.message = "选择文件或文件夹（文件夹将自动 tar.gz 打包传输）"
        guard let window = NSApp.keyWindow else { return }
        panel.beginSheetModal(for: window) { response in
            guard response == .OK else { return }
            panel.urls.forEach(queueUpload)
        }
    }

    private func handleDelete() {
        guard let entry = selectedEntry else { return }
        let alert = NSAlert()
        alert.messageText = "确定删除 \"\(entry.name)\"？"
        alert.informativeText = "此操作不可撤销"
        alert.addButton(withTitle: "删除")
        alert.addButton(withTitle: "取消")
        alert.alertStyle = .warning
        guard let window = NSApp.keyWindow else { return }
        alert.beginSheetModal(for: window) { resp in
            guard resp == .alertFirstButtonReturn else { return }
            guard let serverId = self.effectiveServerId else { return }
            let entryPath = entry.path
            let isDir = entry.is_dir
            let bridge = self.appState.bridge
            let currentPath = self.path
            self.blockingAsync {
                do {
                    try bridge.sftpRemove(serverId: serverId, path: entryPath, isDir: isDir)
                    DispatchQueue.main.async {
                        self.drawerState.invalidateCache(serverId: serverId, path: currentPath)
                        self.loadDir(currentPath, forceRefresh: true)
                    }
                } catch {
                    DispatchQueue.main.async {
                        self.errorTitle = "删除失败"
                        self.errorMessage = error.localizedDescription
                    }
                }
            }
        }
    }

    private func handleRename() {
        guard let entry = selectedEntry, !renameName.isEmpty, renameName != entry.name else { return }
        guard let serverId = effectiveServerId else { return }
        let oldPath = entry.path
        let newPath = path == "/" ? "/\(renameName)" : "\(path)/\(renameName)"
        let bridge = appState.bridge
        let currentPath = path
        blockingAsync {
            do {
                try bridge.sftpRename(serverId: serverId, oldPath: oldPath, newPath: newPath)
                DispatchQueue.main.async {
                    self.drawerState.invalidateCache(serverId: serverId, path: currentPath)
                    self.loadDir(currentPath, forceRefresh: true)
                }
            } catch {
                DispatchQueue.main.async {
                    self.errorTitle = "重命名失败"
                    self.errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func handleMkdir() {
        guard !mkdirName.isEmpty else { return }
        guard let serverId = effectiveServerId else { return }
        let dirPath = path == "/" ? "/\(mkdirName)" : "\(path)/\(mkdirName)"
        let bridge = appState.bridge
        let currentPath = path
        blockingAsync {
            do {
                try bridge.sftpMkdir(serverId: serverId, path: dirPath)
                DispatchQueue.main.async {
                    self.drawerState.invalidateCache(serverId: serverId, path: currentPath)
                    self.loadDir(currentPath, forceRefresh: true)
                }
            } catch {
                DispatchQueue.main.async {
                    self.errorTitle = "新建文件夹失败"
                    self.errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func blockingAsync(_ work: @escaping () -> Void) {
        DispatchQueue.global(qos: .userInitiated).async(execute: work)
    }
}
