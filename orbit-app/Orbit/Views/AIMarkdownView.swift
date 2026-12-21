import AppKit
import SwiftUI

enum AIMarkdownColumnAlignment: Equatable {
    case leading
    case center
    case trailing

    var horizontalAlignment: HorizontalAlignment {
        switch self {
        case .leading: return .leading
        case .center: return .center
        case .trailing: return .trailing
        }
    }

    var textAlignment: TextAlignment {
        switch self {
        case .leading: return .leading
        case .center: return .center
        case .trailing: return .trailing
        }
    }
}

struct AIOrderedListItem: Equatable {
    let number: String
    let text: String
}

enum AIMarkdownBlock: Identifiable, Equatable {
    case heading(id: Int, level: Int, text: String)
    case paragraph(id: Int, text: String)
    case codeBlock(id: Int, language: String, code: String, isClosed: Bool)
    case table(id: Int, headers: [String], alignments: [AIMarkdownColumnAlignment], rows: [[String]])
    case unorderedList(id: Int, items: [String])
    case orderedList(id: Int, items: [AIOrderedListItem])
    case blockquote(id: Int, text: String)
    case divider(id: Int)

    var id: Int {
        switch self {
        case .heading(let id, _, _),
             .paragraph(let id, _),
             .codeBlock(let id, _, _, _),
             .table(let id, _, _, _),
             .unorderedList(let id, _),
             .orderedList(let id, _),
             .blockquote(let id, _),
             .divider(let id):
            return id
        }
    }
}

enum AIMarkdownParser {
    static func parseBlocks(_ markdown: String) -> [AIMarkdownBlock] {
        let normalized = markdown.replacingOccurrences(of: "\r\n", with: "\n")
            .replacingOccurrences(of: "\r", with: "\n")
        let lines = normalized.components(separatedBy: "\n")
        var blocks: [AIMarkdownBlock] = []
        var nextId = 0
        var i = 0

        func allocId() -> Int {
            defer { nextId += 1 }
            return nextId
        }

        while i < lines.count {
            let line = lines[i]
            let trimmed = line.trimmingCharacters(in: .whitespaces)

            if trimmed.isEmpty {
                i += 1
                continue
            }

            if let fence = parseFenceOpen(trimmed) {
                var codeLines: [String] = []
                i += 1
                var closed = false
                while i < lines.count {
                    let innerTrimmed = lines[i].trimmingCharacters(in: .whitespaces)
                    if innerTrimmed.hasPrefix(fence.marker) && innerTrimmed.drop(while: { $0 == fence.marker.first }).isEmpty {
                        closed = true
                        i += 1
                        break
                    }
                    codeLines.append(lines[i])
                    i += 1
                }
                blocks.append(.codeBlock(
                    id: allocId(),
                    language: fence.language,
                    code: codeLines.joined(separator: "\n"),
                    isClosed: closed
                ))
                continue
            }

            if isHorizontalRule(trimmed) {
                blocks.append(.divider(id: allocId()))
                i += 1
                continue
            }

            if let heading = parseHeading(trimmed) {
                blocks.append(.heading(id: allocId(), level: heading.level, text: heading.text))
                i += 1
                continue
            }

            if i + 1 < lines.count,
               let alignments = parseTableSeparator(lines[i + 1]),
               looksLikeTableRow(line) {
                let headers = splitTableCells(line)
                i += 2
                var rows: [[String]] = []
                while i < lines.count {
                    let rowLine = lines[i]
                    if rowLine.trimmingCharacters(in: .whitespaces).isEmpty || !looksLikeTableRow(rowLine) {
                        break
                    }
                    var cells = splitTableCells(rowLine)
                    if cells.count < headers.count {
                        cells.append(contentsOf: Array(repeating: "", count: headers.count - cells.count))
                    } else if cells.count > headers.count {
                        cells = Array(cells.prefix(headers.count))
                    }
                    rows.append(cells)
                    i += 1
                }
                let paddedAlignments = (0..<headers.count).map { idx in
                    idx < alignments.count ? alignments[idx] : .leading
                }
                blocks.append(.table(id: allocId(), headers: headers, alignments: paddedAlignments, rows: rows))
                continue
            }

            if trimmed.hasPrefix(">") {
                var quoteLines: [String] = []
                while i < lines.count {
                    let qt = lines[i].trimmingCharacters(in: .whitespaces)
                    guard qt.hasPrefix(">") else { break }
                    var stripped = String(qt.dropFirst())
                    if stripped.hasPrefix(" ") { stripped.removeFirst() }
                    quoteLines.append(stripped)
                    i += 1
                }
                blocks.append(.blockquote(id: allocId(), text: quoteLines.joined(separator: "\n")))
                continue
            }

            if parseUnorderedListItem(trimmed) != nil {
                var items: [String] = []
                while i < lines.count {
                    let lt = lines[i].trimmingCharacters(in: .whitespaces)
                    if let item = parseUnorderedListItem(lt) {
                        items.append(item)
                        i += 1
                    } else {
                        break
                    }
                }
                blocks.append(.unorderedList(id: allocId(), items: items))
                continue
            }

            if parseOrderedListItem(trimmed) != nil {
                var items: [AIOrderedListItem] = []
                while i < lines.count {
                    let lt = lines[i].trimmingCharacters(in: .whitespaces)
                    if let item = parseOrderedListItem(lt) {
                        items.append(AIOrderedListItem(number: item.number, text: item.text))
                        i += 1
                    } else {
                        break
                    }
                }
                blocks.append(.orderedList(id: allocId(), items: items))
                continue
            }

            var paragraphLines: [String] = []
            while i < lines.count {
                let pLine = lines[i]
                let pTrim = pLine.trimmingCharacters(in: .whitespaces)
                if pTrim.isEmpty
                    || parseFenceOpen(pTrim) != nil
                    || isHorizontalRule(pTrim)
                    || parseHeading(pTrim) != nil
                    || pTrim.hasPrefix(">")
                    || parseUnorderedListItem(pTrim) != nil
                    || parseOrderedListItem(pTrim) != nil {
                    break
                }
                if i + 1 < lines.count && looksLikeTableRow(pLine) && parseTableSeparator(lines[i + 1]) != nil {
                    break
                }
                paragraphLines.append(pLine)
                i += 1
            }
            if !paragraphLines.isEmpty {
                blocks.append(.paragraph(id: allocId(), text: paragraphLines.joined(separator: "\n")))
            } else {
                i += 1
            }
        }

        return blocks
    }

    static func parseInline(_ text: String, baseSize: CGFloat = 12.5) -> AttributedString {
        var result = AttributedString()
        let chars = Array(text)
        let count = chars.count
        var i = 0
        var plainBuffer = ""

        func flushPlain() {
            if !plainBuffer.isEmpty {
                result.append(AttributedString(plainBuffer))
                plainBuffer.removeAll(keepingCapacity: true)
            }
        }

        while i < count {
            let c = chars[i]

            if c == "`" {
                var end = i + 1
                while end < count && chars[end] != "`" {
                    end += 1
                }
                if end < count && end > i + 1 {
                    flushPlain()
                    let codeText = String(chars[(i + 1)..<end])
                    var attr = AttributedString(" \(codeText) ")
                    attr.font = TerminalRenderSettings.swiftUICodeFont(size: max(11, baseSize - 1))
                    attr.backgroundColor = Color.primary.opacity(0.08)
                    result.append(attr)
                    i = end + 1
                    continue
                }
            }

            if c == "*" && i + 1 < count && chars[i + 1] == "*" {
                if let end = findClosingDouble(chars, marker: "*", from: i + 2) {
                    let inner = String(chars[(i + 2)..<end])
                    if !inner.trimmingCharacters(in: .whitespaces).isEmpty {
                        flushPlain()
                        var attr = parseInline(inner, baseSize: baseSize)
                        attr.font = .system(size: baseSize, weight: .semibold)
                        result.append(attr)
                        i = end + 2
                        continue
                    }
                }
            }

            if c == "~" && i + 1 < count && chars[i + 1] == "~" {
                if let end = findClosingDouble(chars, marker: "~", from: i + 2) {
                    let inner = String(chars[(i + 2)..<end])
                    if !inner.trimmingCharacters(in: .whitespaces).isEmpty {
                        flushPlain()
                        var attr = parseInline(inner, baseSize: baseSize)
                        attr.strikethroughStyle = .single
                        attr.foregroundColor = .secondary
                        result.append(attr)
                        i = end + 2
                        continue
                    }
                }
            }

            if c == "*" && (i + 1 < count && chars[i + 1] != " " && chars[i + 1] != "*") {
                if let end = findClosingSingleAsterisk(chars, from: i + 1) {
                    let inner = String(chars[(i + 1)..<end])
                    if !inner.isEmpty && !inner.hasSuffix(" ") {
                        flushPlain()
                        var attr = AttributedString(inner)
                        attr.font = .system(size: baseSize).italic()
                        result.append(attr)
                        i = end + 1
                        continue
                    }
                }
            }

            if c == "[" {
                if let link = parseLink(chars, from: i) {
                    flushPlain()
                    var attr = AttributedString(link.label)
                    attr.foregroundColor = .accentColor
                    attr.underlineStyle = .single
                    if let url = URL(string: link.url) {
                        attr.link = url
                    }
                    result.append(attr)
                    i = link.nextIndex
                    continue
                }
            }

            plainBuffer.append(c)
            i += 1
        }

        flushPlain()
        return result
    }

    static func highlightCode(_ code: String, language: String) -> AttributedString {
        let lowerLang = language.lowercased()
        let isShell = lowerLang.isEmpty || ["sh", "bash", "zsh", "shell", "command", "execute"].contains(lowerLang)
        let isSQL = lowerLang == "sql"
        let lines = code.components(separatedBy: "\n")
        var result = AttributedString()

        let shellKeywords: Set<String> = [
            "if", "then", "else", "elif", "fi", "for", "in", "do", "done", "while", "until",
            "case", "esac", "function", "return", "local", "declare", "export", "continue", "break",
        ]
        let sqlKeywords: Set<String> = [
            "SELECT", "FROM", "WHERE", "JOIN", "LEFT", "RIGHT", "INNER", "OUTER", "ON", "AS",
            "GROUP", "BY", "ORDER", "LIMIT", "OFFSET", "INSERT", "INTO", "VALUES", "UPDATE",
            "SET", "DELETE", "CREATE", "TABLE", "ALTER", "DROP", "INDEX", "AND", "OR", "NOT", "NULL",
        ]

        for (lineIdx, line) in lines.enumerated() {
            if lineIdx > 0 {
                result.append(AttributedString("\n"))
            }
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if (isShell && trimmed.hasPrefix("#")) || (isSQL && trimmed.hasPrefix("--")) {
                var commentAttr = AttributedString(line)
                commentAttr.foregroundColor = Color.secondary.opacity(0.85)
                result.append(commentAttr)
                continue
            }

            if !isShell && !isSQL {
                result.append(AttributedString(line))
                continue
            }

            let chars = Array(line)
            var i = 0
            while i < chars.count {
                let ch = chars[i]
                if ch == "\"" || ch == "'" {
                    let quote = ch
                    var end = i + 1
                    var esc = false
                    while end < chars.count {
                        if esc {
                            esc = false
                        } else if chars[end] == "\\" && quote == "\"" {
                            esc = true
                        } else if chars[end] == quote {
                            end += 1
                            break
                        }
                        end += 1
                    }
                    var strAttr = AttributedString(String(chars[i..<end]))
                    strAttr.foregroundColor = Color.orange
                    result.append(strAttr)
                    i = end
                    continue
                }

                if isShell && ch == "$" {
                    var end = i + 1
                    if end < chars.count && chars[end] == "{" {
                        while end < chars.count && chars[end] != "}" { end += 1 }
                        if end < chars.count { end += 1 }
                    } else if end < chars.count && chars[end] == "(" {
                        end += 1
                    } else {
                        while end < chars.count && (chars[end].isLetter || chars[end].isNumber || chars[end] == "_") {
                            end += 1
                        }
                    }
                    var varAttr = AttributedString(String(chars[i..<end]))
                    varAttr.foregroundColor = Color.cyan
                    result.append(varAttr)
                    i = end
                    continue
                }

                if isShell && (ch == "|" || ch == ";" || ch == "&") {
                    var opAttr = AttributedString(String(ch))
                    opAttr.foregroundColor = Color.purple
                    result.append(opAttr)
                    i += 1
                    continue
                }

                if ch.isLetter || ch == "_" || (isShell && ch == "-") {
                    var end = i + 1
                    while end < chars.count && (chars[end].isLetter || chars[end].isNumber || chars[end] == "_" || chars[end] == "-") {
                        end += 1
                    }
                    let token = String(chars[i..<end])
                    var tokAttr = AttributedString(token)
                    if isShell && shellKeywords.contains(token) {
                        tokAttr.foregroundColor = Color.blue
                        tokAttr.font = .system(size: 11.5, weight: .semibold, design: .monospaced)
                    } else if isShell && token.hasPrefix("-") && token.count > 1 && (i == 0 || chars[i - 1] == " ") {
                        tokAttr.foregroundColor = Color.teal
                    } else if isSQL && sqlKeywords.contains(token.uppercased()) {
                        tokAttr.foregroundColor = Color.blue
                        tokAttr.font = .system(size: 11.5, weight: .semibold, design: .monospaced)
                    }
                    result.append(tokAttr)
                    i = end
                    continue
                }

                result.append(AttributedString(String(ch)))
                i += 1
            }
        }
        return result
    }

    private static func parseFenceOpen(_ trimmed: String) -> (marker: String, language: String)? {
        if trimmed.hasPrefix("```") {
            let lang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
            return ("```", lang)
        }
        if trimmed.hasPrefix("~~~") {
            let lang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
            return ("~~~", lang)
        }
        return nil
    }

    private static func isHorizontalRule(_ trimmed: String) -> Bool {
        let stripped = trimmed.replacingOccurrences(of: " ", with: "")
        guard stripped.count >= 3 else { return false }
        return stripped.allSatisfy { $0 == "-" }
            || stripped.allSatisfy { $0 == "*" }
            || stripped.allSatisfy { $0 == "_" }
    }

    private static func parseHeading(_ trimmed: String) -> (level: Int, text: String)? {
        var hashes = 0
        for ch in trimmed {
            if ch == "#" { hashes += 1 } else { break }
        }
        guard (1...4).contains(hashes), trimmed.count > hashes else { return nil }
        let idx = trimmed.index(trimmed.startIndex, offsetBy: hashes)
        guard trimmed[idx] == " " else { return nil }
        let title = String(trimmed[trimmed.index(after: idx)...]).trimmingCharacters(in: .whitespaces)
        return title.isEmpty ? nil : (hashes, title)
    }

    private static func looksLikeTableRow(_ line: String) -> Bool {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        return trimmed.contains("|") && splitTableCells(trimmed).count >= 2
    }

    private static func parseTableSeparator(_ line: String) -> [AIMarkdownColumnAlignment]? {
        let trimmed = line.trimmingCharacters(in: .whitespaces)
        guard trimmed.contains("|") && trimmed.contains("-") else { return nil }
        let cells = splitTableCells(trimmed)
        guard cells.count >= 2 else { return nil }
        var alignments: [AIMarkdownColumnAlignment] = []
        for rawCell in cells {
            let cell = rawCell.trimmingCharacters(in: .whitespaces)
            guard !cell.isEmpty else { return nil }
            let leftColon = cell.hasPrefix(":")
            let rightColon = cell.hasSuffix(":")
            let inner = cell.trimmingCharacters(in: CharacterSet(charactersIn: ":"))
            guard inner.count >= 2 && inner.allSatisfy({ $0 == "-" }) else { return nil }
            if leftColon && rightColon {
                alignments.append(.center)
            } else if rightColon {
                alignments.append(.trailing)
            } else {
                alignments.append(.leading)
            }
        }
        return alignments
    }

    private static func splitTableCells(_ line: String) -> [String] {
        var working = line.trimmingCharacters(in: .whitespaces)
        if working.hasPrefix("|") { working.removeFirst() }
        if working.hasSuffix("|") && !working.hasSuffix("\\|") { working.removeLast() }
        var cells: [String] = []
        var current = ""
        var escaped = false
        for ch in working {
            if escaped {
                current.append(ch)
                escaped = false
            } else if ch == "\\" {
                escaped = true
            } else if ch == "|" {
                cells.append(current.trimmingCharacters(in: .whitespaces))
                current = ""
            } else {
                current.append(ch)
            }
        }
        cells.append(current.trimmingCharacters(in: .whitespaces))
        return cells
    }

    private static func parseUnorderedListItem(_ trimmed: String) -> String? {
        guard trimmed.count >= 2 else { return nil }
        let first = trimmed.first!
        guard first == "-" || first == "*" || first == "+" else { return nil }
        let secondIdx = trimmed.index(after: trimmed.startIndex)
        guard trimmed[secondIdx] == " " else { return nil }
        return String(trimmed[trimmed.index(after: secondIdx)...]).trimmingCharacters(in: .whitespaces)
    }

    private static func parseOrderedListItem(_ trimmed: String) -> (number: String, text: String)? {
        var digits = ""
        var idx = trimmed.startIndex
        while idx < trimmed.endIndex && trimmed[idx].isNumber {
            digits.append(trimmed[idx])
            idx = trimmed.index(after: idx)
        }
        guard !digits.isEmpty, idx < trimmed.endIndex, trimmed[idx] == "." else { return nil }
        let next = trimmed.index(after: idx)
        guard next < trimmed.endIndex, trimmed[next] == " " else { return nil }
        let text = String(trimmed[trimmed.index(after: next)...]).trimmingCharacters(in: .whitespaces)
        return (digits, text)
    }

    private static func findClosingDouble(_ chars: [Character], marker: Character, from start: Int) -> Int? {
        var idx = start
        while idx + 1 < chars.count {
            if chars[idx] == marker && chars[idx + 1] == marker {
                return idx
            }
            idx += 1
        }
        return nil
    }

    private static func findClosingSingleAsterisk(_ chars: [Character], from start: Int) -> Int? {
        var idx = start
        while idx < chars.count {
            if chars[idx] == "*" {
                let prevIsStar = idx > 0 && chars[idx - 1] == "*"
                let nextIsStar = idx + 1 < chars.count && chars[idx + 1] == "*"
                if !prevIsStar && !nextIsStar {
                    return idx
                }
            }
            if chars[idx] == "\n" { return nil }
            idx += 1
        }
        return nil
    }

    private static func parseLink(_ chars: [Character], from start: Int) -> (label: String, url: String, nextIndex: Int)? {
        var closeBracket = start + 1
        while closeBracket < chars.count && chars[closeBracket] != "]" {
            if chars[closeBracket] == "\n" { return nil }
            closeBracket += 1
        }
        guard closeBracket + 1 < chars.count, chars[closeBracket + 1] == "(" else { return nil }
        var closeParen = closeBracket + 2
        while closeParen < chars.count && chars[closeParen] != ")" {
            if chars[closeParen] == "\n" { return nil }
            closeParen += 1
        }
        guard closeParen < chars.count else { return nil }
        let label = String(chars[(start + 1)..<closeBracket])
        let url = String(chars[(closeBracket + 2)..<closeParen])
        guard !label.isEmpty, !url.isEmpty else { return nil }
        return (label, url, closeParen + 1)
    }
}

struct AIMarkdownView: View {
    let text: String
    var canRunShellCommands: Bool = false
    var onInsertCommand: ((String) -> Void)? = nil
    var onRunCommand: ((String) -> Void)? = nil

    private var blocks: [AIMarkdownBlock] {
        AIMarkdownParser.parseBlocks(text)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            ForEach(blocks) { block in
                blockView(block)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    @ViewBuilder
    private func blockView(_ block: AIMarkdownBlock) -> some View {
        switch block {
        case .heading(_, let level, let headingText):
            let size: CGFloat = level == 1 ? 15 : (level == 2 ? 14 : 13)
            Text(AIMarkdownParser.parseInline(headingText, baseSize: size))
                .font(.system(size: size, weight: .semibold))
                .foregroundStyle(.primary)
                .textSelection(.enabled)
                .padding(.top, level <= 2 ? 4 : 2)

        case .paragraph(_, let paraText):
            Text(AIMarkdownParser.parseInline(paraText, baseSize: 12.5))
                .font(.system(size: 12.5))
                .lineSpacing(3)
                .foregroundStyle(.primary)
                .textSelection(.enabled)
                .fixedSize(horizontal: false, vertical: true)

        case .codeBlock(_, let language, let code, _):
            AICodeBlockView(
                language: language,
                code: code,
                canRunShellCommands: canRunShellCommands,
                onInsertCommand: onInsertCommand,
                onRunCommand: onRunCommand
            )

        case .table(_, let headers, let alignments, let rows):
            AIMarkdownTableView(headers: headers, alignments: alignments, rows: rows)

        case .unorderedList(_, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .top, spacing: 6) {
                        Text("•")
                            .font(.system(size: 12.5, weight: .bold))
                            .foregroundStyle(.secondary)
                            .frame(width: 10, alignment: .center)
                        Text(AIMarkdownParser.parseInline(item, baseSize: 12.5))
                            .font(.system(size: 12.5))
                            .lineSpacing(2.5)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }

        case .orderedList(_, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(Array(items.enumerated()), id: \.offset) { _, item in
                    HStack(alignment: .top, spacing: 6) {
                        Text("\(item.number).")
                            .font(.system(size: 12, weight: .semibold).monospacedDigit())
                            .foregroundStyle(.secondary)
                            .frame(minWidth: 16, alignment: .trailing)
                        Text(AIMarkdownParser.parseInline(item.text, baseSize: 12.5))
                            .font(.system(size: 12.5))
                            .lineSpacing(2.5)
                            .textSelection(.enabled)
                            .fixedSize(horizontal: false, vertical: true)
                    }
                }
            }

        case .blockquote(_, let quoteText):
            HStack(alignment: .top, spacing: 8) {
                RoundedRectangle(cornerRadius: 1.5)
                    .fill(Color.accentColor.opacity(0.6))
                    .frame(width: 3)
                Text(AIMarkdownParser.parseInline(quoteText, baseSize: 12))
                    .font(.system(size: 12))
                    .foregroundStyle(.secondary)
                    .lineSpacing(2.5)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: false, vertical: true)
            }
            .padding(.vertical, 3)
            .padding(.horizontal, 8)
            .background(Color.primary.opacity(0.035))
            .clipShape(RoundedRectangle(cornerRadius: 6))

        case .divider:
            Divider()
                .padding(.vertical, 2)
        }
    }
}

struct AICodeBlockView: View {
    @Environment(\.orbitThemeChrome) private var chrome
    let language: String
    let code: String
    var canRunShellCommands: Bool = false
    var onInsertCommand: ((String) -> Void)? = nil
    var onRunCommand: ((String) -> Void)? = nil

    @State private var copied = false

    private var normalizedLanguage: String {
        language.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    }

    private var isShellLike: Bool {
        let lang = normalizedLanguage
        return lang.isEmpty || ["bash", "sh", "zsh", "shell", "command", "execute"].contains(lang)
    }

    private var displayLanguage: String {
        switch normalizedLanguage {
        case "", "command", "execute": return "SHELL"
        default: return normalizedLanguage.uppercased()
        }
    }

    private var runnableCommand: String {
        AppState.CommandSafety.stripCommentsAndEmptyLines(code)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack(spacing: 6) {
                Text(displayLanguage)
                    .font(.system(size: 10, weight: .semibold, design: .monospaced))
                    .foregroundStyle(.secondary)

                Spacer(minLength: 4)

                Button(action: copyCode) {
                    Label(copied ? "已复制" : "复制", systemImage: copied ? "checkmark" : "doc.on.doc")
                        .font(.system(size: 11, weight: .medium))
                        .foregroundStyle(copied ? .green : .secondary)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                        .background(Color.primary.opacity(0.06))
                        .clipShape(RoundedRectangle(cornerRadius: 5))
                }
                .buttonStyle(.plain)

                if canRunShellCommands && isShellLike && !runnableCommand.isEmpty {
                    if let onInsertCommand {
                        Button(action: { onInsertCommand(runnableCommand) }) {
                            Label("插入", systemImage: "text.insert")
                                .font(.system(size: 11, weight: .medium))
                                .foregroundStyle(.blue)
                                .padding(.horizontal, 8)
                                .padding(.vertical, 4)
                                .background(Color.blue.opacity(0.12))
                                .clipShape(RoundedRectangle(cornerRadius: 5))
                        }
                        .buttonStyle(.plain)
                    }

                    if let onRunCommand {
                        Button(action: { onRunCommand(runnableCommand) }) {
                            Label("运行", systemImage: "play.fill")
                                .font(.system(size: 11, weight: .semibold))
                                .foregroundStyle(.white)
                                .padding(.horizontal, 9)
                                .padding(.vertical, 4)
                                .background(Color.accentColor)
                                .clipShape(RoundedRectangle(cornerRadius: 5))
                        }
                        .buttonStyle(.plain)
                    }
                }
            }
            .padding(.horizontal, 10)
            .padding(.vertical, 6)
            .background(Color.primary.opacity(0.05))

            Divider()

            ScrollView(.horizontal, showsIndicators: true) {
                Text(AIMarkdownParser.highlightCode(code, language: normalizedLanguage))
                    .font(TerminalRenderSettings.swiftUICodeFont(size: 11.5))
                    .lineSpacing(3)
                    .textSelection(.enabled)
                    .fixedSize(horizontal: true, vertical: true)
                    .padding(10)
            }
        }
        .background(chrome.inputBg.opacity(0.92))
        .clipShape(RoundedRectangle(cornerRadius: 8))
        .overlay(
            RoundedRectangle(cornerRadius: 8)
                .stroke(chrome.border, lineWidth: 1)
        )
    }

    private func copyCode() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(code, forType: .string)
        copied = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 1.5) {
            copied = false
        }
    }
}

private struct AIMarkdownTableView: View {
    let headers: [String]
    let alignments: [AIMarkdownColumnAlignment]
    let rows: [[String]]

    var body: some View {
        ScrollView(.horizontal, showsIndicators: true) {
            Grid(alignment: .leading, horizontalSpacing: 0, verticalSpacing: 0) {
                GridRow {
                    ForEach(Array(headers.enumerated()), id: \.offset) { idx, header in
                        let align = idx < alignments.count ? alignments[idx] : .leading
                        Text(AIMarkdownParser.parseInline(header, baseSize: 11.5))
                            .font(.system(size: 11.5, weight: .semibold))
                            .multilineTextAlignment(align.textAlignment)
                            .textSelection(.enabled)
                            .padding(.horizontal, 10)
                            .padding(.vertical, 7)
                            .frame(maxWidth: 260, alignment: Alignment(horizontal: align.horizontalAlignment, vertical: .center))
                    }
                }
                .background(Color.primary.opacity(0.06))

                ForEach(Array(rows.enumerated()), id: \.offset) { rowIdx, row in
                    Divider()
                    GridRow {
                        ForEach(Array(row.enumerated()), id: \.offset) { colIdx, cell in
                            let align = colIdx < alignments.count ? alignments[colIdx] : .leading
                            Text(AIMarkdownParser.parseInline(cell, baseSize: 11.5))
                                .font(.system(size: 11.5))
                                .lineSpacing(2)
                                .multilineTextAlignment(align.textAlignment)
                                .textSelection(.enabled)
                                .fixedSize(horizontal: false, vertical: true)
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                                .frame(maxWidth: 260, alignment: Alignment(horizontal: align.horizontalAlignment, vertical: .top))
                        }
                    }
                    .background(rowIdx % 2 == 1 ? Color.primary.opacity(0.025) : Color.clear)
                }
            }
            .clipShape(RoundedRectangle(cornerRadius: 7))
            .overlay(
                RoundedRectangle(cornerRadius: 7)
                    .stroke(Color.primary.opacity(0.12), lineWidth: 1)
            )
        }
    }
}
