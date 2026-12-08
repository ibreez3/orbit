import AppKit
import Combine
import SwiftUI

struct SessionTunnelView: View {
    let appState: AppState
    let serverId: String?
    let ownerSession: String?
    var showHeaderTitle: Bool = true

    @State private var rules: [OrbitBridge.TunnelRule] = []
    @State private var activeById: [String: OrbitBridge.TunnelRuntimeStatus] = [:]
    @State private var showCreateForm = false
    @State private var name = ""
    @State private var kind = "dynamic_socks5"
    @State private var bindPort = "1080"
    @State private var targetHost = "127.0.0.1"
    @State private var targetPort = "8080"
    @State private var followSession = true
    @State private var errorMessage: String?
    @State private var notice: String?

    private let refreshTimer = Timer.publish(every: 2, on: .main, in: .common).autoconnect()

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            HStack {
                if showHeaderTitle {
                    Text("SSH 隧道与 SOCKS5 代理")
                        .font(.system(size: 12, weight: .semibold))
                } else {
                    Text("支持 -L 本地 / -R 远程 / -D SOCKS5")
                        .font(.system(size: 11))
                        .foregroundStyle(.secondary)
                }
                Spacer()
                Button(action: { showCreateForm.toggle() }) {
                    Label(showCreateForm ? "收起" : "新建隧道", systemImage: showCreateForm ? "chevron.up" : "plus")
                        .font(.system(size: 11))
                }
                .buttonStyle(.bordered)
                .controlSize(.small)
            }

            if showCreateForm {
                createForm
            }

            if let errorMessage {
                Text(errorMessage)
                    .font(.system(size: 11))
                    .foregroundStyle(.red)
            }

            if let notice {
                Text(notice)
                    .font(.system(size: 11))
                    .foregroundStyle(.green)
            }

            if rules.isEmpty {
                VStack(spacing: 6) {
                    Text("当前服务器暂无保存的隧道规则")
                        .font(.system(size: 12))
                        .foregroundStyle(.secondary)
                    Text("支持本地转发 (-L)、远程转发 (-R) 与 SOCKS5 动态代理 (-D)")
                        .font(.system(size: 10))
                        .foregroundStyle(.tertiary)
                }
                .frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ScrollView {
                    VStack(spacing: 8) {
                        ForEach(rules) { rule in
                            ruleCard(rule)
                        }
                    }
                }
            }
        }
        .padding(12)
        .onAppear { reload() }
        .onReceive(refreshTimer) { _ in refreshActive() }
    }

    private var createForm: some View {
        VStack(alignment: .leading, spacing: 8) {
            Picker("类型", selection: $kind) {
                Text("SOCKS5 (-D)").tag("dynamic_socks5")
                Text("本地转发 (-L)").tag("local")
                Text("远程转发 (-R)").tag("remote")
            }
            .pickerStyle(.segmented)

            HStack(spacing: 8) {
                TextField("名称（如 内网代理）", text: $name)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 11))
                TextField("监听端口", text: $bindPort)
                    .textFieldStyle(.roundedBorder)
                    .font(.system(size: 11, design: .monospaced))
                    .frame(width: 80)
            }

            if kind != "dynamic_socks5" {
                HStack(spacing: 8) {
                    TextField("目标主机", text: $targetHost)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 11, design: .monospaced))
                    TextField("目标端口", text: $targetPort)
                        .textFieldStyle(.roundedBorder)
                        .font(.system(size: 11, design: .monospaced))
                        .frame(width: 80)
                }
            }

            HStack {
                Toggle("关闭当前标签页时自动停止", isOn: $followSession)
                    .font(.system(size: 11))
                Spacer()
                Button("保存规则") { createRule() }
                    .buttonStyle(.borderedProminent)
                    .controlSize(.small)
                    .disabled(serverId == nil)
            }
        }
        .padding(10)
        .background(Color(nsColor: .controlBackgroundColor))
        .cornerRadius(8)
    }

    @ViewBuilder
    private func ruleCard(_ rule: OrbitBridge.TunnelRule) -> some View {
        let runtime = activeById[rule.id]
        let isRunning = runtime != nil
        let port = runtime?.actualBindPort ?? rule.bindPort

        VStack(alignment: .leading, spacing: 6) {
            HStack(spacing: 6) {
                Circle()
                    .fill(isRunning ? Color.green : Color.gray.opacity(0.45))
                    .frame(width: 7, height: 7)
                Text(rule.name)
                    .font(.system(size: 12, weight: .medium))
                    .lineLimit(1)
                Text(kindBadge(rule.kind))
                    .font(.system(size: 9, weight: .semibold, design: .monospaced))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(Color.accentColor.opacity(0.14))
                    .foregroundStyle(Color.accentColor)
                    .cornerRadius(4)
                Spacer()
                Button(isRunning ? "停止" : "启动") {
                    if isRunning {
                        OrbitBridge.shared.stopTunnel(ruleId: rule.id)
                        refreshActive()
                    } else {
                        startRule(rule)
                    }
                }
                .controlSize(.small)
                Button(role: .destructive) {
                    deleteRule(rule)
                } label: {
                    Image(systemName: "trash")
                        .font(.system(size: 10))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.secondary)
            }

            Text(routeDescription(rule, actualPort: port))
                .font(.system(size: 10, design: .monospaced))
                .foregroundStyle(.secondary)

            HStack(spacing: 10) {
                if let runtime {
                    Text("连接 \(runtime.activeConnections)")
                    Text("↓ \(formatBytes(runtime.bytesIn))")
                    Text("↑ \(formatBytes(runtime.bytesOut))")
                } else {
                    Text(rule.lifecycle == "FollowSession" ? "跟随会话回收" : "手动管理")
                }
                Spacer()
                if rule.kind == "dynamic_socks5" {
                    Button("复制代理命令") {
                        copyText("export ALL_PROXY=socks5h://\(rule.bindHost):\(port)")
                    }
                    .font(.system(size: 10))
                    .buttonStyle(.link)
                } else if rule.kind == "local" {
                    Button("复制地址") {
                        copyText("\(rule.bindHost):\(port)")
                    }
                    .font(.system(size: 10))
                    .buttonStyle(.link)
                }
            }
            .font(.system(size: 10))
            .foregroundStyle(.secondary)

            if let err = runtime?.lastError, !err.isEmpty {
                Text(err)
                    .font(.system(size: 10))
                    .foregroundStyle(.orange)
                    .lineLimit(2)
            }
        }
        .padding(10)
        .background(Color(nsColor: .controlBackgroundColor).opacity(0.7))
        .cornerRadius(8)
    }

    private func kindBadge(_ kind: String) -> String {
        switch kind {
        case "dynamic_socks5": return "-D SOCKS5"
        case "remote": return "-R 远程"
        default: return "-L 本地"
        }
    }

    private func routeDescription(_ rule: OrbitBridge.TunnelRule, actualPort: UInt16) -> String {
        switch rule.kind {
        case "dynamic_socks5":
            return "socks5h://\(rule.bindHost):\(actualPort) (远端解析 DNS)"
        case "remote":
            return "远端 \(rule.bindHost):\(actualPort) → 本地 \(rule.targetHost):\(rule.targetPort)"
        default:
            return "本地 \(rule.bindHost):\(actualPort) → 远端 \(rule.targetHost):\(rule.targetPort)"
        }
    }

    private func formatBytes(_ bytes: UInt64) -> String {
        ByteCountFormatter.string(fromByteCount: Int64(bytes), countStyle: .binary)
    }

    private func copyText(_ text: String) {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(text, forType: .string)
        notice = "已复制：\(text)"
    }

    private func reload() {
        do {
            rules = try OrbitBridge.shared.listTunnelRules(serverId: serverId)
            refreshActive()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func refreshActive() {
        let active = OrbitBridge.shared.listActiveTunnels()
        activeById = Dictionary(uniqueKeysWithValues: active.map { ($0.id, $0) })
    }

    private func createRule() {
        guard let serverId else { return }
        let bPort = UInt16(bindPort.trimmingCharacters(in: .whitespaces)) ?? 0
        let tPort = UInt16(targetPort.trimmingCharacters(in: .whitespaces)) ?? 0
        let displayName = name.trimmingCharacters(in: .whitespaces).isEmpty
            ? (kind == "dynamic_socks5" ? "SOCKS5 :\(bPort)" : "\(kind) :\(bPort)")
            : name.trimmingCharacters(in: .whitespaces)
        let input = OrbitBridge.TunnelRuleInput(
            id: nil,
            name: displayName,
            serverId: serverId,
            kind: kind,
            bindHost: "127.0.0.1",
            bindPort: bPort,
            targetHost: kind == "dynamic_socks5" ? "" : targetHost.trimmingCharacters(in: .whitespaces),
            targetPort: kind == "dynamic_socks5" ? 0 : tPort,
            lifecycle: followSession ? "FollowSession" : "manual"
        )
        do {
            _ = try OrbitBridge.shared.saveTunnelRule(input)
            name = ""
            showCreateForm = false
            errorMessage = nil
            reload()
        } catch {
            errorMessage = error.localizedDescription
        }
    }

    private func startRule(_ rule: OrbitBridge.TunnelRule) {
        errorMessage = nil
        DispatchQueue.global(qos: .userInitiated).async {
            do {
                _ = try OrbitBridge.shared.startTunnel(ruleId: rule.id, ownerSession: ownerSession)
                DispatchQueue.main.async {
                    refreshActive()
                }
            } catch {
                DispatchQueue.main.async {
                    errorMessage = error.localizedDescription
                }
            }
        }
    }

    private func deleteRule(_ rule: OrbitBridge.TunnelRule) {
        do {
            try OrbitBridge.shared.deleteTunnelRule(id: rule.id)
            reload()
        } catch {
            errorMessage = error.localizedDescription
        }
    }
}
