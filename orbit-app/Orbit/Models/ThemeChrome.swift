import AppKit
import SwiftUI

enum CatppuccinFlavor: String, CaseIterable, Identifiable {
    case latte
    case frappe
    case macchiato
    case mocha

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .latte: return "Catppuccin Latte"
        case .frappe: return "Catppuccin Frappé"
        case .macchiato: return "Catppuccin Macchiato"
        case .mocha: return "Catppuccin Mocha"
        }
    }

    var badge: String {
        self == .latte ? "浅色" : "深色"
    }

    var colorScheme: ColorScheme {
        self == .latte ? .light : .dark
    }

    var appTheme: AppTheme {
        switch self {
        case .latte: return .catppuccinLatte
        case .frappe: return .catppuccinFrappe
        case .macchiato: return .catppuccinMacchiato
        case .mocha: return .catppuccinMocha
        }
    }

    static func from(theme: AppTheme) -> CatppuccinFlavor? {
        let normalized = theme.rawValue.lowercased()
            .replacingOccurrences(of: "-", with: "")
            .replacingOccurrences(of: "_", with: "")
        switch normalized {
        case "catppuccinlatte": return .latte
        case "catppuccinfrappe": return .frappe
        case "catppuccinmacchiato": return .macchiato
        case "catppuccinmocha": return .mocha
        default: return nil
        }
    }

    static func isCatppuccinThemeID(_ id: String) -> Bool {
        let normalized = id.lowercased()
            .replacingOccurrences(of: "-", with: "")
            .replacingOccurrences(of: "_", with: "")
        return normalized == "catppuccinlatte"
            || normalized == "catppuccinfrappe"
            || normalized == "catppuccinmacchiato"
            || normalized == "catppuccinmocha"
    }

    var previewSwatches: [Color] {
        switch self {
        case .latte:
            return [
                Color(hex: 0xD20F39), Color(hex: 0xDF8E1D), Color(hex: 0x40A02B),
                Color(hex: 0x179299), Color(hex: 0x1E66F5), Color(hex: 0x8839EF), Color(hex: 0xEA76CB),
            ]
        case .frappe:
            return [
                Color(hex: 0xE78284), Color(hex: 0xE5C890), Color(hex: 0xA6D189),
                Color(hex: 0x81C8BE), Color(hex: 0x8CAAEE), Color(hex: 0xCA9EE6), Color(hex: 0xF4B8E4),
            ]
        case .macchiato:
            return [
                Color(hex: 0xED8796), Color(hex: 0xEED49F), Color(hex: 0xA6DA95),
                Color(hex: 0x8BD5CA), Color(hex: 0x8AADF4), Color(hex: 0xC6A0F6), Color(hex: 0xF5BDE6),
            ]
        case .mocha:
            return [
                Color(hex: 0xF38BA8), Color(hex: 0xF9E2AF), Color(hex: 0xA6E3A1),
                Color(hex: 0x94E2D5), Color(hex: 0x89B4FA), Color(hex: 0xCBA6F7), Color(hex: 0xF5C2E7),
            ]
        }
    }

    var mantle: Color { ThemeChrome.chrome(for: appTheme).sidebarBg }
    var base: Color { ThemeChrome.chrome(for: appTheme).surfaceBg }
    var mauve: Color { ThemeChrome.chrome(for: appTheme).accentColor }
    var onMauve: Color { ThemeChrome.chrome(for: appTheme).onAccent }
}

struct ThemeChrome: Equatable {
    let flavor: CatppuccinFlavor?
    let colorScheme: ColorScheme
    let windowBg: Color
    let sidebarBg: Color
    let topBarBg: Color
    let surfaceBg: Color
    let cardBg: Color
    let elevatedBg: Color
    let inputBg: Color
    let border: Color
    let accent: Color?
    let accentColor: Color
    let onAccent: Color
    let text: Color?
    let subtext: Color?
    let success: Color
    let warning: Color
    let danger: Color
    let info: Color

    let nsWindowBg: NSColor
    let nsEditorBg: NSColor
    let nsEditorGutterBg: NSColor
    let nsEditorText: NSColor
    let nsEditorCaret: NSColor
    let nsSyntaxComment: NSColor
    let nsSyntaxString: NSColor
    let nsSyntaxKeyword: NSColor
    let nsSyntaxKey: NSColor
    let nsSyntaxNumber: NSColor
    let nsSyntaxError: NSColor
    let nsSyntaxWarn: NSColor
    let nsSyntaxInfo: NSColor

    var isCatppuccin: Bool { flavor != nil }

    static func chrome(for theme: AppTheme) -> ThemeChrome {
        guard let flavor = CatppuccinFlavor.from(theme: theme) else {
            let tc = ThemeColors.colors(for: theme)
            let luminance = 0.299 * tc.foreground.red + 0.587 * tc.foreground.green + 0.114 * tc.foreground.blue
            let scheme: ColorScheme = luminance > 0.5 ? .dark : .light
            let winBg = Color(red: tc.windowBg.red, green: tc.windowBg.green, blue: tc.windowBg.blue)
            let surfBg = Color(red: tc.background.red, green: tc.background.green, blue: tc.background.blue)
            return ThemeChrome(
                flavor: nil,
                colorScheme: scheme,
                windowBg: winBg,
                sidebarBg: Color(NSColor.controlBackgroundColor),
                topBarBg: surfBg,
                surfaceBg: Color(NSColor.windowBackgroundColor),
                cardBg: Color.primary.opacity(0.03),
                elevatedBg: Color(NSColor.windowBackgroundColor),
                inputBg: Color(NSColor.textBackgroundColor),
                border: Color.primary.opacity(0.09),
                accent: nil,
                accentColor: Color.accentColor,
                onAccent: .white,
                text: nil,
                subtext: nil,
                success: .green,
                warning: .orange,
                danger: .red,
                info: .blue,
                nsWindowBg: .windowBackgroundColor,
                nsEditorBg: .textBackgroundColor,
                nsEditorGutterBg: .controlBackgroundColor,
                nsEditorText: .labelColor,
                nsEditorCaret: .labelColor,
                nsSyntaxComment: .systemGray,
                nsSyntaxString: .systemGreen,
                nsSyntaxKeyword: .systemPurple,
                nsSyntaxKey: .systemBlue,
                nsSyntaxNumber: .systemOrange,
                nsSyntaxError: .systemRed,
                nsSyntaxWarn: .systemOrange,
                nsSyntaxInfo: .systemTeal
            )
        }

        switch flavor {
        case .latte:
            return ThemeChrome(
                flavor: .latte,
                colorScheme: .light,
                windowBg: Color(hex: 0xDCE0E8),
                sidebarBg: Color(hex: 0xE6E9EF),
                topBarBg: Color(hex: 0xE6E9EF),
                surfaceBg: Color(hex: 0xEFF1F5),
                cardBg: Color(hex: 0xCCD0DA).opacity(0.45),
                elevatedBg: Color(hex: 0xEFF1F5),
                inputBg: Color(hex: 0xF8F9FC),
                border: Color(hex: 0x4C4F69).opacity(0.14),
                accent: Color(hex: 0x8839EF),
                accentColor: Color(hex: 0x8839EF),
                onAccent: Color(hex: 0xEFF1F5),
                text: Color(hex: 0x4C4F69),
                subtext: Color(hex: 0x6C6F85),
                success: Color(hex: 0x40A02B),
                warning: Color(hex: 0xDF8E1D),
                danger: Color(hex: 0xD20F39),
                info: Color(hex: 0x1E66F5),
                nsWindowBg: NSColor(hex: 0xDCE0E8),
                nsEditorBg: NSColor(hex: 0xEFF1F5),
                nsEditorGutterBg: NSColor(hex: 0xE6E9EF),
                nsEditorText: NSColor(hex: 0x4C4F69),
                nsEditorCaret: NSColor(hex: 0xDC8A78),
                nsSyntaxComment: NSColor(hex: 0x8C8FA1),
                nsSyntaxString: NSColor(hex: 0x40A02B),
                nsSyntaxKeyword: NSColor(hex: 0x8839EF),
                nsSyntaxKey: NSColor(hex: 0x1E66F5),
                nsSyntaxNumber: NSColor(hex: 0xFE640B),
                nsSyntaxError: NSColor(hex: 0xD20F39),
                nsSyntaxWarn: NSColor(hex: 0xDF8E1D),
                nsSyntaxInfo: NSColor(hex: 0x179299)
            )
        case .frappe:
            return ThemeChrome(
                flavor: .frappe,
                colorScheme: .dark,
                windowBg: Color(hex: 0x232634),
                sidebarBg: Color(hex: 0x292C3C),
                topBarBg: Color(hex: 0x292C3C),
                surfaceBg: Color(hex: 0x303446),
                cardBg: Color(hex: 0x414559).opacity(0.48),
                elevatedBg: Color(hex: 0x303446),
                inputBg: Color(hex: 0x232634),
                border: Color(hex: 0xC6D0F5).opacity(0.11),
                accent: Color(hex: 0xCA9EE6),
                accentColor: Color(hex: 0xCA9EE6),
                onAccent: Color(hex: 0x232634),
                text: Color(hex: 0xC6D0F5),
                subtext: Color(hex: 0xA5ADCE),
                success: Color(hex: 0xA6D189),
                warning: Color(hex: 0xE5C890),
                danger: Color(hex: 0xE78284),
                info: Color(hex: 0x8CAAEE),
                nsWindowBg: NSColor(hex: 0x232634),
                nsEditorBg: NSColor(hex: 0x303446),
                nsEditorGutterBg: NSColor(hex: 0x292C3C),
                nsEditorText: NSColor(hex: 0xC6D0F5),
                nsEditorCaret: NSColor(hex: 0xF2D5CF),
                nsSyntaxComment: NSColor(hex: 0x737994),
                nsSyntaxString: NSColor(hex: 0xA6D189),
                nsSyntaxKeyword: NSColor(hex: 0xCA9EE6),
                nsSyntaxKey: NSColor(hex: 0x8CAAEE),
                nsSyntaxNumber: NSColor(hex: 0xEF9F76),
                nsSyntaxError: NSColor(hex: 0xE78284),
                nsSyntaxWarn: NSColor(hex: 0xE5C890),
                nsSyntaxInfo: NSColor(hex: 0x81C8BE)
            )
        case .macchiato:
            return ThemeChrome(
                flavor: .macchiato,
                colorScheme: .dark,
                windowBg: Color(hex: 0x181926),
                sidebarBg: Color(hex: 0x1E2030),
                topBarBg: Color(hex: 0x1E2030),
                surfaceBg: Color(hex: 0x24273A),
                cardBg: Color(hex: 0x363A4F).opacity(0.50),
                elevatedBg: Color(hex: 0x24273A),
                inputBg: Color(hex: 0x181926),
                border: Color(hex: 0xCAD3F5).opacity(0.11),
                accent: Color(hex: 0xC6A0F6),
                accentColor: Color(hex: 0xC6A0F6),
                onAccent: Color(hex: 0x181926),
                text: Color(hex: 0xCAD3F5),
                subtext: Color(hex: 0xA5ADCB),
                success: Color(hex: 0xA6DA95),
                warning: Color(hex: 0xEED49F),
                danger: Color(hex: 0xED8796),
                info: Color(hex: 0x8AADF4),
                nsWindowBg: NSColor(hex: 0x181926),
                nsEditorBg: NSColor(hex: 0x24273A),
                nsEditorGutterBg: NSColor(hex: 0x1E2030),
                nsEditorText: NSColor(hex: 0xCAD3F5),
                nsEditorCaret: NSColor(hex: 0xF4DBD6),
                nsSyntaxComment: NSColor(hex: 0x6E738D),
                nsSyntaxString: NSColor(hex: 0xA6DA95),
                nsSyntaxKeyword: NSColor(hex: 0xC6A0F6),
                nsSyntaxKey: NSColor(hex: 0x8AADF4),
                nsSyntaxNumber: NSColor(hex: 0xF5A97F),
                nsSyntaxError: NSColor(hex: 0xED8796),
                nsSyntaxWarn: NSColor(hex: 0xEED49F),
                nsSyntaxInfo: NSColor(hex: 0x8BD5CA)
            )
        case .mocha:
            return ThemeChrome(
                flavor: .mocha,
                colorScheme: .dark,
                windowBg: Color(hex: 0x11111B),
                sidebarBg: Color(hex: 0x181825),
                topBarBg: Color(hex: 0x181825),
                surfaceBg: Color(hex: 0x1E1E2E),
                cardBg: Color(hex: 0x313244).opacity(0.52),
                elevatedBg: Color(hex: 0x1E1E2E),
                inputBg: Color(hex: 0x11111B),
                border: Color(hex: 0xCDD6F4).opacity(0.11),
                accent: Color(hex: 0xCBA6F7),
                accentColor: Color(hex: 0xCBA6F7),
                onAccent: Color(hex: 0x11111B),
                text: Color(hex: 0xCDD6F4),
                subtext: Color(hex: 0xA6ADC8),
                success: Color(hex: 0xA6E3A1),
                warning: Color(hex: 0xF9E2AF),
                danger: Color(hex: 0xF38BA8),
                info: Color(hex: 0x89B4FA),
                nsWindowBg: NSColor(hex: 0x11111B),
                nsEditorBg: NSColor(hex: 0x1E1E2E),
                nsEditorGutterBg: NSColor(hex: 0x181825),
                nsEditorText: NSColor(hex: 0xCDD6F4),
                nsEditorCaret: NSColor(hex: 0xF5E0DC),
                nsSyntaxComment: NSColor(hex: 0x6C7086),
                nsSyntaxString: NSColor(hex: 0xA6E3A1),
                nsSyntaxKeyword: NSColor(hex: 0xCBA6F7),
                nsSyntaxKey: NSColor(hex: 0x89B4FA),
                nsSyntaxNumber: NSColor(hex: 0xFAB387),
                nsSyntaxError: NSColor(hex: 0xF38BA8),
                nsSyntaxWarn: NSColor(hex: 0xF9E2AF),
                nsSyntaxInfo: NSColor(hex: 0x94E2D5)
            )
        }
    }
}

private struct OrbitThemeChromeKey: EnvironmentKey {
    static let defaultValue: ThemeChrome = ThemeChrome.chrome(for: .catppuccinMocha)
}

extension EnvironmentValues {
    var orbitThemeChrome: ThemeChrome {
        get { self[OrbitThemeChromeKey.self] }
        set { self[OrbitThemeChromeKey.self] = newValue }
    }
}

private struct OrbitThemeChromeModifier: ViewModifier {
    let chrome: ThemeChrome

    func body(content: Content) -> some View {
        content
            .environment(\.orbitThemeChrome, chrome)
            .preferredColorScheme(chrome.colorScheme)
            .tint(chrome.accent)
            .accentColor(chrome.accent)
    }
}

extension View {
    func applyOrbitThemeChrome(_ chrome: ThemeChrome) -> some View {
        modifier(OrbitThemeChromeModifier(chrome: chrome))
    }
}

private extension Color {
    init(hex: UInt32) {
        let r = Double((hex >> 16) & 0xFF) / 255.0
        let g = Double((hex >> 8) & 0xFF) / 255.0
        let b = Double(hex & 0xFF) / 255.0
        self.init(red: r, green: g, blue: b)
    }
}

private extension NSColor {
    convenience init(hex: UInt32) {
        let r = CGFloat((hex >> 16) & 0xFF) / 255.0
        let g = CGFloat((hex >> 8) & 0xFF) / 255.0
        let b = CGFloat(hex & 0xFF) / 255.0
        self.init(srgbRed: r, green: g, blue: b, alpha: 1.0)
    }
}
