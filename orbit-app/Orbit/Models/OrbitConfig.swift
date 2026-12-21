import Foundation
import AppKit

// MARK: - Config File Parser

/// Parses Ghostty-style INI key=value config files.
/// Format:
///   # comment
///   key = value
///   [section]
///   key = value
struct ConfigFile {
    var entries: [String: [String: String]] = [:]

    init() {}

    init(contentsOf url: URL) throws {
        let text = try String(contentsOf: url, encoding: .utf8)
        self = ConfigFile.parse(text)
    }

    init(text: String) {
        self = ConfigFile.parse(text)
    }

    private static func parse(_ text: String) -> ConfigFile {
        var config = ConfigFile()
        var currentSection = ""

        for line in text.split(separator: "\n", omittingEmptySubsequences: false) {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") { continue }

            // Section header
            if trimmed.hasPrefix("[") && trimmed.hasSuffix("]") {
                currentSection = String(trimmed.dropFirst().dropLast())
                continue
            }

            // Key = Value
            if let sepRange = trimmed.range(of: "=", options: .literal) {
                let key = String(trimmed[..<sepRange.lowerBound]).trimmingCharacters(in: .whitespaces)
                let value = String(trimmed[sepRange.upperBound...]).trimmingCharacters(in: .whitespaces)
                if config.entries[currentSection] == nil {
                    config.entries[currentSection] = [:]
                }
                config.entries[currentSection]?[key] = value
            }
        }
        return config
    }

    func get(_ key: String, section: String = "") -> String? {
        return entries[section]?[key]
    }

    func get(_ key: String, section: String = "", default defaultValue: String) -> String {
        return entries[section]?[key] ?? defaultValue
    }
}

// MARK: - Orbit Theme File

/// Represents a loaded theme from a config file.
/// Theme files use sections: [palette], [window], [cursor]
struct OrbitTheme: Identifiable {
    let id: String          // filename without extension
    let name: String        // display name
    let url: URL?           // source file URL (nil for built-in)
    let colors: ThemeColors

    static let fileExtension = "orbit-theme"

    init(id: String, name: String, url: URL? = nil, colors: ThemeColors) {
        self.id = id
        self.name = name
        self.url = url
        self.colors = colors
    }

    init?(from url: URL) {
        guard let config = try? ConfigFile(contentsOf: url) else { return nil }
        self.url = url
        self.id = url.deletingPathExtension().lastPathComponent

        let name = config.get("name") ?? id
            .replacingOccurrences(of: "-", with: " ")
            .replacingOccurrences(of: "_", with: " ")

        // Capitalize first letter of each word
        self.name = name.split(separator: " ")
            .map { $0.prefix(1).uppercased() + $0.dropFirst() }
            .joined(separator: " ")

        self.colors = Self.parseColors(from: config, fallbackId: id)
    }

    private static func parseColors(from config: ConfigFile, fallbackId: String) -> ThemeColors {
        // Parse background
        let bg = parseColor(config.get("background", section: "palette"), default: (0.11, 0.11, 0.12))
        let fg = parseColor(config.get("foreground", section: "palette"), default: (0.96, 0.96, 0.97))
        let winBg = parseColor(config.get("background", section: "window"), default: bg)
        let cursor = parseColor(config.get("color", section: "cursor"), default: fg)

        // Parse 16 ANSI colors
        let colorKeys = [
            "ansi-0", "ansi-1", "ansi-2", "ansi-3", "ansi-4", "ansi-5", "ansi-6", "ansi-7",
            "ansi-8", "ansi-9", "ansi-10", "ansi-11", "ansi-12", "ansi-13", "ansi-14", "ansi-15"
        ]
        let defaultAnsi: [(red: UInt16, green: UInt16, blue: UInt16)] = [
            (0x1C1C, 0x1C1E, 0x1EFF), (0xFF45, 0x453A, 0x3AFF),
            (0x30D1, 0xD158, 0x58FF), (0xFF9F, 0x9F0A, 0x0AFF),
            (0x0A84, 0x84FF, 0xFFFF), (0xBF5A, 0x5AF2, 0xF2FF),
            (0x64D2, 0xD2FF, 0xFFFF), (0x9898, 0x989D, 0x9DFF),
            (0x3939, 0x393B, 0x3BFF), (0xFF45, 0x453A, 0x3AFF),
            (0x30D1, 0xD158, 0x58FF), (0xFF9F, 0x9F0A, 0x0AFF),
            (0x0A84, 0x84FF, 0xFFFF), (0xBF5A, 0x5AF2, 0xF2FF),
            (0x64D2, 0xD2FF, 0xFFFF), (0xF5F5, 0xF5F7, 0xF7FF),
        ]

        var ansi = defaultAnsi
        for (i, key) in colorKeys.enumerated() {
            if let hex = config.get(key, section: "palette") {
                ansi[i] = parseHexColor16(hex)
            }
        }

        return ThemeColors(
            background: bg,
            foreground: fg,
            windowBg: winBg,
            cursor: cursor,
            ansi: ansi
        )
    }

    /// Parse "r, g, b" (0.0-1.0 floats) or "#rrggbb" hex
    private static func parseColor(_ string: String?, default fallback: (CGFloat, CGFloat, CGFloat)) -> (CGFloat, CGFloat, CGFloat) {
        guard let s = string else { return fallback }
        let trimmed = s.trimmingCharacters(in: .whitespaces)

        // Hex format: #rrggbb
        if trimmed.hasPrefix("#") {
            let hex = String(trimmed.dropFirst())
            if let rgb = hexToFloat(hex) {
                return rgb
            }
            return fallback
        }

        // Float format: 0.5, 0.5, 0.5
        let parts = trimmed.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        if parts.count == 3 {
            return (CGFloat(parts[0]), CGFloat(parts[1]), CGFloat(parts[2]))
        }

        return fallback
    }

    private static func hexToFloat(_ hex: String) -> (CGFloat, CGFloat, CGFloat)? {
        var val: UInt64 = 0
        Scanner(string: hex).scanHexInt64(&val)
        let r = CGFloat((val >> 16) & 0xFF) / 255.0
        let g = CGFloat((val >> 8) & 0xFF) / 255.0
        let b = CGFloat(val & 0xFF) / 255.0
        return (r, g, b)
    }

    private static func parseHexColor16(_ hex: String) -> (red: UInt16, green: UInt16, blue: UInt16) {
        let trimmed = hex.trimmingCharacters(in: .whitespaces)
        let clean = trimmed.hasPrefix("#") ? String(trimmed.dropFirst()) : trimmed
        var val: UInt64 = 0
        Scanner(string: clean).scanHexInt64(&val)
        let r8 = UInt16((val >> 16) & 0xFF)
        let g8 = UInt16((val >> 8) & 0xFF)
        let b8 = UInt16(val & 0xFF)
        return ((r8 << 8) | r8, (g8 << 8) | g8, (b8 << 8) | b8)
    }
}

// MARK: - Theme Manager

class ThemeManager {
    static let shared = ThemeManager()

    private(set) var themes: [OrbitTheme] = []
    private let themesDir: URL

    init() {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first!
        themesDir = appSupport.appendingPathComponent("Orbit/themes", isDirectory: true)
    }

    func loadThemes() {
        var loaded: [OrbitTheme] = []
        var seenIds = Set<String>()

        let bundles = [Bundle.main, Bundle(for: ThemeManager.self)]
        var candidateURLs: [URL] = []
        for bundle in bundles {
            if let urls = bundle.urls(forResourcesWithExtension: OrbitTheme.fileExtension, subdirectory: "Themes") {
                candidateURLs.append(contentsOf: urls)
            }
            if let urls = bundle.urls(forResourcesWithExtension: OrbitTheme.fileExtension, subdirectory: nil) {
                candidateURLs.append(contentsOf: urls)
            }
        }
        for url in candidateURLs {
            if let theme = OrbitTheme(from: url), seenIds.insert(theme.id).inserted {
                loaded.append(theme)
            }
        }

        // 2. User themes from Application Support
        try? FileManager.default.createDirectory(at: themesDir, withIntermediateDirectories: true)
        if let userThemes = try? FileManager.default.contentsOfDirectory(at: themesDir, includingPropertiesForKeys: nil)
            .filter({ $0.pathExtension == OrbitTheme.fileExtension }) {
            for url in userThemes {
                if let theme = OrbitTheme(from: url) {
                    // User theme overrides built-in with same id
                    loaded.removeAll { $0.id == theme.id }
                    loaded.append(theme)
                }
            }
        }

        // Sort alphabetically
        loaded.sort { $0.name.localizedCaseInsensitiveCompare($1.name) == .orderedAscending }
        self.themes = loaded
    }

    func theme(withId id: String) -> OrbitTheme? {
        if let exact = themes.first(where: { $0.id == id }) {
            return exact
        }
        let normalized = id.lowercased()
            .replacingOccurrences(of: "-", with: "")
            .replacingOccurrences(of: "_", with: "")
        return themes.first {
            $0.id.lowercased()
                .replacingOccurrences(of: "-", with: "")
                .replacingOccurrences(of: "_", with: "") == normalized
        }
    }

    var userThemesPath: String { themesDir.path }

    @discardableResult
    func importExternalTheme(from url: URL) throws -> OrbitTheme {
        try FileManager.default.createDirectory(at: themesDir, withIntermediateDirectories: true)
        let ext = url.pathExtension.lowercased()
        let rawName = url.deletingPathExtension().lastPathComponent
        let sanitizedId = rawName
            .lowercased()
            .replacingOccurrences(of: " ", with: "-")
            .filter { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" }
        let themeId = sanitizedId.isEmpty ? "imported-\(Int(Date().timeIntervalSince1970))" : sanitizedId
        let destination = themesDir.appendingPathComponent("\(themeId).\(OrbitTheme.fileExtension)")

        if ext == OrbitTheme.fileExtension {
            let content = try String(contentsOf: url, encoding: .utf8)
            try content.write(to: destination, atomically: true, encoding: .utf8)
        } else if ext == "itermcolors" {
            let orbitText = try Self.convertITermColors(from: url, name: rawName)
            try orbitText.write(to: destination, atomically: true, encoding: .utf8)
        } else {
            let content = try String(contentsOf: url, encoding: .utf8)
            let orbitText = try Self.convertGhosttyTheme(content: content, name: rawName)
            try orbitText.write(to: destination, atomically: true, encoding: .utf8)
        }

        loadThemes()
        if let loaded = theme(withId: themeId) {
            return loaded
        }
        guard let parsed = OrbitTheme(from: destination) else {
            throw NSError(domain: "OrbitThemeImport", code: 1, userInfo: [NSLocalizedDescriptionKey: "无法解析导入的主题文件"])
        }
        return parsed
    }

    static func convertGhosttyTheme(content: String, name: String) throws -> String {
        var background = "#1e1e2e"
        var foreground = "#cdd6f4"
        var cursor = "#f5e0dc"
        var ansi: [Int: String] = [:]

        for rawLine in content.components(separatedBy: .newlines) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            if line.isEmpty || line.hasPrefix("#") { continue }
            guard let eq = line.firstIndex(of: "=") else { continue }
            let key = String(line[..<eq]).trimmingCharacters(in: .whitespaces).lowercased()
            let val = String(line[line.index(after: eq)...]).trimmingCharacters(in: .whitespaces)
            if key == "background" {
                background = normalizeHex(val)
            } else if key == "foreground" {
                foreground = normalizeHex(val)
            } else if key == "cursor-color" || key == "cursor" {
                cursor = normalizeHex(val)
            } else if key == "palette" {
                if let subEq = val.firstIndex(of: "="),
                   let idx = Int(String(val[..<subEq]).trimmingCharacters(in: .whitespaces)),
                   (0...15).contains(idx) {
                    let hex = String(val[val.index(after: subEq)...]).trimmingCharacters(in: .whitespaces)
                    ansi[idx] = normalizeHex(hex)
                }
            }
        }

        if ansi.isEmpty && background == "#1e1e2e" && foreground == "#cdd6f4" {
            throw NSError(domain: "OrbitThemeImport", code: 2, userInfo: [NSLocalizedDescriptionKey: "未识别到 Ghostty 配色字段"])
        }

        return renderOrbitTheme(name: name, background: background, foreground: foreground, cursor: cursor, ansi: ansi)
    }

    static func convertITermColors(from url: URL, name: String) throws -> String {
        let data = try Data(contentsOf: url)
        let plist = try PropertyListSerialization.propertyList(from: data, options: [], format: nil)
        guard let dict = plist as? [String: Any] else {
            throw NSError(domain: "OrbitThemeImport", code: 3, userInfo: [NSLocalizedDescriptionKey: "无效的 iTerm2 主题 plist 格式"])
        }
        func colorHex(_ key: String) -> String? {
            guard let entry = dict[key] as? [String: Any],
                  let r = entry["Red Component"] as? Double,
                  let g = entry["Green Component"] as? Double,
                  let b = entry["Blue Component"] as? Double else { return nil }
            let ri = max(0, min(255, Int((r * 255.0).rounded())))
            let gi = max(0, min(255, Int((g * 255.0).rounded())))
            let bi = max(0, min(255, Int((b * 255.0).rounded())))
            return String(format: "#%02x%02x%02x", ri, gi, bi)
        }
        let background = colorHex("Background Color") ?? "#1e1e2e"
        let foreground = colorHex("Foreground Color") ?? "#cdd6f4"
        let cursor = colorHex("Cursor Color") ?? foreground
        var ansi: [Int: String] = [:]
        for i in 0..<16 {
            if let hex = colorHex("Ansi \(i) Color") {
                ansi[i] = hex
            }
        }
        return renderOrbitTheme(name: name, background: background, foreground: foreground, cursor: cursor, ansi: ansi)
    }

    private static func normalizeHex(_ raw: String) -> String {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.hasPrefix("#") ? trimmed : "#\(trimmed)"
    }

    private static func renderOrbitTheme(
        name: String,
        background: String,
        foreground: String,
        cursor: String,
        ansi: [Int: String]
    ) -> String {
        let defaults = [
            "#45475a", "#f38ba8", "#a6e3a1", "#f9e2af",
            "#89b4fa", "#f5c2e7", "#94e2d5", "#bac2de",
            "#585b70", "#f38ba8", "#a6e3a1", "#f9e2af",
            "#89b4fa", "#f5c2e7", "#94e2d5", "#a6adc8"
        ]
        var lines = [
            "name = \(name)",
            "",
            "[palette]",
            "background = \(background)",
            "foreground = \(foreground)"
        ]
        for i in 0..<16 {
            lines.append("ansi-\(i) = \(ansi[i] ?? defaults[i])")
        }
        lines.append("")
        lines.append("[window]")
        lines.append("background = \(background)")
        lines.append("")
        lines.append("[cursor]")
        lines.append("color = \(cursor)")
        return lines.joined(separator: "\n") + "\n"
    }
}

// MARK: - Built-in theme generators

extension OrbitTheme {
    static let builtInLight = OrbitTheme(
        id: "light",
        name: "Light",
        colors: ThemeColors(
            background: (1.0, 1.0, 1.0),
            foreground: (0.114, 0.114, 0.122),
            windowBg: (0.96, 0.96, 0.97),
            cursor: (0.114, 0.114, 0.122),
            ansi: [
                (0x0000, 0x0000, 0x0000), (0xFF3B, 0x3B30, 0x30FF),
                (0x34C7, 0xC759, 0x59FF), (0xFF95, 0x9500, 0x00FF),
                (0x007A, 0x7AFF, 0xFF00), (0xAF52, 0x52DE, 0xDEFF),
                (0x5AC8, 0xC8FA, 0xFAFF), (0x8E8E, 0x8E93, 0x93FF),
                (0x6363, 0x6366, 0x66FF), (0xFF45, 0x453A, 0x3AFF),
                (0x30D1, 0xD158, 0x58FF), (0xFF9F, 0x9F0A, 0x0AFF),
                (0x0A84, 0x84FF, 0xFFFF), (0xBF5A, 0x5AF2, 0xF2FF),
                (0x64D2, 0xD2FF, 0xFFFF), (0x1D1D, 0x1D1F, 0x1FFF),
            ]
        )
    )

    static let builtInDark = OrbitTheme(
        id: "dark",
        name: "Dark",
        colors: ThemeColors(
            background: (0.110, 0.110, 0.118),
            foreground: (0.961, 0.961, 0.965),
            windowBg: (0.0, 0.0, 0.0),
            cursor: (0.961, 0.961, 0.965),
            ansi: [
                (0x1C1C, 0x1C1E, 0x1EFF), (0xFF45, 0x453A, 0x3AFF),
                (0x30D1, 0xD158, 0x58FF), (0xFF9F, 0x9F0A, 0x0AFF),
                (0x0A84, 0x84FF, 0xFFFF), (0xBF5A, 0x5AF2, 0xF2FF),
                (0x64D2, 0xD2FF, 0xFFFF), (0x9898, 0x989D, 0x9DFF),
                (0x3939, 0x393B, 0x3BFF), (0xFF45, 0x453A, 0x3AFF),
                (0x30D1, 0xD158, 0x58FF), (0xFF9F, 0x9F0A, 0x0AFF),
                (0x0A84, 0x84FF, 0xFFFF), (0xBF5A, 0x5AF2, 0xF2FF),
                (0x64D2, 0xD2FF, 0xFFFF), (0xF5F5, 0xF5F7, 0xF7FF),
            ]
        )
    )

    static let builtInCatppuccinLatte = OrbitTheme(
        id: "catppuccinLatte",
        name: "Catppuccin Latte",
        colors: ThemeColors(
            background: (0.937, 0.945, 0.961),
            foreground: (0.298, 0.310, 0.412),
            windowBg: (0.902, 0.914, 0.937),
            cursor: (0.863, 0.541, 0.471),
            ansi: [
                (0x5C5C, 0x5F5F, 0x7777), (0xD2D2, 0x0F0F, 0x3939),
                (0x4040, 0xA0A0, 0x2B2B), (0xDFDF, 0x8E8E, 0x1D1D),
                (0x1E1E, 0x6666, 0xF5F5), (0xEAEA, 0x7676, 0xCBCB),
                (0x1717, 0x9292, 0x9999), (0xACAC, 0xB0B0, 0xBEBE),
                (0x6C6C, 0x6F6F, 0x8585), (0xD2D2, 0x0F0F, 0x3939),
                (0x4040, 0xA0A0, 0x2B2B), (0xDFDF, 0x8E8E, 0x1D1D),
                (0x1E1E, 0x6666, 0xF5F5), (0xEAEA, 0x7676, 0xCBCB),
                (0x1717, 0x9292, 0x9999), (0xBCBC, 0xC0C0, 0xCCCC),
            ]
        )
    )

    static let builtInCatppuccinFrappe = OrbitTheme(
        id: "catppuccinFrappe",
        name: "Catppuccin Frappé",
        colors: ThemeColors(
            background: (0.188, 0.204, 0.275),
            foreground: (0.776, 0.816, 0.961),
            windowBg: (0.161, 0.173, 0.235),
            cursor: (0.949, 0.835, 0.812),
            ansi: [
                (0x5151, 0x5757, 0x6D6D), (0xE7E7, 0x8282, 0x8484),
                (0xA6A6, 0xD1D1, 0x8989), (0xE5E5, 0xC8C8, 0x9090),
                (0x8C8C, 0xAAAA, 0xEEEE), (0xF4F4, 0xB8B8, 0xE4E4),
                (0x8181, 0xC8C8, 0xBEBE), (0xB5B5, 0xBFBF, 0xE2E2),
                (0x6262, 0x6868, 0x8080), (0xE7E7, 0x8282, 0x8484),
                (0xA6A6, 0xD1D1, 0x8989), (0xE5E5, 0xC8C8, 0x9090),
                (0x8C8C, 0xAAAA, 0xEEEE), (0xF4F4, 0xB8B8, 0xE4E4),
                (0x8181, 0xC8C8, 0xBEBE), (0xA5A5, 0xADAD, 0xCECE),
            ]
        )
    )

    static let builtInCatppuccinMacchiato = OrbitTheme(
        id: "catppuccinMacchiato",
        name: "Catppuccin Macchiato",
        colors: ThemeColors(
            background: (0.141, 0.153, 0.227),
            foreground: (0.792, 0.827, 0.961),
            windowBg: (0.118, 0.125, 0.188),
            cursor: (0.957, 0.859, 0.839),
            ansi: [
                (0x4949, 0x4D4D, 0x6464), (0xEDED, 0x8787, 0x9696),
                (0xA6A6, 0xDADA, 0x9595), (0xEEEE, 0xD4D4, 0x9F9F),
                (0x8A8A, 0xADAD, 0xF4F4), (0xF5F5, 0xBDBD, 0xE6E6),
                (0x8B8B, 0xD5D5, 0xCACA), (0xB8B8, 0xC0C0, 0xE0E0),
                (0x5B5B, 0x6060, 0x7878), (0xEDED, 0x8787, 0x9696),
                (0xA6A6, 0xDADA, 0x9595), (0xEEEE, 0xD4D4, 0x9F9F),
                (0x8A8A, 0xADAD, 0xF4F4), (0xF5F5, 0xBDBD, 0xE6E6),
                (0x8B8B, 0xD5D5, 0xCACA), (0xA5A5, 0xADAD, 0xCBCB),
            ]
        )
    )

    static let builtInCatppuccinMocha = OrbitTheme(
        id: "catppuccinMocha",
        name: "Catppuccin Mocha",
        colors: ThemeColors(
            background: (0.118, 0.118, 0.180),
            foreground: (0.804, 0.827, 0.957),
            windowBg: (0.067, 0.067, 0.106),
            cursor: (0.961, 0.878, 0.863),
            ansi: [
                (0x4545, 0x4747, 0x5A5A), (0xF3F3, 0x8B8B, 0xA8A8),
                (0xA6A6, 0xE3E3, 0xA1A1), (0xF9F9, 0xE2E2, 0xAFAF),
                (0x8989, 0xB4B4, 0xFAFA), (0xF5F5, 0xC2C2, 0xE7E7),
                (0x9494, 0xE2E2, 0xD5D5), (0xBABA, 0xC2C2, 0xDEDE),
                (0x5858, 0x5B5B, 0x7070), (0xF3F3, 0x8B8B, 0xA8A8),
                (0xA6A6, 0xE3E3, 0xA1A1), (0xF9F9, 0xE2E2, 0xAFAF),
                (0x8989, 0xB4B4, 0xFAFA), (0xF5F5, 0xC2C2, 0xE7E7),
                (0x9494, 0xE2E2, 0xD5D5), (0xA6A6, 0xADAD, 0xC8C8),
            ]
        )
    )

    static let builtInDracula = OrbitTheme(
        id: "dracula",
        name: "Dracula",
        colors: ThemeColors(
            background: (0.157, 0.165, 0.212),
            foreground: (0.973, 0.973, 0.949),
            windowBg: (0.043, 0.051, 0.075),
            cursor: (0.973, 0.973, 0.949),
            ansi: [
                (0x2121, 0x2222, 0x2C2C), (0xFFFF, 0x5555, 0x5555),
                (0x5050, 0xFAFA, 0x7B7B), (0xF1F1, 0xFAFA, 0x8C8C),
                (0xBDBD, 0x9393, 0xF9F9), (0xFFFF, 0x7979, 0xC6C6),
                (0x8B8B, 0xE9E9, 0xFDFD), (0xF8F8, 0xF8F8, 0xF2F2),
                (0x6262, 0x7272, 0xA4A4), (0xFFFF, 0x6E6E, 0x6E6E),
                (0x6969, 0xFFFF, 0x9494), (0xFFFF, 0xFFFF, 0xA5A5),
                (0xD6D6, 0xACAC, 0xFFFF), (0xFFFF, 0x9292, 0xDFDF),
                (0xA4A4, 0xFFFF, 0xFFFF), (0xFFFF, 0xFFFF, 0xFFFF),
            ]
        )
    )

    static let builtInTokyoNight = OrbitTheme(
        id: "tokyoNight",
        name: "Tokyo Night",
        colors: ThemeColors(
            background: (0.102, 0.106, 0.149),
            foreground: (0.663, 0.694, 0.839),
            windowBg: (0.059, 0.059, 0.078),
            cursor: (0.663, 0.694, 0.839),
            ansi: [
                (0x1515, 0x1616, 0x1E1E), (0xF7F7, 0x7676, 0x8E8E),
                (0x9E9E, 0xCECE, 0x6A6A), (0xE0E0, 0xAFAF, 0x6868),
                (0x7A7A, 0xA2A2, 0xF7F7), (0xBBBB, 0x9A9A, 0xF7F7),
                (0x7D7D, 0xCFCF, 0xFFFF), (0xA9A9, 0xB1B1, 0xD6D6),
                (0x4141, 0x4848, 0x6868), (0xF7F7, 0x7676, 0x8E8E),
                (0x9E9E, 0xCECE, 0x6A6A), (0xE0E0, 0xAFAF, 0x6868),
                (0x7A7A, 0xA2A2, 0xF7F7), (0xBBBB, 0x9A9A, 0xF7F7),
                (0x7D7D, 0xCFCF, 0xFFFF), (0xC0C0, 0xCACA, 0xF5F5),
            ]
        )
    )

    static let builtInNord = OrbitTheme(
        id: "nord",
        name: "Nord",
        colors: ThemeColors(
            background: (0.180, 0.204, 0.251),
            foreground: (0.847, 0.871, 0.914),
            windowBg: (0.098, 0.118, 0.157),
            cursor: (0.847, 0.871, 0.914),
            ansi: [
                (0x3B3B, 0x4242, 0x5252), (0xBFBF, 0x6161, 0x6A6A),
                (0xA3A3, 0xBEBE, 0x8C8C), (0xEBEB, 0xCBCB, 0x8B8B),
                (0x8181, 0xA1A1, 0xC1C1), (0xB4B4, 0x8E8E, 0xADAD),
                (0x8F8F, 0xBCBC, 0xBBBB), (0xD8D8, 0xDEDE, 0xE9E9),
                (0x4C4C, 0x5656, 0x6A6A), (0xBFBF, 0x6161, 0x6A6A),
                (0xA3A3, 0xBEBE, 0x8C8C), (0xEBEB, 0xCBCB, 0x8B8B),
                (0x8181, 0xA1A1, 0xC1C1), (0xB4B4, 0x8E8E, 0xADAD),
                (0x8F8F, 0xBCBC, 0xBBBB), (0xECEC, 0xEFEF, 0xF4F4),
            ]
        )
    )

    static let builtInSolarizedDark = OrbitTheme(
        id: "solarizedDark",
        name: "Solarized Dark",
        colors: ThemeColors(
            background: (0.000, 0.169, 0.212),
            foreground: (0.514, 0.580, 0.588),
            windowBg: (0.000, 0.118, 0.149),
            cursor: (0.514, 0.580, 0.588),
            ansi: [
                (0x0707, 0x3636, 0x4242), (0xDCDC, 0x3232, 0x2F2F),
                (0x8585, 0x9999, 0x0000), (0xB5B5, 0x8989, 0x0000),
                (0x2626, 0x8B8B, 0xD2D2), (0x6C6C, 0x7171, 0xC4C4),
                (0x2A2A, 0xA1A1, 0x9898), (0xEEEE, 0xE8E8, 0xD5D5),
                (0x0000, 0x2B2B, 0x3636), (0xCBCB, 0x4B4B, 0x1616),
                (0x5858, 0x6E6E, 0x7575), (0x6565, 0x7B7B, 0x8383),
                (0x8383, 0x9494, 0x9696), (0x6C6C, 0x7171, 0xC4C4),
                (0x9393, 0xA1A1, 0xA1A1), (0xFDFD, 0xF6F6, 0xE3E3),
            ]
        )
    )

    static let builtInGruvboxDark = OrbitTheme(
        id: "gruvboxDark",
        name: "Gruvbox Dark",
        colors: ThemeColors(
            background: (0.157, 0.157, 0.157),
            foreground: (0.835, 0.769, 0.631),
            windowBg: (0.114, 0.125, 0.129),
            cursor: (0.835, 0.769, 0.631),
            ansi: [
                (0x1D1D, 0x2020, 0x2121), (0xCCCC, 0x2424, 0x1D1D),
                (0x9898, 0x9797, 0x1A1A), (0xD7D7, 0x9999, 0x2121),
                (0x4545, 0x8585, 0x8888), (0xB1B1, 0x6262, 0xD8D8),
                (0x6868, 0x9D9D, 0x6A6A), (0xA8A8, 0x9999, 0x8484),
                (0x5050, 0x4949, 0x4545), (0xFBFB, 0x4949, 0x3434),
                (0xB8B8, 0xBBBB, 0x2626), (0xFAFA, 0xBDBD, 0x2F2F),
                (0x8383, 0xA5A5, 0x9898), (0xD3D3, 0x8686, 0x9B9B),
                (0x8E8E, 0xC0C0, 0x7C7C), (0xEBEB, 0xDBDB, 0xB2B2),
            ]
        )
    )

    static let allBuiltIn: [OrbitTheme] = [
        .builtInLight, .builtInDark,
        .builtInCatppuccinLatte, .builtInCatppuccinFrappe,
        .builtInCatppuccinMacchiato, .builtInCatppuccinMocha,
        .builtInDracula, .builtInTokyoNight, .builtInNord,
        .builtInSolarizedDark, .builtInGruvboxDark,
    ]
}
