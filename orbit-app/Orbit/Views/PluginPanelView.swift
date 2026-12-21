import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct PluginPanelView: View {
    @EnvironmentObject var toolState: ToolState
    @EnvironmentObject var tabState: TabState
    @Environment(\.orbitThemeChrome) private var chrome
    let appState: AppState
    let activePanel: ActivePluginPanel

    @State private var document: PluginPanelDocument?
    @State private var documentOwnerId: String?
    @State private var isLoading: Bool = false
    @State private var isSyncing: Bool = false
    @State private var errorMessage: String?
    @State private var toast: PluginToast?
    @State private var searchQueries: [Int: String] = [:]
    @State private var selectedRowIds: [Int: Set<String>] = [:]
    @State private var formValues: [Int: [String: String]] = [:]
    @State private var pendingConfirmAction: PluginActionSpec?
    @State private var pendingConfirmExtraPayload: [String: JSONValue]?
    @State private var pendingConfirmTableIndex: Int?
    @State private var requestSeq: UInt64 = 0
    @State private var activeTask: Task<Void, Never>?
    @State private var autoRefreshTask: Task<Void, Never>?
    @State private var dragStartWidth: CGFloat?

    private var visibleDocument: PluginPanelDocument? {
        documentOwnerId == activePanel.id ? document : nil
    }

    private var installedPlugin: InstalledPluginView? {
        toolState.pluginCatalog?.installed.first(where: { $0.id == activePanel.pluginId })
    }

    private var sessionContextPayload: [String: Any] {
        let ctx = appState.activeSessionContext
        var dict: [String: Any] = [
            "kind": ctx.kind == .database ? "database" : "terminal",
            "serverName": ctx.serverName ?? "",
            "host": ctx.host ?? "",
        ]
        if let activeId = tabState.activeTabId,
           let tab = tabState.tabs.first(where: { $0.id == activeId }),
           case .saved(let sid) = tab.connectionTarget {
            dict["serverId"] = sid
        }
        return dict
    }

    var body: some View {
        HStack(spacing: 0) {
            Rectangle()
                .fill(Color.primary.opacity(0.0))
                .frame(width: 6)
                .contentShape(Rectangle())
                .onHover { hovering in
                    if hovering { NSCursor.resizeLeftRight.set() } else { NSCursor.arrow.set() }
                }
                .gesture(
                    DragGesture(coordinateSpace: .global)
                        .onChanged { value in
                            if dragStartWidth == nil {
                                dragStartWidth = toolState.pluginPanelWidth
                            }
                            let start = dragStartWidth ?? toolState.pluginPanelWidth
                            toolState.pluginPanelWidth = min(1040, max(340, start - value.translation.width))
                        }
                        .onEnded { _ in
                            dragStartWidth = nil
                        }
                )

            VStack(spacing: 0) {
                headerBar
                Divider()

                if let toast {
                    toastBanner(toast)
                    Divider()
                }

                if isLoading && visibleDocument == nil {
                    VStack(spacing: 10) {
                        Spacer()
                        ProgressView()
                            .controlSize(.small)
                        Text("正在加载插件视图...")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                        Spacer()
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let errorMessage, visibleDocument == nil {
                    VStack(spacing: 10) {
                        Spacer()
                        Image(systemName: "exclamationmark.triangle")
                            .font(.system(size: 24))
                            .foregroundStyle(.orange)
                        Text("插件加载失败")
                            .font(.system(size: 13, weight: .semibold))
                        Text(errorMessage)
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                            .multilineTextAlignment(.center)
                            .padding(.horizontal, 20)
                        HStack(spacing: 8) {
                            Button("重试") { loadPanel(for: activePanel) }
                                .buttonStyle(.borderedProminent)
                                .controlSize(.small)
                            Button("插件设置") {
                                SettingsWindowController.shared.open(with: appState)
                            }
                            .controlSize(.small)
                        }
                        Spacer()
                    }
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let document = visibleDocument {
                    ScrollView {
                        VStack(alignment: .leading, spacing: 12) {
                            if let errorMessage {
                                Text(errorMessage)
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(.red)
                                    .padding(8)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                                    .background(Color.red.opacity(0.08))
                                    .clipShape(RoundedRectangle(cornerRadius: 7))
                            }

                            ForEach(Array(document.blocks.enumerated()), id: \.offset) { idx, block in
                                renderBlock(block, index: idx)
                            }
                        }
                        .padding(12)
                    }
                }
            }
            .frame(width: toolState.pluginPanelWidth)
            .background(chrome.sidebarBg)
        }
        .onAppear { loadPanel(for: activePanel) }
        .onDisappear {
            autoRefreshTask?.cancel()
            autoRefreshTask = nil
            activeTask?.cancel()
            activeTask = nil
            requestSeq &+= 1
        }
        .onChange(of: activePanel) { nextPanel in
            resetStateForPanelSwitch()
            loadPanel(for: nextPanel)
        }
        .onChange(of: tabState.activeTabId) { _ in
            loadPanel(for: activePanel)
        }
        .alert(
            pendingConfirmAction?.confirm?.title ?? "确认操作",
            isPresented: Binding(
                get: { pendingConfirmAction != nil },
                set: {
                    if !$0 {
                        pendingConfirmAction = nil
                        pendingConfirmExtraPayload = nil
                        pendingConfirmTableIndex = nil
                    }
                }
            )
        ) {
            Button("取消", role: .cancel) {
                pendingConfirmAction = nil
                pendingConfirmExtraPayload = nil
                pendingConfirmTableIndex = nil
            }
            Button("确认执行", role: pendingConfirmAction?.style == "danger" ? .destructive : nil) {
                if let action = pendingConfirmAction {
                    let extra = pendingConfirmExtraPayload
                    let tableIdx = pendingConfirmTableIndex
                    pendingConfirmAction = nil
                    pendingConfirmExtraPayload = nil
                    pendingConfirmTableIndex = nil
                    if let tableIdx {
                        selectedRowIds[tableIdx] = []
                    }
                    executeAction(action, extraPayload: extra)
                }
            }
        } message: {
            Text(pendingConfirmAction?.confirm?.message ?? "")
        }
    }

    private var headerBar: some View {
        HStack(spacing: 8) {
            Image(systemName: safeSFSymbol(activePanel.icon))
                .font(.system(size: 12.5, weight: .semibold))
                .foregroundStyle(Color.accentColor)
            VStack(alignment: .leading, spacing: 1) {
                Text(visibleDocument?.title ?? activePanel.title)
                    .font(.system(size: 12.5, weight: .semibold))
                    .lineLimit(1)
                if let sub = visibleDocument?.subtitle, !sub.isEmpty {
                    Text(sub)
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
            }

            Spacer(minLength: 4)

            if installedPlugin?.manifest.contributes.inventoryProvider != nil {
                Button {
                    syncInventory()
                } label: {
                    HStack(spacing: 4) {
                        if isSyncing {
                            ProgressView().controlSize(.mini)
                        } else {
                            Image(systemName: "arrow.triangle.2.circlepath")
                                .font(.system(size: 10.5))
                        }
                        Text("同步资产")
                            .font(.system(size: 11, weight: .medium))
                    }
                    .padding(.horizontal, 8)
                    .padding(.vertical, 4)
                    .background(Color.accentColor.opacity(0.12))
                    .foregroundStyle(Color.accentColor)
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                .buttonStyle(.plain)
                .disabled(isSyncing || isLoading)
            }

            Button {
                loadPanel(for: activePanel)
            } label: {
                Image(systemName: "arrow.clockwise")
                    .font(.system(size: 11.5))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .disabled(isLoading)
            .help("刷新插件视图")

            Button {
                SettingsWindowController.shared.open(with: appState)
            } label: {
                Image(systemName: "gearshape")
                    .font(.system(size: 11.5))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .help("插件配置")

            Button {
                appState.closePluginPanel()
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 11.5))
                    .frame(width: 24, height: 24)
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .help("关闭插件面板")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private func toastBanner(_ item: PluginToast) -> some View {
        let color: Color = item.level == "error" ? .red : (item.level == "warning" ? .orange : (item.level == "success" ? .green : .blue))
        return HStack(spacing: 6) {
            Image(systemName: item.level == "error" ? "xmark.circle.fill" : "checkmark.circle.fill")
                .font(.system(size: 11))
                .foregroundStyle(color)
            Text(item.message)
                .font(.system(size: 11.5))
                .frame(maxWidth: .infinity, alignment: .leading)
            Button {
                toast = nil
            } label: {
                Image(systemName: "xmark")
                    .font(.system(size: 9.5))
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 7)
        .background(color.opacity(0.1))
    }

    @ViewBuilder
    private func renderBlock(_ block: PluginUIBlock, index: Int) -> some View {
        switch block.type {
        case "stats_row":
            if let items = block.items, !items.isEmpty {
                HStack(spacing: 8) {
                    ForEach(Array(items.enumerated()), id: \.offset) { _, stat in
                        VStack(alignment: .leading, spacing: 3) {
                            Text(stat.label)
                                .font(.system(size: 10.5))
                                .foregroundStyle(.secondary)
                            Text(stat.value)
                                .font(.system(size: 15, weight: .semibold))
                                .foregroundStyle(toneColor(stat.tone))
                                .lineLimit(1)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.primary.opacity(0.04))
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(
                            RoundedRectangle(cornerRadius: 8)
                                .stroke(Color.primary.opacity(0.07), lineWidth: 1)
                        )
                    }
                }
            }

        case "action_bar":
            if let actions = block.actions, !actions.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
                            actionButton(action)
                        }
                    }
                    .padding(.vertical, 1)
                }
            }

        case "table":
            tableBlockView(block, index: index)

        case "key_value":
            if let kv = block.kvItems {
                VStack(alignment: .leading, spacing: 6) {
                    if let title = block.title {
                        Text(title)
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(.secondary)
                    }
                    VStack(spacing: 0) {
                        ForEach(Array(kv.enumerated()), id: \.offset) { idx, item in
                            if idx > 0 { Divider() }
                            HStack(alignment: .top, spacing: 10) {
                                Text(item.key)
                                    .font(.system(size: 11.5))
                                    .foregroundStyle(.secondary)
                                    .frame(width: 96, alignment: .leading)
                                Text(item.value)
                                    .font(.system(size: 11.5, design: (item.mono ?? false) ? .monospaced : .default))
                                    .textSelection(.enabled)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                        }
                    }
                    .background(Color.primary.opacity(0.035))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                    .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.primary.opacity(0.08), lineWidth: 1))
                }
            }

        case "markdown":
            if let content = block.content {
                AIMarkdownView(text: content, canRunShellCommands: false)
            }

        case "code_block":
            VStack(alignment: .leading, spacing: 5) {
                if let title = block.title {
                    Text(title)
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                }
                AICodeBlockView(
                    language: block.language ?? "text",
                    code: block.code ?? "",
                    canRunShellCommands: false
                )
            }

        case "form":
            formBlockView(block, index: index)

        case "empty_state":
            VStack(spacing: 8) {
                Image(systemName: safeSFSymbol(activePanel.icon))
                    .font(.system(size: 26))
                    .foregroundStyle(.secondary)
                if let title = block.title {
                    Text(title)
                        .font(.system(size: 13, weight: .semibold))
                }
                if let message = block.message {
                    Text(message)
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                        .multilineTextAlignment(.center)
                }
                if let action = block.action {
                    actionButton(action)
                        .padding(.top, 4)
                }
            }
            .padding(20)
            .frame(maxWidth: .infinity)
            .background(Color.primary.opacity(0.03))
            .clipShape(RoundedRectangle(cornerRadius: 10))

        default:
            EmptyView()
        }
    }

    private func tableBlockView(_ block: PluginUIBlock, index: Int) -> some View {
        let columns = block.columns ?? []
        let allRows = block.rows ?? []
        let query = (searchQueries[index] ?? "").trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let filteredRows = query.isEmpty ? allRows : allRows.filter { row in
            row.cells.values.contains { $0.lowercased().contains(query) }
        }
        let hasRowActions = allRows.contains { !($0.rowActions ?? []).isEmpty }
        let bulkActions = block.bulkActions ?? []
        let hasBulk = !bulkActions.isEmpty
        let selectableFilteredIds = Set(filteredRows.filter { $0.selectable ?? true }.map(\.id))
        let validAllIds = Set(allRows.filter { $0.selectable ?? true }.map(\.id))
        let currentSelected = (selectedRowIds[index] ?? []).intersection(validAllIds)
        let allFilteredSelected = !selectableFilteredIds.isEmpty && selectableFilteredIds.isSubset(of: currentSelected)

        return VStack(alignment: .leading, spacing: 6) {
            HStack {
                if let title = block.title {
                    Text("\(title) (\(filteredRows.count))")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                if block.searchable == true {
                    TextField("筛选...", text: Binding(
                        get: { searchQueries[index] ?? "" },
                        set: { searchQueries[index] = $0 }
                    ))
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 11))
                    .frame(width: 150)
                }
            }

            if hasBulk && !currentSelected.isEmpty {
                let orderedSelected = allRows.filter { currentSelected.contains($0.id) }.map(\.id)
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 6) {
                        Text("已选 \(orderedSelected.count) 项")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(Color.accentColor)
                            .padding(.trailing, 2)
                        ForEach(Array(bulkActions.enumerated()), id: \.offset) { _, action in
                            bulkActionButton(action, selectedIds: orderedSelected, tableIndex: index)
                        }
                        Button("取消选择") {
                            selectedRowIds[index] = []
                        }
                        .font(.system(size: 11))
                        .buttonStyle(.plain)
                        .foregroundStyle(.secondary)
                        .padding(.horizontal, 6)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                }
                .background(Color.accentColor.opacity(0.08))
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.accentColor.opacity(0.22), lineWidth: 1))
            }

            if filteredRows.isEmpty {
                Text("暂无数据")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.tertiary)
                    .frame(maxWidth: .infinity, alignment: .center)
                    .padding(.vertical, 16)
                    .background(Color.primary.opacity(0.03))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
            } else {
                let tableViewportWidth = max(300, toolState.pluginPanelWidth - 24)
                let checkboxColWidth: CGFloat = hasBulk ? 24 : 0
                let colWidths = resolvedColumnWidths(
                    columns: columns,
                    hasRowActions: hasRowActions,
                    hasBulk: hasBulk,
                    viewportWidth: tableViewportWidth
                )
                let actionsColWidth: CGFloat = hasRowActions ? 136 : 0
                let totalSlots = columns.count + (hasRowActions ? 1 : 0) + (hasBulk ? 1 : 0)
                let contentWidth = max(
                    tableViewportWidth,
                    checkboxColWidth + colWidths.reduce(0, +) + actionsColWidth + 20 + CGFloat(max(0, totalSlots - 1)) * 10
                )

                ScrollView(.horizontal, showsIndicators: contentWidth > tableViewportWidth + 1) {
                    VStack(spacing: 0) {
                        HStack(spacing: 10) {
                            if hasBulk {
                                Button {
                                    var next = currentSelected
                                    if allFilteredSelected {
                                        next.subtract(selectableFilteredIds)
                                    } else {
                                        next.formUnion(selectableFilteredIds)
                                    }
                                    selectedRowIds[index] = next
                                } label: {
                                    Image(systemName: allFilteredSelected ? "checkmark.square.fill" : "square")
                                        .font(.system(size: 13))
                                        .foregroundStyle(allFilteredSelected ? Color.accentColor : Color.secondary)
                                }
                                .buttonStyle(.plain)
                                .disabled(selectableFilteredIds.isEmpty)
                                .frame(width: checkboxColWidth, alignment: .center)
                                .help(allFilteredSelected ? "取消全选当前列表" : "全选当前列表")
                            }
                            ForEach(Array(columns.enumerated()), id: \.element.id) { colIdx, col in
                                Text(col.title)
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(.secondary)
                                    .lineLimit(1)
                                    .frame(width: colWidths[colIdx], alignment: .leading)
                            }
                            if hasRowActions {
                                Text("操作")
                                    .font(.system(size: 11, weight: .semibold))
                                    .foregroundStyle(.secondary)
                                    .frame(width: actionsColWidth, alignment: .trailing)
                            }
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 7)
                        .frame(width: contentWidth, alignment: .leading)
                        .background(Color.primary.opacity(0.055))

                        ForEach(Array(filteredRows.enumerated()), id: \.element.id) { rowIdx, row in
                            let rowSelectable = row.selectable ?? true
                            let isChecked = currentSelected.contains(row.id)
                            Divider()
                            HStack(spacing: 10) {
                                if hasBulk {
                                    if rowSelectable {
                                        Button {
                                            var next = currentSelected
                                            if isChecked {
                                                next.remove(row.id)
                                            } else {
                                                next.insert(row.id)
                                            }
                                            selectedRowIds[index] = next
                                        } label: {
                                            Image(systemName: isChecked ? "checkmark.square.fill" : "square")
                                                .font(.system(size: 13))
                                                .foregroundStyle(isChecked ? Color.accentColor : Color.secondary.opacity(0.75))
                                        }
                                        .buttonStyle(.plain)
                                        .frame(width: checkboxColWidth, alignment: .center)
                                    } else {
                                        Image(systemName: "minus.square")
                                            .font(.system(size: 12))
                                            .foregroundStyle(Color.secondary.opacity(0.28))
                                            .frame(width: checkboxColWidth, alignment: .center)
                                    }
                                }
                                ForEach(Array(columns.enumerated()), id: \.element.id) { colIdx, col in
                                    Text(row.cells[col.key] ?? "-")
                                        .font(.system(size: 11.5))
                                        .lineLimit(1)
                                        .truncationMode(.tail)
                                        .help(row.cells[col.key] ?? "")
                                        .frame(width: colWidths[colIdx], alignment: .leading)
                                }
                                if hasRowActions {
                                    rowActionsView(row.rowActions ?? [])
                                        .frame(width: actionsColWidth, alignment: .trailing)
                                }
                            }
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .frame(width: contentWidth, alignment: .leading)
                            .background(
                                isChecked
                                    ? Color.accentColor.opacity(0.07)
                                    : (rowIdx % 2 == 1 ? Color.primary.opacity(0.025) : Color.clear)
                            )
                        }
                    }
                    .frame(width: contentWidth, alignment: .leading)
                }
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Color.primary.opacity(0.1), lineWidth: 1))
            }
        }
    }

    private func bulkActionButton(_ action: PluginActionSpec, selectedIds: [String], tableIndex: Int) -> some View {
        let isPrimary = action.style == "primary"
        let isDanger = action.style == "danger"
        let countStr = String(selectedIds.count)
        let extra: [String: JSONValue] = [
            "ids": .array(selectedIds.map { .string($0) }),
            "count": .number(Double(selectedIds.count))
        ]
        return Button {
            if let confirm = action.confirm {
                let interpolated = PluginActionSpec(
                    id: action.id,
                    label: action.label,
                    style: action.style,
                    payload: action.payload,
                    confirm: PluginConfirmSpec(
                        title: confirm.title.replacingOccurrences(of: "{{count}}", with: countStr),
                        message: confirm.message.replacingOccurrences(of: "{{count}}", with: countStr)
                    )
                )
                pendingConfirmAction = interpolated
                pendingConfirmExtraPayload = extra
                pendingConfirmTableIndex = tableIndex
            } else {
                selectedRowIds[tableIndex] = []
                executeAction(action, extraPayload: extra)
            }
        } label: {
            Text(action.label)
                .font(.system(size: 11, weight: (isPrimary || isDanger) ? .semibold : .medium))
                .foregroundStyle(isPrimary ? .white : (isDanger ? .red : .primary))
                .padding(.horizontal, 9)
                .padding(.vertical, 4)
                .background(
                    isPrimary ? Color.accentColor : (isDanger ? Color.red.opacity(0.14) : Color.primary.opacity(0.08))
                )
                .clipShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .disabled(isLoading)
    }

    private func columnWeight(for key: String, index: Int) -> (minWidth: CGFloat, weight: CGFloat) {
        switch key.lowercased() {
        case "image", "repo", "config":
            return (130, 1.45)
        case "name":
            return (126, 1.25)
        case "ports", "status", "io", "mem":
            return (108, 1.05)
        case "id", "size", "total", "active", "cpu", "driver", "scope":
            return (72, 0.7)
        default:
            return (index == 0 ? 126 : 104, index == 0 ? 1.2 : 1.0)
        }
    }

    private func resolvedColumnWidths(
        columns: [PluginTableColumn],
        hasRowActions: Bool,
        hasBulk: Bool,
        viewportWidth: CGFloat
    ) -> [CGFloat] {
        guard !columns.isEmpty else { return [] }
        let specs = columns.enumerated().map { columnWeight(for: $0.element.key, index: $0.offset) }
        let checkboxWidth: CGFloat = hasBulk ? 24 : 0
        let actionsWidth: CGFloat = hasRowActions ? 136 : 0
        let totalSlots = columns.count + (hasRowActions ? 1 : 0) + (hasBulk ? 1 : 0)
        let chromeWidth = checkboxWidth + actionsWidth + 20 + CGFloat(max(0, totalSlots - 1)) * 10
        let available = max(0, viewportWidth - chromeWidth)
        let minTotal = specs.reduce(0) { $0 + $1.minWidth }
        if available <= minTotal {
            return specs.map(\.minWidth)
        }
        let extra = available - minTotal
        let weightSum = max(0.01, specs.reduce(0) { $0 + $1.weight })
        return specs.map { spec in
            floor(spec.minWidth + extra * (spec.weight / weightSum))
        }
    }

    private func formBlockView(_ block: PluginUIBlock, index: Int) -> some View {
        let fields = block.fields ?? []
        return VStack(alignment: .leading, spacing: 8) {
            if let title = block.title {
                Text(title)
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)
            }
            ForEach(fields) { field in
                formFieldView(field, blockIndex: index)
            }
            if let submitAction = block.submitAction {
                Button(block.submitLabel ?? "提交") {
                    var values: [String: JSONValue] = [:]
                    for field in fields {
                        let resolved = formValues[index]?[field.key] ?? field.default?.stringValue ?? ""
                        values[field.key] = .string(resolved)
                    }
                    executeAction(
                        PluginActionSpec(id: submitAction, label: block.submitLabel ?? "提交", style: "primary", payload: values, confirm: nil),
                        extraPayload: nil
                    )
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(isLoading)
            }
        }
        .padding(10)
        .background(Color.primary.opacity(0.035))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    @ViewBuilder
    private func formFieldView(_ field: PluginFormField, blockIndex index: Int) -> some View {
        let fieldType = (field.type ?? "text").lowercased()
        let binding = Binding<String>(
            get: { formValues[index]?[field.key] ?? field.default?.stringValue ?? "" },
            set: { val in
                var dict = formValues[index] ?? [:]
                dict[field.key] = val
                formValues[index] = dict
            }
        )
        switch fieldType {
        case "select":
            VStack(alignment: .leading, spacing: 3) {
                Text(field.label)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Picker("", selection: binding) {
                    ForEach(field.options ?? [], id: \.value) { opt in
                        Text(opt.label).tag(opt.value)
                    }
                }
                .pickerStyle(.menu)
                .labelsHidden()
            }
        case "boolean":
            Toggle(
                field.label,
                isOn: Binding<Bool>(
                    get: {
                        let raw = binding.wrappedValue.lowercased()
                        return raw == "true" || raw == "1"
                    },
                    set: { binding.wrappedValue = $0 ? "true" : "false" }
                )
            )
            .font(.system(size: 11.5))
        case "textarea":
            VStack(alignment: .leading, spacing: 3) {
                Text(field.label)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                TextEditor(text: binding)
                    .font(.system(size: 11.5, design: .monospaced))
                    .frame(height: 72)
                    .padding(2)
                    .background(Color(NSColor.textBackgroundColor))
                    .clipShape(RoundedRectangle(cornerRadius: 6))
                    .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.primary.opacity(0.16), lineWidth: 1))
            }
        case "file":
            let rawValue = binding.wrappedValue
            let paths = rawValue.split(separator: "\n").map(String.init).filter { !$0.isEmpty }
            VStack(alignment: .leading, spacing: 3) {
                Text(field.label)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                HStack(spacing: 6) {
                    Text(paths.isEmpty ? (field.placeholder ?? "未选择文件") : paths.joined(separator: "；"))
                        .font(.system(size: 11.5))
                        .foregroundStyle(paths.isEmpty ? Color.secondary : Color.primary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                        .frame(maxWidth: .infinity, alignment: .leading)
                    Button("选择…") {
                        pickFiles(for: field, into: binding)
                    }
                    .controlSize(.small)
                    if !paths.isEmpty {
                        Button("清除") {
                            binding.wrappedValue = ""
                        }
                        .controlSize(.small)
                    }
                }
            }
        default:
            VStack(alignment: .leading, spacing: 3) {
                Text(field.label)
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                TextField(field.placeholder ?? "", text: binding)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 12))
            }
        }
    }

    private func pickFiles(for field: PluginFormField, into binding: Binding<String>) {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = field.multiple ?? false
        if let exts = field.extensions, !exts.isEmpty {
            let types = exts.compactMap { UTType(filenameExtension: $0) }
            if !types.isEmpty {
                panel.allowedContentTypes = types
            }
        }
        if panel.runModal() == .OK {
            binding.wrappedValue = panel.urls.map(\.path).joined(separator: "\n")
        }
    }

    @ViewBuilder
    private func rowActionsView(_ actions: [PluginActionSpec]) -> some View {
        if actions.count <= 2 {
            HStack(spacing: 6) {
                ForEach(Array(actions.enumerated()), id: \.offset) { _, action in
                    actionButton(action, compact: true)
                }
            }
        } else {
            HStack(spacing: 5) {
                ForEach(Array(actions.prefix(2).enumerated()), id: \.offset) { _, action in
                    actionButton(action, compact: true)
                }
                Menu {
                    ForEach(Array(actions.dropFirst(2).enumerated()), id: \.offset) { _, action in
                        Button(role: action.style == "danger" ? .destructive : nil) {
                            if action.confirm != nil {
                                pendingConfirmAction = action
                            } else {
                                executeAction(action, extraPayload: nil)
                            }
                        } label: {
                            Text(action.label)
                        }
                    }
                } label: {
                    Image(systemName: "ellipsis")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 24, height: 22)
                        .background(Color.primary.opacity(0.07))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .disabled(isLoading)
                .help("更多操作")
            }
        }
    }

    private func actionButton(_ action: PluginActionSpec, compact: Bool = false) -> some View {
        let isPrimary = action.style == "primary"
        let isDanger = action.style == "danger"
        return Button {
            if action.confirm != nil {
                pendingConfirmAction = action
            } else {
                executeAction(action, extraPayload: nil)
            }
        } label: {
            Text(action.label)
                .font(.system(size: compact ? 11 : 11.5, weight: (isPrimary || isDanger) ? .semibold : .medium))
                .foregroundStyle(isPrimary ? .white : (isDanger ? .red : .primary))
                .padding(.horizontal, compact ? 8 : 11)
                .padding(.vertical, compact ? 4 : 6)
                .background(
                    isPrimary ? Color.accentColor : (isDanger ? Color.red.opacity(0.12) : Color.primary.opacity(0.07))
                )
                .clipShape(RoundedRectangle(cornerRadius: 6))
        }
        .buttonStyle(.plain)
        .disabled(isLoading)
    }

    private func toneColor(_ tone: String?) -> Color {
        switch tone {
        case "success": return .green
        case "warning": return .orange
        case "danger": return .red
        default: return .primary
        }
    }

    private func safeSFSymbol(_ name: String) -> String {
        NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil ? name : "puzzlepiece.extension"
    }

    private func resetStateForPanelSwitch() {
        autoRefreshTask?.cancel()
        autoRefreshTask = nil
        activeTask?.cancel()
        activeTask = nil
        requestSeq &+= 1
        document = nil
        documentOwnerId = nil
        errorMessage = nil
        toast = nil
        searchQueries = [:]
        selectedRowIds = [:]
        formValues = [:]
        pendingConfirmAction = nil
        pendingConfirmExtraPayload = nil
        pendingConfirmTableIndex = nil
        isSyncing = false
        isLoading = false
    }

    private func isRequestCurrent(token: UInt64, target: ActivePluginPanel) -> Bool {
        !Task.isCancelled
            && requestSeq == token
            && activePanel.id == target.id
            && toolState.activePluginPanel?.id == target.id
    }

    private func scheduleAutoRefresh(token: UInt64, target: ActivePluginPanel, sec: Int?) {
        autoRefreshTask?.cancel()
        autoRefreshTask = nil
        guard let sec, sec >= 3 else { return }
        autoRefreshTask = Task {
            try? await Task.sleep(nanoseconds: UInt64(sec) * 1_000_000_000)
            guard !Task.isCancelled else { return }
            await MainActor.run {
                guard self.isRequestCurrent(token: token, target: target),
                      !self.isLoading,
                      self.pendingConfirmAction == nil else { return }
                self.loadPanel(for: target)
            }
        }
    }

    private func loadPanel(for target: ActivePluginPanel? = nil) {
        let resolvedTarget = target ?? activePanel
        autoRefreshTask?.cancel()
        autoRefreshTask = nil
        activeTask?.cancel()
        requestSeq &+= 1
        let token = requestSeq
        isLoading = true
        errorMessage = nil
        let pluginId = resolvedTarget.pluginId
        let panelId = resolvedTarget.panelId
        let params: [String: Any] = [
            "panelId": panelId,
            "sessionContext": sessionContextPayload
        ]

        activeTask = Task {
            do {
                let outcome = try await OrbitBridge.shared.callPlugin(pluginId: pluginId, method: "panel.render", params: params)
                let docData = try JSONEncoder().encode(outcome.result)
                let doc = try JSONDecoder().decode(PluginPanelDocument.self, from: docData)
                await MainActor.run {
                    guard self.isRequestCurrent(token: token, target: resolvedTarget) else { return }
                    self.document = doc
                    self.documentOwnerId = resolvedTarget.id
                    if let firstToast = outcome.toasts.last { self.toast = firstToast }
                    self.isLoading = false
                    self.scheduleAutoRefresh(token: token, target: resolvedTarget, sec: doc.autoRefreshSec)
                }
            } catch {
                await MainActor.run {
                    guard self.isRequestCurrent(token: token, target: resolvedTarget) else { return }
                    self.errorMessage = error.localizedDescription
                    self.isLoading = false
                }
            }
        }
    }

    private func executeAction(_ action: PluginActionSpec, extraPayload: [String: JSONValue]?) {
        let target = activePanel
        activeTask?.cancel()
        requestSeq &+= 1
        let token = requestSeq
        isLoading = true
        errorMessage = nil
        let pluginId = target.pluginId
        let panelId = target.panelId
        var payloadDict: [String: Any] = [:]
        if let base = action.payload {
            for (k, v) in base {
                payloadDict[k] = v.anyValue
            }
        }
        if let extra = extraPayload {
            for (k, v) in extra {
                payloadDict[k] = v.anyValue
            }
        }
        let params: [String: Any] = [
            "panelId": panelId,
            "actionId": action.id,
            "payload": payloadDict,
            "sessionContext": sessionContextPayload
        ]

        activeTask = Task {
            do {
                let outcome = try await OrbitBridge.shared.callPlugin(pluginId: pluginId, method: "panel.action", params: params)
                let data = try JSONEncoder().encode(outcome.result)
                let resp = try JSONDecoder().decode(PluginActionResponse.self, from: data)
                await MainActor.run {
                    guard self.isRequestCurrent(token: token, target: target) else { return }
                    if let updatedPanel = resp.panel {
                        self.document = updatedPanel
                        self.documentOwnerId = target.id
                    }
                    if let t = resp.toast ?? outcome.toasts.last {
                        self.toast = t
                    }
                    if let cmd = resp.insertCommand, !cmd.isEmpty,
                       let activeId = tabState.activeTabId,
                       let tab = tabState.tabs.first(where: { $0.id == activeId }),
                       let sid = tab.focusedChannelId ?? tab.sessionId,
                       let tv = OrbitBridge.shared.terminalView(for: sid) as? OrbitTerminalView {
                        appState.insertSnippetCommand(cmd, into: tv)
                    }
                    if let openPath = resp.openPath, !openPath.isEmpty {
                        NSWorkspace.shared.open(URL(fileURLWithPath: openPath))
                    }
                    self.isLoading = false
                    if let updatedPanel = resp.panel {
                        self.scheduleAutoRefresh(token: token, target: target, sec: updatedPanel.autoRefreshSec)
                    }
                }
            } catch {
                await MainActor.run {
                    guard self.isRequestCurrent(token: token, target: target) else { return }
                    self.errorMessage = error.localizedDescription
                    self.isLoading = false
                }
            }
        }
    }

    private func syncInventory() {
        let target = activePanel
        let token = requestSeq
        isSyncing = true
        errorMessage = nil
        Task {
            do {
                let summary = try await appState.syncPluginInventory(pluginId: target.pluginId)
                await MainActor.run {
                    guard self.activePanel.id == target.id && self.toolState.activePluginPanel?.id == target.id else { return }
                    self.toast = PluginToast(
                        level: "success",
                        message: "同步完成：新增 \(summary.created) 台，更新 \(summary.updated) 台（共 \(summary.total) 台）"
                    )
                    self.isSyncing = false
                    if self.requestSeq == token {
                        self.loadPanel(for: target)
                    }
                }
            } catch {
                await MainActor.run {
                    guard self.activePanel.id == target.id && self.toolState.activePluginPanel?.id == target.id else { return }
                    self.errorMessage = error.localizedDescription
                    self.isSyncing = false
                }
            }
        }
    }
}
