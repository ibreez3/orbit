import Foundation

enum Osc7DirectoryParser {
    static func parse(_ raw: String?) -> String? {
        guard let raw else { return nil }
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }

        let rawPath: String
        if trimmed.lowercased().hasPrefix("file://") {
            let afterScheme = String(trimmed.dropFirst("file://".count))
            if afterScheme.hasPrefix("/") {
                rawPath = afterScheme
            } else if let slashIdx = afterScheme.firstIndex(of: "/") {
                rawPath = String(afterScheme[slashIdx...])
            } else {
                return nil
            }
        } else if trimmed.hasPrefix("/") {
            rawPath = trimmed
        } else {
            return nil
        }

        let withoutQueryOrFragment: String
        if let cutIdx = rawPath.firstIndex(where: { $0 == "?" || $0 == "#" }) {
            withoutQueryOrFragment = String(rawPath[..<cutIdx])
        } else {
            withoutQueryOrFragment = rawPath
        }

        guard let decoded = withoutQueryOrFragment.removingPercentEncoding else {
            return nil
        }
        guard decoded.hasPrefix("/") else { return nil }

        for scalar in decoded.unicodeScalars {
            if scalar.value == 0 || scalar.value < 0x20 || scalar.value == 0x7F {
                return nil
            }
        }

        var normalized = decoded
        while normalized.count > 1 && normalized.hasSuffix("/") {
            normalized.removeLast()
        }
        return normalized
    }
}
