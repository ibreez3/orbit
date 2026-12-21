import SwiftUI

struct SftpDrawerView: View {
    let tab: TabItem
    let appState: AppState
    @EnvironmentObject var drawerState: SftpDrawerState
    @Environment(\.orbitThemeChrome) private var chrome
    @State private var dragStartHeight: CGFloat?

    var body: some View {
        VStack(spacing: 0) {
            dragHandle
            SftpView(tab: tab, appState: appState, compact: true)
        }
        .frame(height: drawerState.height)
        .background(chrome.isCatppuccin ? AnyShapeStyle(chrome.sidebarBg) : AnyShapeStyle(.ultraThinMaterial))
    }

    private var dragHandle: some View {
        VStack(spacing: 4) {
            Capsule()
                .fill(Color.secondary.opacity(0.3))
                .frame(width: 36, height: 4)
                .padding(.top, 4)

            HStack(spacing: 8) {
                Text("SFTP · \(tab.serverName)")
                    .font(.system(size: 12, weight: .medium))
                Button(action: { drawerState.followTerminalDirectory.toggle() }) {
                    HStack(spacing: 4) {
                        Image(systemName: drawerState.followTerminalDirectory ? "link.circle.fill" : "link.circle")
                            .font(.system(size: 11))
                        Text(drawerState.followTerminalDirectory ? "跟随终端目录" : "目录跟随已关闭")
                            .font(.system(size: 10))
                    }
                    .foregroundStyle(drawerState.followTerminalDirectory ? Color.accentColor : Color.secondary)
                }
                .buttonStyle(.plain)
                .help("开启后，SFTP 目录自动跟随当前终端的 cd 工作目录 (OSC 7)")
                .accessibilityIdentifier("sftpFollowTerminalDirectoryToggle")
                Spacer()
                Button(action: { drawerState.close() }) {
                    Image(systemName: "chevron.down")
                        .font(.system(size: 10, weight: .bold))
                        .foregroundStyle(.secondary)
                }
                .buttonStyle(.plain)
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 4)
        }
        .contentShape(Rectangle())
        .gesture(
            DragGesture()
                .onChanged { value in
                    if dragStartHeight == nil { dragStartHeight = drawerState.height }
                    let newHeight = (dragStartHeight ?? drawerState.height) - value.translation.height
                    drawerState.height = max(360, min(newHeight, 600))
                }
                .onEnded { _ in dragStartHeight = nil }
        )
    }
}
