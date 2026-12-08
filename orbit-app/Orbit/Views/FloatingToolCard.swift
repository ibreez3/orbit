import SwiftUI

struct FloatingToolCard<Content: View>: View {
    let title: String
    let subtitle: String
    let isPinned: Bool
    let pinnedWidth: CGFloat
    let pinnedHeight: CGFloat?
    let floatingSize: CGSize
    let dockPlacement: SftpDockPlacement?
    let onToggleDockPlacement: (() -> Void)?
    let onPin: () -> Void
    let onExpand: (() -> Void)?
    let onClose: () -> Void
    private let content: () -> Content

    init(
        title: String,
        subtitle: String,
        isPinned: Bool = false,
        pinnedWidth: CGFloat = 440,
        pinnedHeight: CGFloat? = nil,
        floatingSize: CGSize = CGSize(width: 420, height: 520),
        dockPlacement: SftpDockPlacement? = nil,
        onToggleDockPlacement: (() -> Void)? = nil,
        onPin: @escaping () -> Void,
        onExpand: (() -> Void)? = nil,
        onClose: @escaping () -> Void,
        @ViewBuilder content: @escaping () -> Content
    ) {
        self.title = title
        self.subtitle = subtitle
        self.isPinned = isPinned
        self.pinnedWidth = pinnedWidth
        self.pinnedHeight = pinnedHeight
        self.floatingSize = floatingSize
        self.dockPlacement = dockPlacement
        self.onToggleDockPlacement = onToggleDockPlacement
        self.onPin = onPin
        self.onExpand = onExpand
        self.onClose = onClose
        self.content = content
    }

    var body: some View {
        let cardBody = VStack(spacing: 0) {
            HStack(spacing: 8) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(title)
                        .font(.system(size: 13, weight: .semibold))
                    Text(subtitle)
                        .font(.system(size: 10.5))
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                }

                Spacer()

                if isPinned, let placement = dockPlacement, let onToggleDockPlacement {
                    iconButton(
                        placement == .right ? "rectangle.bottomhalf.inset.filled" : "rectangle.righthalf.inset.filled",
                        active: false,
                        action: onToggleDockPlacement,
                        help: placement == .right ? "切换到底部停靠" : "切换到右侧停靠"
                    )
                }

                iconButton(
                    isPinned ? "pin.fill" : "pin",
                    active: isPinned,
                    action: onPin,
                    help: isPinned ? "切换为浮层窗口" : "固定到停靠栏"
                )
                if let onExpand {
                    iconButton(
                        "arrow.up.left.and.arrow.down.right",
                        action: onExpand,
                        help: "在独立标签页打开"
                    )
                }
                iconButton("xmark", action: onClose, help: "关闭")
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 9)

            Divider()

            content()
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        }

        if isPinned {
            if let pinnedHeight {
                cardBody
                    .frame(maxWidth: .infinity)
                    .frame(height: pinnedHeight)
                    .background(Color(NSColor.windowBackgroundColor))
            } else {
                cardBody
                    .frame(width: pinnedWidth)
                    .frame(maxHeight: .infinity)
                    .background(Color(NSColor.windowBackgroundColor))
            }
        } else {
            cardBody
                .frame(width: floatingSize.width, height: floatingSize.height)
                .background(Color(NSColor.windowBackgroundColor))
                .clipShape(RoundedRectangle(cornerRadius: 10))
                .overlay(
                    RoundedRectangle(cornerRadius: 10)
                        .stroke(Color.primary.opacity(0.12), lineWidth: 1)
                )
                .shadow(color: .black.opacity(0.18), radius: 18, y: 10)
        }
    }

    private func iconButton(
        _ symbol: String,
        active: Bool = false,
        action: @escaping () -> Void,
        help: String
    ) -> some View {
        Button(action: action) {
            Image(systemName: symbol)
                .font(.system(size: 11, weight: .medium))
                .frame(width: 24, height: 24)
                .background(active ? Color.accentColor.opacity(0.14) : Color.clear)
                .clipShape(RoundedRectangle(cornerRadius: 5))
        }
        .buttonStyle(.plain)
        .foregroundStyle(active ? Color.accentColor : Color.secondary)
        .help(help)
        .accessibilityLabel(help)
    }
}
