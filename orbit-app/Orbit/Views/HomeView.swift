import SwiftUI

struct HomeView: View {
    @ObservedObject var appState: AppState
    @Environment(\.orbitThemeChrome) private var chrome

    var body: some View {
        ScrollView {
            VStack(spacing: 12) {
                RecentConnectionsView(appState: appState)

                HStack(spacing: 10) {
                    HomeActionButton(
                        icon: "plus",
                        label: "添加服务器",
                        prominent: true,
                        action: { appState.openDialog() }
                    )
                    .accessibilityIdentifier("homeAddServerButton")
                    HomeActionButton(
                        icon: "terminal",
                        label: "本地终端",
                        action: { appState.addLocalTerminalTab() }
                    )
                    .accessibilityIdentifier("homeLocalTerminalButton")
                    HomeActionButton(
                        icon: "doc.text.magnifyingglass",
                        label: "导入 Xshell / SSH",
                        action: { appState.uiState.sshConfigImportOpen = true }
                    )
                    .accessibilityIdentifier("homeImportSshConfigButton")
                    HomeActionButton(
                        icon: "magnifyingglass",
                        label: "命令面板",
                        action: { appState.openWorkspaceEntry(.commandPalette) }
                    )
                    .accessibilityIdentifier("homeCommandPaletteButton")
                }
                .frame(maxWidth: .infinity)
            }
            .frame(maxWidth: 800)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity)
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(chrome.surfaceBg)
        .onAppear {
            appState.loadServers()
        }
    }
}

private struct HomeActionButton: View {
    let icon: String
    let label: String
    var prominent: Bool = false
    let action: () -> Void

    var body: some View {
        let labelView = HStack(spacing: 6) {
            Image(systemName: icon)
                .font(.system(size: 11, weight: .medium))
            Text(label)
                .font(.system(size: 11.5, weight: .medium))
        }
        .padding(.horizontal, 10)
        .frame(height: 30)

        if prominent {
            Button(action: action) { labelView }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
        } else {
            Button(action: action) { labelView }
                .buttonStyle(.bordered)
                .controlSize(.small)
        }
    }
}
