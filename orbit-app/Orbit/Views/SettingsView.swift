import SwiftUI
import UniformTypeIdentifiers

enum SettingsSection: String, CaseIterable, Identifiable {
    case workbench = "工作台"
    case network = "连接与网络"
    case ai = "AI 与 Agent"
    case tools = "扩展工具"
    case system = "数据与系统"

    var id: String { rawValue }

    var categories: [SettingsCategory] {
        switch self {
        case .workbench:
            return [.appearance, .terminal, .keybindings, .keywords]
        case .network:
            return [.connection, .portForwarding]
        case .ai:
            return [.ai, .agent]
        case .tools:
            return [.monitor, .database, .plugins]
        case .system:
            return [.sync, .exportImport, .about]
        }
    }
}

enum SettingsCategory: String, CaseIterable, Identifiable {
    case appearance = "外观"
    case terminal = "终端"
    case keybindings = "快捷键"
    case keywords = "关键词高亮"
    case connection = "连接"
    case portForwarding = "端口转发"
    case ai = "AI 助手"
    case agent = "AI Agent"
    case monitor = "监控"
    case database = "数据库"
    case plugins = "插件"
    case sync = "备份与同步"
    case exportImport = "导入导出"
    case about = "关于"

    var id: String { rawValue }

    var icon: String {
        switch self {
        case .appearance:     return "paintpalette"
        case .terminal:       return "apple.terminal"
        case .keybindings:    return "keyboard"
        case .keywords:       return "text.word.spacing"
        case .connection:     return "network"
        case .portForwarding: return "point.topleft.down.to.point.bottomright.curvepath"
        case .ai:             return "sparkles"
        case .agent:          return "cpu"
        case .monitor:        return "gauge.with.dots.needle.33percent"
        case .database:       return "cylinder"
        case .plugins:        return "puzzlepiece.extension"
        case .sync:           return "icloud.and.arrow.up"
        case .exportImport:   return "arrow.triangle.pull"
        case .about:          return "info.circle"
        }
    }
}

struct SettingsView: View {
    let appState: AppState
    @Environment(\.orbitThemeChrome) private var chrome
    @State private var selectedCategory: SettingsCategory = .appearance

    var body: some View {
        HStack(spacing: 0) {
            sidebar
                .frame(width: 192)
            Divider()
            contentArea
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(chrome.surfaceBg)
    }

    private var sidebar: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                ForEach(SettingsSection.allCases) { section in
                    VStack(alignment: .leading, spacing: 2) {
                        Text(section.rawValue)
                            .font(.system(size: 10.5, weight: .semibold))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 10)
                            .padding(.bottom, 2)

                        ForEach(section.categories) { category in
                            let isSelected = selectedCategory == category
                            Button(action: { selectedCategory = category }) {
                                HStack(spacing: 8) {
                                    Image(systemName: category.icon)
                                        .font(.system(size: 12, weight: isSelected ? .semibold : .regular))
                                        .frame(width: 16, alignment: .center)
                                        .foregroundStyle(isSelected ? Color.accentColor : Color.secondary)
                                    Text(category.rawValue)
                                        .font(.system(size: 12.5, weight: isSelected ? .medium : .regular))
                                        .foregroundStyle(isSelected ? Color.accentColor : Color.primary)
                                    Spacer(minLength: 0)
                                }
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .background(
                                    isSelected
                                        ? Color.accentColor.opacity(0.14)
                                        : Color.clear
                                )
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                                .contentShape(RoundedRectangle(cornerRadius: 6))
                            }
                            .buttonStyle(.plain)
                            .accessibilityLabel(category.rawValue)
                            .accessibilityAddTraits(isSelected ? .isSelected : [])
                        }
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 12)
        }
        .background(chrome.sidebarBg)
    }

    @ViewBuilder
    private var contentArea: some View {
        switch selectedCategory {
        case .appearance:     AppearancePane(appState: appState)
        case .terminal:       TerminalPane()
        case .keybindings:    KeybindingsPane()
        case .keywords:       KeywordsPane(appState: appState)
        case .connection:     ConnectionPane(appState: appState)
        case .portForwarding: PortForwardingPane(appState: appState)
        case .ai:             AIPane(appState: appState)
        case .agent:          AgentPane(appState: appState)
        case .monitor:        MonitorPane()
        case .database:       DatabasePane()
        case .plugins:        PluginSettingsPane(appState: appState)
        case .sync:           SyncSettingsView(appState: appState)
        case .exportImport:   ExportImportPane(appState: appState)
        case .about:          AboutSettingsPane()
        }
    }
}

// MARK: - Appearance Pane

private struct AppearancePane: View {
    let appState: AppState
    @EnvironmentObject var themeState: ThemeState
    @State private var themeRevision = 0
    @State private var importMessage: String?
    @AppStorage("terminalBackgroundImagePath") private var backgroundImagePath: String = ""
    @AppStorage("terminalBackgroundDimming") private var backgroundDimming: Double = 0.78
    @AppStorage("terminalBackgroundBlurRadius") private var backgroundBlurRadius: Double = 6

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsHeader("外观", "Catppuccin 四套支持全界面 Mauve 定制皮肤，也支持导入 Ghostty / iTerm2 主题与背景图片")

                VStack(alignment: .leading, spacing: 8) {
                    Text("Catppuccin 定制系列（全界面皮肤）")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(.secondary)

                    LazyVGrid(columns: [
                        GridItem(.flexible(), spacing: 10),
                        GridItem(.flexible(), spacing: 10),
                        GridItem(.flexible(), spacing: 10),
                        GridItem(.flexible(), spacing: 10),
                    ], spacing: 10) {
                        ForEach(CatppuccinFlavor.allCases) { flavor in
                            CatppuccinThemeCard(
                                flavor: flavor,
                                isSelected: CatppuccinFlavor.from(theme: themeState.theme) == flavor
                            ) {
                                appState.setTheme(flavor.appTheme)
                            }
                        }
                    }
                }

                HStack(spacing: 8) {
                    Text("其他内置与自定义配色 (\(otherThemes.count))")
                        .font(.system(size: 12, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button(action: importExternalTheme) {
                        Label("导入 Ghostty / iTerm2 主题", systemImage: "square.and.arrow.down")
                            .font(.system(size: 11))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)

                    Button(action: openThemesFolder) {
                        Label("打开主题文件夹", systemImage: "folder")
                            .font(.system(size: 11))
                    }
                    .buttonStyle(.plain)
                    .foregroundStyle(.secondary)
                }

                if let importMessage {
                    Text(importMessage)
                        .font(.system(size: 11))
                        .foregroundStyle(Color.accentColor)
                }

                LazyVGrid(columns: [
                    GridItem(.adaptive(minimum: 130, maximum: 160), spacing: 10)
                ], spacing: 10) {
                    ForEach(otherThemes) { theme in
                        ThemeCard(theme: theme, isSelected: AppTheme(themeFileID: theme.id) == themeState.theme) {
                            if let t = AppTheme(themeFileID: theme.id) {
                                appState.setTheme(t)
                            }
                        }
                    }
                }
                .id(themeRevision)

                SettingsGroup("终端背景图片") {
                    VStack(alignment: .leading, spacing: 10) {
                        LabeledRow("背景图片") {
                            if backgroundImagePath.isEmpty {
                                Text("未设置")
                                    .font(.system(size: 12))
                                    .foregroundStyle(.tertiary)
                            } else {
                                Text((backgroundImagePath as NSString).lastPathComponent)
                                    .font(.system(size: 12, design: .monospaced))
                                    .lineLimit(1)
                                    .truncationMode(.middle)
                                    .frame(maxWidth: 180, alignment: .leading)
                            }
                            Button("选择图片…") { selectBackgroundImage() }
                                .controlSize(.small)
                            if !backgroundImagePath.isEmpty {
                                Button("清除") { backgroundImagePath = "" }
                                    .controlSize(.small)
                            }
                        }

                        if !backgroundImagePath.isEmpty {
                            LabeledRow("遮罩浓度") {
                                Slider(value: $backgroundDimming, in: 0.35...0.95, step: 0.02)
                                    .frame(width: 180)
                                Text("\(Int(backgroundDimming * 100))%")
                                    .font(.system(.body, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }

                            LabeledRow("背景模糊") {
                                Slider(value: $backgroundBlurRadius, in: 0...24, step: 1)
                                    .frame(width: 180)
                                Text("\(Int(backgroundBlurRadius))px")
                                    .font(.system(.body, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    private var displayThemes: [OrbitTheme] {
        _ = themeRevision
        let loaded = ThemeManager.shared.themes
        return loaded.isEmpty ? OrbitTheme.allBuiltIn : loaded
    }

    private var otherThemes: [OrbitTheme] {
        displayThemes.filter { !CatppuccinFlavor.isCatppuccinThemeID($0.id) }
    }

    private func openThemesFolder() {
        let path = ThemeManager.shared.userThemesPath
        try? FileManager.default.createDirectory(atPath: path, withIntermediateDirectories: true)
        NSWorkspace.shared.open(URL(fileURLWithPath: path))
    }

    private func importExternalTheme() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.prompt = "导入主题"
        panel.message = "支持 Ghostty 主题文件、iTerm2 (.itermcolors) 或 .orbit-theme"
        if panel.runModal() == .OK, let url = panel.url {
            do {
                let imported = try ThemeManager.shared.importExternalTheme(from: url)
                themeRevision &+= 1
                if let appTheme = AppTheme(themeFileID: imported.id) {
                    appState.setTheme(appTheme)
                }
                importMessage = "已导入并应用主题「\(imported.name)」"
            } catch {
                importMessage = "导入失败：\(error.localizedDescription)"
            }
        }
    }

    private func selectBackgroundImage() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.allowedContentTypes = [.image]
        panel.prompt = "设为终端背景"
        if panel.runModal() == .OK, let url = panel.url {
            backgroundImagePath = url.path
        }
    }
}

// MARK: - Terminal Pane

private struct TerminalPane: View {
    @AppStorage("fontSize") private var fontSize: Double = 14
    @AppStorage("fontFamily") private var fontFamily: String = TerminalRenderSettings.defaultFontName
    @AppStorage("cursorStyle") private var cursorStyle: String = "bar"
    @AppStorage("backgroundBlur") private var backgroundBlur: Bool = false
    @AppStorage("fontLigatures") private var fontLigatures: Bool = true
    @AppStorage("selectToCopy") private var selectToCopy: Bool = true
    @AppStorage("scrollbackLines") private var scrollbackLines: Int = 10000

    private static let cachedMonoFonts: [String] = TerminalRenderSettings.availableTerminalFonts()
    private var monoFonts: [String] { Self.cachedMonoFonts }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsHeader("终端", "字体、渲染与交互行为")

                SettingsGroup("字体") {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledRow("渲染字体") {
                            Picker("", selection: $fontFamily) {
                                ForEach(monoFonts, id: \.self) { name in Text(name).tag(name) }
                            }
                            .buttonStyle(.plain)
                            .frame(width: 200)
                        }

                        LabeledRow("字体大小") {
                            Slider(value: $fontSize, in: 10...24, step: 1).frame(width: 180)
                            Text("\(Int(fontSize))px")
                                .font(.system(.body, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }

                        SettingsToggle("字体连字", isOn: $fontLigatures, identifier: "fontLigaturesToggle")

                        Text("user@host ~/workspace  ABC abc 012  => != ->")
                            .font(.custom(fontFamily, size: fontSize))
                            .lineLimit(1)
                            .foregroundStyle(.secondary)
                            .padding(.top, 4)

                        Text("已内置 Maple Mono 作为默认终端与代码字体（支持连字）。如果提示符里的图标显示为问号，可安装 Maple Mono NF、MesloLGS NF 或其他 Nerd Font 作为回退。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }

                SettingsGroup("光标与显示") {
                    VStack(alignment: .leading, spacing: 8) {
                        LabeledRow("光标样式") {
                            Picker("", selection: $cursorStyle) {
                                Text("竖线").tag("bar")
                                Text("方块").tag("block")
                                Text("下划线").tag("underline")
                            }
                            .pickerStyle(.segmented)
                            .frame(width: 200)
                        }
                        LabeledRow("滚动缓冲") {
                            Slider(value: Binding(get: { Double(scrollbackLines) },
                                                  set: { scrollbackLines = Int($0) }),
                                   in: 1000...50000, step: 1000)
                                .frame(width: 180)
                            Text("\(scrollbackLines) 行")
                                .font(.system(.body, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                    }
                }

                SettingsGroup("交互") {
                    SettingsToggle("选中即复制", isOn: $selectToCopy, identifier: "selectToCopyToggle")
                    SettingsToggle("背景模糊", isOn: $backgroundBlur, identifier: "backgroundBlurToggle")
                }

                SettingsGroup("快速终端") {
                    LabeledRow("快捷键") {
                        Text("^` (Ctrl + `)")
                            .font(.system(size: 12, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }
            }
            .padding(24)
        }
    }
}

// MARK: - Keybindings Pane

private struct KeybindingsPane: View {
    @ObservedObject private var keyBindings = KeyBindings.shared
    @State private var recordingAction: String? = nil
    @State private var keyMonitor: Any? = nil

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("快捷键", "点击快捷键开始录制新组合键")

                if recordingAction != nil {
                    recordingOverlay
                }

                let actions = keyBindings.allActions()
                ForEach(actions, id: \.action) { item in
                    Button(action: { startRecording(item.action) }) {
                        HStack {
                            Text(actionLabel(for: item.action)).font(.system(size: 13))
                            Spacer()
                            Text(item.binding.displayString)
                                .font(.system(size: 12, design: .monospaced))
                                .foregroundStyle(recordingAction == item.action ? Color.accentColor : Color.secondary)
                                .padding(.horizontal, 8).padding(.vertical, 2)
                                .background(
                                    recordingAction == item.action
                                        ? Color.accentColor.opacity(0.12)
                                        : Color.primary.opacity(0.06)
                                )
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                        }
                        .padding(.vertical, 2)
                        .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                    .accessibilityIdentifier("keybinding-\(item.action)")
                }

                Divider()
                Button("恢复默认快捷键") { keyBindings.resetToDefaults() }
                    .font(.system(size: 12))
                    .accessibilityIdentifier("keybindingResetButton")
            }
            .padding(24)
        }
        .onAppear { installKeyMonitor() }
        .onDisappear {
            removeKeyMonitor()
            recordingAction = nil
        }
        .onReceive(NotificationCenter.default.publisher(for: NSWindow.willCloseNotification)) { _ in
            recordingAction = nil
        }
    }

    private var recordingOverlay: some View {
        return HStack {
            Image(systemName: "record.circle")
                .foregroundStyle(.red)
            Text("正在录制快捷键... 请按下组合键")
                .font(.system(size: 12))
                .accessibilityIdentifier("keybindingRecordingStatus")
            Spacer()
            Button("取消") { recordingAction = nil }
                .font(.system(size: 11))
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
        }
        .padding(8)
        .background(Color.accentColor.opacity(0.06))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private func startRecording(_ action: String) {
        recordingAction = action
    }

    /// Records keys through a local event monitor so recording works no
    /// matter which control currently owns first responder.
    private func installKeyMonitor() {
        guard keyMonitor == nil else { return }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard let action = recordingAction else { return event }
            guard NSApp.windows.contains(where: { $0.title == "设置" && $0.isVisible }) else {
                recordingAction = nil
                return event
            }
            guard !event.isARepeat else { return nil }

            let mods = KeyBinding.Modifiers(
                flags: event.modifierFlags.intersection(.deviceIndependentFlagsMask)
            )
            guard !mods.isEmpty || event.keyCode == 0x35 else { return nil }
            guard let key = KeyBinding.token(
                keyCode: event.keyCode,
                characters: event.charactersIgnoringModifiers
            ) else { return nil }

            keyBindings.setBinding(action: action, key: key, modifiers: mods)
            recordingAction = nil
            return nil
        }
    }

    private func removeKeyMonitor() {
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
        }
        keyMonitor = nil
    }

    private func actionLabel(for action: String) -> String {
        switch action {
        case "quickConnect": return "快速连接"
        case "commandPalette": return "命令面板"
        case "settings": return "打开设置"
        case "newTerminal": return "新建终端"
        case "toggleSftp": return "SFTP 侧栏"
        case "findInTerminal": return "查找"
        case "clearScreen": return "清屏"
        case "reconnect": return "重新连接"
        case "splitHorizontal": return "水平分屏"
        case "splitVertical": return "垂直分屏"
        case "closePane": return "关闭窗格"
        case "navPrevPane": return "上一个窗格"
        case "navNextPane": return "下一个窗格"
        case "navLeftPane": return "左侧窗格"
        case "navRightPane": return "右侧窗格"
        case "growPane": return "扩大窗格"
        case "shrinkPane": return "缩小窗格"
        case "toggleBroadcastInput": return "实时同步输入"
        case "toggleBroadcastBar": return "群发命令栏"
        default: return action
        }
    }
}

// MARK: - Keywords Pane

private struct KeywordEditorDraft: Identifiable {
    let id = UUID()
    let editingId: String?
    var pattern: String
    var colorHex: String
    var enabled: Bool
}

private struct KeywordsPane: View {
    let appState: AppState
    @EnvironmentObject var themeState: ThemeState
    @State private var editorDraft: KeywordEditorDraft?

    private var customHighlights: [KeywordHighlight] {
        themeState.keywordHighlights.filter(\.isCustomRule)
    }

    private var builtInHighlights: [KeywordHighlight] {
        themeState.keywordHighlights.filter(\.isBuiltInRule)
    }

    private var pluginHighlights: [KeywordHighlight] {
        themeState.keywordHighlights.filter(\.isPluginRule)
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(alignment: .top, spacing: 12) {
                    SettingsHeader("关键词高亮", "在终端输出中高亮匹配的关键词或正则表达式（忽略大小写）")
                    Spacer(minLength: 12)
                    HStack(spacing: 8) {
                        Button("恢复默认关键词") {
                            appState.resetKeywordsToDefaults()
                        }
                        .buttonStyle(.bordered)
                        .controlSize(.small)

                        Button(action: {
                            editorDraft = KeywordEditorDraft(
                                editingId: nil,
                                pattern: "",
                                colorHex: KeywordHighlight.presetColorHexes[0],
                                enabled: true
                            )
                        }) {
                            Label("新增关键词", systemImage: "plus")
                                .font(.system(size: 12, weight: .medium))
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                    }
                    .padding(.top, 2)
                }

                SettingsGroup("自定义关键词 (\(customHighlights.count))") {
                    if customHighlights.isEmpty {
                        Text("暂无自定义关键词，点击右上角「新增关键词」添加正则模式与颜色")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .padding(.vertical, 2)
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(customHighlights) { kw in
                                keywordRow(kw, editable: true)
                            }
                        }
                    }
                }

                SettingsGroup("默认关键词 (\(builtInHighlights.count))") {
                    if builtInHighlights.isEmpty {
                        Text("已移除全部默认关键词，点击右上角「恢复默认关键词」可一键还原")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .padding(.vertical, 2)
                    } else {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(builtInHighlights) { kw in
                                keywordRow(kw, editable: true)
                            }
                        }
                    }
                }

                if !pluginHighlights.isEmpty {
                    SettingsGroup("插件关键词 (\(pluginHighlights.count))") {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(pluginHighlights) { kw in
                                keywordRow(kw, editable: false)
                            }
                        }
                    }
                }

                Text("支持正则表达式（忽略大小写），自定义关键词优先于默认规则匹配。")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
            }
            .padding(24)
        }
        .sheet(item: $editorDraft) { draft in
            KeywordEditorSheet(draft: draft) { pattern, colorHex in
                if let editingId = draft.editingId {
                    appState.updateKeyword(
                        id: editingId,
                        pattern: pattern,
                        colorHex: colorHex,
                        enabled: draft.enabled
                    )
                } else {
                    appState.addKeyword(pattern: pattern, colorHex: colorHex)
                }
            }
        }
    }

    private func keywordRow(_ kw: KeywordHighlight, editable: Bool) -> some View {
        HStack(spacing: 10) {
            Circle()
                .fill(Color(hex: kw.colorHex) ?? .yellow)
                .frame(width: 10, height: 10)

            Text(kw.pattern)
                .font(.system(size: 12, design: .monospaced))
                .lineLimit(1)
                .truncationMode(.tail)
                .frame(maxWidth: .infinity, alignment: .leading)
                .help(kw.pattern)

            if !editable {
                Text(pluginDisplayName(for: kw))
                    .font(.system(size: 10, weight: .medium))
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 6)
                    .padding(.vertical, 2)
                    .background(Color.primary.opacity(0.06))
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                    .help("由已启用插件提供，可在插件设置中管理")
            } else {
                Button(action: {
                    editorDraft = KeywordEditorDraft(
                        editingId: kw.id,
                        pattern: kw.pattern,
                        colorHex: KeywordHighlight.normalizedHex(kw.colorHex),
                        enabled: kw.enabled
                    )
                }) {
                    Image(systemName: "pencil")
                        .font(.system(size: 11))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("编辑关键词")

                Button(action: { appState.deleteKeyword(kw.id) }) {
                    Image(systemName: "trash")
                        .font(.system(size: 11))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
                .help("删除关键词")
            }

            Toggle("", isOn: Binding(
                get: { kw.enabled },
                set: { appState.updateKeyword(id: kw.id, pattern: kw.pattern, colorHex: kw.colorHex, enabled: $0) }
            ))
            .labelsHidden()
            .toggleStyle(.switch)
            .controlSize(.small)
        }
        .frame(height: 24)
    }

    private func pluginDisplayName(for kw: KeywordHighlight) -> String {
        guard kw.isPluginRule else { return "插件" }
        let suffix = kw.id.dropFirst(KeywordHighlight.pluginIDPrefix.count)
        guard let separator = suffix.firstIndex(of: ":") else { return "插件" }
        let pluginId = String(suffix[..<separator])
        return appState.toolState.pluginCatalog?.installed
            .first(where: { $0.id == pluginId })?
            .manifest.name ?? "插件"
    }
}

private struct KeywordEditorSheet: View {
    let draft: KeywordEditorDraft
    let onSave: (String, String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var pattern: String
    @State private var colorHex: String

    init(draft: KeywordEditorDraft, onSave: @escaping (String, String) -> Void) {
        self.draft = draft
        self.onSave = onSave
        _pattern = State(initialValue: draft.pattern)
        _colorHex = State(initialValue: KeywordHighlight.normalizedHex(draft.colorHex))
    }

    private var validationError: String? {
        KeywordHighlight.validatePattern(pattern)
    }

    private var colorBinding: Binding<Color> {
        Binding(
            get: { Color(hex: colorHex) ?? .red },
            set: { newColor in
                if let hex = newColor.hexRGBString {
                    colorHex = hex
                }
            }
        )
    }

    private var previewText: String {
        let trimmed = pattern.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? "Sample Keyword" : trimmed
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text(draft.editingId == nil ? "新增关键词高亮" : "编辑关键词高亮")
                .font(.system(size: 15, weight: .semibold))

            VStack(alignment: .leading, spacing: 6) {
                Text("关键词 / 正则表达式")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                TextField(#"例如：ORDER_ID|timeout|\b5\d{2}\b"#, text: $pattern)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 12, design: .monospaced))
                    .onSubmit { submit() }
                if !pattern.isEmpty, let validationError {
                    Text(validationError)
                        .font(.system(size: 11))
                        .foregroundStyle(.red)
                }
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("高亮颜色")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    ForEach(KeywordHighlight.presetColorHexes, id: \.self) { hex in
                        let isSelected = KeywordHighlight.normalizedHex(colorHex) == hex
                        Button(action: { colorHex = hex }) {
                            Circle()
                                .fill(Color(hex: hex) ?? .yellow)
                                .frame(width: 18, height: 18)
                                .overlay(
                                    Circle()
                                        .stroke(isSelected ? Color.primary : Color.clear, lineWidth: 2)
                                        .padding(-2)
                                )
                        }
                        .buttonStyle(.plain)
                        .help(hex)
                    }

                    ColorPicker("", selection: colorBinding, supportsOpacity: false)
                        .labelsHidden()
                        .frame(width: 26, height: 22)

                    Text(KeywordHighlight.normalizedHex(colorHex))
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                    Spacer()
                }
            }

            HStack(spacing: 6) {
                Text("预览:")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
                Text(previewText)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(Color(hex: colorHex) ?? .red)
                    .lineLimit(1)
                    .truncationMode(.tail)
                    .padding(.horizontal, 8)
                    .padding(.vertical, 3)
                    .background(Color.black.opacity(0.75))
                    .clipShape(RoundedRectangle(cornerRadius: 4))
                Spacer()
            }

            HStack {
                Spacer()
                Button("取消") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Button(draft.editingId == nil ? "添加" : "保存") { submit() }
                    .buttonStyle(.borderedProminent)
                    .keyboardShortcut(.defaultAction)
                    .disabled(validationError != nil)
            }
        }
        .padding(20)
        .frame(width: 440)
    }

    private func submit() {
        let trimmed = pattern.trimmingCharacters(in: .whitespacesAndNewlines)
        guard KeywordHighlight.validatePattern(trimmed) == nil else { return }
        onSave(trimmed, KeywordHighlight.normalizedHex(colorHex))
        dismiss()
    }
}

// MARK: - AI Pane

private struct AIPane: View {
    let appState: AppState
    @EnvironmentObject var aiState: AIState
    @AppStorage("aiChatRedactSecrets") private var aiChatRedactSecrets = true
    @State private var showDisableAIRedactionAlert = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("AI 助手", "接入 OpenAI 兼容接口辅助排障")

                SettingsGroup("基本设置") {
                    SettingsToggle(
                        "启用 AI 面板",
                        isOn: Binding(
                            get: { aiState.aiConfig.enabled },
                            set: {
                                aiState.aiConfig.enabled = $0
                                appState.saveAIConfig()
                                appState.applyAIEnabledSetting()
                            }
                        ),
                        identifier: "aiEnabledToggle"
                    )
                    Divider()
                    SettingsToggle(
                        "发送上下文前自动脱敏",
                        subtitle: "发往外部模型前自动遮蔽终端输出中的私钥、连接密码与 API Token。",
                        isOn: Binding(
                            get: { aiChatRedactSecrets },
                            set: { newValue in
                                if !newValue {
                                    showDisableAIRedactionAlert = true
                                } else {
                                    aiChatRedactSecrets = true
                                }
                            }
                        ),
                        identifier: "aiChatRedactSecretsToggle"
                    )
                    Divider()
                    LabeledRow("命令执行权限") {
                        Picker("", selection: Binding(
                            get: { aiState.aiConfig.executionPolicy },
                            set: {
                                aiState.aiConfig.executionPolicy = $0
                                appState.saveAIConfig()
                            }
                        )) {
                            ForEach(AIExecutionPolicy.allCases) { policy in
                                Text(policy.label).tag(policy)
                            }
                        }
                        .labelsHidden()
                        .pickerStyle(.segmented)
                        .frame(maxWidth: 260)
                    }
                    Text(aiState.aiConfig.executionPolicy.shortDescription)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .padding(.top, 2)
                }

                SettingsGroup("连接配置") {
                    LabeledRow("API 地址") {
                        TextField("https://api.openai.com/v1", text: Binding(
                            get: { aiState.aiConfig.endpoint },
                            set: { aiState.aiConfig.endpoint = $0; appState.saveAIConfig() }
                        ))
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                        .frame(maxWidth: 300)
                    }
                    LabeledRow("API Key") {
                        SecureField("sk-...", text: Binding(
                            get: { aiState.aiConfig.apiKey },
                            set: { aiState.aiConfig.apiKey = $0; appState.saveAIConfig() }
                        ))
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                        .frame(maxWidth: 300)
                    }
                    LabeledRow("模型") {
                        TextField("gpt-4o", text: Binding(
                            get: { aiState.aiConfig.model },
                            set: { aiState.aiConfig.model = $0; appState.saveAIConfig() }
                        ))
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                        .frame(maxWidth: 300)
                    }
                    Text("支持 OpenAI、DeepSeek、Qwen、Kimi、Ollama 等兼容接口")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .padding(.top, 2)
                }
            }
            .padding(24)
        }
        .alert("关闭 AI 助手敏感信息脱敏？", isPresented: $showDisableAIRedactionAlert) {
            Button("保持开启", role: .cancel) {}
            Button("确认关闭", role: .destructive) {
                aiChatRedactSecrets = false
            }
        } message: {
            Text("关闭后，发送给外部大模型的终端上下文将不再自动遮蔽密码、私钥与 API Token。")
        }
    }
}

// MARK: - Connection Pane

private struct ConnectionPane: View {
    let appState: AppState
    @AppStorage("sshTimeout") private var sshTimeout: Double = 10
    @AppStorage("sshReconnectEnabled") private var sshReconnectEnabled: Bool = true
    @AppStorage("sshReconnectInterval") private var sshReconnectInterval: Double = 3
    @AppStorage("sshKeepaliveInterval") private var sshKeepaliveInterval: Double = 30

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("连接", "SSH 连接与重连配置")

                SettingsGroup("超时与重连") {
                    VStack(alignment: .leading, spacing: 10) {
                        LabeledRow("连接超时") {
                            Slider(value: $sshTimeout, in: 3...60, step: 1).frame(width: 160)
                            Text("\(Int(sshTimeout))s")
                                .font(.system(.body, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                        SettingsToggle("自动重连", isOn: $sshReconnectEnabled, identifier: "sshReconnectToggle")
                        if sshReconnectEnabled {
                            LabeledRow("重连间隔") {
                                Slider(value: $sshReconnectInterval, in: 1...30, step: 1).frame(width: 160)
                                Text("\(Int(sshReconnectInterval))s")
                                    .font(.system(.body, design: .monospaced))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }

                SettingsGroup("心跳保活") {
                    LabeledRow("心跳间隔") {
                        Slider(value: $sshKeepaliveInterval, in: 0...300, step: 10).frame(width: 160)
                        Text(sshKeepaliveInterval == 0 ? "关闭" : "\(Int(sshKeepaliveInterval))s")
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    Text("0 表示关闭心跳，设置为每 N 秒发送一次 keepalive 包")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }
            .padding(24)
        }
        .onChange(of: sshTimeout) { _ in
            appState.bridge.applyConnectionPreferences()
        }
        .onChange(of: sshKeepaliveInterval) { _ in
            appState.bridge.applyConnectionPreferences()
        }
        .onChange(of: sshReconnectEnabled) { enabled in
            if !enabled {
                appState.cancelAutoReconnects()
            }
        }
    }
}

// MARK: - Monitor Pane

private struct MonitorPane: View {
    @AppStorage("monitorRefreshInterval") private var monitorRefreshInterval: Double = 3
    @AppStorage("monitorDiskThreshold") private var monitorDiskThreshold: Double = 80
    @AppStorage("monitorHistoryPoints") private var monitorHistoryPoints: Double = 60

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("监控", "资源监控采集配置")

                SettingsGroup("采集频率") {
                    LabeledRow("刷新间隔") {
                        Slider(value: $monitorRefreshInterval, in: 1...10, step: 1).frame(width: 160)
                        Text("\(Int(monitorRefreshInterval))s")
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    Text("设置 CPU / 内存 / 磁盘 / 网络数据的采集间隔")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }

                SettingsGroup("告警阈值") {
                    LabeledRow("磁盘告警") {
                        Slider(value: $monitorDiskThreshold, in: 50...99, step: 1).frame(width: 160)
                        Text("\(Int(monitorDiskThreshold))%")
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(monitorDiskThreshold >= 90 ? .red : .secondary)
                    }
                    Text("磁盘使用率超过该值时高亮提示")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }

                SettingsGroup("趋势图") {
                    LabeledRow("保留数据点") {
                        Slider(value: $monitorHistoryPoints, in: 10...300, step: 10).frame(width: 160)
                        Text("\(Int(monitorHistoryPoints))")
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                    Text("趋势图中保留的历史数据点数量")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
            }
            .padding(24)
        }
    }
}

// MARK: - Database Pane

private struct DatabasePane: View {
    @AppStorage("dbDefaultLimit") private var dbDefaultLimit: Double = 200
    @AppStorage("dbQueryTimeout") private var dbQueryTimeout: Double = 30
    @AppStorage("dbReadOnlyMode") private var dbReadOnlyMode: Bool = false
    @AppStorage("dbAutoLimit") private var dbAutoLimit: Bool = true

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("数据库", "数据库连接查询默认值与只读保护")

                SettingsGroup("查询设置") {
                    SettingsToggle("自动添加 LIMIT", isOn: $dbAutoLimit, identifier: "dbAutoLimitToggle")
                    if dbAutoLimit {
                        LabeledRow("默认 LIMIT") {
                            Slider(value: $dbDefaultLimit, in: 10...1000, step: 10).frame(width: 160)
                            Text("\(Int(dbDefaultLimit))")
                                .font(.system(.body, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                    }
                    LabeledRow("查询超时") {
                        Slider(value: $dbQueryTimeout, in: 5...120, step: 5).frame(width: 160)
                        Text("\(Int(dbQueryTimeout))s")
                            .font(.system(.body, design: .monospaced))
                            .foregroundStyle(.secondary)
                    }
                }

                SettingsGroup("安全") {
                    SettingsToggle(
                        "所有数据库连接只读",
                        subtitle: "开启后，所有连接的表数据均为只读。SQL 查询始终受只读策略保护。",
                        isOn: $dbReadOnlyMode,
                        identifier: "dbReadOnlyToggle"
                    )
                }
            }
            .padding(24)
        }
    }
}

// MARK: - Export / Import Pane

private struct ExportImportPane: View {
    let appState: AppState
    @State private var includeSecretsOnExport: Bool = false
    @State private var exportResult: String = ""
    @State private var importResult: String = ""
    @State private var strategy: ImportStrategy = .skipExisting

    enum ImportStrategy: String, CaseIterable {
        case skipExisting = "跳过重复"
        case overwrite = "覆盖所有"

        var value: Int32 {
            switch self {
            case .skipExisting: return 0
            case .overwrite: return 1
            }
        }
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("导入导出", "备份/迁移服务器配置与凭据")

                SettingsGroup("导出配置") {
                    VStack(alignment: .leading, spacing: 10) {
                        Text(includeSecretsOnExport
                            ? "已勾选导出敏感凭据：密码、私钥、口令与代理密码将以解密后的明文写入 JSON 文件，请务必妥善保管。"
                            : "默认导出所有服务器与凭据分组结构，不包含密码、私钥、口令与代理密码。如需完整明文迁移，请勾选下方选项。"
                        )
                            .font(.system(size: 11))
                            .foregroundStyle(includeSecretsOnExport ? .orange : .secondary)

                        Toggle("导出时包含敏感凭据（明文）", isOn: $includeSecretsOnExport)
                            .toggleStyle(.checkbox)
                            .font(.system(size: 12))

                        HStack {
                            Button(action: performExport) {
                                Label("导出配置", systemImage: "square.and.arrow.up")
                            }

                            if !exportResult.isEmpty {
                                Text(exportResult)
                                    .font(.system(size: 11))
                                    .foregroundStyle(exportResult.contains("成功") ? .green : .red)
                            }
                        }
                    }
                }

                SettingsGroup("导入配置") {
                    VStack(alignment: .leading, spacing: 10) {
                        Text("从 JSON 文件导入服务器与凭据分组配置。")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)

                        VStack(alignment: .leading, spacing: 6) {
                            LabeledRow("合并策略") {
                                Picker("", selection: $strategy) {
                                    ForEach(ImportStrategy.allCases, id: \.rawValue) { s in
                                        Text(s.rawValue).tag(s)
                                    }
                                }
                                .pickerStyle(.segmented)
                                .frame(width: 180)
                            }
                            Text(strategy == .skipExisting
                                ? "同名主机将被跳过，不覆盖已有配置"
                                : "同名主机将被新配置覆盖"
                            )
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        }

                        HStack {
                            Button(action: performImport) {
                                Label("导入配置", systemImage: "square.and.arrow.down")
                            }

                            Button(action: { appState.uiState.sshConfigImportOpen = true }) {
                                Label("从 Xshell / SSH Config 导入…", systemImage: "doc.text.magnifyingglass")
                            }

                            if !importResult.isEmpty {
                                Text(importResult)
                                    .font(.system(size: 11))
                                    .foregroundStyle(importResult.contains("成功") ? .green : .red)
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    private func performExport() {
        let panel = NSSavePanel()
        panel.allowedContentTypes = [.json]
        panel.nameFieldStringValue = "orbit-config-\(isoDateString()).json"
        panel.beginSheetModal(for: NSApp.keyWindow!) { response in
            guard response == .OK, let url = panel.url else { return }
            do {
                let json = try appState.bridge.exportConfig(includeSecrets: includeSecretsOnExport)
                let prettyData = try JSONSerialization.jsonObject(with: Data(json.utf8))
                let pretty = try JSONSerialization.data(withJSONObject: prettyData, options: [.prettyPrinted, .sortedKeys])
                try pretty.write(to: url)
                exportResult = "导出成功"
            } catch {
                exportResult = "导出失败: \(error.localizedDescription)"
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { exportResult = "" }
        }
    }

    private func performImport() {
        let panel = NSOpenPanel()
        panel.allowedContentTypes = [.json]
        panel.beginSheetModal(for: NSApp.keyWindow!) { response in
            guard response == .OK, let url = panel.url else { return }
            do {
                let data = try Data(contentsOf: url)
                let json = String(decoding: data, as: UTF8.self)
                let count = try appState.bridge.importConfig(jsonContent: json, strategy: strategy.value)
                importResult = "导入成功: \(count) 项"
                appState.loadServers()
                appState.loadCredentialGroups()
            } catch {
                importResult = "导入失败: \(error.localizedDescription)"
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { importResult = "" }
        }
    }

    private func isoDateString() -> String {
        let f = ISO8601DateFormatter()
        f.formatOptions = [.withFullDate, .withDashSeparatorInDate]
        return f.string(from: Date())
    }
}

// MARK: - Shared Components

struct SettingsHeader: View {
    let title: String
    let subtitle: String
    init(_ title: String, _ subtitle: String) {
        self.title = title; self.subtitle = subtitle
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(title).font(.system(size: 18, weight: .semibold))
            Text(subtitle)
                .font(.system(size: 12))
                .foregroundStyle(.secondary)
                .fixedSize(horizontal: false, vertical: true)
        }
        .padding(.bottom, 4)
    }
}

struct SettingsGroup<Content: View>: View {
    @Environment(\.orbitThemeChrome) private var chrome
    let title: String
    @ViewBuilder let content: () -> Content
    init(_ title: String, @ViewBuilder content: @escaping () -> Content) {
        self.title = title; self.content = content
    }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title)
                .font(.system(size: 11, weight: .semibold))
                .foregroundStyle(.secondary)
                .textCase(.uppercase)
            VStack(alignment: .leading, spacing: 10) {
                content()
            }
            .padding(14)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(chrome.cardBg)
            .clipShape(RoundedRectangle(cornerRadius: 8))
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(chrome.border, lineWidth: 1)
            )
        }
    }
}

private struct LabeledRow<Content: View>: View {
    let label: String
    let labelWidth: CGFloat
    @ViewBuilder let content: () -> Content
    init(_ label: String, labelWidth: CGFloat = 112, @ViewBuilder content: @escaping () -> Content) {
        self.label = label
        self.labelWidth = labelWidth
        self.content = content
    }
    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            Text(label)
                .font(.system(size: 12.5))
                .foregroundStyle(.primary.opacity(0.85))
                .frame(width: labelWidth, alignment: .leading)
                .fixedSize(horizontal: false, vertical: true)
            content()
        }
    }
}

private struct SettingsToggle: View {
    let label: String
    let subtitle: String?
    let identifier: String?
    @Binding var isOn: Bool
    init(_ label: String, subtitle: String? = nil, isOn: Binding<Bool>, identifier: String? = nil) {
        self.label = label
        self.subtitle = subtitle
        self.identifier = identifier
        self._isOn = isOn
    }
    var body: some View {
        HStack(alignment: .center, spacing: 12) {
            VStack(alignment: .leading, spacing: 2) {
                Text(label)
                    .font(.system(size: 12.5))
                    .foregroundStyle(.primary)
                if let subtitle, !subtitle.isEmpty {
                    Text(subtitle)
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                        .fixedSize(horizontal: false, vertical: true)
                }
            }
            Spacer(minLength: 8)
            Toggle("", isOn: $isOn)
                .labelsHidden()
                .toggleStyle(.switch)
                .accessibilityIdentifier(identifier ?? label)
        }
        .frame(minHeight: 24)
    }
}

private struct PortForwardingPane: View {
    let appState: AppState
    @EnvironmentObject var inventoryState: InventoryState
    @State private var tunnelRules: [OrbitBridge.TunnelRule] = []
    @State private var activeTunnels: [String: OrbitBridge.TunnelRuntimeStatus] = [:]
    @State private var tunnelError: String?
    @State private var showAddSheet = false
    @State private var newServerId: String = ""
    @State private var newName: String = ""
    @State private var newKind: String = "local"
    @State private var newLocalPort: String = "8080"
    @State private var newRemoteHost: String = "127.0.0.1"
    @State private var newRemotePort: String = "80"

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                SettingsHeader("端口转发", "管理本地转发 (-L)、远程转发 (-R) 与 SOCKS5 动态代理 (-D)")

                SettingsGroup("SSH 隧道规则") {
                    if let tunnelError {
                        Text(tunnelError)
                            .font(.system(size: 11))
                            .foregroundStyle(.red)
                    }

                    if tunnelRules.isEmpty {
                        Text("暂无端口转发规则")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                            .padding(.vertical, 6)
                    } else {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(tunnelRules) { rule in
                                tunnelRuleRow(rule)
                            }
                        }
                    }

                    Button(action: { showAddSheet = true }) {
                        Label("新增隧道规则", systemImage: "plus")
                            .font(.system(size: 12, weight: .medium))
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                    .disabled(inventoryState.servers.isEmpty)
                    .padding(.top, 2)
                }

                if !inventoryState.portForwardRules.isEmpty {
                    SettingsGroup("会话本地转发") {
                        VStack(alignment: .leading, spacing: 6) {
                            ForEach(inventoryState.portForwardRules) { rule in
                                portForwardRow(rule)
                            }
                        }
                    }
                }
            }
            .padding(24)
        }
        .onAppear { reloadTunnels() }
        .sheet(isPresented: $showAddSheet) {
            addRuleSheet
        }
    }

    private func tunnelRuleRow(_ rule: OrbitBridge.TunnelRule) -> some View {
        let serverName = inventoryState.servers.first(where: { $0.id == rule.serverId })?.name ?? rule.serverId
        let runtime = activeTunnels[rule.id]
        let isRunning = runtime != nil
        let port = runtime?.actualBindPort ?? rule.bindPort

        return HStack(spacing: 10) {
            Circle()
                .fill(isRunning ? Color.green : Color.secondary.opacity(0.45))
                .frame(width: 7, height: 7)

            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 6) {
                    Text(rule.name)
                        .font(.system(size: 12, weight: .medium))
                    Text(tunnelKindLabel(rule.kind))
                        .font(.system(size: 9.5, weight: .semibold, design: .monospaced))
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1)
                        .background(Color.accentColor.opacity(0.14))
                        .foregroundStyle(Color.accentColor)
                        .clipShape(RoundedRectangle(cornerRadius: 4))
                    Text(serverName)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                }
                Text(tunnelRoute(rule, actualPort: port))
                    .font(.system(size: 10.5, design: .monospaced))
                    .foregroundStyle(.secondary)
            }

            Spacer()

            Button(isRunning ? "停止" : "启动") {
                if isRunning {
                    OrbitBridge.shared.stopTunnel(ruleId: rule.id)
                    refreshActiveTunnels()
                } else {
                    startTunnel(rule)
                }
            }
            .controlSize(.small)

            Button(action: { deleteTunnel(rule) }) {
                Image(systemName: "trash")
                    .font(.system(size: 11))
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
            .help("删除规则")
        }
        .padding(8)
        .background(Color.primary.opacity(0.03))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private func portForwardRow(_ rule: PortForwardRule) -> some View {
        let serverName = inventoryState.servers.first(where: { $0.id == rule.serverId })?.name ?? rule.serverId
        return HStack(spacing: 8) {
            Circle()
                .fill(rule.enabled ? Color.green : Color.secondary)
                .frame(width: 7, height: 7)

            VStack(alignment: .leading, spacing: 1) {
                Text(rule.description)
                    .font(.system(size: 11, design: .monospaced))
                Text(serverName)
                    .font(.system(size: 10))
                    .foregroundStyle(.secondary)
            }

            Spacer()

            if rule.enabled {
                Button("关闭") { appState.stopPortForward(rule) }
                    .font(.system(size: 11))
                    .buttonStyle(.plain)
                    .foregroundStyle(.orange)
            } else {
                Button("开启") { appState.startPortForward(rule) }
                    .font(.system(size: 11))
                    .buttonStyle(.plain)
                    .foregroundStyle(.green)
            }

            Button(action: { appState.removePortForwardRule(rule) }) {
                Image(systemName: "trash")
                    .font(.system(size: 11))
            }
            .buttonStyle(.plain)
            .foregroundStyle(.red)
        }
        .padding(8)
        .background(Color.primary.opacity(0.03))
        .clipShape(RoundedRectangle(cornerRadius: 6))
    }

    private var addRuleSheet: some View {
        VStack(alignment: .leading, spacing: 14) {
            Text("新增隧道规则")
                .font(.system(size: 15, weight: .semibold))

            Picker("类型", selection: $newKind) {
                Text("本地转发 (-L)").tag("local")
                Text("远程转发 (-R)").tag("remote")
                Text("SOCKS5 (-D)").tag("dynamic_socks5")
            }
            .pickerStyle(.segmented)

            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("服务器").font(.system(size: 11)).foregroundStyle(.secondary)
                    Picker("", selection: $newServerId) {
                        Text("请选择").tag("")
                        ForEach(inventoryState.servers, id: \.id) { s in
                            Text(s.name).tag(s.id)
                        }
                    }
                    .labelsHidden()
                    .frame(maxWidth: .infinity)
                }

                VStack(alignment: .leading, spacing: 4) {
                    Text("规则名称").font(.system(size: 11)).foregroundStyle(.secondary)
                    TextField("可选，自动生成", text: $newName)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                }
            }

            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 4) {
                    Text(newKind == "remote" ? "远端监听端口" : "本地监听端口")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                    TextField(newKind == "dynamic_socks5" ? "1080" : "8080", text: $newLocalPort)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12, design: .monospaced))
                        .frame(width: 110)
                }

                if newKind != "dynamic_socks5" {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(newKind == "remote" ? "本地目标地址" : "远端目标地址")
                            .font(.system(size: 11))
                            .foregroundStyle(.secondary)
                        TextField("127.0.0.1", text: $newRemoteHost)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12, design: .monospaced))
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text("目标端口").font(.system(size: 11)).foregroundStyle(.secondary)
                        TextField("80", text: $newRemotePort)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12, design: .monospaced))
                            .frame(width: 84)
                    }
                }
            }

            HStack {
                Spacer()
                Button("取消") { showAddSheet = false }
                Button("添加") { saveNewTunnel() }
                    .buttonStyle(.borderedProminent)
                    .disabled(newServerId.isEmpty)
            }
        }
        .padding(20)
        .frame(width: 440)
    }

    private func tunnelKindLabel(_ kind: String) -> String {
        switch kind {
        case "dynamic_socks5": return "-D SOCKS5"
        case "remote": return "-R 远程"
        default: return "-L 本地"
        }
    }

    private func tunnelRoute(_ rule: OrbitBridge.TunnelRule, actualPort: UInt16) -> String {
        switch rule.kind {
        case "dynamic_socks5":
            return "socks5h://\(rule.bindHost):\(actualPort)"
        case "remote":
            return "远端 \(rule.bindHost):\(actualPort) → 本地 \(rule.targetHost):\(rule.targetPort)"
        default:
            return "本地 \(rule.bindHost):\(actualPort) → 远端 \(rule.targetHost):\(rule.targetPort)"
        }
    }

    private func reloadTunnels() {
        do {
            tunnelRules = try OrbitBridge.shared.listTunnelRules(serverId: nil)
            refreshActiveTunnels()
            tunnelError = nil
        } catch {
            tunnelError = error.localizedDescription
        }
    }

    private func refreshActiveTunnels() {
        let active = OrbitBridge.shared.listActiveTunnels()
        activeTunnels = Dictionary(uniqueKeysWithValues: active.map { ($0.id, $0) })
    }

    private func saveNewTunnel() {
        guard !newServerId.isEmpty,
              let bindPort = UInt16(newLocalPort.trimmingCharacters(in: .whitespaces)) else { return }
        let targetPort = UInt16(newRemotePort.trimmingCharacters(in: .whitespaces)) ?? 0
        if newKind != "dynamic_socks5", (newRemoteHost.trimmingCharacters(in: .whitespaces).isEmpty || targetPort == 0) {
            return
        }
        let displayName = newName.trimmingCharacters(in: .whitespaces).isEmpty
            ? (newKind == "dynamic_socks5" ? "SOCKS5 :\(bindPort)" : "\(tunnelKindLabel(newKind)) :\(bindPort)")
            : newName.trimmingCharacters(in: .whitespaces)
        let input = OrbitBridge.TunnelRuleInput(
            id: nil,
            name: displayName,
            serverId: newServerId,
            kind: newKind,
            bindHost: "127.0.0.1",
            bindPort: bindPort,
            targetHost: newKind == "dynamic_socks5" ? "" : newRemoteHost.trimmingCharacters(in: .whitespaces),
            targetPort: newKind == "dynamic_socks5" ? 0 : targetPort,
            lifecycle: "manual"
        )
        do {
            _ = try OrbitBridge.shared.saveTunnelRule(input)
            showAddSheet = false
            newName = ""
            reloadTunnels()
        } catch {
            tunnelError = error.localizedDescription
        }
    }

    private func startTunnel(_ rule: OrbitBridge.TunnelRule) {
        tunnelError = nil
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                _ = try OrbitBridge.shared.startTunnel(ruleId: rule.id, ownerSession: nil)
                DispatchQueue.main.async { refreshActiveTunnels() }
            } catch {
                DispatchQueue.main.async { tunnelError = error.localizedDescription }
            }
        }
    }

    private func deleteTunnel(_ rule: OrbitBridge.TunnelRule) {
        do {
            try OrbitBridge.shared.deleteTunnelRule(id: rule.id)
            reloadTunnels()
        } catch {
            tunnelError = error.localizedDescription
        }
    }
}

private struct AboutSettingsPane: View {
    @ObservedObject private var updateManager = UpdateManager.shared

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                SettingsHeader("关于", "应用版本、更新渠道与自动检查")

                SettingsGroup("应用信息") {
                    HStack(spacing: 14) {
                        Group {
                            if let icon = NSApp.applicationIconImage {
                                Image(nsImage: icon).resizable()
                            } else {
                                Image(systemName: "terminal").resizable().scaledToFit()
                            }
                        }
                        .frame(width: 52, height: 52)

                        VStack(alignment: .leading, spacing: 3) {
                            Text("Hostwren")
                                .font(.system(size: 16, weight: .semibold))
                            Text("原生 macOS SSH 与服务器工作台")
                                .font(.system(size: 12))
                                .foregroundStyle(.secondary)
                            Text(updateManager.currentVersion.displayText)
                                .font(.system(size: 11, design: .monospaced))
                                .foregroundStyle(.secondary)
                        }
                    }
                }

                SettingsGroup("软件更新") {
                    HStack(spacing: 8) {
                        statusIcon
                        Text(updateManager.status.statusText)
                            .font(.system(size: 12.5))
                        Spacer()
                        updateButton
                            .disabled(
                                updateManager.isDisabledForTesting
                                    || !updateManager.canCheckForUpdates
                                    || updateManager.status == .checking
                            )
                    }

                    Divider()

                    SettingsToggle(
                        "启动时自动检查更新",
                        subtitle: "更新渠道：稳定版 · 上次检查：\(lastCheckText)",
                        isOn: Binding(
                            get: { updateManager.automaticallyChecksForUpdates },
                            set: { updateManager.setAutomaticallyChecksForUpdates($0) }
                        ),
                        identifier: "settingsAutoCheckUpdateToggle"
                    )
                    .disabled(updateManager.isDisabledForTesting)
                }

                if case .updateAvailable(let update) = updateManager.status,
                   let notes = update.notes,
                   !notes.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    SettingsGroup("更新说明") {
                        ReleaseNotesView(markdown: notes)
                            .frame(maxWidth: .infinity, alignment: .leading)
                        if let url = update.fullNotesURL ?? update.releasePageURL {
                            Link("查看完整更新说明", destination: url)
                                .font(.system(size: 11))
                        }
                    }
                }
            }
            .padding(24)
        }
    }

    @ViewBuilder
    private var updateButton: some View {
        if case .updateAvailable(let update) = updateManager.status {
            Button("安装更新 \(update.displayVersion)") {
                updateManager.checkForUpdates()
            }
            .buttonStyle(.borderedProminent)
            .controlSize(.small)
        } else {
            Button(updateManager.status == .checking ? "正在检查…" : "检查更新") {
                updateManager.checkForUpdateInformation()
            }
            .buttonStyle(.bordered)
            .controlSize(.small)
        }
    }

    @ViewBuilder
    private var statusIcon: some View {
        switch updateManager.status {
        case .checking:
            ProgressView().controlSize(.small)
        case .updateAvailable:
            Image(systemName: "arrow.down.circle.fill").foregroundStyle(Color.accentColor)
        case .upToDate:
            Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        case .failed:
            Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red)
        case .newerThanFeed:
            Image(systemName: "info.circle.fill").foregroundStyle(.secondary)
        case .disabled:
            Image(systemName: "gearshape").foregroundStyle(.secondary)
        case .idle:
            Image(systemName: "clock").foregroundStyle(.secondary)
        }
    }

    private var lastCheckText: String {
        guard let date = updateManager.lastCheckDate else { return "从未" }
        return DateFormatter.localizedString(from: date, dateStyle: .medium, timeStyle: .short)
    }
}

// MARK: - Theme Card

private struct CatppuccinThemeCard: View {
    let flavor: CatppuccinFlavor
    let isSelected: Bool
    let onSelect: () -> Void

    var body: some View {
        let palette = ThemeChrome.chrome(for: flavor.appTheme)
        Button(action: onSelect) {
            VStack(spacing: 6) {
                ZStack {
                    RoundedRectangle(cornerRadius: 8)
                        .fill(palette.surfaceBg)
                        .frame(height: 60)
                        .overlay(alignment: .top) {
                            HStack {
                                Spacer()
                                Text(flavor.badge)
                                    .font(.system(size: 9, weight: .semibold))
                                    .foregroundStyle(palette.onAccent)
                                    .padding(.horizontal, 6)
                                    .padding(.vertical, 1.5)
                                    .background(palette.accentColor)
                                    .clipShape(Capsule())
                            }
                            .padding(.horizontal, 6)
                            .frame(height: 21)
                            .background(palette.sidebarBg)
                            .overlay(alignment: .bottom) {
                                Rectangle().fill(palette.border).frame(height: 1)
                            }
                        }
                        .overlay(alignment: .bottom) {
                            HStack(spacing: 4) {
                                ForEach(Array(flavor.previewSwatches.enumerated()), id: \.offset) { _, swatch in
                                    Circle()
                                        .fill(swatch)
                                        .frame(width: 7, height: 7)
                                }
                            }
                            .padding(.bottom, 9)
                        }
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(
                            RoundedRectangle(cornerRadius: 8)
                                .stroke(isSelected ? palette.accentColor : palette.border,
                                        lineWidth: isSelected ? 2 : 1)
                        )

                    if isSelected {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 14))
                            .foregroundStyle(palette.accentColor)
                            .background(Circle().fill(palette.surfaceBg).padding(-2))
                            .offset(y: -2)
                    }
                }
                Text(flavor.displayName)
                    .font(.system(size: 11, weight: isSelected ? .semibold : .regular))
                    .foregroundStyle(isSelected ? .primary : .secondary)
                    .lineLimit(1)
            }
        }
        .buttonStyle(.plain)
    }
}

private struct ThemeCard: View {
    let theme: OrbitTheme
    let isSelected: Bool
    let onSelect: () -> Void

    var body: some View {
        Button(action: onSelect) {
            VStack(spacing: 6) {
                ZStack {
                    RoundedRectangle(cornerRadius: 7)
                        .fill(LinearGradient(
                            colors: [
                                Color(red: theme.colors.background.red, green: theme.colors.background.green, blue: theme.colors.background.blue),
                                Color(red: theme.colors.windowBg.red, green: theme.colors.windowBg.green, blue: theme.colors.windowBg.blue),
                            ],
                            startPoint: .top, endPoint: .bottom
                        ))
                        .frame(height: 52)
                        .overlay(
                            HStack(spacing: 3) {
                                ForEach(0..<8, id: \.self) { i in
                                    Circle()
                                        .fill(Color(
                                            red: Double(theme.colors.ansi[i].red) / 65535.0,
                                            green: Double(theme.colors.ansi[i].green) / 65535.0,
                                            blue: Double(theme.colors.ansi[i].blue) / 65535.0
                                        ))
                                        .frame(width: 7, height: 7)
                                }
                            }
                            .padding(.top, 26)
                        )
                        .overlay(
                            RoundedRectangle(cornerRadius: 7)
                                .stroke(isSelected ? Color.accentColor : Color.primary.opacity(0.1),
                                        lineWidth: isSelected ? 2 : 1)
                        )
                    if isSelected {
                        Image(systemName: "checkmark.circle.fill")
                            .font(.system(size: 14))
                            .foregroundStyle(Color.accentColor)
                            .background(Circle().fill(.white).padding(-2))
                    }
                }
                Text(theme.name)
                    .font(.system(size: 11))
                    .foregroundStyle(isSelected ? .primary : .secondary)
            }
        }
        .buttonStyle(.plain)
    }
}
