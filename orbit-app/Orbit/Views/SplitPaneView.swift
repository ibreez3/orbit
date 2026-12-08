import SwiftUI
import AppKit

struct SplitPaneView: View {
    let node: PaneNode
    let connectionTarget: ServerConnectionTarget
    let tabId: String
    var isActiveTab: Bool = true
    let appState: AppState
    @EnvironmentObject var tabState: TabState
    @EnvironmentObject var broadcastState: BroadcastState
    @EnvironmentObject var inventoryState: InventoryState
    @EnvironmentObject var themeState: ThemeState
    @State private var hoveredHeaderChannelId: String?

    private var themeTerminalBg: Color {
        let tc = ThemeColors.colors(for: themeState.theme)
        return Color(red: tc.background.red, green: tc.background.green, blue: tc.background.blue)
    }

    var body: some View {
        switch node {
        case .leaf(let channelId):
            let tab = tabState.tabs.first(where: { $0.id == tabId })
            let paneTarget = tab?.connectionTarget(for: channelId) ?? connectionTarget
            let paneTitle = tab?.displayTitle(for: channelId) ?? (tab?.serverName ?? "")
            let isFocused = tab?.focusedChannelId == channelId
            let isBroadcastTargeted = appState.isChannelBroadcastTargeted(channelId)
            let isLocal = tab?.isLocalChannel(channelId) ?? {
                if case .local = paneTarget { return true }
                return false
            }()

            VStack(spacing: 0) {
                paneHeader(
                    channelId: channelId,
                    title: paneTitle,
                    target: paneTarget,
                    isLocal: isLocal,
                    isFocused: isFocused,
                    isBroadcastTargeted: isBroadcastTargeted
                )
                Divider()
                TerminalView(
                    channelId: channelId,
                    connectionTarget: paneTarget,
                    tabId: tabId,
                    isActive: isActiveTab,
                    appState: appState
                )
            }
            .overlay(
                ZStack {
                    if !isFocused {
                        themeTerminalBg.opacity(0.18)
                    }
                    if isBroadcastTargeted {
                        Rectangle()
                            .strokeBorder(Color.orange.opacity(0.75), lineWidth: 1.5)
                    }
                }
                .allowsHitTesting(false)
            )
            .onTapGesture {
                focusThisPane(channelId: channelId)
            }
        case .split(let splitId, let direction, let ratio, let first, let second):
            SplitContainer(direction: direction, ratio: ratio, splitId: splitId) { newRatio in
                appState.updatePaneRatio(tabId: tabId, splitId: splitId, newRatio: newRatio)
            } first: {
                SplitPaneView(
                    node: first,
                    connectionTarget: connectionTarget,
                    tabId: tabId,
                    isActiveTab: isActiveTab,
                    appState: appState
                )
            } second: {
                SplitPaneView(
                    node: second,
                    connectionTarget: connectionTarget,
                    tabId: tabId,
                    isActiveTab: isActiveTab,
                    appState: appState
                )
            }
            .id(splitId)
        }
    }

    private func focusThisPane(channelId: String) {
        appState.requestFocusPane(tabId: tabId, paneId: channelId)
        if let tv = OrbitBridge.shared.terminalView(for: channelId) as? OrbitTerminalView {
            tv.window?.makeFirstResponder(tv)
        }
    }

    private func paneHeader(
        channelId: String,
        title: String,
        target: ServerConnectionTarget,
        isLocal: Bool,
        isFocused: Bool,
        isBroadcastTargeted: Bool
    ) -> some View {
        let showActions = isFocused || hoveredHeaderChannelId == channelId
        return HStack(spacing: 5) {
            Circle()
                .fill(isFocused ? Color.accentColor : Color.secondary.opacity(0.4))
                .frame(width: 5.5, height: 5.5)

            Image(systemName: isLocal ? "apple.terminal" : "server.rack")
                .font(.system(size: 9.5))
                .foregroundStyle(isFocused ? .primary : .secondary)

            Text(title.isEmpty ? "终端" : title)
                .font(.system(size: 11, weight: isFocused ? .medium : .regular))
                .foregroundStyle(isFocused ? .primary : .secondary)
                .lineLimit(1)

            if isBroadcastTargeted {
                Image(systemName: "antenna.radiowaves.left.and.right")
                    .font(.system(size: 9.5, weight: .semibold))
                    .foregroundStyle(Color.orange)
                    .help("该窗格已开启同步输入广播")
            }

            Spacer(minLength: 4)

            if showActions {
                Menu {
                    Button("左右分屏（当前会话）") {
                        appState.splitPane(
                            tabId: tabId,
                            sourceChannelId: channelId,
                            direction: .horizontal,
                            withTarget: target,
                            title: title
                        )
                    }
                    Button("上下分屏（当前会话）") {
                        appState.splitPane(
                            tabId: tabId,
                            sourceChannelId: channelId,
                            direction: .vertical,
                            withTarget: target,
                            title: title
                        )
                    }
                    Divider()
                    Button("左右分屏 · 本地终端") {
                        appState.splitPane(
                            tabId: tabId,
                            sourceChannelId: channelId,
                            direction: .horizontal,
                            withTarget: .local,
                            title: "本地终端"
                        )
                    }
                    Button("上下分屏 · 本地终端") {
                        appState.splitPane(
                            tabId: tabId,
                            sourceChannelId: channelId,
                            direction: .vertical,
                            withTarget: .local,
                            title: "本地终端"
                        )
                    }
                    if !inventoryState.servers.isEmpty {
                        Divider()
                        Menu("左右分屏 · 其他服务器") {
                            ForEach(inventoryState.servers) { server in
                                Button(server.name) {
                                    appState.splitPane(
                                        tabId: tabId,
                                        sourceChannelId: channelId,
                                        direction: .horizontal,
                                        withTarget: .saved(serverId: server.id),
                                        title: server.name
                                    )
                                }
                            }
                        }
                        Menu("上下分屏 · 其他服务器") {
                            ForEach(inventoryState.servers) { server in
                                Button(server.name) {
                                    appState.splitPane(
                                        tabId: tabId,
                                        sourceChannelId: channelId,
                                        direction: .vertical,
                                        withTarget: .saved(serverId: server.id),
                                        title: server.name
                                    )
                                }
                            }
                        }
                    }
                } label: {
                    Image(systemName: "plus")
                        .font(.system(size: 9.5, weight: .medium))
                        .foregroundStyle(.secondary)
                        .frame(width: 16, height: 16)
                }
                .menuStyle(.borderlessButton)
                .menuIndicator(.hidden)
                .fixedSize()
                .help("在此窗格旁分屏打开")

                Button(action: { appState.closePane(tabId: tabId, channelId: channelId) }) {
                    Image(systemName: "xmark")
                        .font(.system(size: 8.5, weight: .semibold))
                        .foregroundStyle(.secondary)
                        .frame(width: 16, height: 16)
                }
                .buttonStyle(.plain)
                .help("关闭此窗格")
            }
        }
        .padding(.horizontal, 8)
        .frame(height: 22)
        .background(isFocused ? Color.accentColor.opacity(0.06) : Color(NSColor.controlBackgroundColor).opacity(0.55))
        .contentShape(Rectangle())
        .onHover { hovering in
            hoveredHeaderChannelId = hovering ? channelId : (hoveredHeaderChannelId == channelId ? nil : hoveredHeaderChannelId)
        }
        .onTapGesture {
            focusThisPane(channelId: channelId)
        }
    }
}

struct SplitContainer<First: View, Second: View>: View {
    let direction: SplitDirection
    let splitId: String
    let onRatioChange: (Double) -> Void
    @ViewBuilder let first: First
    @ViewBuilder let second: Second

    @State private var committedRatio: Double
    @State private var dragOffset: CGFloat = 0
    @State private var dragging: Bool = false
    @State private var hoveringDivider: Bool = false

    init(direction: SplitDirection, ratio: Double, splitId: String,
         onRatioChange: @escaping (Double) -> Void,
         @ViewBuilder first: () -> First,
         @ViewBuilder second: () -> Second) {
        self.direction = direction
        self.splitId = splitId
        self.onRatioChange = onRatioChange
        self._committedRatio = State(initialValue: ratio)
        self.first = first()
        self.second = second()
    }

    var body: some View {
        GeometryReader { geo in
            let isH = direction == .horizontal
            let total = max(1, isH ? geo.size.width : geo.size.height)
            let baseSize = total * committedRatio
            let dividerPos = (baseSize + dragOffset).clamped(to: total * 0.1 ... total * 0.9)

            ZStack(alignment: isH ? .leading : .top) {
                if isH {
                    HStack(spacing: 0) {
                        first
                            .frame(width: max(0, baseSize - 0.5))
                        Color.clear.frame(width: 1)
                        second
                    }
                } else {
                    VStack(spacing: 0) {
                        first
                            .frame(height: max(0, baseSize - 0.5))
                        Color.clear.frame(height: 1)
                        second
                    }
                }

                divider(geo: geo, isHorizontal: isH)
                    .position(
                        x: isH ? dividerPos : geo.size.width / 2,
                        y: isH ? geo.size.height / 2 : dividerPos
                    )
            }
        }
    }

    private func divider(geo: GeometryProxy, isHorizontal: Bool) -> some View {
        let highlighted = dragging || hoveringDivider
        return ZStack {
            Rectangle()
                .fill(highlighted ? Color.accentColor.opacity(0.75) : Color(nsColor: .separatorColor))
                .frame(
                    width: isHorizontal ? (highlighted ? 2 : 1) : nil,
                    height: isHorizontal ? nil : (highlighted ? 2 : 1)
                )
                .allowsHitTesting(false)

            SplitDividerHandleView(
                isHorizontal: isHorizontal,
                onHoverChanged: { hovering in
                    hoveringDivider = hovering
                },
                onDragChanged: { delta in
                    if !dragging {
                        dragging = true
                    }
                    dragOffset = delta
                },
                onDragEnded: { delta in
                    dragging = false
                    let total = max(1, isHorizontal ? geo.size.width : geo.size.height)
                    let newRatio = (total * committedRatio + delta) / total
                    let clamped = max(0.1, min(0.9, newRatio))
                    committedRatio = clamped
                    dragOffset = 0
                    onRatioChange(clamped)
                },
                onDoubleClick: {
                    dragging = false
                    committedRatio = 0.5
                    dragOffset = 0
                    onRatioChange(0.5)
                }
            )
        }
        .frame(
            width: isHorizontal ? 9 : nil,
            height: isHorizontal ? nil : 9
        )
    }
}

struct SplitDividerHandleView: NSViewRepresentable {
    let isHorizontal: Bool
    let onHoverChanged: (Bool) -> Void
    let onDragChanged: (CGFloat) -> Void
    let onDragEnded: (CGFloat) -> Void
    var onDoubleClick: (() -> Void)? = nil

    func makeNSView(context: Context) -> SplitDividerHandleNSView {
        let view = SplitDividerHandleNSView()
        view.isHorizontal = isHorizontal
        view.onHoverChanged = onHoverChanged
        view.onDragChanged = onDragChanged
        view.onDragEnded = onDragEnded
        view.onDoubleClick = onDoubleClick
        return view
    }

    func updateNSView(_ nsView: SplitDividerHandleNSView, context: Context) {
        nsView.isHorizontal = isHorizontal
        nsView.onHoverChanged = onHoverChanged
        nsView.onDragChanged = onDragChanged
        nsView.onDragEnded = onDragEnded
        nsView.onDoubleClick = onDoubleClick
    }
}

final class SplitDividerHandleNSView: NSView {
    var isHorizontal: Bool = true {
        didSet {
            if oldValue != isHorizontal {
                window?.invalidateCursorRects(for: self)
            }
        }
    }
    var onHoverChanged: ((Bool) -> Void)?
    var onDragChanged: ((CGFloat) -> Void)?
    var onDragEnded: ((CGFloat) -> Void)?
    var onDoubleClick: (() -> Void)?

    private var trackingArea: NSTrackingArea?
    private var dragStartScreenPoint: NSPoint?

    private var resizeCursor: NSCursor {
        isHorizontal ? .resizeLeftRight : .resizeUpDown
    }

    override func resetCursorRects() {
        super.resetCursorRects()
        discardCursorRects()
        addCursorRect(bounds, cursor: resizeCursor)
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.mouseEnteredAndExited, .cursorUpdate, .activeInKeyWindow, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseEntered(with event: NSEvent) {
        resizeCursor.set()
        onHoverChanged?(true)
    }

    override func mouseExited(with event: NSEvent) {
        if dragStartScreenPoint == nil {
            NSCursor.arrow.set()
            onHoverChanged?(false)
        }
    }

    override func cursorUpdate(with event: NSEvent) {
        resizeCursor.set()
    }

    override func mouseDown(with event: NSEvent) {
        if event.clickCount == 2, let onDoubleClick {
            onDoubleClick()
            return
        }
        dragStartScreenPoint = NSEvent.mouseLocation
        resizeCursor.push()
        onHoverChanged?(true)
    }

    override func mouseDragged(with event: NSEvent) {
        guard let start = dragStartScreenPoint else { return }
        let current = NSEvent.mouseLocation
        let delta = isHorizontal ? (current.x - start.x) : (start.y - current.y)
        onDragChanged?(delta)
    }

    override func mouseUp(with event: NSEvent) {
        guard let start = dragStartScreenPoint else { return }
        let current = NSEvent.mouseLocation
        let delta = isHorizontal ? (current.x - start.x) : (start.y - current.y)
        dragStartScreenPoint = nil
        NSCursor.pop()
        onDragEnded?(delta)
        let local = convert(event.locationInWindow, from: nil)
        let stillInside = bounds.contains(local)
        onHoverChanged?(stillInside)
        if stillInside {
            resizeCursor.set()
        } else {
            NSCursor.arrow.set()
        }
    }
}

extension CGFloat {
    func clamped(to range: ClosedRange<CGFloat>) -> CGFloat {
        Swift.min(Swift.max(self, range.lowerBound), range.upperBound)
    }
}
