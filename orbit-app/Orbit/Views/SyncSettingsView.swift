import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct SyncSettingsView: View {
    let appState: AppState

    @AppStorage("syncProvider") private var provider = "webdav"
    @AppStorage("syncEndpointUrl") private var endpointUrl = ""
    @AppStorage("syncRemotePath") private var remotePath = "sync-vault.orbsync"
    @AppStorage("syncUsername") private var username = ""
    @AppStorage("syncAccessKey") private var accessKey = ""
    @AppStorage("syncRegion") private var region = "us-east-1"
    @AppStorage("syncBucket") private var bucket = ""
    @AppStorage("syncAllowInsecureHttp") private var allowInsecureHttp = false
    @AppStorage("syncLastSuccessAt") private var lastSuccessAt = ""

    @State private var passwordOrSecret = ""
    @State private var syncPassphrase = ""
    @State private var backupPassphrase = ""
    @State private var busy = false
    @State private var statusMessage: String?
    @State private var errorMessage: String?
    @State private var warnings: [String] = []

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(alignment: .leading, spacing: 4) {
                    Text("加密备份与跨设备同步")
                        .font(.system(size: 16, weight: .semibold))
                    Text("使用独立同步主口令在本机通过 PBKDF2-HMAC-SHA256 + AES-256-GCM 端到端加密后传输。窗口布局、Agent 会话和本机主机指纹不会上传。")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }

                SettingsGroup("离线加密备份 (.hostwrenbak)") {
                    VStack(alignment: .leading, spacing: 10) {
                        SecureField("输入加密备份口令（不会保存到磁盘）", text: $backupPassphrase)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12))
                        HStack(spacing: 10) {
                            Button("导出加密备份…") { exportBackup() }
                                .disabled(busy || backupPassphrase.isEmpty)
                            Button("从加密备份恢复…") { importBackup() }
                                .disabled(busy || backupPassphrase.isEmpty)
                        }
                        Text("包含服务器、凭据组、目录标签、数据库连接、隧道规则与命令片段；恢复时按记录级时间戳与墓碑无损合并。")
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                    }
                }

                SettingsGroup("WebDAV / S3 跨设备同步") {
                    VStack(alignment: .leading, spacing: 10) {
                        Picker("存储类型", selection: $provider) {
                            Text("WebDAV").tag("webdav")
                            Text("S3 兼容存储").tag("s3")
                        }
                        .pickerStyle(.segmented)

                        TextField(provider == "webdav" ? "WebDAV 地址 (https://dav.example.com/orbit)" : "S3 Endpoint (https://s3.us-east-1.amazonaws.com)", text: $endpointUrl)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12))

                        TextField("远端文件名（默认 sync-vault.orbsync）", text: $remotePath)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12, design: .monospaced))

                        if provider == "webdav" {
                            TextField("用户名", text: $username)
                                .textFieldStyle(.roundedBorder)
                                .font(.system(size: 12))
                            SecureField("密码 / 应用专用密码", text: $passwordOrSecret)
                                .textFieldStyle(.roundedBorder)
                                .font(.system(size: 12))
                        } else {
                            HStack(spacing: 8) {
                                TextField("Region (us-east-1)", text: $region)
                                    .textFieldStyle(.roundedBorder)
                                    .font(.system(size: 12))
                                TextField("Bucket", text: $bucket)
                                    .textFieldStyle(.roundedBorder)
                                    .font(.system(size: 12))
                            }
                            TextField("Access Key ID", text: $accessKey)
                                .textFieldStyle(.roundedBorder)
                                .font(.system(size: 12))
                            SecureField("Secret Access Key", text: $passwordOrSecret)
                                .textFieldStyle(.roundedBorder)
                                .font(.system(size: 12))
                        }

                        SecureField("独立端到端同步口令 (ORBSYNC1)", text: $syncPassphrase)
                            .textFieldStyle(.roundedBorder)
                            .font(.system(size: 12))

                        Toggle("允许局域网 HTTP（数据仍在本机端到端加密后传输）", isOn: $allowInsecureHttp)
                            .font(.system(size: 11))

                        HStack(spacing: 12) {
                            Button(busy ? "正在同步…" : "立即同步") {
                                runSync()
                            }
                            .buttonStyle(.borderedProminent)
                            .disabled(busy || endpointUrl.trimmingCharacters(in: .whitespaces).isEmpty || syncPassphrase.isEmpty)

                            if !lastSuccessAt.isEmpty {
                                Text("上次同步：\(lastSuccessAt)")
                                    .font(.system(size: 10))
                                    .foregroundStyle(.secondary)
                            }
                        }
                    }
                }

                if let statusMessage {
                    Text(statusMessage)
                        .font(.system(size: 12, weight: .medium))
                        .foregroundStyle(.green)
                }

                if let errorMessage {
                    Text(errorMessage)
                        .font(.system(size: 12))
                        .foregroundStyle(.red)
                }

                if !warnings.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        ForEach(warnings, id: \.self) { item in
                            Label(item, systemImage: "exclamationmark.triangle")
                                .font(.system(size: 11))
                                .foregroundStyle(.orange)
                        }
                    }
                    .padding(8)
                    .background(Color.orange.opacity(0.08))
                    .cornerRadius(6)
                }
            }
            .padding(24)
        }
    }

    private func exportBackup() {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = "hostwren-vault.hostwrenbak"
        guard panel.runModal() == .OK, let url = panel.url else { return }
        busy = true
        errorMessage = nil
        statusMessage = nil
        warnings = []
        let pass = backupPassphrase
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let count = try OrbitBridge.shared.exportEncryptedBackup(path: url.path, passphrase: pass)
                DispatchQueue.main.async {
                    busy = false
                    statusMessage = "已导出加密备份（共 \(count) 项资产）：\(url.lastPathComponent)"
                }
            } catch {
                DispatchQueue.main.async {
                    busy = false
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func importBackup() {
        let panel = NSOpenPanel()
        panel.canChooseFiles = true
        panel.canChooseDirectories = false
        panel.allowsMultipleSelection = false
        guard panel.runModal() == .OK, let url = panel.url else { return }
        busy = true
        errorMessage = nil
        statusMessage = nil
        warnings = []
        let pass = backupPassphrase
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                let report = try OrbitBridge.shared.importEncryptedBackup(path: url.path, passphrase: pass)
                DispatchQueue.main.async {
                    busy = false
                    appState.loadServers()
                    appState.loadDatabaseConnections()
                    warnings = report.warnings
                    statusMessage = "恢复合并完成：应用更新 \(report.appliedUpserts) 项，应用删除 \(report.appliedDeletes) 项。"
                }
            } catch {
                DispatchQueue.main.async {
                    busy = false
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func runSync() {
        busy = true
        errorMessage = nil
        statusMessage = nil
        warnings = []
        let cfg = OrbitBridge.SyncEndpointConfig(
            provider: provider,
            endpointUrl: endpointUrl.trimmingCharacters(in: .whitespacesAndNewlines),
            remotePath: remotePath.trimmingCharacters(in: .whitespacesAndNewlines),
            username: username,
            passwordOrSecret: passwordOrSecret,
            accessKey: accessKey,
            region: region,
            bucket: bucket,
            allowInsecureHttp: allowInsecureHttp
        )
        let pass = syncPassphrase
        Task {
            do {
                let res = try await OrbitBridge.shared.runRemoteSync(config: cfg, passphrase: pass)
                await MainActor.run {
                    busy = false
                    appState.loadServers()
                    appState.loadDatabaseConnections()
                    warnings = res.report.warnings
                    lastSuccessAt = ISO8601DateFormatter().string(from: Date())
                    statusMessage = "同步完成：拉取更新 \(res.report.appliedUpserts) 项，删除 \(res.report.appliedDeletes) 项，\(res.pushed ? "已推送本地变更" : "远端已是最新")。"
                }
            } catch {
                await MainActor.run {
                    busy = false
                    errorMessage = error.localizedDescription
                }
            }
        }
    }
}
