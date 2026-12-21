import AppKit
import SwiftUI

enum SshCandidateStatus: String, Codable, Equatable {
    case new = "new"
    case conflictExisting = "conflict_existing"
    case unsupported = "unsupported"
}

enum SshConflictAction: String, Codable, CaseIterable, Equatable {
    case skip = "skip"
    case importAsCopy = "import_as_copy"
    case updateNonSecretFields = "update_non_secret_fields"

    var label: String {
        switch self {
        case .skip: return "跳过"
        case .importAsCopy: return "作为副本导入"
        case .updateNonSecretFields: return "更新非密钥字段"
        }
    }
}

struct SshImportCandidate: Codable, Equatable, Identifiable {
    var id: String { candidateKey }
    let candidateKey: String
    let alias: String
    let host: String
    let port: UInt16
    let username: String
    let authType: String
    let keyFilePath: String?
    let proxyJumpKey: String?
    let proxyJumpDisplay: String?
    var relativeFolder: String? = nil
    let status: SshCandidateStatus
    let existingServerId: String?
    let existingServerName: String?
    let defaultSelected: Bool
    let warnings: [String]
}

struct SshImportPreview: Codable, Equatable {
    let sourcePath: String
    let candidates: [SshImportCandidate]
    let warnings: [String]
}

struct SshImportSelectionItem: Codable, Equatable {
    let candidateKey: String
    let selected: Bool
    let conflictAction: SshConflictAction
}

struct SshImportApplyRequest: Codable, Equatable {
    let sourcePath: String?
    let selections: [SshImportSelectionItem]
    let folderId: String?
    let createFolderName: String?
    let tagName: String?
    var tagNames: [String]? = nil
    var preserveFolders: Bool? = nil
}

struct SshImportApplyResult: Codable, Equatable {
    let importedCount: Int
    let updatedCount: Int
    let skippedCount: Int
    let createdServerIds: [String]
    let warnings: [String]
}

enum ImportSourceKind: String, CaseIterable, Equatable {
    case sshConfig = "ssh_config"
    case xshell = "xshell"

    var title: String {
        switch self {
        case .sshConfig: return "SSH Config"
        case .xshell: return "Xshell 会话"
        }
    }

    var defaultFolderName: String {
        switch self {
        case .sshConfig: return "SSH Config 导入"
        case .xshell: return "Xshell 导入"
        }
    }

    var defaultTagName: String {
        switch self {
        case .sshConfig: return "ssh-config"
        case .xshell: return "xshell"
        }
    }
}

struct SshConfigImportSheet: View {
    let appState: AppState
    @EnvironmentObject private var inventoryState: InventoryState
    @Environment(\.dismiss) private var dismiss
    @Environment(\.orbitThemeChrome) private var chrome

    @State private var sourceKind: ImportSourceKind = .xshell
    @State private var customPath: String?
    @State private var preview: SshImportPreview?
    @State private var selectedKeys: Set<String> = []
    @State private var conflictActions: [String: SshConflictAction] = [:]
    @State private var folderChoice: String = "__new__"
    @State private var newFolderName: String = "Xshell 导入"
    @State private var preserveFolders: Bool = true
    @State private var selectedTagNames: [String] = ["xshell"]
    @State private var customTagInput: String = ""
    @State private var isLoading = false
    @State private var errorMessage: String?
    @State private var resultMessage: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack {
                VStack(alignment: .leading, spacing: 2) {
                    Text(sourceKind == .xshell ? "从 Xshell 导入主机" : "从 SSH Config 导入主机")
                        .font(.system(size: 15, weight: .semibold))
                    Text(preview?.sourcePath ?? (sourceKind == .xshell ? "请选择 Xshell Sessions 目录、.xsh 或 .xts 文件" : "~/.ssh/config"))
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                }
                Spacer()
                Picker("", selection: Binding(
                    get: { sourceKind },
                    set: { nextKind in
                        guard nextKind != sourceKind else { return }
                        let prevDefault = sourceKind.defaultTagName
                        sourceKind = nextKind
                        customPath = nil
                        newFolderName = nextKind.defaultFolderName
                        swapDefaultTag(from: prevDefault, to: nextKind.defaultTagName)
                        loadPreview()
                    }
                )) {
                    ForEach(ImportSourceKind.allCases, id: \.self) { kind in
                        Text(kind.title).tag(kind)
                    }
                }
                .pickerStyle(.segmented)
                .labelsHidden()
                .frame(width: 190)
                if sourceKind == .xshell {
                    Button("选择目录…") { chooseDirectory() }
                    Button("选择 .xsh / .xts…") { chooseFile() }
                } else {
                    Button("选择文件…") { chooseFile() }
                }
                Button("重新扫描") { loadPreview() }
            }

            if let errorMessage {
                Text(errorMessage)
                    .font(.system(size: 12))
                    .foregroundStyle(.red)
            }

            if let preview, !preview.warnings.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(preview.warnings, id: \.self) { warning in
                        Label(warning, systemImage: "exclamationmark.triangle")
                            .font(.system(size: 11))
                            .foregroundStyle(.orange)
                    }
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.orange.opacity(0.08))
                .cornerRadius(6)
            }

            HStack(spacing: 12) {
                Button("全选可导入项") {
                    guard let preview else { return }
                    selectedKeys = Set(preview.candidates.filter { $0.status != .unsupported }.map(\.candidateKey))
                }
                .font(.system(size: 11))
                Button("取消全选") {
                    selectedKeys.removeAll()
                }
                .font(.system(size: 11))
                Spacer()
                Text("已选 \(selectedKeys.count) / \(preview?.candidates.count ?? 0)")
                    .font(.system(size: 11))
                    .foregroundStyle(.secondary)
            }

            Group {
                if isLoading {
                    ProgressView("正在解析 SSH 配置…")
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                } else if let preview, !preview.candidates.isEmpty {
                    List {
                        ForEach(preview.candidates) { candidate in
                            candidateRow(candidate)
                        }
                    }
                    .listStyle(.inset)
                } else {
                    Text("未在配置文件中发现可导入的具体 Host 条目。")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                        .frame(maxWidth: .infinity, maxHeight: .infinity)
                }
            }
            .frame(minHeight: 240, maxHeight: 340)

            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 12) {
                    Text("目标目录:")
                        .font(.system(size: 12))
                    Picker("", selection: $folderChoice) {
                        Text("不归入目录").tag("")
                        Text("新建目录「\(newFolderName)」").tag("__new__")
                        ForEach(appState.serverOrganization.folders) { folder in
                            Text(folder.name).tag(folder.id)
                        }
                    }
                    .labelsHidden()
                    .frame(width: 210)

                    if sourceKind == .xshell {
                        Toggle("保留 Xshell 目录层级", isOn: $preserveFolders)
                            .font(.system(size: 12))
                    }
                    Spacer()
                }

                HStack(alignment: .top, spacing: 8) {
                    Text("导入标签:")
                        .font(.system(size: 12))
                        .padding(.top, 3)
                    VStack(alignment: .leading, spacing: 6) {
                        ScrollView(.horizontal, showsIndicators: false) {
                            HStack(spacing: 6) {
                                ForEach(selectedTagNames, id: \.self) { tagName in
                                    Button {
                                        selectedTagNames.removeAll { $0 == tagName }
                                    } label: {
                                        HStack(spacing: 3) {
                                            Text(tagName)
                                            Image(systemName: "xmark")
                                                .font(.system(size: 8, weight: .bold))
                                        }
                                        .font(.system(size: 11))
                                        .padding(.horizontal, 8)
                                        .padding(.vertical, 3)
                                        .background(Color.accentColor.opacity(0.14))
                                        .foregroundStyle(Color.accentColor)
                                        .clipShape(Capsule())
                                    }
                                    .buttonStyle(.plain)
                                }
                                ForEach(appState.serverOrganization.tags.filter { existing in
                                    !selectedTagNames.contains(where: { $0.lowercased() == existing.name.lowercased() })
                                }) { tag in
                                    Button("+ \(tag.name)") {
                                        addImportTag(tag.name)
                                    }
                                    .font(.system(size: 11))
                                    .padding(.horizontal, 8)
                                    .padding(.vertical, 3)
                                    .background(Color.primary.opacity(0.05))
                                    .foregroundStyle(.secondary)
                                    .clipShape(Capsule())
                                    .buttonStyle(.plain)
                                }
                            }
                        }
                        HStack(spacing: 6) {
                            TextField("自定义标签，如：测试主机", text: $customTagInput)
                                .textFieldStyle(.roundedBorder)
                                .frame(width: 210)
                                .onSubmit { addImportTag(customTagInput) }
                            Button("添加标签") { addImportTag(customTagInput) }
                                .disabled(customTagInput.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                            Spacer()
                        }
                    }
                }
            }

            if let resultMessage {
                Text(resultMessage)
                    .font(.system(size: 12, weight: .medium))
                    .foregroundStyle(.green)
            }

            HStack {
                Button("关闭") { dismiss() }
                    .keyboardShortcut(.cancelAction)
                Spacer()
                Button("开始导入 (\(selectedKeys.count))") {
                    applyImport()
                }
                .keyboardShortcut(.defaultAction)
                .disabled(selectedKeys.isEmpty || isLoading)
            }
        }
        .padding(20)
        .frame(width: 740, height: 560)
        .background(chrome.surfaceBg)
        .onAppear {
            loadPreview()
        }
    }

    @ViewBuilder
    private func candidateRow(_ candidate: SshImportCandidate) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 8) {
                Toggle("", isOn: Binding(
                    get: { selectedKeys.contains(candidate.candidateKey) },
                    set: { checked in
                        if checked {
                            selectedKeys.insert(candidate.candidateKey)
                            if candidate.status == .conflictExisting,
                               (conflictActions[candidate.candidateKey] ?? .skip) == .skip {
                                conflictActions[candidate.candidateKey] = .updateNonSecretFields
                            }
                        } else {
                            selectedKeys.remove(candidate.candidateKey)
                        }
                    }
                ))
                .labelsHidden()
                .disabled(candidate.status == .unsupported)

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(candidate.alias)
                            .font(.system(size: 12, weight: .semibold))
                        statusBadge(candidate.status)
                        if let relFolder = candidate.relativeFolder, !relFolder.isEmpty {
                            Text(relFolder)
                                .font(.system(size: 10))
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Color.secondary.opacity(0.14))
                                .foregroundStyle(.secondary)
                                .cornerRadius(4)
                        }
                        if let jump = candidate.proxyJumpDisplay, !jump.isEmpty {
                            Text("跳板: \(jump)")
                                .font(.system(size: 10))
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1)
                                .background(Color.blue.opacity(0.12))
                                .foregroundStyle(.blue)
                                .cornerRadius(4)
                        }
                    }
                    Text("\(candidate.username)@\(candidate.host):\(candidate.port) · \(candidate.authType == "key" ? "私钥文件" : "密码待补全")")
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.secondary)
                }

                Spacer()

                if candidate.status == .conflictExisting {
                    Picker("", selection: Binding(
                        get: { conflictActions[candidate.candidateKey] ?? .skip },
                        set: { action in
                            conflictActions[candidate.candidateKey] = action
                            if action == .skip {
                                selectedKeys.remove(candidate.candidateKey)
                            } else {
                                selectedKeys.insert(candidate.candidateKey)
                            }
                        }
                    )) {
                        ForEach(SshConflictAction.allCases, id: \.self) { action in
                            Text(action.label).tag(action)
                        }
                    }
                    .labelsHidden()
                    .frame(width: 130)
                }
            }

            if !candidate.warnings.isEmpty {
                Text(candidate.warnings.joined(separator: "；"))
                    .font(.system(size: 10))
                    .foregroundStyle(.orange)
                    .padding(.leading, 24)
            }
        }
        .padding(.vertical, 2)
    }

    @ViewBuilder
    private func statusBadge(_ status: SshCandidateStatus) -> some View {
        let (title, color): (String, Color) = {
            switch status {
            case .new: return ("新增", .green)
            case .conflictExisting: return ("冲突", .orange)
            case .unsupported: return ("不支持", .red)
            }
        }()
        Text(title)
            .font(.system(size: 10, weight: .medium))
            .padding(.horizontal, 5)
            .padding(.vertical, 1)
            .background(color.opacity(0.14))
            .foregroundStyle(color)
            .cornerRadius(4)
    }

    private func chooseFile() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        panel.showsHiddenFiles = true
        if sourceKind == .sshConfig {
            panel.directoryURL = FileManager.default.homeDirectoryForCurrentUser.appendingPathComponent(".ssh")
        }
        if panel.runModal() == .OK, let url = panel.url {
            let ext = url.pathExtension.lowercased()
            if sourceKind == .sshConfig && (ext == "xsh" || ext == "xts" || ext == "zip") {
                let prevDefault = sourceKind.defaultTagName
                sourceKind = .xshell
                newFolderName = ImportSourceKind.xshell.defaultFolderName
                swapDefaultTag(from: prevDefault, to: ImportSourceKind.xshell.defaultTagName)
            }
            customPath = url.path
            loadPreview()
        }
    }

    private func chooseDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = false
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        panel.showsHiddenFiles = true
        if panel.runModal() == .OK, let url = panel.url {
            customPath = url.path
            loadPreview()
        }
    }

    private func loadPreview() {
        isLoading = true
        errorMessage = nil
        resultMessage = nil
        do {
            let loaded = sourceKind == .xshell
                ? try OrbitBridge.shared.previewXshellImport(path: customPath)
                : try OrbitBridge.shared.previewSshConfig(path: customPath)
            preview = loaded
            selectedKeys = Set(loaded.candidates.filter(\.defaultSelected).map(\.candidateKey))
            conflictActions = Dictionary(
                uniqueKeysWithValues: loaded.candidates.map { ($0.candidateKey, SshConflictAction.skip) }
            )
        } catch {
            preview = nil
            selectedKeys.removeAll()
            errorMessage = error.localizedDescription
        }
        isLoading = false
    }

    private func applyImport() {
        guard let preview else { return }
        isLoading = true
        errorMessage = nil
        let selections = preview.candidates.map { candidate in
            SshImportSelectionItem(
                candidateKey: candidate.candidateKey,
                selected: selectedKeys.contains(candidate.candidateKey),
                conflictAction: conflictActions[candidate.candidateKey] ?? .skip
            )
        }
        let req = SshImportApplyRequest(
            sourcePath: preview.sourcePath,
            selections: selections,
            folderId: (folderChoice.isEmpty || folderChoice == "__new__") ? nil : folderChoice,
            createFolderName: folderChoice == "__new__" ? newFolderName : nil,
            tagName: nil,
            tagNames: selectedTagNames,
            preserveFolders: sourceKind == .xshell ? preserveFolders : nil
        )
        do {
            let res = sourceKind == .xshell
                ? try OrbitBridge.shared.applyXshellImport(req)
                : try OrbitBridge.shared.applySshConfigImport(req)
            appState.loadServers()
            resultMessage = "导入完成：新增 \(res.importedCount) 台，更新 \(res.updatedCount) 台，跳过 \(res.skippedCount) 台。"
            loadPreview()
        } catch {
            errorMessage = error.localizedDescription
        }
        isLoading = false
    }

    private func addImportTag(_ raw: String) {
        let separators = CharacterSet(charactersIn: ",，")
        let parts = raw
            .components(separatedBy: separators)
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
        guard !parts.isEmpty else { return }
        for part in parts {
            if !selectedTagNames.contains(where: { $0.lowercased() == part.lowercased() }) {
                selectedTagNames.append(part)
            }
        }
        customTagInput = ""
    }

    private func swapDefaultTag(from oldDefault: String, to newDefault: String) {
        guard let index = selectedTagNames.firstIndex(where: { $0.lowercased() == oldDefault.lowercased() }) else {
            return
        }
        selectedTagNames[index] = newDefault
        var seen = Set<String>()
        selectedTagNames = selectedTagNames.filter { seen.insert($0.lowercased()).inserted }
    }
}
