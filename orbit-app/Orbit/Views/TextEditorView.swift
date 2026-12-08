import SwiftUI
import AppKit

struct EditorDocumentKey: Hashable {
    let serverId: String
    let filePath: String
}

struct RemoteTextConflict: Equatable {
    let remoteSha256: String
    let remoteSize: UInt64
    let remoteMtime: UInt64?
}

protocol RemoteTextDocumentTransport {
    func readDocument(serverId: String, path: String, maxSize: UInt64) throws -> OrbitBridge.RemoteTextDocument
    func saveDocument(serverId: String, request: OrbitBridge.SaveRemoteTextRequest) throws -> OrbitBridge.SaveRemoteTextOutcome
    func readTailDocument(serverId: String, path: String, maxBytes: UInt64) throws -> OrbitBridge.RemoteTextDocument
}

extension RemoteTextDocumentTransport {
    func readTailDocument(serverId: String, path: String, maxBytes: UInt64) throws -> OrbitBridge.RemoteTextDocument {
        try OrbitBridge.shared.sftpReadTail(serverId: serverId, path: path, maxBytes: maxBytes)
    }
}

struct BridgeRemoteTextDocumentTransport: RemoteTextDocumentTransport {
    func readDocument(serverId: String, path: String, maxSize: UInt64) throws -> OrbitBridge.RemoteTextDocument {
        try OrbitBridge.shared.sftpReadDocument(serverId: serverId, path: path, maxSize: maxSize)
    }

    func saveDocument(serverId: String, request: OrbitBridge.SaveRemoteTextRequest) throws -> OrbitBridge.SaveRemoteTextOutcome {
        try OrbitBridge.shared.sftpSaveDocument(serverId: serverId, request: request)
    }

    func readTailDocument(serverId: String, path: String, maxBytes: UInt64) throws -> OrbitBridge.RemoteTextDocument {
        try OrbitBridge.shared.sftpReadTail(serverId: serverId, path: path, maxBytes: maxBytes)
    }
}

class TextEditorState: ObservableObject {
    @Published var content: String = "" {
        didSet {
            onDirtyChanged?(isDirty)
        }
    }
    @Published var originalContent: String = "" {
        didSet {
            onDirtyChanged?(isDirty)
        }
    }
    @Published var loading = true
    @Published var saving = false
    @Published var errorMessage: String?
    @Published var statusNotice: String?
    @Published var baselineSha256: String?
    @Published var permissions: UInt32?
    @Published var mtime: UInt64?
    @Published var conflict: RemoteTextConflict?
    @Published var showFindBar = false
    @Published var findQuery = ""
    @Published var replaceQuery = ""
    @Published var showGoToLine = false
    @Published var goToLineInput = ""
    @Published var highlightedLine: Int?
    @Published var jumpToken: Int = 0
    @Published var language: CodeLanguage
    @Published var isReadOnlyTail = false
    @Published var remoteTotalSize: UInt64 = 0
    @Published var showOutline = false

    let serverId: String
    let filePath: String
    let fileName: String
    let onClose: () -> Void
    var onDirtyChanged: ((Bool) -> Void)?

    private let transport: RemoteTextDocumentTransport
    private let maxFileSize: UInt64 = 2 * 1024 * 1024

    var isDirty: Bool { content != originalContent }

    var lineCount: Int {
        if content.isEmpty { return 1 }
        return content.reduce(1) { $0 + ($1 == "\n" ? 1 : 0) }
    }

    var permissionsLabel: String {
        guard let permissions else { return "—" }
        return String(format: "%04o", permissions & 0o777)
    }

    init(
        serverId: String,
        filePath: String,
        fileName: String,
        transport: RemoteTextDocumentTransport = BridgeRemoteTextDocumentTransport(),
        onClose: @escaping () -> Void
    ) {
        self.serverId = serverId
        self.filePath = filePath
        self.fileName = fileName
        self.language = CodeLanguage.detect(fileName: fileName)
        self.transport = transport
        self.onClose = onClose
    }

    var outlineItems: [CodeOutlineItem] {
        CodeSyntaxHighlighter.extractOutline(from: content, language: language)
    }

    func loadContent() {
        loading = true
        errorMessage = nil
        conflict = nil
        isReadOnlyTail = false
        let serverId = serverId
        let filePath = filePath
        let maxSize = maxFileSize
        let transport = transport
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                let doc = try transport.readDocument(serverId: serverId, path: filePath, maxSize: maxSize)
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.content = doc.content
                    self.originalContent = doc.content
                    self.baselineSha256 = doc.sha256
                    self.permissions = doc.permissions
                    self.mtime = doc.mtime
                    self.remoteTotalSize = doc.size
                    self.loading = false
                    self.statusNotice = "已加载"
                }
            } catch {
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.errorMessage = error.localizedDescription
                    self.loading = false
                }
            }
        }
    }

    func loadTailPreview(maxBytes: UInt64 = 256 * 1024) {
        loading = true
        errorMessage = nil
        conflict = nil
        let serverId = serverId
        let filePath = filePath
        let transport = transport
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                let doc = try transport.readTailDocument(serverId: serverId, path: filePath, maxBytes: maxBytes)
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.content = doc.content
                    self.originalContent = doc.content
                    self.baselineSha256 = doc.sha256
                    self.permissions = doc.permissions
                    self.mtime = doc.mtime
                    self.remoteTotalSize = doc.size
                    self.isReadOnlyTail = true
                    self.loading = false
                    self.statusNotice = "只读尾部预览（最后 \(maxBytes / 1024) KB）"
                }
            } catch {
                DispatchQueue.main.async { [weak self] in
                    guard let self else { return }
                    self.errorMessage = error.localizedDescription
                    self.loading = false
                }
            }
        }
    }

    func saveContent(
        forceOverwrite: Bool = false,
        allowInPlaceFallback: Bool = false,
        completion: ((Bool) -> Void)? = nil
    ) {
        guard !saving else {
            completion?(false)
            return
        }
        saving = true
        conflict = nil
        statusNotice = "保存中…"
        let serverId = serverId
        let filePath = filePath
        let newContent = content
        let expected = forceOverwrite ? nil : baselineSha256
        let transport = transport

        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            do {
                let outcome = try transport.saveDocument(
                    serverId: serverId,
                    request: OrbitBridge.SaveRemoteTextRequest(
                        path: filePath,
                        content: newContent,
                        expectedSha256: expected,
                        allowInPlaceFallback: allowInPlaceFallback
                    )
                )
                DispatchQueue.main.async { [weak self] in
                    guard let self else {
                        completion?(false)
                        return
                    }
                    self.saving = false
                    switch outcome {
                    case .saved(let sha, _, let updatedMtime):
                        self.originalContent = newContent
                        self.baselineSha256 = sha
                        self.mtime = updatedMtime ?? self.mtime
                        self.statusNotice = "已保存"
                        completion?(true)
                    case .conflict(let remoteSha, let remoteSize, let remoteMtime):
                        self.conflict = RemoteTextConflict(
                            remoteSha256: remoteSha,
                            remoteSize: remoteSize,
                            remoteMtime: remoteMtime
                        )
                        self.statusNotice = "检测到远端修改冲突"
                        completion?(false)
                    }
                }
            } catch {
                DispatchQueue.main.async { [weak self] in
                    guard let self else {
                        completion?(false)
                        return
                    }
                    self.saving = false
                    self.statusNotice = "保存失败"
                    let message = error.localizedDescription
                    if !allowInPlaceFallback && message.contains("原子保存临时文件") {
                        let alert = NSAlert()
                        alert.messageText = "无法在同目录创建临时文件"
                        alert.informativeText = "\(message)\n\n是否降级为原地写入该文件？"
                        alert.addButton(withTitle: "原地写入")
                        alert.addButton(withTitle: "取消")
                        alert.alertStyle = .warning
                        if alert.runModal() == .alertFirstButtonReturn {
                            self.saveContent(
                                forceOverwrite: forceOverwrite,
                                allowInPlaceFallback: true,
                                completion: completion
                            )
                            return
                        }
                    } else {
                        let alert = NSAlert()
                        alert.messageText = "保存失败"
                        alert.informativeText = message
                        alert.addButton(withTitle: "确定")
                        alert.alertStyle = .warning
                        alert.runModal()
                    }
                    completion?(false)
                }
            }
        }
    }

    func saveLocalCopy() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = fileName
        if panel.runModal() == .OK, let url = panel.url {
            do {
                try content.write(to: url, atomically: true, encoding: .utf8)
                statusNotice = "已另存副本到 \(url.lastPathComponent)"
            } catch {
                statusNotice = "另存失败: \(error.localizedDescription)"
            }
        }
    }

    @discardableResult
    func replaceNext() -> Bool {
        guard !findQuery.isEmpty, let range = content.range(of: findQuery) else { return false }
        content.replaceSubrange(range, with: replaceQuery)
        return true
    }

    @discardableResult
    func replaceAll() -> Int {
        guard !findQuery.isEmpty else { return 0 }
        let parts = content.components(separatedBy: findQuery)
        let hits = max(0, parts.count - 1)
        if hits > 0 {
            content = parts.joined(separator: replaceQuery)
        }
        return hits
    }

    func findMatchCount() -> Int {
        guard !findQuery.isEmpty else { return 0 }
        return max(0, content.components(separatedBy: findQuery).count - 1)
    }

    func jumpToLine() {
        guard let line = Int(goToLineInput.trimmingCharacters(in: .whitespaces)), line >= 1 else { return }
        jump(to: line)
        showGoToLine = false
    }

    func jump(to line: Int) {
        let clamped = min(max(1, line), max(1, lineCount))
        highlightedLine = clamped
        jumpToken &+= 1
        statusNotice = "已定位到第 \(clamped) 行"
    }
}

class TextEditorWindowController: NSObject, NSWindowDelegate {
    private struct Entry {
        let key: EditorDocumentKey
        let window: NSWindow
        let state: TextEditorState
    }

    private var entries: [EditorDocumentKey: Entry] = [:]
    private var bypassDirtyPrompt: Set<EditorDocumentKey> = []

    deinit {
        for entry in entries.values {
            entry.window.delegate = nil
            entry.window.close()
        }
        entries.removeAll()
    }

    var openWindowCount: Int { entries.count }

    func open(serverId: String, filePath: String, fileName: String) {
        let key = EditorDocumentKey(serverId: serverId, filePath: filePath)
        if let existing = entries[key] {
            existing.window.makeKeyAndOrderFront(nil)
            return
        }

        let state = TextEditorState(
            serverId: serverId,
            filePath: filePath,
            fileName: fileName,
            onClose: { [weak self] in
                self?.entries[key]?.window.performClose(nil)
            }
        )

        let contentView = TextEditorView(state: state)
        let hosting = NSHostingController(rootView: contentView)
        let win = NSWindow(contentViewController: hosting)
        win.title = fileName
        win.setContentSize(NSSize(width: 780, height: 560))
        win.minSize = NSSize(width: 540, height: 360)
        win.styleMask = [.titled, .closable, .miniaturizable, .resizable]
        win.isReleasedWhenClosed = false
        win.delegate = self

        let offset = CGFloat(entries.count % 8) * 24
        win.center()
        if offset > 0 {
            let origin = win.frame.origin
            win.setFrameOrigin(NSPoint(x: origin.x + offset, y: origin.y - offset))
        }

        state.onDirtyChanged = { [weak win] dirty in
            guard let win else { return }
            win.isDocumentEdited = dirty
            win.title = dirty ? "● \(fileName)" : fileName
        }

        entries[key] = Entry(key: key, window: win, state: state)
        win.makeKeyAndOrderFront(nil)
    }

    func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard let entry = entries.values.first(where: { $0.window === sender }) else {
            return true
        }
        if bypassDirtyPrompt.remove(entry.key) != nil || !entry.state.isDirty {
            return true
        }

        let alert = NSAlert()
        alert.messageText = "是否保存对「\(entry.state.fileName)」的更改？"
        alert.informativeText = "如果不保存，未提交的更改将会丢失。"
        alert.addButton(withTitle: "保存")
        alert.addButton(withTitle: "不保存")
        alert.addButton(withTitle: "取消")
        alert.alertStyle = .warning

        let response = alert.runModal()
        switch response {
        case .alertFirstButtonReturn:
            entry.state.saveContent { [weak self, weak sender] saved in
                guard saved, let self, let sender else { return }
                self.bypassDirtyPrompt.insert(entry.key)
                sender.performClose(nil)
            }
            return false
        case .alertSecondButtonReturn:
            return true
        default:
            return false
        }
    }

    func windowWillClose(_ notification: Notification) {
        guard let win = notification.object as? NSWindow else { return }
        if let pair = entries.first(where: { $0.value.window === win }) {
            entries.removeValue(forKey: pair.key)
            bypassDirtyPrompt.remove(pair.key)
        }
    }
}

struct TextEditorView: View {
    @ObservedObject var state: TextEditorState

    init(state: TextEditorState) {
        self.state = state
    }

    var body: some View {
        VStack(spacing: 0) {
            header
            if state.showFindBar {
                Divider()
                findBar
            }
            if state.showGoToLine {
                Divider()
                goToLineBar
            }
            Divider()
            if state.loading {
                ProgressView("正在通过 SFTP 加载文件内容…")
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else if let error = state.errorMessage {
                errorView(error)
            } else {
                editor
            }
            Divider()
            statusBar
        }
        .frame(minWidth: 540, minHeight: 360)
        .onAppear { state.loadContent() }
        .alert("远端文件已被其他进程修改", isPresented: Binding(
            get: { state.conflict != nil },
            set: { if !$0 { state.conflict = nil } }
        )) {
            Button("重新加载远端内容") {
                state.loadContent()
            }
            Button("另存副本到本地") {
                state.saveLocalCopy()
            }
            Button("强制覆盖远端", role: .destructive) {
                state.saveContent(forceOverwrite: true)
            }
            Button("取消", role: .cancel) {
                state.conflict = nil
            }
        } message: {
            Text("文件 \(state.fileName) 的远端内容校验值已变化。为防止静默覆盖，请选择处理方式。")
        }
    }

    private var header: some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                HStack(spacing: 5) {
                    Text(state.fileName)
                        .font(.system(size: 13, weight: .semibold))
                        .lineLimit(1)
                    if state.isReadOnlyTail {
                        Text("只读尾部预览")
                            .font(.system(size: 10, weight: .medium))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(Color.blue.opacity(0.16))
                            .foregroundStyle(.blue)
                            .cornerRadius(4)
                    } else if state.isDirty {
                        Text("未保存")
                            .font(.system(size: 10, weight: .medium))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1)
                            .background(Color.orange.opacity(0.18))
                            .foregroundStyle(.orange)
                            .cornerRadius(4)
                    }
                }
                Text(state.filePath)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            Spacer()
            if !state.loading && state.errorMessage == nil {
                Picker("", selection: $state.language) {
                    ForEach(CodeLanguage.allCases, id: \.self) { lang in
                        Text(lang.rawValue).tag(lang)
                    }
                }
                .labelsHidden()
                .frame(width: 105)
                .controlSize(.small)

                Button(action: { state.showOutline.toggle() }) {
                    Image(systemName: "list.bullet.indent")
                        .foregroundStyle(state.showOutline ? Color.accentColor : .secondary)
                }
                .buttonStyle(.borderless)
                .help("结构大纲 / 区块跳转")

                Button(action: { state.showFindBar.toggle() }) {
                    Image(systemName: "magnifyingglass")
                }
                .buttonStyle(.borderless)
                .help("查找与替换 (⌘F)")
                .keyboardShortcut("f", modifiers: .command)

                Button(action: {
                    state.goToLineInput = "\(state.highlightedLine ?? 1)"
                    state.showGoToLine.toggle()
                }) {
                    Image(systemName: "number")
                }
                .buttonStyle(.borderless)
                .help("跳转到行 (⌘L)")
                .keyboardShortcut("l", modifiers: .command)

                if state.isReadOnlyTail {
                    Button("刷新尾部") {
                        state.loadTailPreview()
                    }
                    .buttonStyle(.bordered)
                    .controlSize(.small)
                } else {
                    Button("保存") {
                        state.saveContent()
                    }
                    .buttonStyle(.borderedProminent)
                    .disabled(state.saving || !state.isDirty)
                    .keyboardShortcut("s", modifiers: .command)
                }
            }
            Button("关闭") {
                state.onClose()
            }
            .buttonStyle(.plain)
            .foregroundStyle(.secondary)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .background(Color(nsColor: .controlBackgroundColor))
    }

    private var findBar: some View {
        HStack(spacing: 8) {
            TextField("查找…", text: $state.findQuery)
                .textFieldStyle(.roundedBorder)
                .font(.system(size: 11))
                .frame(width: 170)
            TextField("替换为…", text: $state.replaceQuery)
                .textFieldStyle(.roundedBorder)
                .font(.system(size: 11))
                .frame(width: 150)
            Text("\(state.findMatchCount()) 处匹配")
                .font(.system(size: 10))
                .foregroundStyle(.secondary)
            Button("替换下一处") { state.replaceNext() }
                .font(.system(size: 11))
                .disabled(state.findQuery.isEmpty)
            Button("全部替换") {
                let n = state.replaceAll()
                state.statusNotice = "已替换 \(n) 处"
            }
            .font(.system(size: 11))
            .disabled(state.findQuery.isEmpty)
            Spacer()
            Button(action: { state.showFindBar = false }) {
                Image(systemName: "xmark")
                    .font(.system(size: 10))
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private var goToLineBar: some View {
        HStack(spacing: 8) {
            Text("跳转到行 (1–\(state.lineCount)):")
                .font(.system(size: 11))
            TextField("行号", text: $state.goToLineInput)
                .textFieldStyle(.roundedBorder)
                .font(.system(size: 11, design: .monospaced))
                .frame(width: 80)
                .onSubmit { state.jumpToLine() }
            Button("跳转") { state.jumpToLine() }
                .font(.system(size: 11))
            Spacer()
            Button(action: { state.showGoToLine = false }) {
                Image(systemName: "xmark")
                    .font(.system(size: 10))
            }
            .buttonStyle(.plain)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .background(Color(nsColor: .windowBackgroundColor))
    }

    private func errorView(_ message: String) -> some View {
        VStack(spacing: 12) {
            Image(systemName: "exclamationmark.triangle")
                .font(.system(size: 32))
                .foregroundStyle(.orange)
            Text(message)
                .font(.system(size: 13))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
            HStack {
                Button("只读尾部预览 (256KB)") { state.loadTailPreview() }
                    .buttonStyle(.borderedProminent)
                Button("重试") { state.loadContent() }
                Button("关闭") { state.onClose() }
            }
        }
        .padding(24)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var editor: some View {
        HStack(spacing: 0) {
            SyntaxCodeEditorView(
                text: $state.content,
                language: state.language,
                isEditable: !state.isReadOnlyTail,
                highlightedLine: state.highlightedLine,
                jumpToken: state.jumpToken
            )
            .frame(maxWidth: .infinity, maxHeight: .infinity)

            if state.showOutline {
                Divider()
                VStack(alignment: .leading, spacing: 0) {
                    HStack {
                        Text("结构大纲")
                            .font(.system(size: 11, weight: .semibold))
                            .foregroundStyle(.secondary)
                        Spacer()
                        Text("\(state.outlineItems.count)")
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.tertiary)
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    Divider()
                    let items = state.outlineItems
                    if items.isEmpty {
                        Text("当前语法无结构块")
                            .font(.system(size: 11))
                            .foregroundStyle(.tertiary)
                            .padding(12)
                        Spacer()
                    } else {
                        ScrollView {
                            LazyVStack(alignment: .leading, spacing: 2) {
                                ForEach(items) { item in
                                    Button {
                                        state.jump(to: item.line)
                                    } label: {
                                        HStack(spacing: 6) {
                                            Text("L\(item.line)")
                                                .font(.system(size: 9.5, design: .monospaced))
                                                .foregroundStyle(.tertiary)
                                                .frame(width: 32, alignment: .trailing)
                                            Text(item.title)
                                                .font(.system(size: 11, design: .monospaced))
                                                .lineLimit(1)
                                                .truncationMode(.tail)
                                        }
                                        .padding(.leading, item.depth > 0 ? 12 : 4)
                                        .padding(.vertical, 4)
                                        .padding(.trailing, 8)
                                        .frame(maxWidth: .infinity, alignment: .leading)
                                        .background(state.highlightedLine == item.line ? Color.accentColor.opacity(0.14) : Color.clear)
                                        .clipShape(RoundedRectangle(cornerRadius: 4))
                                    }
                                    .buttonStyle(.plain)
                                }
                            }
                            .padding(6)
                        }
                    }
                }
                .frame(width: 210)
                .background(Color(nsColor: .controlBackgroundColor).opacity(0.6))
            }
        }
    }

    private var statusBar: some View {
        HStack(spacing: 12) {
            Text("UTF-8")
            Text("权限: \(state.permissionsLabel)")
            Text("共 \(state.lineCount) 行")
            Text("\(state.content.utf8.count) B")
            if let highlighted = state.highlightedLine {
                Text("定位行: \(highlighted)")
            }
            Spacer()
            if let notice = state.statusNotice {
                Text(notice)
                    .foregroundStyle(state.conflict != nil ? .orange : .secondary)
            }
        }
        .font(.system(size: 10, design: .monospaced))
        .foregroundStyle(.secondary)
        .padding(.horizontal, 12)
        .padding(.vertical, 5)
        .background(Color(nsColor: .controlBackgroundColor))
    }
}
