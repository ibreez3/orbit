import SwiftUI

struct BroadcastCommandBarView: View {
    let appState: AppState
    @EnvironmentObject private var broadcastState: BroadcastState
    @EnvironmentObject private var tabState: TabState
    @ObservedObject private var keyBindings = KeyBindings.shared
    @FocusState private var isCommandFocused: Bool
    @State private var showTargetPicker = false
    @State private var statusClearTask: Task<Void, Never>?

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

            HStack(spacing: 6) {
                HStack(spacing: 6) {
                    Text("$")
                        .font(.system(size: 12, weight: .semibold, design: .monospaced))
                        .foregroundStyle(.tertiary)

                    TextField(
                        "输入要同步发送到 \(resolvedTargets.count) 个会话的命令，按 Return 发送…",
                        text: $broadcastState.commandText
                    )
                    .textFieldStyle(.plain)
                    .font(.system(size: 12, design: .monospaced))
                    .focused($isCommandFocused)
                    .onSubmit {
                        submitCommand()
                    }
                    .onExitCommand {
                        appState.closeBroadcastCommandBar()
                    }
                    .accessibilityIdentifier("broadcastCommandField")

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
                .background(Color(nsColor: .textBackgroundColor).opacity(0.85))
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
        .background(.ultraThinMaterial)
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
                .background(isSelected ? Color(nsColor: .controlBackgroundColor) : Color.clear)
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
        _ = appState.sendBroadcastCommand()
        isCommandFocused = true
    }

    private func sendInterrupt() {
        _ = appState.sendBroadcastControlSignal(Data([0x03]), label: "^C")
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
