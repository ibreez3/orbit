import SwiftUI

struct BroadcastCommandBarView: View {
    let appState: AppState
    @EnvironmentObject private var broadcastState: BroadcastState
    @EnvironmentObject private var tabState: TabState
    @Environment(\.orbitThemeChrome) private var chrome
    @ObservedObject private var keyBindings = KeyBindings.shared
    @FocusState private var isCommandFocused: Bool
    @State private var showTargetPicker = false
    @State private var statusClearTask: Task<Void, Never>?
    @State private var showRemoteFiles = false
    @State private var remoteFiles: [FileEntry] = []
    @State private var remoteFilesPath: String = ""
    @State private var loadingRemoteFiles = false
    @State private var persistentHistory: [String] = CommandAssistStore.loadHistory()

    private static let presetCommands: [String] = [
        "docker ps -a",
        "docker logs -f --tail 100 ",
        "docker compose ps",
        "systemctl status ",
        "journalctl -u ",
        "df -h",
        "free -h",
        "ss -tulnp",
        "tail -f ",
        "ls -la",
        "ps aux --sort=-%cpu | head -20",
        "nginx -t && nginx -s reload",
        "netstat -tulnp",
        "top -bn1 | head -20",
        "du -sh * | sort -rh | head -20"
    ]

    var body: some View {
        let allTargets = appState.allBroadcastTargets
        let resolvedTargets = appState.resolvedBroadcastTargets
        let activeTabTargets = appState.currentTabBroadcastTargets

        VStack(spacing: 6) {
            HStack(spacing: 8) {
                HStack(spacing: 5) {
                    Image(systemName: "antenna.radiowaves.left.and.right")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(broadcastState.syncInputEnabled ? Color.orange : Color.accentColor)
                    Text("群发命令")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(.primary)
                }

                scopeSelector(
                    activeTabCount: activeTabTargets.count,
                    totalCount: allTargets.count,
                    customCount: broadcastState.customSelectedChannelIds.count
                )

                targetPickerButton(
                    allTargets: allTargets,
                    resolvedTargets: resolvedTargets
                )

                if let status = broadcastState.lastDispatchStatus {
                    HStack(spacing: 4) {
                        Image(systemName: broadcastState.lastDispatchHasError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                            .font(.system(size: 10))
                        Text(status)
                            .font(.system(size: 10.5))
                            .lineLimit(1)
                    }
                    .foregroundStyle(broadcastState.lastDispatchHasError ? Color.orange : Color.green)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background((broadcastState.lastDispatchHasError ? Color.orange : Color.green).opacity(0.1))
                    .clipShape(Capsule())
                }

                Spacer(minLength: 4)

                syncInputToggleButton

                Button(action: { broadcastState.appendNewline.toggle() }) {
                    HStack(spacing: 3) {
                        Image(systemName: broadcastState.appendNewline ? "checkmark.square.fill" : "square")
                            .font(.system(size: 10.5))
                            .foregroundStyle(broadcastState.appendNewline ? Color.accentColor : .secondary)
                        Text("自动回车")
                            .font(.system(size: 10.5))
                            .foregroundStyle(.secondary)
                    }
                    .padding(.horizontal, 5)
                    .padding(.vertical, 3)
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .help("发送命令时自动附加回车执行")

                Button(action: { appState.closeBroadcastCommandBar() }) {
                    Image(systemName: "xmark")
                        .font(.system(size: 9.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 20, height: 20)
                        .background(Color.primary.opacity(0.06))
                        .clipShape(Circle())
                }
                .buttonStyle(.plain)
                .help("收起群发命令栏 (\(keyBindings.binding(for: "toggleBroadcastBar").displayString))")
                .accessibilityLabel("收起群发命令栏")
            }

            if let atQuery = activeAtFileQuery {
                remoteFileAssistBar(query: atQuery)
            } else if !commandSuggestions.isEmpty && isCommandFocused {
                commandSuggestionBar
            }

            HStack(spacing: 6) {
                HStack(spacing: 6) {
                    Text("$")
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .foregroundStyle(.tertiary)

                    TextField(
                        "输入命令发送至 \(resolvedTargets.count) 个会话（输入 @ 插入远端文件，Return 发送）…",
                        text: $broadcastState.commandText
                    )
                    .textFieldStyle(.plain)
                    .font(.system(size: 12, design: .monospaced))
                    .focused($isCommandFocused)
                    .onSubmit {
                        submitCommand()
                    }
                    .onExitCommand {
                        if showRemoteFiles {
                            showRemoteFiles = false
                        } else {
                            appState.closeBroadcastCommandBar()
                        }
                    }
                    .onChange(of: broadcastState.commandText) { newValue in
                        if newValue.contains("@") && remoteFiles.isEmpty && !loadingRemoteFiles {
                            loadActiveRemoteFiles()
                        }
                    }
                    .accessibilityIdentifier("broadcastCommandField")

                    Button(action: {
                        if showRemoteFiles {
                            showRemoteFiles = false
                        } else {
                            showRemoteFiles = true
                            loadActiveRemoteFiles()
                        }
                    }) {
                        Text("@")
                            .font(.system(size: 11, weight: .semibold, design: .monospaced))
                            .foregroundStyle(showRemoteFiles || activeAtFileQuery != nil ? Color.accentColor : .secondary)
                            .frame(width: 20, height: 20)
                            .background((showRemoteFiles || activeAtFileQuery != nil) ? Color.accentColor.opacity(0.14) : Color.clear)
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                    .buttonStyle(.plain)
                    .help("选择并插入当前服务器目录的文件路径")

                    if !broadcastState.commandText.isEmpty {
                        Button(action: { broadcastState.commandText = "" }) {
                            Image(systemName: "xmark.circle.fill")
                                .font(.system(size: 11))
                                .foregroundStyle(.tertiary)
                        }
                        .buttonStyle(.plain)
                        .help("清空输入")
                    }

                    if !broadcastState.commandHistory.isEmpty {
                        Menu {
                            ForEach(broadcastState.commandHistory, id: \.self) { item in
                                Button(item) {
                                    broadcastState.commandText = item
                                    isCommandFocused = true
                                }
                            }
                            Divider()
                            Button("清空历史", role: .destructive) {
                                broadcastState.commandHistory.removeAll()
                            }
                        } label: {
                            Image(systemName: "clock.arrow.circlepath")
                                .font(.system(size: 11))
                                .foregroundStyle(.secondary)
                                .frame(width: 20, height: 20)
                        }
                        .menuStyle(.borderlessButton)
                        .fixedSize()
                        .help("群发历史命令")
                    }
                }
                .padding(.horizontal, 9)
                .padding(.vertical, 6)
                .background(chrome.inputBg.opacity(0.9))
                .overlay(
                    RoundedRectangle(cornerRadius: 6)
                        .stroke(
                            isCommandFocused
                                ? (broadcastState.syncInputEnabled ? Color.orange.opacity(0.6) : Color.accentColor.opacity(0.6))
                                : Color.primary.opacity(0.12),
                            lineWidth: 1
                        )
                )
                .clipShape(RoundedRectangle(cornerRadius: 6))

                Button(action: sendInterrupt) {
                    Text("^C")
                        .font(.system(size: 11, weight: .medium, design: .monospaced))
                        .foregroundStyle(resolvedTargets.isEmpty ? .tertiary : .secondary)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 6)
                        .background(Color.primary.opacity(0.06))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(.plain)
                .disabled(resolvedTargets.isEmpty)
                .help("向所选会话发送 Ctrl+C 中断信号")
                .accessibilityIdentifier("broadcastInterruptButton")

                Button(action: submitCommand) {
                    HStack(spacing: 4) {
                        Image(systemName: "paperplane.fill")
                            .font(.system(size: 10))
                        Text("发送")
                            .font(.system(size: 11.5, weight: .medium))
                    }
                    .foregroundStyle(canSend(targets: resolvedTargets) ? Color.white : Color.secondary)
                    .padding(.horizontal, 11)
                    .padding(.vertical, 6)
                    .background(canSend(targets: resolvedTargets) ? Color.accentColor : Color.primary.opacity(0.08))
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(.plain)
                .disabled(!canSend(targets: resolvedTargets))
                .help("发送命令到所有选中的会话")
                .accessibilityIdentifier("broadcastSendButton")
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(chrome.isCatppuccin ? AnyShapeStyle(chrome.topBarBg) : AnyShapeStyle(.ultraThinMaterial))
        .fixedSize(horizontal: false, vertical: true)
        .onAppear {
            DispatchQueue.main.async {
                isCommandFocused = true
            }
        }
        .onDisappear {
            statusClearTask?.cancel()
            statusClearTask = nil
        }
        .onChange(of: broadcastState.lastDispatchStatus) { newValue in
            statusClearTask?.cancel()
            guard newValue != nil else { return }
            statusClearTask = Task {
                try? await Task.sleep(nanoseconds: 4_000_000_000)
                guard !Task.isCancelled else { return }
                await MainActor.run {
                    broadcastState.lastDispatchStatus = nil
                    broadcastState.lastDispatchHasError = false
                }
            }
        }
    }

    private func scopeSelector(activeTabCount: Int, totalCount: Int, customCount: Int) -> some View {
        HStack(spacing: 2) {
            scopePill(.currentTab, count: activeTabCount)
            scopePill(.allSessions, count: totalCount)
            scopePill(.custom, count: customCount)
        }
        .padding(2)
        .background(Color.primary.opacity(0.06))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private func scopePill(_ scope: BroadcastScope, count: Int) -> some View {
        let isSelected = broadcastState.scope == scope
        return Button(action: {
            appState.setBroadcastScope(scope)
            if scope == .custom {
                showTargetPicker = true
            }
        }) {
            Text("\(scope.shortTitle) (\(count))")
                .font(.system(size: 10.5, weight: isSelected ? .semibold : .regular))
                .foregroundStyle(isSelected ? .primary : .secondary)
                .padding(.horizontal, 7)
                .padding(.vertical, 3)
                .background(isSelected ? chrome.cardBg : Color.clear)
                .clipShape(RoundedRectangle(cornerRadius: 4))
                .shadow(color: isSelected ? .black.opacity(0.06) : .clear, radius: 1, y: 0.5)
        }
        .buttonStyle(.plain)
        .accessibilityIdentifier("broadcastScope-\(scope.rawValue)")
    }

    private func targetPickerButton(
        allTargets: [BroadcastTarget],
        resolvedTargets: [BroadcastTarget]
    ) -> some View {
        let resolvedIds = Set(resolvedTargets.map(\.channelId))
        return Button(action: { showTargetPicker.toggle() }) {
            HStack(spacing: 4) {
                Text("目标 \(resolvedTargets.count)/\(allTargets.count)")
                    .font(.system(size: 10.5, weight: .medium))
                Image(systemName: "chevron.down")
                    .font(.system(size: 8.5, weight: .semibold))
            }
            .foregroundStyle(resolvedTargets.isEmpty ? Color.orange : Color.secondary)
            .padding(.horizontal, 7)
            .padding(.vertical, 3.5)
            .background(Color.primary.opacity(0.05))
            .clipShape(RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
        .popover(isPresented: $showTargetPicker, arrowEdge: .top) {
            BroadcastTargetPickerPopover(
                appState: appState,
                allTargets: allTargets,
                selectedChannelIds: resolvedIds
            )
        }
        .help("查看或勾选要接收命令的会话")
        .accessibilityIdentifier("broadcastTargetPickerButton")
    }

    private var syncInputToggleButton: some View {
        Button(action: { appState.toggleBroadcastSyncInput() }) {
            HStack(spacing: 4) {
                Circle()
                    .fill(broadcastState.syncInputEnabled ? Color.orange : Color.secondary.opacity(0.45))
                    .frame(width: 6, height: 6)
                Text(broadcastState.syncInputEnabled ? "实时同步中" : "同步键入")
                    .font(.system(size: 10.5, weight: broadcastState.syncInputEnabled ? .semibold : .regular))
            }
            .foregroundStyle(broadcastState.syncInputEnabled ? Color.orange : Color.secondary)
            .padding(.horizontal, 7)
            .padding(.vertical, 3)
            .background(broadcastState.syncInputEnabled ? Color.orange.opacity(0.14) : Color.primary.opacity(0.05))
            .clipShape(Capsule())
        }
        .buttonStyle(.plain)
        .help("开启后在任意目标终端敲击键盘或粘贴将实时同步到所有选中会话 (\(keyBindings.binding(for: "toggleBroadcastInput").displayString))")
        .accessibilityIdentifier("broadcastSyncToggleButton")
    }

    private func canSend(targets: [BroadcastTarget]) -> Bool {
        !targets.isEmpty && !broadcastState.commandText.isEmpty
    }

    private func submitCommand() {
        guard !broadcastState.commandText.isEmpty else { return }
        let cmd = broadcastState.commandText.trimmingCharacters(in: .whitespacesAndNewlines)
        if !cmd.isEmpty {
            persistentHistory = CommandAssistStore.record(cmd)
        }
        showRemoteFiles = false
        _ = appState.sendBroadcastCommand()
        isCommandFocused = true
    }

    private func sendInterrupt() {
        _ = appState.sendBroadcastControlSignal(Data([0x03]), label: "^C")
    }

    private var activeAtFileQuery: String? {
        if showRemoteFiles {
            if let token = extractAtToken(broadcastState.commandText) {
                return token
            }
            return ""
        }
        return extractAtToken(broadcastState.commandText)
    }

    private func extractAtToken(_ text: String) -> String? {
        guard let lastAt = text.lastIndex(of: "@") else { return nil }
        if lastAt > text.startIndex {
            let prev = text[text.index(before: lastAt)]
            if !prev.isWhitespace { return nil }
        }
        let after = String(text[text.index(after: lastAt)...])
        if after.contains(" ") { return nil }
        return after
    }

    private var commandSuggestions: [String] {
        let query = broadcastState.commandText.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !query.isEmpty, activeAtFileQuery == nil else { return [] }
        let lower = query.lowercased()
        var pool: [String] = []
        var seen: Set<String> = []
        for item in broadcastState.commandHistory + persistentHistory + Self.presetCommands {
            if item.lowercased() == lower { continue }
            if seen.insert(item).inserted {
                pool.append(item)
            }
        }
        let prefixMatches = pool.filter { $0.lowercased().hasPrefix(lower) }
        let containsMatches = pool.filter { !$0.lowercased().hasPrefix(lower) && $0.lowercased().contains(lower) }
        return Array((prefixMatches + containsMatches).prefix(6))
    }

    private var commandSuggestionBar: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 5) {
                Image(systemName: "sparkles")
                    .font(.system(size: 10))
                    .foregroundStyle(.tertiary)
                ForEach(commandSuggestions, id: \.self) { suggestion in
                    Button {
                        broadcastState.commandText = suggestion
                        isCommandFocused = true
                    } label: {
                        Text(suggestion)
                            .font(.system(size: 10.5, design: .monospaced))
                            .lineLimit(1)
                            .padding(.horizontal, 7)
                            .padding(.vertical, 3)
                            .background(Color.primary.opacity(0.06))
                            .clipShape(RoundedRectangle(cornerRadius: 4))
                    }
                    .buttonStyle(.plain)
                }
            }
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func remoteFileAssistBar(query: String) -> some View {
        let lower = query.lowercased()
        let matched = remoteFiles.filter { entry in
            lower.isEmpty || entry.name.lowercased().contains(lower)
        }
        return HStack(spacing: 6) {
            Image(systemName: "folder")
                .font(.system(size: 10))
                .foregroundStyle(Color.accentColor)
            if !remoteFilesPath.isEmpty {
                Text(remoteFilesPath)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.tertiary)
                    .lineLimit(1)
                    .truncationMode(.head)
                    .frame(maxWidth: 130, alignment: .leading)
            }
            if loadingRemoteFiles {
                ProgressView().controlSize(.mini)
            } else if matched.isEmpty {
                Text("当前目录无匹配文件")
                    .font(.system(size: 10.5))
                    .foregroundStyle(.tertiary)
            } else {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 5) {
                        ForEach(matched.prefix(16)) { entry in
                            Button {
                                insertRemoteFile(entry)
                            } label: {
                                HStack(spacing: 4) {
                                    Image(systemName: entry.is_dir ? "folder.fill" : "doc.text")
                                        .font(.system(size: 9.5))
                                        .foregroundStyle(entry.is_dir ? Color.accentColor : .secondary)
                                    Text(entry.name)
                                        .font(.system(size: 10.5, design: .monospaced))
                                        .lineLimit(1)
                                }
                                .padding(.horizontal, 7)
                                .padding(.vertical, 3)
                                .background(Color.accentColor.opacity(0.09))
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                            }
                            .buttonStyle(.plain)
                            .help(entry.path)
                        }
                    }
                }
                .fixedSize(horizontal: false, vertical: true)
            }
            Spacer(minLength: 0)
            Button {
                showRemoteFiles = false
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 9))
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
        }
    }

    private func insertRemoteFile(_ entry: FileEntry) {
        let needsQuotes = entry.name.contains(" ") || entry.name.contains("'")
        let inserted = needsQuotes ? "'\(entry.name.replacingOccurrences(of: "'", with: "'\\''"))'" : entry.name
        if let lastAt = broadcastState.commandText.lastIndex(of: "@"), extractAtToken(broadcastState.commandText) != nil {
            broadcastState.commandText = String(broadcastState.commandText[..<lastAt]) + inserted + " "
        } else {
            let sep = broadcastState.commandText.isEmpty || broadcastState.commandText.hasSuffix(" ") ? "" : " "
            broadcastState.commandText += sep + inserted + " "
        }
        showRemoteFiles = false
        isCommandFocused = true
    }

    private func loadActiveRemoteFiles() {
        guard let serverId = appState.activeSessionContext.serverId else {
            remoteFiles = []
            remoteFilesPath = ""
            return
        }
        let preferredDir = appState.activeSessionContext.workingDirectory
        if let cached = appState.sftpDrawer.latestEntries(forServerId: serverId, preferredPath: preferredDir) {
            remoteFilesPath = cached.path
            remoteFiles = cached.entries
            return
        }
        loadingRemoteFiles = true
        let bridge = appState.bridge
        let drawer = appState.sftpDrawer
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let targetDir = (preferredDir?.isEmpty == false ? preferredDir! : (try? bridge.getServerHome(serverId: serverId)) ?? "/")
                let entries = try bridge.sftpListFull(serverId: serverId, path: targetDir)
                DispatchQueue.main.async {
                    drawer.cacheEntries(entries, serverId: serverId, path: targetDir)
                    self.remoteFilesPath = targetDir
                    self.remoteFiles = entries
                    self.loadingRemoteFiles = false
                }
            } catch {
                DispatchQueue.main.async {
                    self.loadingRemoteFiles = false
                }
            }
        }
    }
}

enum CommandAssistStore {
    private static let key = "orbitCommandAssistHistory"
    private static let maxCount = 150

    static func loadHistory(defaults: UserDefaults = .standard) -> [String] {
        defaults.stringArray(forKey: key) ?? []
    }

    @discardableResult
    static func record(_ command: String, defaults: UserDefaults = .standard) -> [String] {
        let trimmed = command.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return loadHistory(defaults: defaults) }
        var list = loadHistory(defaults: defaults)
        list.removeAll { $0 == trimmed }
        list.insert(trimmed, at: 0)
        if list.count > maxCount {
            list = Array(list.prefix(maxCount))
        }
        defaults.set(list, forKey: key)
        return list
    }
}

private struct BroadcastTargetPickerPopover: View {
    let appState: AppState
    let allTargets: [BroadcastTarget]
    let selectedChannelIds: Set<String>

    var body: some View {
        let hasLocal = allTargets.contains(where: \.isLocal)
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Text("目标会话 (\(selectedChannelIds.count)/\(allTargets.count))")
                    .font(.system(size: 12, weight: .semibold))
                Spacer()
                Button("全选") {
                    appState.selectAllCustomBroadcastTargets(sshOnly: false)
                }
                .font(.system(size: 10.5))
                .buttonStyle(.plain)
                .foregroundStyle(Color.accentColor)

                if hasLocal {
                    Button("仅 SSH") {
                        appState.selectAllCustomBroadcastTargets(sshOnly: true)
                    }
                    .font(.system(size: 10.5))
                    .buttonStyle(.plain)
                    .foregroundStyle(Color.accentColor)
                }

                Button("清空") {
                    appState.clearCustomBroadcastTargets()
                }
                .font(.system(size: 10.5))
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
            }

            Divider()

            if allTargets.isEmpty {
                Text("暂无已连接的终端会话")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .frame(maxWidth: .infinity, minHeight: 60)
            } else {
                ScrollView {
                    VStack(spacing: 3) {
                        ForEach(allTargets) { target in
                            targetRow(target)
                        }
                    }
                }
                .frame(maxHeight: 240)
            }
        }
        .padding(12)
        .frame(width: 280)
    }

    private func targetRow(_ target: BroadcastTarget) -> some View {
        let isSelected = selectedChannelIds.contains(target.channelId)
        return Button(action: {
            appState.toggleCustomBroadcastTarget(target.channelId)
        }) {
            HStack(spacing: 7) {
                Image(systemName: isSelected ? "checkmark.square.fill" : "square")
                    .font(.system(size: 12))
                    .foregroundStyle(isSelected ? Color.accentColor : .secondary)

                Circle()
                    .fill(Color.green)
                    .frame(width: 6, height: 6)

                Text(target.displayLabel)
                    .font(.system(size: 11.5))
                    .foregroundStyle(isSelected ? .primary : .secondary)
                    .lineLimit(1)

                Spacer(minLength: 4)

                if target.isLocal {
                    Text("本地")
                        .font(.system(size: 9.5))
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Color.primary.opacity(0.06))
                        .clipShape(Capsule())
                } else if target.isActiveTab {
                    Text("当前")
                        .font(.system(size: 9.5))
                        .foregroundStyle(Color.accentColor)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Color.accentColor.opacity(0.12))
                        .clipShape(Capsule())
                }
            }
            .padding(.horizontal, 6)
            .padding(.vertical, 5)
            .background(isSelected ? Color.accentColor.opacity(0.07) : Color.clear)
            .clipShape(RoundedRectangle(cornerRadius: 5))
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}
