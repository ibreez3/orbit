import AppKit
import SwiftUI

struct PluginSettingsPane: View {
    private enum SectionTab: String, CaseIterable {
        case market = "在线市场"
        case installed = "已安装"
        case custom = "自定义与源"
    }

    @EnvironmentObject var toolState: ToolState
    let appState: AppState

    @State private var activeTab: SectionTab = .market
    @State private var searchQuery: String = ""
    @State private var selectedCategory: String = "全部"
    @State private var isLoadingRegistry: Bool = false
    @State private var customInstallUrl: String = ""
    @State private var newSourceName: String = ""
    @State private var newSourceUrl: String = ""
    @State private var expandedPluginId: String?
    @State private var draftConfigs: [String: [String: JSONValue]] = [:]
    @State private var draftSecrets: [String: [String: String]] = [:]
    @State private var pluginLogs: [String: [String]] = [:]
    @State private var statusBanner: (isError: Bool, text: String)?
    @State private var busyPluginId: String?

    private var catalog: PluginCatalogResponse? {
        toolState.pluginCatalog
    }

    private var registry: PluginRegistryResponse? {
        toolState.pluginRegistry
    }

    private var onlineById: [String: OnlinePluginItem] {
        Dictionary(uniqueKeysWithValues: (registry?.plugins ?? []).map { ($0.id, $0) })
    }

    private var categories: [String] {
        var list = ["全部"]
        for p in registry?.plugins ?? [] {
            if !list.contains(p.category) { list.append(p.category) }
        }
        return list
    }

    private var filteredOnlinePlugins: [OnlinePluginItem] {
        let q = searchQuery.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        return (registry?.plugins ?? []).filter { item in
            let catOk = selectedCategory == "全部" || item.category == selectedCategory
            let queryOk = q.isEmpty
                || item.name.lowercased().contains(q)
                || item.id.lowercased().contains(q)
                || item.description.lowercased().contains(q)
                || item.author.lowercased().contains(q)
            return catOk && queryOk
        }
    }

    private var updateCount: Int {
        (registry?.plugins ?? []).filter(\.updateAvailable).count
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                HStack(alignment: .top) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("插件体系 (OPP v1.0)")
                            .font(.system(size: 18, weight: .semibold))
                        Text("连接 GitHub 在线插件集合，支持 SHA-256 校验安装与更新、企业私有源以及第三方自定义插件。")
                            .font(.system(size: 12))
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    HStack(spacing: 8) {
                        Button("打开插件目录") {
                            if let dir = catalog?.pluginsDir {
                                NSWorkspace.shared.open(URL(fileURLWithPath: dir))
                            }
                        }
                        .controlSize(.small)
                        Button("刷新") {
                            appState.loadPlugins()
                            loadRegistry()
                        }
                        .controlSize(.small)
                        .disabled(isLoadingRegistry)
                    }
                }

                HStack(spacing: 8) {
                    Picker("", selection: $activeTab) {
                        Text("在线市场 (\(registry?.plugins.count ?? 0))").tag(SectionTab.market)
                        Text(updateCount > 0 ? "已安装 (\(catalog?.installed.count ?? 0) · \(updateCount) 可更新)" : "已安装 (\(catalog?.installed.count ?? 0))").tag(SectionTab.installed)
                        Text("自定义与源").tag(SectionTab.custom)
                    }
                    .pickerStyle(.segmented)
                    .labelsHidden()
                    .frame(maxWidth: 440)
                    Spacer()
                    if isLoadingRegistry {
                        ProgressView().controlSize(.small)
                    }
                }

                if let banner = statusBanner {
                    HStack(spacing: 8) {
                        Image(systemName: banner.isError ? "exclamationmark.triangle.fill" : "checkmark.circle.fill")
                            .foregroundStyle(banner.isError ? .red : .green)
                        Text(banner.text)
                            .font(.system(size: 12))
                        Spacer()
                        Button { statusBanner = nil } label: {
                            Image(systemName: "xmark").font(.system(size: 10))
                        }
                        .buttonStyle(.plain)
                    }
                    .padding(10)
                    .background((banner.isError ? Color.red : Color.green).opacity(0.1))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }

                if activeTab == .market {
                    onlineMarketSection
                } else if activeTab == .installed {
                    installedSection
                } else {
                    customAndSourcesSection
                }
            }
            .padding(24)
        }
        .onAppear {
            appState.loadPlugins()
            if toolState.pluginRegistry == nil {
                loadRegistry()
            }
        }
    }

    private var onlineMarketSection: some View {
        VStack(alignment: .leading, spacing: 14) {
            HStack(spacing: 8) {
                TextField("搜索插件名称、ID、作者或功能...", text: $searchQuery)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 12))
                Picker("分类", selection: $selectedCategory) {
                    ForEach(categories, id: \.self) { cat in
                        Text(cat).tag(cat)
                    }
                }
                .labelsHidden()
                .frame(width: 140)
            }

            if let errs = registry?.errors, !errs.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    ForEach(errs, id: \.self) { err in
                        Text(err)
                            .font(.system(size: 11))
                            .foregroundStyle(.orange)
                    }
                }
                .padding(8)
                .frame(maxWidth: .infinity, alignment: .leading)
                .background(Color.orange.opacity(0.1))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            if isLoadingRegistry && (registry?.plugins.isEmpty ?? true) {
                HStack(spacing: 8) {
                    ProgressView().controlSize(.small)
                    Text("正在从 GitHub 拉取在线插件市场 (ibreez3/orbit-plugins)...")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                }
                .padding(16)
            } else if !filteredOnlinePlugins.isEmpty {
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                    ForEach(filteredOnlinePlugins) { item in
                        onlinePluginCard(item)
                    }
                }
            } else if registry != nil {
                Text("未匹配到符合条件的在线插件。")
                    .font(.system(size: 12))
                    .foregroundStyle(.tertiary)
                    .padding(14)
            }

            Divider().padding(.top, 4)

            DisclosureGroup("离线内置模板兜底 (\(catalog?.templates.count ?? 0))") {
                LazyVGrid(columns: [GridItem(.flexible(), spacing: 10), GridItem(.flexible(), spacing: 10)], spacing: 10) {
                    ForEach(catalog?.templates ?? []) { tpl in
                        templateCard(tpl)
                    }
                }
                .padding(.top, 8)
            }
            .font(.system(size: 12, weight: .medium))
            .foregroundStyle(.secondary)
        }
    }

    private var installedSection: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let installed = catalog?.installed, !installed.isEmpty {
                ForEach(installed) { plugin in
                    installedPluginCard(plugin)
                }
            } else {
                Text("尚未安装插件。可切换到「在线市场」一键安装官方与社区插件，或在「自定义与源」导入自定义插件。")
                    .font(.system(size: 12))
                    .foregroundStyle(.tertiary)
                    .padding(14)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background(Color.primary.opacity(0.035))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
            }
        }
    }

    private var customAndSourcesSection: some View {
        VStack(alignment: .leading, spacing: 16) {
            VStack(alignment: .leading, spacing: 8) {
                Text("从 GitHub 仓库或压缩包 URL 安装自定义插件")
                    .font(.system(size: 13, weight: .semibold))
                Text("支持直接粘贴 GitHub 仓库地址（如 https://github.com/user/my-orbit-plugin）或 .tar.gz / .zip 直链，自动校验 manifest.yaml 与防路径穿越安全规则。")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    TextField("https://github.com/owner/repo 或 .tar.gz / .zip 链接", text: $customInstallUrl)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                    Button("下载并安装") {
                        installFromCustomUrl()
                    }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(customInstallUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busyPluginId == "__url__")
                }
            }
            .padding(12)
            .background(Color.primary.opacity(0.035))
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.primary.opacity(0.08), lineWidth: 1))

            VStack(alignment: .leading, spacing: 8) {
                Text("从本地目录或压缩包导入（开发调试）")
                    .font(.system(size: 13, weight: .semibold))
                Text("选择包含 manifest.yaml 的本地插件文件夹，或已打包的 .tar.gz / .zip 插件包，直接导入到 Orbit 插件目录。")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                HStack(spacing: 8) {
                    Button("选择本地目录 / 压缩包...") {
                        pickAndInstallLocalPlugin()
                    }
                    .controlSize(.small)
                    .disabled(busyPluginId == "__local__")
                    if let url = URL(string: "https://github.com/ibreez3/orbit-plugins") {
                        Link("查看插件开发与贡献指南 (GitHub)", destination: url)
                            .font(.system(size: 11.5))
                    }
                }
            }
            .padding(12)
            .background(Color.primary.opacity(0.035))
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.primary.opacity(0.08), lineWidth: 1))

            VStack(alignment: .leading, spacing: 10) {
                Text("在线插件市场源 (registry.json)")
                    .font(.system(size: 13, weight: .semibold))
                Text("支持添加企业内网或社区维护的 registry.json 索引地址，与官方源合并展示。")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)

                ForEach(registry?.sources ?? []) { src in
                    HStack(spacing: 8) {
                        VStack(alignment: .leading, spacing: 2) {
                            HStack(spacing: 6) {
                                Text(src.name)
                                    .font(.system(size: 12, weight: .medium))
                                if src.builtin {
                                    Text("官方默认")
                                        .font(.system(size: 9.5, weight: .medium))
                                        .padding(.horizontal, 5)
                                        .padding(.vertical, 1.5)
                                        .background(Color.accentColor.opacity(0.14))
                                        .foregroundStyle(Color.accentColor)
                                        .clipShape(Capsule())
                                }
                            }
                            Text(src.url)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(.secondary)
                                .textSelection(.enabled)
                        }
                        Spacer()
                        if !src.builtin {
                            Button("移除") {
                                removeSource(src.url)
                            }
                            .controlSize(.small)
                        }
                    }
                    .padding(8)
                    .background(Color.primary.opacity(0.03))
                    .clipShape(RoundedRectangle(cornerRadius: 8))
                }

                HStack(spacing: 8) {
                    TextField("源名称（如 公司内部插件）", text: $newSourceName)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                        .frame(width: 170)
                    TextField("https://.../registry.json", text: $newSourceUrl)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 12))
                    Button("添加源") {
                        addSource()
                    }
                    .controlSize(.small)
                    .disabled(newSourceUrl.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || busyPluginId == "__source__")
                }
            }
            .padding(12)
            .background(Color.primary.opacity(0.035))
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.primary.opacity(0.08), lineWidth: 1))

            if let dir = catalog?.pluginsDir {
                VStack(alignment: .leading, spacing: 4) {
                    Text("本地插件存储目录")
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Text(dir)
                        .font(.system(size: 11, design: .monospaced))
                        .foregroundStyle(.tertiary)
                        .textSelection(.enabled)
                }
            }
        }
    }

    private func onlinePluginCard(_ item: OnlinePluginItem) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: safeSymbol(item.icon))
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 28, height: 28)
                    .background(Color.accentColor.opacity(0.12))
                    .clipShape(RoundedRectangle(cornerRadius: 7))
                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 5) {
                        Text(item.name)
                            .font(.system(size: 12.5, weight: .semibold))
                            .lineLimit(1)
                        Text("v\(item.version)")
                            .font(.system(size: 10, design: .monospaced))
                            .foregroundStyle(.secondary)
                        if item.official {
                            Text("官方")
                                .font(.system(size: 9, weight: .semibold))
                                .padding(.horizontal, 4.5)
                                .padding(.vertical, 1)
                                .background(Color.accentColor.opacity(0.14))
                                .foregroundStyle(Color.accentColor)
                                .clipShape(Capsule())
                        }
                    }
                    Text("\(item.category) · \(item.author) · \(item.runtimeType == "process" ? "L2 JSON-RPC" : "L1 声明式")")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }
                Spacer()
            }

            Text(item.description)
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
                .lineLimit(3)
                .fixedSize(horizontal: false, vertical: true)

            if !item.permissions.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 4) {
                        ForEach(item.permissions, id: \.self) { perm in
                            Text(perm)
                                .font(.system(size: 9.5, design: .monospaced))
                                .padding(.horizontal, 5)
                                .padding(.vertical, 1.5)
                                .background(Color.primary.opacity(0.06))
                                .clipShape(RoundedRectangle(cornerRadius: 4))
                        }
                    }
                }
            }

            Spacer(minLength: 2)

            HStack {
                if let installedVer = item.installedVersion {
                    Text(item.updateAvailable ? "已装 v\(installedVer) → v\(item.version)" : "已安装 v\(installedVer)")
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(item.updateAvailable ? Color.orange : Color.secondary)
                } else {
                    Text(item.id)
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.tertiary)
                }
                Spacer()
                if item.updateAvailable {
                    Button(busyPluginId == item.id ? "更新中..." : "更新至 v\(item.version)") {
                        installOnlinePlugin(item)
                    }
                    .controlSize(.small)
                    .buttonStyle(.borderedProminent)
                    .disabled(busyPluginId == item.id)
                } else if item.installed {
                    Button(busyPluginId == item.id ? "安装中..." : "重装") {
                        installOnlinePlugin(item)
                    }
                    .controlSize(.small)
                    .disabled(busyPluginId == item.id)
                } else {
                    Button(busyPluginId == item.id ? "下载中..." : "在线安装") {
                        installOnlinePlugin(item)
                    }
                    .controlSize(.small)
                    .buttonStyle(.borderedProminent)
                    .disabled(busyPluginId == item.id)
                }
            }
        }
        .padding(12)
        .background(Color.primary.opacity(0.035))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(item.updateAvailable ? Color.orange.opacity(0.45) : Color.primary.opacity(0.08), lineWidth: 1))
    }

    private func templateCard(_ tpl: PluginTemplateSummary) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 8) {
                Image(systemName: safeSymbol(tpl.icon))
                    .font(.system(size: 15, weight: .semibold))
                    .foregroundStyle(Color.accentColor)
                    .frame(width: 28, height: 28)
                    .background(Color.accentColor.opacity(0.12))
                    .clipShape(RoundedRectangle(cornerRadius: 7))
                VStack(alignment: .leading, spacing: 1) {
                    Text(tpl.name)
                        .font(.system(size: 12.5, weight: .semibold))
                    Text("\(tpl.category) · \(tpl.runtimeType == "process" ? "L2 JSON-RPC" : "L1 声明式")")
                        .font(.system(size: 10))
                        .foregroundStyle(.secondary)
                }
                Spacer()
            }

            Text(tpl.description)
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
                .lineLimit(3)
                .fixedSize(horizontal: false, vertical: true)

            Spacer(minLength: 2)

            HStack {
                Text(tpl.id)
                    .font(.system(size: 10, design: .monospaced))
                    .foregroundStyle(.tertiary)
                Spacer()
                Button(tpl.installed ? "已安装（重装）" : "一键安装") {
                    installTemplate(tpl.id)
                }
                .controlSize(.small)
                .buttonStyle(.borderedProminent)
                .disabled(busyPluginId == tpl.id)
            }
        }
        .padding(12)
        .background(Color.primary.opacity(0.035))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.primary.opacity(0.08), lineWidth: 1))
    }

    private func installedPluginCard(_ plugin: InstalledPluginView) -> some View {
        let isExpanded = expandedPluginId == plugin.id
        let hasPanels = !plugin.manifest.contributes.panels.isEmpty
        let hasInventory = plugin.manifest.contributes.inventoryProvider != nil

        return VStack(alignment: .leading, spacing: 10) {
            HStack(spacing: 10) {
                Image(systemName: safeSymbol(plugin.manifest.contributes.panels.first?.icon ?? plugin.manifest.contributes.inventoryProvider?.icon ?? "puzzlepiece.extension"))
                    .font(.system(size: 14, weight: .semibold))
                    .foregroundStyle(plugin.enabled ? Color.accentColor : .secondary)
                    .frame(width: 30, height: 30)
                    .background(Color.primary.opacity(0.06))
                    .clipShape(RoundedRectangle(cornerRadius: 7))

                VStack(alignment: .leading, spacing: 2) {
                    HStack(spacing: 6) {
                        Text(plugin.manifest.name)
                            .font(.system(size: 13, weight: .semibold))
                        Text("v\(plugin.manifest.version)")
                            .font(.system(size: 10.5, design: .monospaced))
                            .foregroundStyle(.tertiary)
                        if let remote = onlineById[plugin.id], remote.updateAvailable {
                            Button("更新至 v\(remote.version)") {
                                installOnlinePlugin(remote)
                            }
                            .controlSize(.mini)
                            .buttonStyle(.borderedProminent)
                            .disabled(busyPluginId == remote.id)
                        }
                        Text(plugin.manifest.runtime.type == "process" ? "JSON-RPC" : "L1 声明式")
                            .font(.system(size: 9.5, weight: .medium))
                            .padding(.horizontal, 5)
                            .padding(.vertical, 1.5)
                            .background(Color.blue.opacity(0.12))
                            .foregroundStyle(.blue)
                            .clipShape(Capsule())
                    }
                    Text(plugin.loadError ?? plugin.manifest.description)
                        .font(.system(size: 11.5))
                        .foregroundStyle(plugin.loadError != nil ? .red : .secondary)
                        .lineLimit(2)
                }

                Spacer()

                HStack(spacing: 6) {
                    if hasPanels && plugin.enabled {
                        Button {
                            togglePin(plugin)
                        } label: {
                            Image(systemName: plugin.pinned ? "pin.fill" : "pin")
                                .font(.system(size: 11))
                                .foregroundStyle(plugin.pinned ? Color.accentColor : .secondary)
                                .frame(width: 26, height: 26)
                                .background(plugin.pinned ? Color.accentColor.opacity(0.14) : Color.primary.opacity(0.05))
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                        }
                        .buttonStyle(.plain)
                        .help(plugin.pinned ? "取消固定到右侧快捷栏" : "固定到右侧快捷栏（最多 4 个）")
                    }

                    if hasInventory && plugin.enabled {
                        Button("同步资产") {
                            syncInventory(plugin.id)
                        }
                        .controlSize(.small)
                        .disabled(busyPluginId == plugin.id)
                    }

                    Button(isExpanded ? "收起配置" : "配置与权限") {
                        if isExpanded {
                            expandedPluginId = nil
                        } else {
                            expandedPluginId = plugin.id
                            draftConfigs[plugin.id] = plugin.config.objectValue
                            loadLogs(plugin.id)
                        }
                    }
                    .controlSize(.small)

                    Toggle("", isOn: Binding(
                        get: { plugin.enabled },
                        set: { enabled in toggleEnabled(plugin, enabled: enabled) }
                    ))
                    .labelsHidden()
                    .toggleStyle(.switch)
                    .controlSize(.small)
                }
            }

            if isExpanded {
                Divider()
                pluginDetailSection(plugin)
            }
        }
        .padding(12)
        .background(Color.primary.opacity(0.035))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(RoundedRectangle(cornerRadius: 10).stroke(Color.primary.opacity(0.08), lineWidth: 1))
    }

    private func pluginDetailSection(_ plugin: InstalledPluginView) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            if !plugin.manifest.permissions.isEmpty {
                VStack(alignment: .leading, spacing: 5) {
                    Text("已声明权限")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                    HStack(spacing: 6) {
                        ForEach(plugin.manifest.permissions, id: \.self) { perm in
                            Text(perm)
                                .font(.system(size: 10.5, design: .monospaced))
                                .padding(.horizontal, 7)
                                .padding(.vertical, 3)
                                .background(Color.orange.opacity(0.12))
                                .foregroundStyle(.orange)
                                .clipShape(RoundedRectangle(cornerRadius: 5))
                        }
                    }
                }
            }

            if !plugin.manifest.configSchema.isEmpty || !plugin.manifest.secrets.isEmpty {
                VStack(alignment: .leading, spacing: 8) {
                    Text("参数与加密凭据")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)

                    ForEach(plugin.manifest.configSchema) { field in
                        configFieldRow(plugin: plugin, field: field)
                    }

                    ForEach(plugin.manifest.secrets) { secret in
                        let isSaved = plugin.configuredSecrets.contains(secret.key)
                        HStack {
                            VStack(alignment: .leading, spacing: 1) {
                                Text(secret.label)
                                    .font(.system(size: 12))
                                if isSaved {
                                    Text("已通过 ORB2 加密保存，留空保持不变")
                                        .font(.system(size: 10))
                                        .foregroundStyle(.green)
                                }
                            }
                            Spacer()
                            SecureField(secret.placeholder ?? (isSaved ? "••••••••" : "请输入"), text: Binding(
                                get: { draftSecrets[plugin.id]?[secret.key] ?? "" },
                                set: { val in
                                    var dict = draftSecrets[plugin.id] ?? [:]
                                    dict[secret.key] = val
                                    draftSecrets[plugin.id] = dict
                                }
                            ))
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12))
                            .frame(width: 240)
                        }
                    }

                    HStack {
                        Button("保存配置") {
                            saveConfig(plugin)
                        }
                        .buttonStyle(.borderedProminent)
                        .controlSize(.small)
                        Spacer()
                        Button("卸载插件", role: .destructive) {
                            uninstallPlugin(plugin.id)
                        }
                        .controlSize(.small)
                    }
                    .padding(.top, 4)
                }
            } else {
                HStack {
                    if !plugin.manifest.contributes.highlights.isEmpty || !plugin.manifest.contributes.snippets.isEmpty {
                        Text("贡献：\(plugin.manifest.contributes.highlights.count) 条高亮规则 · \(plugin.manifest.contributes.snippets.count) 条命令片段")
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                    }
                    Spacer()
                    Button("卸载插件", role: .destructive) {
                        uninstallPlugin(plugin.id)
                    }
                    .controlSize(.small)
                }
            }

            let logs = pluginLogs[plugin.id] ?? []
            if !logs.isEmpty {
                VStack(alignment: .leading, spacing: 4) {
                    Text("最近 stderr 日志")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(.secondary)
                    Text(logs.suffix(20).joined(separator: "\n"))
                        .font(.system(size: 10.5, design: .monospaced))
                        .padding(8)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.black.opacity(0.06))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                }
            }
        }
    }

    @ViewBuilder
    private func configFieldRow(plugin: InstalledPluginView, field: PluginConfigField) -> some View {
        let currentVal = draftConfigs[plugin.id]?[field.key] ?? plugin.config.objectValue[field.key] ?? field.default ?? .string("")
        HStack {
            Text(field.label)
                .font(.system(size: 12))
            Spacer()
            if field.type == "boolean" {
                Toggle("", isOn: Binding(
                    get: { currentVal.boolValue },
                    set: { setDraft(plugin.id, key: field.key, value: .bool($0)) }
                ))
                .labelsHidden()
                .toggleStyle(.switch)
                .controlSize(.small)
            } else if field.type == "select", !field.options.isEmpty {
                Picker("", selection: Binding(
                    get: { currentVal.stringValue },
                    set: { setDraft(plugin.id, key: field.key, value: .string($0)) }
                )) {
                    ForEach(field.options, id: \.value) { opt in
                        Text(opt.label).tag(opt.value)
                    }
                }
                .labelsHidden()
                .frame(width: 240)
            } else {
                TextField(field.placeholder ?? "", text: Binding(
                    get: { currentVal.stringValue },
                    set: { val in
                        if field.type == "number", let num = Double(val) {
                            setDraft(plugin.id, key: field.key, value: .number(num))
                        } else {
                            setDraft(plugin.id, key: field.key, value: .string(val))
                        }
                    }
                ))
                .textFieldStyle(.roundedBorder)
                .font(.system(size: 12))
                .frame(width: 240)
            }
        }
    }

    private func setDraft(_ pluginId: String, key: String, value: JSONValue) {
        var dict = draftConfigs[pluginId] ?? [:]
        dict[key] = value
        draftConfigs[pluginId] = dict
    }

    private func safeSymbol(_ name: String) -> String {
        NSImage(systemSymbolName: name, accessibilityDescription: nil) != nil ? name : "puzzlepiece.extension"
    }

    private func installTemplate(_ templateId: String) {
        busyPluginId = templateId
        Task {
            do {
                try await appState.installPluginTemplate(templateId)
                await MainActor.run {
                    statusBanner = (false, "插件 \(templateId) 安装成功")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func uninstallPlugin(_ pluginId: String) {
        Task {
            do {
                try await appState.uninstallPlugin(pluginId)
                await MainActor.run {
                    expandedPluginId = nil
                    statusBanner = (false, "已卸载插件 \(pluginId)")
                }
            } catch {
                await MainActor.run { statusBanner = (true, error.localizedDescription) }
            }
        }
    }

    private func toggleEnabled(_ plugin: InstalledPluginView, enabled: Bool) {
        Task {
            do {
                try await appState.setPluginState(pluginId: plugin.id, enabled: enabled, pinned: enabled ? plugin.pinned : false)
            } catch {
                await MainActor.run { statusBanner = (true, error.localizedDescription) }
            }
        }
    }

    private func togglePin(_ plugin: InstalledPluginView) {
        Task {
            do {
                try await appState.setPluginState(pluginId: plugin.id, enabled: plugin.enabled, pinned: !plugin.pinned)
            } catch {
                await MainActor.run { statusBanner = (true, error.localizedDescription) }
            }
        }
    }

    private func saveConfig(_ plugin: InstalledPluginView) {
        let cfg = draftConfigs[plugin.id] ?? plugin.config.objectValue
        let secs = (draftSecrets[plugin.id] ?? [:]).filter { !$0.value.isEmpty }
        Task {
            do {
                try await appState.savePluginConfig(pluginId: plugin.id, config: .object(cfg), secrets: secs)
                await MainActor.run {
                    draftSecrets[plugin.id] = [:]
                    statusBanner = (false, "已保存 \(plugin.manifest.name) 配置与加密凭据")
                }
            } catch {
                await MainActor.run { statusBanner = (true, error.localizedDescription) }
            }
        }
    }

    private func syncInventory(_ pluginId: String) {
        busyPluginId = pluginId
        Task {
            do {
                let summary = try await appState.syncPluginInventory(pluginId: pluginId)
                await MainActor.run {
                    statusBanner = (false, "资产同步完成：新增 \(summary.created) 台，更新 \(summary.updated) 台（共 \(summary.total) 台）")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func loadLogs(_ pluginId: String) {
        Task {
            if let logs = try? await OrbitBridge.shared.pluginLogs(pluginId: pluginId) {
                await MainActor.run { pluginLogs[pluginId] = logs }
            }
        }
    }

    private func loadRegistry() {
        isLoadingRegistry = true
        Task {
            do {
                _ = try await appState.refreshPluginRegistry()
                await MainActor.run { isLoadingRegistry = false }
            } catch {
                await MainActor.run {
                    isLoadingRegistry = false
                    statusBanner = (true, "拉取在线插件市场失败：\(error.localizedDescription)")
                }
            }
        }
    }

    private func installOnlinePlugin(_ item: OnlinePluginItem) {
        busyPluginId = item.id
        statusBanner = nil
        Task {
            do {
                try await appState.installRemotePlugin(url: item.downloadUrl, sha256: item.sha256)
                await MainActor.run {
                    statusBanner = (false, "已安装 \(item.name) v\(item.version)（已通过 SHA-256 安全校验）")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func installFromCustomUrl() {
        let trimmed = customInstallUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        busyPluginId = "__url__"
        statusBanner = nil
        Task {
            do {
                try await appState.installRemotePlugin(url: trimmed, sha256: nil)
                await MainActor.run {
                    customInstallUrl = ""
                    statusBanner = (false, "自定义插件安装成功，已自动加载到已安装列表")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func pickAndInstallLocalPlugin() {
        let panel = NSOpenPanel()
        panel.title = "选择本地插件目录或 .tar.gz / .zip 压缩包"
        panel.canChooseFiles = true
        panel.canChooseDirectories = true
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        busyPluginId = "__local__"
        statusBanner = nil
        Task {
            do {
                try await appState.installLocalPlugin(path: url.path)
                await MainActor.run {
                    statusBanner = (false, "已导入本地插件：\(url.lastPathComponent)")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func addSource() {
        let url = newSourceUrl.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !url.isEmpty else { return }
        let name = newSourceName.trimmingCharacters(in: .whitespacesAndNewlines)
        busyPluginId = "__source__"
        statusBanner = nil
        Task {
            do {
                try await appState.addPluginRegistrySource(name: name.isEmpty ? "自定义插件源" : name, url: url)
                await MainActor.run {
                    newSourceName = ""
                    newSourceUrl = ""
                    statusBanner = (false, "已添加自定义插件源并同步索引")
                    busyPluginId = nil
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                    busyPluginId = nil
                }
            }
        }
    }

    private func removeSource(_ url: String) {
        Task {
            do {
                try await appState.removePluginRegistrySource(url: url)
                await MainActor.run {
                    statusBanner = (false, "已移除插件源")
                }
            } catch {
                await MainActor.run {
                    statusBanner = (true, error.localizedDescription)
                }
            }
        }
    }
}
