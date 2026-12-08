import Foundation

struct SnippetParameter: Identifiable, Equatable {
    let name: String
    let defaultValue: String
    var id: String { name }
}

enum SnippetTemplateResolver {
    static let builtInVariables: Set<String> = [
        "host", "user", "port", "server_name", "group"
    ]

    private static let historyDefaultsKey = "orbitSnippetParamHistory"
    private static let placeholderRegex = try! NSRegularExpression(
        pattern: #"\{\{\s*([a-zA-Z0-9_\-\u4e00-\u9fa5]+)(?::([^}]*))?\s*\}\}"#
    )

    static func extractCustomParameters(from template: String) -> [SnippetParameter] {
        let ns = template as NSString
        let matches = placeholderRegex.matches(in: template, range: NSRange(location: 0, length: ns.length))
        var seen: Set<String> = []
        var result: [SnippetParameter] = []
        for match in matches {
            guard match.numberOfRanges >= 2 else { continue }
            let name = ns.substring(with: match.range(at: 1)).trimmingCharacters(in: .whitespaces)
            guard !name.isEmpty, !builtInVariables.contains(name), !seen.contains(name) else { continue }
            seen.insert(name)
            let defaultVal: String
            if match.numberOfRanges >= 3, match.range(at: 2).location != NSNotFound {
                defaultVal = ns.substring(with: match.range(at: 2))
            } else {
                defaultVal = ""
            }
            result.append(SnippetParameter(name: name, defaultValue: defaultVal))
        }
        return result
    }

    static func resolve(
        template: String,
        server: Server?,
        customValues: [String: String]
    ) -> String {
        let ns = template as NSString
        let matches = placeholderRegex.matches(in: template, range: NSRange(location: 0, length: ns.length))
        var output = template
        for match in matches.reversed() {
            guard match.numberOfRanges >= 2 else { continue }
            let name = ns.substring(with: match.range(at: 1)).trimmingCharacters(in: .whitespaces)
            let defaultVal: String
            if match.numberOfRanges >= 3, match.range(at: 2).location != NSNotFound {
                defaultVal = ns.substring(with: match.range(at: 2))
            } else {
                defaultVal = ""
            }
            let replacement: String
            switch name {
            case "host": replacement = server?.host ?? ""
            case "user": replacement = server?.username ?? ""
            case "port": replacement = server.map { String($0.port) } ?? ""
            case "server_name": replacement = server?.name ?? ""
            case "group": replacement = server?.group_name ?? ""
            default:
                if let provided = customValues[name], !provided.isEmpty {
                    replacement = provided
                } else {
                    replacement = defaultVal
                }
            }
            if let range = Range(match.range, in: output) {
                output.replaceSubrange(range, with: replacement)
            }
        }
        return output
    }

    static func loadHistory(defaults: UserDefaults = .standard) -> [String: String] {
        defaults.dictionary(forKey: historyDefaultsKey) as? [String: String] ?? [:]
    }

    static func saveHistory(_ values: [String: String], defaults: UserDefaults = .standard) {
        var merged = loadHistory(defaults: defaults)
        for (k, v) in values where !v.isEmpty {
            merged[k] = v
        }
        if merged.count > 200 {
            let trimmed = Dictionary(uniqueKeysWithValues: merged.prefix(200).map { ($0.key, $0.value) })
            defaults.set(trimmed, forKey: historyDefaultsKey)
        } else {
            defaults.set(merged, forKey: historyDefaultsKey)
        }
    }
}
