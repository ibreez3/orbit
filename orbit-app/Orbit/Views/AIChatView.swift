import AgentKit
import AppKit
import SwiftUI

struct AIChatView: View {
    @EnvironmentObject var aiState: AIState
    @EnvironmentObject var tabState: TabState
    @Environment(\.orbitThemeChrome) private var chrome
    let appState: AppState
    @StateObject private var service = OpenAIService()
    @State private var inputText: String = ""
    @State private var scrollProxy: ScrollViewProxy? = nil
    @State private var showSessionPicker: Bool = false
    @State private var attachTerminalContext: Bool = true
    @State private var agentIteration: Int = 0
    @State private var activeTurnMessageId: String? = nil
    @State private var activeCommandTask: Task<Void, Never>? = nil
    @State private var activeRunningJobId: String? = nil
    @State private var pendingCommandStepContext: (messageId: String, stepId: String, pending: PendingAICommand)? = nil
    @State private var statusLine: String = ""

    private var isAgentBusy: Bool {
        service.isLoading || activeCommandTask != nil
    }

    private var activeContextBadge: (title: String, detail: String?, connected: Bool, isDatabase: Bool) {
        let ctx = appState.activeSessionContext
        if ctx.kind == .database {
            return (ctx.serverName ?? "数据库", "SQL 辅助模式", true, true)
        }
        if let tabId = tabState.activeTabId,
           let tab = tabState.tabs.first(where: { $0.id == tabId }) {
            let connected = (tab.focusedChannelId ?? tab.sessionId) != nil
            switch tab.connectionTarget {
            case .saved:
                return (ctx.serverName ?? tab.title, ctx.host, connected, false)
            case .temporary:
                return (ctx.serverName ?? tab.title, ctx.host, connected, false)
            case .local:
                return ("本地终端", "Local Shell", connected, false)
            }
        }
        return ("未连接终端", nil, false, false)
    }

    private var canRunShellCommands: Bool {
        let ctx = appState.activeSessionContext
        return ctx.kind != .database && ctx.sessionId != nil
    }

    var body: some View {
        HStack(spacing: 0) {
            Rectangle()
                .fill(Color.primary.opacity(0.0))
                .frame(width: 6)
                .contentShape(Rectangle())
                .onHover { hovering in
                    if hovering {
                        NSCursor.resizeLeftRight.set()
                    } else {
                        NSCursor.arrow.set()
                    }
                }
                .gesture(
                    DragGesture()
                        .onChanged { value in
                            let newWidth = aiState.aiPanelWidth - value.translation.width
                            aiState.aiPanelWidth = min(760, max(300, newWidth))
                        }
                        .onEnded { _ in
                            appState.saveAIPanelWidth(aiState.aiPanelWidth)
                        }
                )

            VStack(spacing: 0) {
                headerBar
                Divider()

                if aiState.aiConfig.apiKey.isEmpty && !isLocalEndpoint(aiState.aiConfig.endpoint) {
                    unconfiguredView
                } else {
                    if showSessionPicker {
                        SessionPickerView(
                            appState: appState,
                            onNewSession: {
                                stopAgentRun()
                                appState.createNewAISessionForCurrentTab()
                                showSessionPicker = false
                            },
                            onSelect: { session in
                                stopAgentRun()
                                guard let tabId = appState.activeTabId else { return }
                                aiState.activeAISessionId[tabId] = session.id
                                showSessionPicker = false
                            },
                            onDismiss: { showSessionPicker = false }
                        )
                        Divider()
                    }

                    messagesScrollView
                    Divider()
                    composerBar
                }
            }
            .frame(width: aiState.aiPanelWidth)
            .background(chrome.sidebarBg)
        }
        .onReceive(NotificationCenter.default.publisher(for: .askAI)) { notification in
            guard !isAgentBusy,
                  let question = notification.userInfo?["question"] as? String,
                  !question.isEmpty else { return }
            sendMessage(text: question)
        }
        .onAppear {
            let serverId = appState.currentServerId
            appState.loadAISessions(serverId: serverId)
            let tabId = appState.activeTabId ?? "_standalone_tab_"
            _ = appState.ensureSession(tabId: tabId, serverId: serverId)
        }
        .onDisappear {
            stopAgentRun()
        }
    }

    private var headerBar: some View {
        let badge = activeContextBadge
        return HStack(spacing: 8) {
            HStack(spacing: 6) {
                ZStack {
                    RoundedRectangle(cornerRadius: 6)
                        .fill(Color.accentColor.opacity(0.14))
                        .frame(width: 22, height: 22)
                    Image(systemName: "sparkles")
                        .font(.system(size: 11, weight: .semibold))
                        .foregroundStyle(Color.accentColor)
                }

                VStack(alignment: .leading, spacing: 1) {
                    HStack(spacing: 5) {
                        Text("AI Agent")
                            .font(.system(size: 12.5, weight: .semibold))
                            .foregroundStyle(.primary)
                        HStack(spacing: 4) {
                            Circle()
                                .fill(badge.connected ? Color.green : Color.secondary.opacity(0.45))
                                .frame(width: 6, height: 6)
                            Text(badge.title)
                                .font(.system(size: 10.5, weight: .medium))
                                .foregroundStyle(.secondary)
                                .lineLimit(1)
                        }
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.primary.opacity(0.055))
                        .clipShape(Capsule())
                    }
                    if !appState.currentSessionTitle().isEmpty {
                        Text(appState.currentSessionTitle())
                            .font(.system(size: 10))
                            .foregroundStyle(.tertiary)
                            .lineLimit(1)
                    }
                }
            }

            Spacer(minLength: 4)

            HStack(spacing: 2) {
                headerIconButton(
                    systemName: "plus.bubble",
                    help: "新建对话",
                    disabled: isAgentBusy
                ) {
                    appState.createNewAISessionForCurrentTab()
                    showSessionPicker = false
                }

                headerIconButton(
                    systemName: "clock.arrow.circlepath",
                    help: "历史会话",
                    isActive: showSessionPicker
                ) {
                    showSessionPicker.toggle()
                }

                headerIconButton(
                    systemName: "trash",
                    help: "清空当前会话",
                    disabled: appState.currentMessages.isEmpty || isAgentBusy
                ) {
                    appState.clearCurrentSessionMessages()
                }

                headerIconButton(
                    systemName: "gearshape",
                    help: "AI 模型与权限设置"
                ) {
                    SettingsWindowController.shared.open(with: appState)
                }

                headerIconButton(
                    systemName: "xmark",
                    help: "关闭 AI 面板"
                ) {
                    appState.toggleAIPanel()
                }
            }
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    private func headerIconButton(
        systemName: String,
        help: String,
        disabled: Bool = false,
        isActive: Bool = false,
        action: @escaping () -> Void
    ) -> some View {
        Button(action: action) {
            Image(systemName: systemName)
                .font(.system(size: 11.5, weight: .medium))
                .foregroundStyle(isActive ? Color.accentColor : Color.secondary)
                .frame(width: 24, height: 24)
                .background(isActive ? Color.accentColor.opacity(0.12) : Color.clear)
                .clipShape(RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
        .disabled(disabled)
        .opacity(disabled ? 0.4 : 1)
        .help(help)
    }

    private var unconfiguredView: some View {
        VStack(spacing: 10) {
            Spacer()
            ZStack {
                Circle()
                    .fill(Color.accentColor.opacity(0.12))
                    .frame(width: 48, height: 48)
                Image(systemName: "sparkles")
                    .font(.system(size: 20, weight: .semibold))
                    .foregroundStyle(Color.accentColor)
            }
            Text("配置 AI Agent")
                .font(.system(size: 14, weight: .semibold))
            Text("接入 OpenAI、DeepSeek、Qwen 或本地 Ollama 后即可在终端中自动排障与执行诊断命令。")
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
                .multilineTextAlignment(.center)
                .padding(.horizontal, 24)
            Button {
                SettingsWindowController.shared.open(with: appState)
            } label: {
                Label("打开 AI 设置", systemImage: "gearshape")
                    .font(.system(size: 12, weight: .medium))
                    .padding(.horizontal, 14)
                    .padding(.vertical, 7)
                    .background(Color.accentColor)
                    .foregroundStyle(.white)
                    .clipShape(RoundedRectangle(cornerRadius: 7))
            }
            .buttonStyle(.plain)
            .padding(.top, 4)
            Spacer()
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }

    private var messagesScrollView: some View {
        ScrollViewReader { scrollView in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 12) {
                    if appState.currentMessages.isEmpty && !isAgentBusy {
                        emptyStateView
                    }

                    ForEach(appState.currentMessages) { message in
                        let isActiveTurn = message.id == activeTurnMessageId
                        AIAgentMessageRow(
                            message: message,
                            isActiveStreamingTurn: isActiveTurn && service.isLoading,
                            liveStreamingText: isActiveTurn ? service.streamingText : "",
                            liveStreamingReasoning: isActiveTurn ? service.streamingReasoning : "",
                            liveStatusLine: isActiveTurn ? statusLine : "",
                            canRunShellCommands: canRunShellCommands,
                            onInsertCommand: { cmd in insertCommandToTerminal(cmd) },
                            onRunSuggestedCommand: { cmd in triggerManualCommand(cmd) },
                            onApproveStep: { stepId, editedCommand in
                                approvePendingStep(messageId: message.id, stepId: stepId, editedCommand: editedCommand)
                            },
                            onRejectStep: { stepId in
                                rejectPendingStep(messageId: message.id, stepId: stepId)
                            },
                            onCancelRunningStep: { stepId in
                                cancelRunningStep(messageId: message.id, stepId: stepId)
                            }
                        )
                        .id(message.id)
                    }

                    Color.clear
                        .frame(height: 1)
                        .id("_ai_bottom_anchor_")
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 10)
            }
            .onAppear { scrollProxy = scrollView }
            .onChange(of: appState.currentMessages.count) { _ in
                scrollToBottom(animated: true)
            }
            .onChange(of: service.streamingText.count) { _ in
                scrollToBottom(animated: false)
            }
            .onChange(of: statusLine) { _ in
                scrollToBottom(animated: false)
            }
        }
    }

    private var emptyStateView: some View {
        let isDB = activeContextBadge.isDatabase
        let prompts: [(icon: String, title: String, prompt: String)] = isDB ? [
            ("bolt.horizontal", "优化当前 SQL", "请分析当前 SQL 的性能瓶颈和索引使用情况，给出优化建议。"),
            ("tablecells", "解释表结构与关联", "请结合当前数据库上下文解释表结构与常见查询写法。"),
            ("exclamationmark.shield", "排查 SQL 风险", "请检查当前 SQL 是否存在锁表、全表扫描或误删风险。")
        ] : [
            ("gauge.with.dots.needle.67percent", "排查负载与性能瓶颈", "帮我全面检查当前主机的 CPU、负载、内存、磁盘 IO 与 Top 进程，定位压力来源并给出结论。"),
            ("internaldrive", "检查磁盘空间与大文件", "检查当前主机各分区磁盘使用率、inode 使用率，并找出占用最大的目录。"),
            ("network", "分析端口监听与异常进程", "列出当前所有监听端口及对应进程，排查是否有异常连接或僵尸进程。"),
            ("doc.text.magnifyingglass", "排查最近系统错误日志", "检查最近的系统日志和内核告警（dmesg / journalctl），汇总关键报错原因。")
        ]

        return VStack(alignment: .leading, spacing: 14) {
            VStack(alignment: .leading, spacing: 5) {
                Text(isDB ? "数据库 SQL 智能助手" : "终端运维 Agent 已就绪")
                    .font(.system(size: 14, weight: .semibold))
                Text(isDB ? "可分析当前 SQL、解释查询计划并给出安全改写建议。" : "自动采集只读指标、分析根因并给出可执行处置方案，命令结果独立隔离不污染终端。")
                    .font(.system(size: 11.5))
                    .foregroundStyle(.secondary)
                    .lineSpacing(2.5)
            }

            VStack(alignment: .leading, spacing: 6) {
                Text("快捷诊断")
                    .font(.system(size: 10.5, weight: .semibold))
                    .foregroundStyle(.tertiary)
                ForEach(prompts, id: \.title) { item in
                    Button {
                        sendMessage(text: item.prompt)
                    } label: {
                        HStack(spacing: 8) {
                            Image(systemName: item.icon)
                                .font(.system(size: 12))
                                .foregroundStyle(Color.accentColor)
                                .frame(width: 20)
                            Text(item.title)
                                .font(.system(size: 12, weight: .medium))
                                .foregroundStyle(.primary)
                            Spacer()
                            Image(systemName: "arrow.up.right")
                                .font(.system(size: 10))
                                .foregroundStyle(.tertiary)
                        }
                        .padding(.horizontal, 10)
                        .padding(.vertical, 8)
                        .background(Color.primary.opacity(0.045))
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(
                            RoundedRectangle(cornerRadius: 8)
                                .stroke(Color.primary.opacity(0.07), lineWidth: 1)
                        )
                    }
                    .buttonStyle(.plain)
                }
            }

            HStack(spacing: 6) {
                Image(systemName: aiState.aiConfig.executionPolicy.iconName)
                    .font(.system(size: 11))
                    .foregroundStyle(policyColor(aiState.aiConfig.executionPolicy))
                Text("当前权限：\(aiState.aiConfig.executionPolicy.label) — \(aiState.aiConfig.executionPolicy.shortDescription)")
                    .font(.system(size: 10.5))
                    .foregroundStyle(.secondary)
            }
            .padding(.top, 2)
        }
        .padding(.vertical, 12)
        .padding(.horizontal, 4)
    }

    private var composerBar: some View {
        let policy = aiState.aiConfig.executionPolicy
        return VStack(spacing: 8) {
            if policy == .fullAuto {
                HStack(spacing: 6) {
                    Image(systemName: "bolt.fill")
                        .font(.system(size: 10))
                    Text("完全执行模式已开启：AI 规划的所有命令将自动连续执行")
                        .font(.system(size: 10.5, weight: .medium))
                        .lineLimit(1)
                    Spacer()
                }
                .foregroundStyle(.orange)
                .padding(.horizontal, 9)
                .padding(.vertical, 5)
                .background(Color.orange.opacity(0.11))
                .clipShape(RoundedRectangle(cornerRadius: 6))
            }

            VStack(spacing: 8) {
                TextField("描述你的排障目标或需求... (Enter 发送, /new 新建)", text: $inputText, axis: .vertical)
                    .textFieldStyle(.plain)
                    .font(.system(size: 12.5))
                    .lineLimit(1...5)
                    .onSubmit {
                        if !isAgentBusy {
                            sendMessage()
                        }
                    }

                HStack(spacing: 6) {
                    Menu {
                        ForEach(AIExecutionPolicy.allCases) { mode in
                            Button {
                                aiState.aiConfig.executionPolicy = mode
                                appState.saveAIConfig()
                            } label: {
                                HStack {
                                    Image(systemName: mode.iconName)
                                    Text("\(mode.label) · \(mode.shortDescription)")
                                }
                            }
                        }
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: policy.iconName)
                                .font(.system(size: 10.5, weight: .semibold))
                            Text(policy.label)
                                .font(.system(size: 11, weight: .medium))
                            Image(systemName: "chevron.down")
                                .font(.system(size: 8.5, weight: .semibold))
                        }
                        .foregroundStyle(policyColor(policy))
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(policyColor(policy).opacity(0.12))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .menuStyle(.borderlessButton)
                    .fixedSize()
                    .help(policy.shortDescription)

                    Button {
                        attachTerminalContext.toggle()
                    } label: {
                        HStack(spacing: 4) {
                            Image(systemName: attachTerminalContext ? "terminal.fill" : "terminal")
                                .font(.system(size: 10.5))
                            Text("终端上下文")
                                .font(.system(size: 10.5, weight: .medium))
                        }
                        .foregroundStyle(attachTerminalContext ? Color.accentColor : Color.secondary)
                        .padding(.horizontal, 7)
                        .padding(.vertical, 4)
                        .background(attachTerminalContext ? Color.accentColor.opacity(0.1) : Color.primary.opacity(0.05))
                        .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)
                    .help("首轮提问时附带最近终端屏幕输出")

                    Spacer(minLength: 4)

                    if !aiState.aiConfig.model.isEmpty {
                        Button {
                            SettingsWindowController.shared.open(with: appState)
                        } label: {
                            Text(aiState.aiConfig.model)
                                .font(.system(size: 10.5, design: .monospaced))
                                .foregroundStyle(.tertiary)
                                .lineLimit(1)
                        }
                        .buttonStyle(.plain)
                        .help("点击修改模型配置")
                    }

                    if isAgentBusy {
                        Button(action: stopAgentRun) {
                            HStack(spacing: 4) {
                                Image(systemName: "stop.fill")
                                    .font(.system(size: 9.5))
                                Text("停止")
                                    .font(.system(size: 11, weight: .semibold))
                            }
                            .foregroundStyle(.white)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 5)
                            .background(Color.red)
                            .clipShape(RoundedRectangle(cornerRadius: 7))
                        }
                        .buttonStyle(.plain)
                    } else {
                        Button(action: { sendMessage() }) {
                            Image(systemName: "arrow.up")
                                .font(.system(size: 12, weight: .bold))
                                .foregroundStyle(.white)
                                .frame(width: 26, height: 26)
                                .background(
                                    inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                                        ? Color.secondary.opacity(0.35)
                                        : Color.accentColor
                                )
                                .clipShape(RoundedRectangle(cornerRadius: 7))
                        }
                        .buttonStyle(.plain)
                        .disabled(inputText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    }
                }
            }
            .padding(10)
            .background(chrome.inputBg)
            .clipShape(RoundedRectangle(cornerRadius: 10))
            .overlay(
                RoundedRectangle(cornerRadius: 10)
                    .stroke(Color.primary.opacity(0.12), lineWidth: 1)
            )
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 10)
    }

    private func policyColor(_ policy: AIExecutionPolicy) -> Color {
        switch policy {
        case .askEveryTime: return .blue
        case .autoApproveSafe: return .green
        case .fullAuto: return .orange
        }
    }

    private func isLocalEndpoint(_ endpoint: String) -> Bool {
        let lower = endpoint.lowercased()
        return lower.contains("localhost") || lower.contains("127.0.0.1") || lower.contains("0.0.0.0")
    }

    private func scrollToBottom(animated: Bool) {
        guard let proxy = scrollProxy else { return }
        if animated {
            withAnimation(.easeOut(duration: 0.18)) {
                proxy.scrollTo("_ai_bottom_anchor_", anchor: .bottom)
            }
        } else {
            proxy.scrollTo("_ai_bottom_anchor_", anchor: .bottom)
        }
    }

    private func sendMessage(text: String? = nil) {
        let questionText: String
        if let text {
            questionText = text.trimmingCharacters(in: .whitespacesAndNewlines)
        } else {
            let trimmed = inputText.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmed.isEmpty else { return }
            questionText = trimmed
            inputText = ""
        }
        guard !questionText.isEmpty else { return }

        if questionText.hasPrefix("/") {
            let result = appState.handleSlashCommand(questionText)
            switch result {
            case .handled(let msg):
                let sysMsg = AIChatMessage(id: UUID().uuidString, role: "system", content: msg, timestamp: Date())
                appState.addMessageToCurrentSession(sysMsg)
                if questionText == "/sessions" {
                    showSessionPicker = true
                }
            case .switchSession:
                showSessionPicker = false
            case .ignore:
                startNewAgentTurn(with: questionText)
            }
            return
        }

        startNewAgentTurn(with: questionText)
    }

    private func startNewAgentTurn(with questionText: String) {
        stopAgentRun()

        let userMsg = AIChatMessage(
            id: UUID().uuidString,
            role: "user",
            content: questionText,
            timestamp: Date()
        )
        appState.addMessageToCurrentSession(userMsg)

        let turnId = UUID().uuidString
        let turnMsg = AIChatMessage(
            id: turnId,
            role: "assistant",
            content: "",
            timestamp: Date(),
            reasoning: nil,
            steps: []
        )
        appState.addMessageToCurrentSession(turnMsg, shouldSave: false)
        activeTurnMessageId = turnId
        agentIteration = 0
        continueAgentLoop()
    }

    private func stopAgentRun() {
        service.cancelAgent()
        if let jobId = activeRunningJobId {
            activeRunningJobId = nil
            Task {
                try? await OrbitBridge.shared.agentJobCancel(jobId: jobId)
            }
        }
        activeCommandTask?.cancel()
        activeCommandTask = nil

        if let turnId = activeTurnMessageId {
            let partial = service.streamingText.trimmingCharacters(in: .whitespacesAndNewlines)
            let partialReasoning = service.streamingReasoning.trimmingCharacters(in: .whitespacesAndNewlines)
            if !partial.isEmpty || !partialReasoning.isEmpty {
                mutateTurnMessage(id: turnId, shouldSave: true) { msg in
                    if !partialReasoning.isEmpty {
                        msg.reasoning = [msg.reasoning, partialReasoning].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n\n")
                    }
                    if !partial.isEmpty {
                        var steps = msg.steps ?? []
                        steps.append(.text(id: UUID().uuidString, content: partial))
                        msg.steps = steps
                        msg.content = msg.plainSummaryText
                    }
                }
            }
        }
        service.streamingText = ""
        service.streamingReasoning = ""
        statusLine = ""
    }

    private func continueAgentLoop() {
        guard let turnId = activeTurnMessageId else { return }
        let maxIterations = 10
        guard agentIteration < maxIterations else {
            mutateTurnMessage(id: turnId, shouldSave: true) { msg in
                var steps = msg.steps ?? []
                steps.append(.text(id: UUID().uuidString, content: "> 已达到单轮最大自动执行步数（\(maxIterations) 步），你可以继续提问或手动运行命令。"))
                msg.steps = steps
                msg.content = msg.plainSummaryText
            }
            statusLine = ""
            activeTurnMessageId = nil
            return
        }

        let sessionContext = appState.activeSessionContext
        let shouldIncludeScreen = agentIteration == 0 && attachTerminalContext
        let contextText = shouldIncludeScreen ? collectAIContext(for: sessionContext) : ""
        let canExec = sessionContext.kind != .database && sessionContext.sessionId != nil
        let systemPrompt = buildSystemPrompt(
            context: contextText,
            agentMode: canExec,
            sessionContext: sessionContext,
            policy: aiState.aiConfig.executionPolicy,
            isFollowUpStep: agentIteration > 0
        )

        service.streamingText = ""
        service.streamingReasoning = ""
        statusLine = agentIteration == 0 ? "正在思考..." : "正在分析命令结果..."

        service.runAgent(
            messages: appState.currentMessages,
            systemPrompt: systemPrompt,
            config: aiState.aiConfig,
            onToken: { token in
                self.service.streamingText += token
                self.statusLine = ""
            },
            onReasoningToken: { token in
                self.service.streamingReasoning += token
                if self.service.streamingText.isEmpty {
                    self.statusLine = "深度思考中..."
                }
            },
            onCommands: { prose, reasoning, commands in
                self.service.streamingText = ""
                self.service.streamingReasoning = ""
                self.statusLine = ""
                self.commitProseAndReasoning(turnId: turnId, prose: prose, reasoning: reasoning)
                self.handleProposedCommands(turnId: turnId, commands: commands)
            },
            onComplete: { result in
                self.service.streamingText = ""
                self.service.streamingReasoning = ""
                self.statusLine = ""
                switch result {
                case .success(let output):
                    self.commitProseAndReasoning(turnId: turnId, prose: output.content, reasoning: output.reasoning)
                    self.appState.saveAISessions(serverId: self.appState.currentServerId)
                    self.activeTurnMessageId = nil
                case .failure(let error):
                    self.mutateTurnMessage(id: turnId, shouldSave: true) { msg in
                        var steps = msg.steps ?? []
                        steps.append(.text(id: UUID().uuidString, content: "> 请求失败：\(error.localizedDescription)"))
                        msg.steps = steps
                        msg.content = msg.plainSummaryText
                    }
                    self.activeTurnMessageId = nil
                }
            }
        )
    }

    private func commitProseAndReasoning(turnId: String, prose: String, reasoning: String) {
        let cleanProse = prose.trimmingCharacters(in: .whitespacesAndNewlines)
        let cleanReasoning = reasoning.trimmingCharacters(in: .whitespacesAndNewlines)
        mutateTurnMessage(id: turnId, shouldSave: false) { msg in
            if !cleanReasoning.isEmpty {
                msg.reasoning = [msg.reasoning, cleanReasoning].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: "\n\n")
            }
            if !cleanProse.isEmpty {
                var steps = msg.steps ?? []
                steps.append(.text(id: UUID().uuidString, content: cleanProse))
                msg.steps = steps
                msg.content = msg.plainSummaryText
            }
        }
    }

    private func handleProposedCommands(turnId: String, commands: [String]) {
        guard let firstRaw = commands.first else {
            agentIteration += 1
            continueAgentLoop()
            return
        }
        let command = AppState.CommandSafety.stripCommentsAndEmptyLines(firstRaw)
        guard !command.isEmpty else {
            agentIteration += 1
            continueAgentLoop()
            return
        }

        guard let pending = buildPendingContext(for: command) else {
            mutateTurnMessage(id: turnId, shouldSave: true) { msg in
                var steps = msg.steps ?? []
                steps.append(.text(id: UUID().uuidString, content: "> 无法执行命令：当前没有活跃的终端会话。"))
                msg.steps = steps
                msg.content = msg.plainSummaryText
            }
            activeTurnMessageId = nil
            return
        }

        let classification = AppState.CommandSafety.classify(command: command)
        let policy = aiState.aiConfig.executionPolicy
        let shouldAutoRun: Bool
        switch policy {
        case .askEveryTime:
            shouldAutoRun = false
        case .autoApproveSafe:
            shouldAutoRun = classification.isSafeReadOnly
        case .fullAuto:
            shouldAutoRun = true
        }

        let stepId = UUID().uuidString
        let step = AIAgentCommandStep(
            id: stepId,
            command: command,
            status: shouldAutoRun ? .running : .pending,
            isHighRisk: classification.isHighRisk,
            riskReason: classification.reason,
            autoApproved: shouldAutoRun,
            serverName: pending.serverName,
            host: pending.host
        )

        mutateTurnMessage(id: turnId, shouldSave: true) { msg in
            var steps = msg.steps ?? []
            steps.append(.command(step))
            msg.steps = steps
            msg.content = msg.plainSummaryText
        }

        if shouldAutoRun {
            appState.appendAuditEvent(
                category: .aiAction,
                action: "command_auto_approved",
                target: command,
                result: .authorized,
                summary: "AI 命令按「\(policy.label)」策略自动执行"
            )
            executeStepCommand(turnId: turnId, stepId: stepId, command: command, pending: pending, autoContinue: true)
        } else {
            aiState.aiPendingConfirmation = pending
            pendingCommandStepContext = (turnId, stepId, pending)
            appState.appendAuditEvent(
                category: .aiAction,
                action: "command_confirmation",
                target: command,
                result: .requested,
                summary: "AI 请求执行命令，等待用户确认"
            )
        }
    }

    private func triggerManualCommand(_ rawCommand: String) {
        let command = AppState.CommandSafety.stripCommentsAndEmptyLines(rawCommand)
        guard !command.isEmpty, !isAgentBusy else { return }
        guard let pending = buildPendingContext(for: command) else { return }

        let classification = AppState.CommandSafety.classify(command: command)
        let policy = aiState.aiConfig.executionPolicy
        let shouldAutoRun: Bool
        switch policy {
        case .askEveryTime:
            shouldAutoRun = false
        case .autoApproveSafe:
            shouldAutoRun = classification.isSafeReadOnly
        case .fullAuto:
            shouldAutoRun = true
        }

        let turnId: String
        if let last = appState.currentMessages.last, last.role == "assistant" {
            turnId = last.id
        } else {
            turnId = UUID().uuidString
            let turnMsg = AIChatMessage(id: turnId, role: "assistant", content: "", timestamp: Date(), steps: [])
            appState.addMessageToCurrentSession(turnMsg, shouldSave: false)
        }
        activeTurnMessageId = turnId
        agentIteration = 0

        let stepId = UUID().uuidString
        let step = AIAgentCommandStep(
            id: stepId,
            command: command,
            status: shouldAutoRun ? .running : .pending,
            isHighRisk: classification.isHighRisk,
            riskReason: classification.reason,
            autoApproved: shouldAutoRun,
            serverName: pending.serverName,
            host: pending.host
        )
        mutateTurnMessage(id: turnId, shouldSave: true) { msg in
            var steps = msg.steps ?? []
            steps.append(.command(step))
            msg.steps = steps
            msg.content = msg.plainSummaryText
        }

        if shouldAutoRun {
            executeStepCommand(turnId: turnId, stepId: stepId, command: command, pending: pending, autoContinue: true)
        } else {
            aiState.aiPendingConfirmation = pending
            pendingCommandStepContext = (turnId, stepId, pending)
        }
    }

    private func approvePendingStep(messageId: String, stepId: String, editedCommand: String) {
        let command = AppState.CommandSafety.stripCommentsAndEmptyLines(editedCommand)
        guard !command.isEmpty else { return }

        let pending: PendingAICommand
        if let ctx = pendingCommandStepContext, ctx.messageId == messageId, ctx.stepId == stepId {
            var updated = ctx.pending
            updated.command = command
            pending = updated
        } else if let fresh = buildPendingContext(for: command) {
            pending = fresh
        } else {
            return
        }

        aiState.aiPendingConfirmation = nil
        pendingCommandStepContext = nil
        activeTurnMessageId = messageId

        updateCommandStep(turnId: messageId, stepId: stepId, shouldSave: false) { step in
            step.command = command
            step.status = .running
            step.autoApproved = false
        }

        appState.appendAuditEvent(
            category: .aiAction,
            action: "command_confirmation",
            target: command,
            result: .authorized,
            summary: "用户确认执行 AI 命令"
        )

        executeStepCommand(turnId: messageId, stepId: stepId, command: command, pending: pending, autoContinue: true)
    }

    private func rejectPendingStep(messageId: String, stepId: String) {
        let cmd = findCommandStep(turnId: messageId, stepId: stepId)?.command ?? ""
        aiState.aiPendingConfirmation = nil
        pendingCommandStepContext = nil

        updateCommandStep(turnId: messageId, stepId: stepId, shouldSave: true) { step in
            step.status = .rejected
        }
        appState.appendAuditEvent(
            category: .aiAction,
            action: "command_confirmation",
            target: cmd,
            result: .denied,
            summary: "用户拒绝执行 AI 命令"
        )
        activeTurnMessageId = nil
    }

    private func cancelRunningStep(messageId: String, stepId: String) {
        if let jobId = activeRunningJobId {
            activeRunningJobId = nil
            Task {
                try? await OrbitBridge.shared.agentJobCancel(jobId: jobId)
            }
        }
        activeCommandTask?.cancel()
        activeCommandTask = nil
        statusLine = ""
        updateCommandStep(turnId: messageId, stepId: stepId, shouldSave: true) { step in
            step.status = .canceled
        }
        activeTurnMessageId = nil
    }

    private func executeStepCommand(
        turnId: String,
        stepId: String,
        command: String,
        pending: PendingAICommand,
        autoContinue: Bool
    ) {
        guard let tab = tabState.tabs.first(where: { $0.id == pending.tabId }) else {
            updateCommandStep(turnId: turnId, stepId: stepId, shouldSave: true) { step in
                step.status = .canceled
                step.stderr = "执行已取消：对应终端标签页已关闭"
            }
            activeTurnMessageId = nil
            return
        }

        statusLine = "正在执行命令..."
        let target = tab.connectionTarget
        let sessionId = pending.sessionId

        activeCommandTask = Task {
            let started = Date()
            let execOutcome = await runIsolatedCommand(command: command, target: target, sessionId: sessionId)

            await MainActor.run {
                self.activeCommandTask = nil
                self.activeRunningJobId = nil
                self.statusLine = ""

                if Task.isCancelled {
                    self.updateCommandStep(turnId: turnId, stepId: stepId, shouldSave: true) { step in
                        if step.status == .running {
                            step.status = .canceled
                        }
                    }
                    return
                }

                let elapsed = execOutcome.durationMs ?? UInt64(max(1, Date().timeIntervalSince(started) * 1000))
                let succeeded = execOutcome.exitCode == 0 && execOutcome.errorMessage == nil
                self.updateCommandStep(turnId: turnId, stepId: stepId, shouldSave: true) { step in
                    step.status = succeeded ? .succeeded : .failed
                    step.output = execOutcome.stdout
                    step.stderr = execOutcome.errorMessage ?? execOutcome.stderr
                    step.exitCode = execOutcome.exitCode
                    step.durationMs = elapsed
                    step.truncated = execOutcome.truncated
                }

                self.appState.appendAuditEvent(
                    category: .terminalCommand,
                    action: "ai_command_execute",
                    target: command,
                    result: succeeded ? .succeeded : .failed,
                    summary: "AI 命令执行完成，exit=\(execOutcome.exitCode)"
                )

                if autoContinue {
                    self.agentIteration += 1
                    self.continueAgentLoop()
                }
            }
        }
    }

    private struct IsolatedExecOutcome {
        var stdout: String
        var stderr: String
        var exitCode: Int32
        var durationMs: UInt64?
        var truncated: Bool
        var errorMessage: String?
    }

    private func runIsolatedCommand(
        command: String,
        target: ServerConnectionTarget,
        sessionId: String
    ) async -> IsolatedExecOutcome {
        switch target {
        case .saved(let serverId):
            return await runViaAgentExec(serverId: serverId, command: command)
        case .local:
            return await runViaLocalShell(command: command)
        case .temporary:
            return await runViaMarkedTerminal(command: command, sessionId: sessionId)
        }
    }

    private func runViaAgentExec(serverId: String, command: String) async -> IsolatedExecOutcome {
        do {
            var result = try await OrbitBridge.shared.agentExec(
                serverId: serverId,
                command: command,
                timeoutMs: 30_000,
                waitMs: 15_000,
                maxOutputBytes: 65_536
            )

            if result.status == .running, let jobId = result.jobId {
                await MainActor.run { self.activeRunningJobId = jobId }
                var collectedStdout = result.stdout ?? ""
                let collectedStderr = result.stderr ?? ""
                var cursor: Int? = nil
                let deadline = Date().addingTimeInterval(35)

                while Date() < deadline && !Task.isCancelled {
                    try? await Task.sleep(nanoseconds: 450_000_000)
                    if Task.isCancelled { break }
                    if let jobOut = try? await OrbitBridge.shared.agentJobOutput(jobId: jobId, cursor: cursor) {
                        if !jobOut.chunk.isEmpty { collectedStdout += jobOut.chunk }
                        cursor = jobOut.nextCursor
                        result.truncated = result.truncated || jobOut.truncated
                    }
                    if let status = try? await OrbitBridge.shared.agentJobStatus(jobId: jobId),
                       status.status != .running {
                        result.status = status.status
                        result.exitCode = status.exitCode
                        result.durationMs = status.durationMs
                        result.truncated = result.truncated || status.truncated
                        break
                    }
                }
                result.stdout = collectedStdout
                result.stderr = collectedStderr
            }

            let exitCode: Int32 = result.exitCode ?? (result.status == .completed ? 0 : 1)
            let errMsg: String? = result.status == .timedOut ? "命令执行超时（30s）" : nil
            return IsolatedExecOutcome(
                stdout: result.stdout ?? "",
                stderr: result.stderr ?? "",
                exitCode: exitCode,
                durationMs: result.durationMs,
                truncated: result.truncated,
                errorMessage: errMsg
            )
        } catch {
            return IsolatedExecOutcome(
                stdout: "",
                stderr: error.localizedDescription,
                exitCode: 1,
                durationMs: nil,
                truncated: false,
                errorMessage: error.localizedDescription
            )
        }
    }

    private func runViaLocalShell(command: String) async -> IsolatedExecOutcome {
        await withCheckedContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                let start = Date()
                let process = Process()
                process.executableURL = URL(fileURLWithPath: "/bin/zsh")
                process.arguments = ["-lc", command]

                let stdoutPipe = Pipe()
                let stderrPipe = Pipe()
                process.standardOutput = stdoutPipe
                process.standardError = stderrPipe

                do {
                    try process.run()
                } catch {
                    continuation.resume(returning: IsolatedExecOutcome(
                        stdout: "",
                        stderr: error.localizedDescription,
                        exitCode: 1,
                        durationMs: nil,
                        truncated: false,
                        errorMessage: error.localizedDescription
                    ))
                    return
                }

                let deadline = Date().addingTimeInterval(30)
                while process.isRunning && Date() < deadline {
                    Thread.sleep(forTimeInterval: 0.05)
                }
                var timedOut = false
                if process.isRunning {
                    timedOut = true
                    process.terminate()
                }
                process.waitUntilExit()

                let outData = stdoutPipe.fileHandleForReading.readDataToEndOfFile()
                let errData = stderrPipe.fileHandleForReading.readDataToEndOfFile()
                let outStr = String(data: outData, encoding: .utf8) ?? ""
                let errStr = String(data: errData, encoding: .utf8) ?? ""
                let elapsed = UInt64(max(1, Date().timeIntervalSince(start) * 1000))
                let truncated = outStr.count > 65_536
                continuation.resume(returning: IsolatedExecOutcome(
                    stdout: truncated ? String(outStr.prefix(65_536)) : outStr,
                    stderr: String(errStr.prefix(16_384)),
                    exitCode: timedOut ? 124 : process.terminationStatus,
                    durationMs: elapsed,
                    truncated: truncated,
                    errorMessage: timedOut ? "本地命令执行超时（30s）" : nil
                ))
            }
        }
    }

    private func runViaMarkedTerminal(command: String, sessionId: String) async -> IsolatedExecOutcome {
        let token = String(UUID().uuidString.prefix(8))
        let beginMarker = "__ORBIT_BEGIN_\(token)__"
        let endMarker = "__ORBIT_END_\(token)__"
        let wrapped = "printf '\\n\(beginMarker)\\n'; { \(command)\n}; printf '\\n\(endMarker):%d\\n' $?\n"

        do {
            try await MainActor.run {
                try appState.sendTerminalInput(wrapped, sessionId: sessionId)
            }
        } catch {
            return IsolatedExecOutcome(
                stdout: "",
                stderr: error.localizedDescription,
                exitCode: 1,
                durationMs: nil,
                truncated: false,
                errorMessage: error.localizedDescription
            )
        }

        let start = Date()
        let deadline = Date().addingTimeInterval(20)
        while Date() < deadline && !Task.isCancelled {
            try? await Task.sleep(nanoseconds: 400_000_000)
            let screen = await MainActor.run { self.collectTerminalContext(maxLines: 140) }
            if let endRange = screen.range(of: "\(endMarker):", options: .backwards) {
                let afterEnd = screen[endRange.upperBound...]
                let exitLine = afterEnd.split(whereSeparator: \.isNewline).first.map(String.init) ?? "0"
                let exitCode = Int32(exitLine.trimmingCharacters(in: .whitespaces)) ?? 0
                let body: String
                if let beginRange = screen[..<endRange.lowerBound].range(of: beginMarker, options: .backwards) {
                    body = String(screen[beginRange.upperBound..<endRange.lowerBound])
                        .trimmingCharacters(in: .whitespacesAndNewlines)
                } else {
                    body = String(screen[..<endRange.lowerBound]).trimmingCharacters(in: .whitespacesAndNewlines)
                }
                let elapsed = UInt64(max(1, Date().timeIntervalSince(start) * 1000))
                return IsolatedExecOutcome(
                    stdout: body,
                    stderr: "",
                    exitCode: exitCode,
                    durationMs: elapsed,
                    truncated: false,
                    errorMessage: nil
                )
            }
        }

        return IsolatedExecOutcome(
            stdout: "",
            stderr: "临时会话命令采集超时（建议保存服务器以启用独立 SSH 通道执行）",
            exitCode: 124,
            durationMs: 20_000,
            truncated: false,
            errorMessage: "临时会话命令采集超时"
        )
    }

    private func buildPendingContext(for command: String) -> PendingAICommand? {
        guard let tabId = appState.activeTabId else { return nil }
        let context = appState.activeSessionContext
        guard context.kind != .database, let sid = context.sessionId else { return nil }
        let classification = AppState.CommandSafety.classify(command: command)
        return PendingAICommand(
            command: command,
            sessionId: sid,
            tabId: tabId,
            contextIdentity: context.identity,
            serverName: context.serverName,
            host: context.host,
            isHighRisk: classification.isHighRisk,
            riskReason: classification.reason
        )
    }

    private func insertCommandToTerminal(_ command: String) {
        guard let activeId = tabState.activeTabId,
              let tab = tabState.tabs.first(where: { $0.id == activeId }),
              let sid = tab.focusedChannelId ?? tab.sessionId,
              let tv = OrbitBridge.shared.terminalView(for: sid) as? OrbitTerminalView else { return }
        appState.insertSnippetCommand(command, into: tv)
        appState.appendAuditEvent(
            category: .aiAction,
            action: "command_insert",
            target: command,
            result: .succeeded,
            summary: "AI 建议命令已插入终端"
        )
    }

    private func mutateTurnMessage(id: String, shouldSave: Bool, _ transform: (inout AIChatMessage) -> Void) {
        guard var msg = appState.currentMessages.first(where: { $0.id == id }) else { return }
        transform(&msg)
        appState.updateMessageInCurrentSession(msg, shouldSave: shouldSave)
    }

    private func findCommandStep(turnId: String, stepId: String) -> AIAgentCommandStep? {
        guard let msg = appState.currentMessages.first(where: { $0.id == turnId }),
              let steps = msg.steps else { return nil }
        for step in steps {
            if case .command(let cmd) = step, cmd.id == stepId {
                return cmd
            }
        }
        return nil
    }

    private func updateCommandStep(
        turnId: String,
        stepId: String,
        shouldSave: Bool,
        _ transform: (inout AIAgentCommandStep) -> Void
    ) {
        mutateTurnMessage(id: turnId, shouldSave: shouldSave) { msg in
            guard var steps = msg.steps,
                  let idx = steps.firstIndex(where: { $0.id == stepId }),
                  case .command(var cmd) = steps[idx] else { return }
            transform(&cmd)
            steps[idx] = .command(cmd)
            msg.steps = steps
        }
    }

    private func collectAIContext(for sessionContext: ActiveSessionContext) -> String {
        if sessionContext.kind == .database {
            guard let tabId = sessionContext.tabId,
                  let dbContext = appState.databaseAIContexts[tabId] else {
                return "（Database 面板已打开，暂无 SQL 上下文）"
            }
            return """
            当前 Database Tab: \(sessionContext.serverName ?? "Database")
            当前选表: \(dbContext.selectedTable ?? "未选择")
            SQL 编辑器:
            ```sql
            \(dbContext.sqlText)
            ```
            结果摘要: \(dbContext.resultSummary)
            """
        }
        return collectTerminalContext(maxLines: 35)
    }

    private func collectTerminalContext(maxLines: Int = 35) -> String {
        guard let activeId = appState.activeTabId,
              let tab = appState.tabs.first(where: { $0.id == activeId }),
              let sid = tab.focusedChannelId ?? tab.sessionId,
              let tv = OrbitBridge.shared.terminalView(for: sid) as? OrbitTerminalView else {
            return ""
        }
        let raw = tv.contextText()
        let lines = raw.components(separatedBy: .newlines)
        let tail = lines.suffix(maxLines).joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
        return tail
    }

    private func buildSystemPrompt(
        context: String,
        agentMode: Bool,
        sessionContext: ActiveSessionContext,
        policy: AIExecutionPolicy,
        isFollowUpStep: Bool
    ) -> String {
        if sessionContext.kind == .database {
            return """
            你是 Hostwren 数据库 AI Agent，帮助用户分析 SQL、索引、表结构和查询性能。

            \(context.isEmpty ? "" : "## 当前数据库上下文\n\(context)\n")
            ## 输出规范
            - 使用清晰规范的 Markdown（标题、列表、表格、```sql 代码块）
            - 对 UPDATE/DELETE/DROP/ALTER/TRUNCATE 等高风险 SQL 明确提示风险
            - 不要使用 execute 代码块
            """
        }

        var prompt = """
        你是 Hostwren 终端运维 AI Agent，擅长 Linux/macOS 系统排查、性能分析、容器与网络诊断。
        """

        if let hostName = sessionContext.serverName {
            let hostDetail = sessionContext.host.map { " (\($0))" } ?? ""
            prompt += "\n当前目标主机：\(hostName)\(hostDetail)"
        }

        if !context.isEmpty && !isFollowUpStep {
            prompt += """

            ## 当前终端最近屏幕内容（仅供参考）
            ```text
            \(context)
            ```
            """
        }

        prompt += """

        ## 输出规范（严格遵守）
        1. 使用规范 Markdown 排版：合理使用 `##` / `###` 标题、GFM 表格（列对齐清晰）、无序/有序列表与加粗。
        2. 所有 Shell 脚本或参考命令必须放在独立的 ` ```bash ` 代码块中，**保持正常换行与缩进**，不要把多行脚本挤成一行，也不要把注释与命令混在同一行。
        3. 避免在普通数字范围中使用 `~~`，范围请使用 `-` 或 `~`（例如 `5-15 分钟`）。
        4. **增量推进，严禁重复**：当你收到上一步命令的执行结果继续回复时，只输出新的分析、下一步命令或最终汇总报告，**绝对不要重复输出前面已经回答过的内容、旧表格或旧命令**。
        """

        if agentMode {
            let policyHint: String
            switch policy {
            case .askEveryTime:
                policyHint = "当前权限模式为「每次询问」，每条 execute 命令都会展示给用户确认。"
            case .autoApproveSafe:
                policyHint = "当前权限模式为「自动审批」，只读诊断命令会自动执行并立即返回独立隔离的 stdout/stderr 与真实退出码；变更类命令会暂停由用户确认。"
            case .fullAuto:
                policyHint = "当前权限模式为「完全执行」，你的 execute 命令会自动执行并返回结果，请谨慎且精准地规划排查步骤。"
            }

            prompt += """

            ## 自主执行协议
            \(policyHint)
            - 当你需要实际采集服务器数据或执行操作时，输出一个独立的 ` ```execute ` 代码块：
            ```execute
            uptime
            free -h
            df -hT | grep -Ev 'tmpfs|udev'
            ```
            - 每次回复最多输出一个 ` ```execute ` 代码块，里面不要写无意义的提示性文字（说明文字写在代码块外）。
            - `execute` 块会在独立 SSH exec 通道运行，返回干净的 stdout / stderr / exitCode，**不会**混入历史终端屏幕。
            - 拿到足够数据后，停止输出 `execute` 块，直接给出结构化的最终诊断报告与处置建议（参考命令用 ` ```bash ` 代码块）。
            """
        }

        return prompt
    }
}

private struct AIAgentMessageRow: View {
    let message: AIChatMessage
    let isActiveStreamingTurn: Bool
    let liveStreamingText: String
    let liveStreamingReasoning: String
    let liveStatusLine: String
    let canRunShellCommands: Bool
    let onInsertCommand: (String) -> Void
    let onRunSuggestedCommand: (String) -> Void
    let onApproveStep: (String, String) -> Void
    let onRejectStep: (String) -> Void
    let onCancelRunningStep: (String) -> Void

    @State private var showReasoning = false
    @State private var copiedAll = false

    var body: some View {
        if message.role == "user" {
            userBubble
        } else if message.role == "system" {
            systemNotice
        } else {
            assistantTurnView
        }
    }

    private var userBubble: some View {
        HStack {
            Spacer(minLength: 36)
            Text(message.content)
                .font(.system(size: 12.5))
                .lineSpacing(3)
                .textSelection(.enabled)
                .padding(.horizontal, 12)
                .padding(.vertical, 8)
                .background(Color.accentColor.opacity(0.14))
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .overlay(
                    RoundedRectangle(cornerRadius: 10)
                        .stroke(Color.accentColor.opacity(0.22), lineWidth: 1)
                )
        }
    }

    private var systemNotice: some View {
        HStack(alignment: .top, spacing: 6) {
            Image(systemName: "info.circle")
                .font(.system(size: 11))
                .foregroundStyle(.secondary)
                .padding(.top, 1)
            Text(message.content)
                .font(.system(size: 11.5))
                .foregroundStyle(.secondary)
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
        }
        .padding(.horizontal, 10)
        .padding(.vertical, 7)
        .background(Color.primary.opacity(0.04))
        .clipShape(RoundedRectangle(cornerRadius: 8))
    }

    private var assistantTurnView: some View {
        let combinedReasoning = [message.reasoning, isActiveStreamingTurn ? liveStreamingReasoning : nil]
            .compactMap { $0 }
            .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: "\n\n")

        let steps: [AIAgentStep] = {
            if let existing = message.steps, !existing.isEmpty {
                return existing
            }
            if !message.content.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                return [.text(id: "\(message.id)_legacy", content: message.content)]
            }
            return []
        }()

        let commandCount = steps.reduce(0) { acc, step in
            if case .command = step { return acc + 1 }
            return acc
        }

        return VStack(alignment: .leading, spacing: 8) {
            HStack(spacing: 6) {
                Image(systemName: "sparkles")
                    .font(.system(size: 11, weight: .semibold))
                    .foregroundStyle(Color.accentColor)
                Text("Hostwren Agent")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)

                if commandCount > 0 {
                    Text("\(commandCount) 个执行步骤")
                        .font(.system(size: 10, weight: .medium))
                        .foregroundStyle(.tertiary)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background(Color.primary.opacity(0.05))
                        .clipShape(Capsule())
                }

                Spacer()

                if !isActiveStreamingTurn && !message.plainSummaryText.isEmpty {
                    Button {
                        NSPasteboard.general.clearContents()
                        NSPasteboard.general.setString(message.plainSummaryText, forType: .string)
                        copiedAll = true
                        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { copiedAll = false }
                    } label: {
                        Label(copiedAll ? "已复制" : "复制回复", systemImage: copiedAll ? "checkmark" : "doc.on.doc")
                            .font(.system(size: 10.5))
                            .foregroundStyle(copiedAll ? .green : .secondary)
                    }
                    .buttonStyle(.plain)
                }
            }

            if !combinedReasoning.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Button {
                        withAnimation(.easeInOut(duration: 0.15)) {
                            showReasoning.toggle()
                        }
                    } label: {
                        HStack(spacing: 5) {
                            Image(systemName: showReasoning ? "chevron.down" : "chevron.right")
                                .font(.system(size: 9, weight: .semibold))
                            Image(systemName: "brain")
                                .font(.system(size: 10.5))
                            Text(isActiveStreamingTurn && liveStreamingText.isEmpty ? "正在深度思考..." : "思考过程")
                                .font(.system(size: 11, weight: .medium))
                            Spacer()
                        }
                        .foregroundStyle(.secondary)
                    }
                    .buttonStyle(.plain)

                    if showReasoning {
                        Text(combinedReasoning)
                            .font(.system(size: 11.5))
                            .foregroundStyle(.secondary)
                            .lineSpacing(2.5)
                            .textSelection(.enabled)
                            .padding(.leading, 10)
                            .overlay(alignment: .leading) {
                                RoundedRectangle(cornerRadius: 1)
                                    .fill(Color.secondary.opacity(0.3))
                                    .frame(width: 2)
                            }
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 7)
                .background(Color.primary.opacity(0.035))
                .clipShape(RoundedRectangle(cornerRadius: 8))
            }

            ForEach(steps) { step in
                switch step {
                case .text(_, let text):
                    AIMarkdownView(
                        text: text,
                        canRunShellCommands: canRunShellCommands,
                        onInsertCommand: onInsertCommand,
                        onRunCommand: onRunSuggestedCommand
                    )
                case .command(let cmdStep):
                    AICommandStepCard(
                        step: cmdStep,
                        onInsert: { onInsertCommand($0) },
                        onApprove: { edited in onApproveStep(cmdStep.id, edited) },
                        onReject: { onRejectStep(cmdStep.id) },
                        onCancel: { onCancelRunningStep(cmdStep.id) }
                    )
                }
            }

            if isActiveStreamingTurn && !liveStreamingText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                AIMarkdownView(
                    text: liveStreamingText,
                    canRunShellCommands: false
                )
            }

            if !liveStatusLine.isEmpty {
                HStack(spacing: 7) {
                    ProgressView()
                        .controlSize(.small)
                        .scaleEffect(0.75)
                    Text(liveStatusLine)
                        .font(.system(size: 11.5))
                        .foregroundStyle(.secondary)
                }
                .padding(.top, 2)
            }
        }
        .padding(11)
        .background(Color.primary.opacity(0.035))
        .clipShape(RoundedRectangle(cornerRadius: 10))
        .overlay(
            RoundedRectangle(cornerRadius: 10)
                .stroke(Color.primary.opacity(0.07), lineWidth: 1)
        )
    }
}

private struct AICommandStepCard: View {
    @Environment(\.orbitThemeChrome) private var chrome
    let step: AIAgentCommandStep
    let onInsert: (String) -> Void
    let onApprove: (String) -> Void
    let onReject: () -> Void
    let onCancel: () -> Void

    @State private var showOutput: Bool = false
    @State private var isEditing: Bool = false
    @State private var editedCommand: String = ""
    @State private var copiedCommand: Bool = false
    @State private var copiedOutput: Bool = false

    private var combinedOutput: String {
        var parts: [String] = []
        if !step.output.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            parts.append(step.output.trimmingCharacters(in: .newlines))
        }
        if !step.stderr.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            parts.append("[stderr]\n" + step.stderr.trimmingCharacters(in: .newlines))
        }
        return parts.joined(separator: "\n")
    }

    private var outputLineCount: Int {
        let trimmed = combinedOutput.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return 0 }
        return trimmed.components(separatedBy: .newlines).count
    }

    private var statusColor: Color {
        switch step.status {
        case .pending: return step.isHighRisk ? .red : .orange
        case .running: return .blue
        case .succeeded: return .green
        case .failed: return .red
        case .rejected, .canceled: return .secondary
        }
    }

    private var statusTitle: String {
        switch step.status {
        case .pending: return step.isHighRisk ? "高风险命令待确认" : "等待确认执行"
        case .running: return "执行中..."
        case .succeeded: return "执行成功"
        case .failed: return "执行失败"
        case .rejected: return "已拒绝"
        case .canceled: return "已中止"
        }
    }

    private var statusIcon: String {
        switch step.status {
        case .pending: return step.isHighRisk ? "exclamationmark.triangle.fill" : "clock.fill"
        case .running: return "terminal.fill"
        case .succeeded: return "checkmark.circle.fill"
        case .failed: return "xmark.circle.fill"
        case .rejected: return "hand.raised.slash.fill"
        case .canceled: return "stop.circle.fill"
        }
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                if step.status == .running {
                    ProgressView()
                        .controlSize(.small)
                        .scaleEffect(0.7)
                } else {
                    Image(systemName: statusIcon)
                        .font(.system(size: 11.5, weight: .semibold))
                        .foregroundStyle(statusColor)
                }

                Text(statusTitle)
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(statusColor)

                if step.autoApproved {
                    Text("自动审批")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(.green)
                        .padding(.horizontal, 5)
                        .padding(.vertical, 1.5)
                        .background(Color.green.opacity(0.12))
                        .clipShape(Capsule())
                }

                if let serverName = step.serverName {
                    Text(serverName)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.tertiary)
                        .lineLimit(1)
                }

                Spacer(minLength: 4)

                if let exitCode = step.exitCode {
                    Text("exit \(exitCode)")
                        .font(.system(size: 10, weight: .semibold, design: .monospaced))
                        .foregroundStyle(exitCode == 0 ? .green : .red)
                        .padding(.horizontal, 6)
                        .padding(.vertical, 2)
                        .background((exitCode == 0 ? Color.green : Color.red).opacity(0.12))
                        .clipShape(RoundedRectangle(cornerRadius: 4))
                }

                if let ms = step.durationMs {
                    Text(ms >= 1000 ? String(format: "%.1fs", Double(ms) / 1000.0) : "\(ms)ms")
                        .font(.system(size: 10, design: .monospaced))
                        .foregroundStyle(.tertiary)
                }

                Button {
                    NSPasteboard.general.clearContents()
                    NSPasteboard.general.setString(step.command, forType: .string)
                    copiedCommand = true
                    DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { copiedCommand = false }
                } label: {
                    Image(systemName: copiedCommand ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 10.5))
                        .foregroundStyle(copiedCommand ? .green : .secondary)
                        .frame(width: 22, height: 22)
                }
                .buttonStyle(.plain)
                .help("复制命令")
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 7)
            .background(statusColor.opacity(0.08))

            Divider()

            if isEditing && step.status == .pending {
                TextEditor(text: $editedCommand)
                    .font(.system(size: 11.5, design: .monospaced))
                    .frame(minHeight: 54, maxHeight: 140)
                    .padding(6)
                    .background(chrome.inputBg)
            } else {
                ScrollView(.horizontal, showsIndicators: true) {
                    Text(AIMarkdownParser.highlightCode(step.command, language: "bash"))
                        .font(.system(size: 11.5, design: .monospaced))
                        .lineSpacing(3)
                        .textSelection(.enabled)
                        .fixedSize(horizontal: true, vertical: true)
                        .padding(10)
                }
                .background(chrome.inputBg.opacity(0.9))
            }

            if step.status == .pending {
                if let risk = step.riskReason {
                    HStack(spacing: 6) {
                        Image(systemName: step.isHighRisk ? "exclamationmark.octagon.fill" : "info.circle.fill")
                            .font(.system(size: 11))
                        Text(risk)
                            .font(.system(size: 11))
                    }
                    .foregroundStyle(step.isHighRisk ? .red : .orange)
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .background((step.isHighRisk ? Color.red : Color.orange).opacity(0.08))
                }

                Divider()
                HStack(spacing: 8) {
                    Button {
                        let cmdToRun = isEditing ? editedCommand : step.command
                        isEditing = false
                        onApprove(cmdToRun)
                    } label: {
                        Label(step.isHighRisk ? "确认执行高风险命令" : "运行命令", systemImage: "play.fill")
                            .font(.system(size: 11.5, weight: .semibold))
                            .foregroundStyle(.white)
                            .padding(.horizontal, 12)
                            .padding(.vertical, 6)
                            .background(step.isHighRisk ? Color.red : Color.accentColor)
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)

                    Button {
                        onInsert(isEditing ? editedCommand : step.command)
                    } label: {
                        Label("插入终端", systemImage: "text.insert")
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(.blue)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 6)
                            .background(Color.blue.opacity(0.12))
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)

                    Button {
                        if !isEditing {
                            editedCommand = step.command
                        }
                        isEditing.toggle()
                    } label: {
                        Text(isEditing ? "完成编辑" : "编辑")
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                            .background(Color.primary.opacity(0.06))
                            .clipShape(RoundedRectangle(cornerRadius: 6))
                    }
                    .buttonStyle(.plain)

                    Spacer()

                    Button {
                        onReject()
                    } label: {
                        Text("拒绝")
                            .font(.system(size: 11.5, weight: .medium))
                            .foregroundStyle(.secondary)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 6)
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
            } else if step.status == .running {
                Divider()
                HStack {
                    Text("独立 SSH 通道运行中，不会干扰终端屏幕...")
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                    Spacer()
                    Button {
                        onCancel()
                    } label: {
                        Label("中止", systemImage: "stop.fill")
                            .font(.system(size: 11, weight: .medium))
                            .foregroundStyle(.red)
                            .padding(.horizontal, 9)
                            .padding(.vertical, 4)
                            .background(Color.red.opacity(0.1))
                            .clipShape(RoundedRectangle(cornerRadius: 5))
                    }
                    .buttonStyle(.plain)
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 6)
            } else if !combinedOutput.isEmpty {
                Divider()
                VStack(alignment: .leading, spacing: 0) {
                    HStack(spacing: 6) {
                        Button {
                            withAnimation(.easeInOut(duration: 0.15)) {
                                showOutput.toggle()
                            }
                        } label: {
                            HStack(spacing: 5) {
                                Image(systemName: showOutput ? "chevron.down" : "chevron.right")
                                    .font(.system(size: 9, weight: .semibold))
                                Text(showOutput ? "收起输出（\(outputLineCount) 行）" : "查看命令输出（\(outputLineCount) 行）")
                                    .font(.system(size: 11, weight: .medium))
                                if step.truncated {
                                    Text("已截断")
                                        .font(.system(size: 9.5))
                                        .foregroundStyle(.orange)
                                }
                            }
                            .foregroundStyle(.secondary)
                        }
                        .buttonStyle(.plain)

                        Spacer()

                        if showOutput {
                            Button {
                                NSPasteboard.general.clearContents()
                                NSPasteboard.general.setString(combinedOutput, forType: .string)
                                copiedOutput = true
                                DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) { copiedOutput = false }
                            } label: {
                                Label(copiedOutput ? "已复制" : "复制输出", systemImage: copiedOutput ? "checkmark" : "doc.on.doc")
                                    .font(.system(size: 10.5))
                                    .foregroundStyle(copiedOutput ? .green : .secondary)
                            }
                            .buttonStyle(.plain)
                        }
                    }
                    .padding(.horizontal, 10)
                    .padding(.vertical, 6)

                    if showOutput {
                        Divider()
                        ScrollView([.horizontal, .vertical], showsIndicators: true) {
                            Text(combinedOutput)
                                .font(.system(size: 11, design: .monospaced))
                                .lineSpacing(2.5)
                                .foregroundStyle(.primary.opacity(0.9))
                                .textSelection(.enabled)
                                .frame(maxWidth: .infinity, alignment: .leading)
                                .padding(9)
                        }
                        .frame(maxHeight: 220)
                        .background(Color.black.opacity(0.05))
                    }
                }
            }
        }
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(statusColor.opacity(step.status == .pending ? 0.35 : 0.18), lineWidth: 1)
        )
        .onAppear {
            if step.status == .failed {
                showOutput = true
            }
        }
    }
}

struct AIErrorBanner: View {
    @Environment(\.orbitThemeChrome) private var chrome
    let error: ActiveTabError
    let appState: AppState

    var body: some View {
        Button(action: {
            appState.clearActiveTabError(matchingGeneration: error.generation)
            appState.submitAIQuestion("请分析这个错误:\n\(error.message)")
        }) {
            HStack(spacing: 6) {
                Image(systemName: "sparkles")
                    .font(.system(size: 11))
                    .foregroundStyle(.blue)
                Text("AI 分析此错误")
                    .font(.system(size: 11, weight: .medium))
                    .foregroundStyle(.primary)
                Button(action: {
                    appState.clearActiveTabError(matchingGeneration: error.generation)
                }) {
                    Image(systemName: "xmark")
                        .font(.system(size: 9, weight: .bold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.tertiary)
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(
                RoundedRectangle(cornerRadius: 8)
                    .fill(chrome.isCatppuccin ? AnyShapeStyle(chrome.elevatedBg) : AnyShapeStyle(.ultraThinMaterial))
            )
            .overlay(
                RoundedRectangle(cornerRadius: 8)
                    .stroke(Color.blue.opacity(0.3), lineWidth: 1)
            )
        }
        .buttonStyle(.plain)
    }
}

private struct SessionPickerView: View {
    @EnvironmentObject var aiState: AIState
    @EnvironmentObject var tabState: TabState
    let appState: AppState
    let onNewSession: () -> Void
    let onSelect: (AISession) -> Void
    let onDismiss: () -> Void

    var sessions: [AISession] {
        let serverId = appState.currentServerId
        return aiState.aiSessions[serverId] ?? []
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            HStack {
                Text("历史会话")
                    .font(.system(size: 11.5, weight: .semibold))
                    .foregroundStyle(.secondary)
                Spacer()
                Button(action: onNewSession) {
                    Label("新建", systemImage: "plus")
                        .font(.system(size: 10.5, weight: .medium))
                        .foregroundStyle(Color.accentColor)
                }
                .buttonStyle(.plain)
                Button(action: onDismiss) {
                    Image(systemName: "xmark")
                        .font(.system(size: 9.5, weight: .bold))
                }
                .buttonStyle(.plain)
                .foregroundStyle(.tertiary)
            }

            if sessions.isEmpty {
                Text("暂无历史会话")
                    .font(.system(size: 11))
                    .foregroundStyle(.tertiary)
            } else {
                ScrollView {
                    VStack(spacing: 4) {
                        ForEach(sessions) { session in
                            let isActive = aiState.activeAISessionId[appState.activeTabId ?? ""] == session.id
                            Button(action: { onSelect(session) }) {
                                HStack {
                                    Text(session.title.isEmpty ? "（新对话）" : session.title)
                                        .font(.system(size: 11.5, weight: isActive ? .semibold : .regular))
                                        .lineLimit(1)
                                    Spacer()
                                    Text(formatDate(session.updatedAt))
                                        .font(.system(size: 10))
                                        .foregroundStyle(.tertiary)
                                    if isActive {
                                        Circle()
                                            .fill(Color.accentColor)
                                            .frame(width: 6, height: 6)
                                    }
                                }
                                .padding(.horizontal, 8)
                                .padding(.vertical, 5)
                                .background(isActive ? Color.accentColor.opacity(0.1) : Color.primary.opacity(0.04))
                                .clipShape(RoundedRectangle(cornerRadius: 6))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
                .frame(maxHeight: 160)
            }
        }
        .padding(10)
    }

    private func formatDate(_ date: Date) -> String {
        let f = DateFormatter()
        f.dateFormat = "MM-dd HH:mm"
        return f.string(from: date)
    }
}
