import AgentKit
import AppKit
import SwiftUI

final class AgentApprovalController: NSObject, AgentApprovalPresenting {
    static let shared = AgentApprovalController()

    private enum Kind {
        case admission(AgentAdmissionRequest)
        case write(AgentWriteRequest)
    }

    private struct Pending {
        let id: String
        let kind: Kind
        let continuation: CheckedContinuation<Bool, Never>
    }

    private var queue: [Pending] = []
    private var active: Pending?
    private var panel: NSPanel?
    private var timeoutWorkItem: DispatchWorkItem?
    private var attentionRequestId: Int?

    static func configurePanel(_ panel: NSPanel, title: String) {
        panel.title = title
        panel.styleMask = [.titled]
        panel.isReleasedWhenClosed = false
        panel.isFloatingPanel = true
        panel.hidesOnDeactivate = false
        panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
    }

    func requestAdmission(_ request: AgentAdmissionRequest) async -> Bool {
        await enqueue(requestId: request.requestId, kind: .admission(request))
    }

    func requestWrite(_ request: AgentWriteRequest) async -> Bool {
        await enqueue(requestId: request.requestId, kind: .write(request))
    }

    private func enqueue(requestId: String, kind: Kind) async -> Bool {
        await withCheckedContinuation { continuation in
            DispatchQueue.main.async {
                self.queue.append(Pending(id: requestId, kind: kind, continuation: continuation))
                self.showNextIfNeeded()
            }
        }
    }

    private func showNextIfNeeded() {
        guard active == nil, !queue.isEmpty else { return }
        let pending = queue.removeFirst()
        active = pending

        let view: AgentApprovalView
        let title: String
        let message: String
        let details: String
        let allowTitle: String

        switch pending.kind {
        case .admission(let request):
            title = "AI Agent 请求接入 Hostwren"
            message = "允许 \(request.agentName) 访问已开放的服务器并只读查询已开放的数据库？"
            details = """
            Agent: \(request.agentName)
            Client: \(request.clientVersion.isEmpty ? "unknown" : request.clientVersion)
            Parent: \(request.parentPath.isEmpty ? "unknown" : request.parentPath) [\(request.parentPid)]
            """
            allowTitle = "允许"
        case .write(let request):
            if request.highRisk {
                title = "AI 请求高危操作（逐次审批）"
                message = "允许 \(request.agentName) 在 \(request.targetLabel ?? request.serverName) 上执行这一次高危操作？不会记住会话免批。"
                details = """
                Agent: \(request.agentName)
                Target: \(request.targetLabel ?? request.serverName) (\(request.serverId))
                Action:
                \(request.command)
                """
                allowTitle = "仅允许本次执行"
            } else {
                title = "AI 请求写权限"
                message = "允许本会话在 \(request.targetLabel ?? request.serverName) 上的写操作？"
                details = """
                Agent: \(request.agentName)
                Target: \(request.targetLabel ?? request.serverName) (\(request.serverId))
                Command:
                \(request.command)
                """
                allowTitle = "允许本会话写操作"
            }
        }

        view = AgentApprovalView(
            title: title,
            message: message,
            details: details,
            allowTitle: allowTitle,
            onAllow: { [weak self] in self?.resolve(true) },
            onDeny: { [weak self] in self?.resolve(false) }
        )

        let panel = NSPanel(contentViewController: NSHostingController(rootView: view))
        Self.configurePanel(panel, title: title)
        panel.centerOverMainWindow()
        self.panel = panel

        let workItem = DispatchWorkItem { [weak self] in
            self?.resolve(false)
        }
        timeoutWorkItem = workItem
        DispatchQueue.main.asyncAfter(deadline: .now() + 120, execute: workItem)

        NSApp.unhide(nil)
        attentionRequestId = NSApp.requestUserAttention(.criticalRequest)
        NSApp.activate(ignoringOtherApps: true)
        panel.orderFrontRegardless()
        panel.makeKeyAndOrderFront(nil)
    }

    private func resolve(_ allowed: Bool) {
        guard let pending = active else { return }
        active = nil
        timeoutWorkItem?.cancel()
        timeoutWorkItem = nil
        if let attentionRequestId {
            NSApp.cancelUserAttentionRequest(attentionRequestId)
            self.attentionRequestId = nil
        }
        panel?.close()
        panel = nil
        pending.continuation.resume(returning: allowed)
        showNextIfNeeded()
    }
}
