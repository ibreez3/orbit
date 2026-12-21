import AppKit
import SwiftUI

enum CodeLanguage: String, CaseIterable {
    case plain = "纯文本"
    case nginx = "Nginx/Conf"
    case yaml = "YAML"
    case json = "JSON"
    case shell = "Shell"
    case dockerfile = "Dockerfile"
    case ini = "INI/TOML/Env"
    case sql = "SQL"
    case code = "代码"
    case log = "日志"

    static func detect(fileName: String) -> CodeLanguage {
        let lower = fileName.lowercased()
        if lower == "dockerfile" || lower.hasPrefix("dockerfile.") { return .dockerfile }
        let ext = (lower as NSString).pathExtension
        switch ext {
        case "conf", "nginx", "cfg", "vhost": return .nginx
        case "yml", "yaml": return .yaml
        case "json", "jsonc": return .json
        case "sh", "bash", "zsh", "fish", "bashrc", "zshrc", "profile": return .shell
        case "toml", "ini", "env", "properties", "cnf": return .ini
        case "sql": return .sql
        case "log", "out": return .log
        case "py", "go", "rs", "js", "ts", "jsx", "tsx", "swift", "java", "c", "cpp", "h", "rb", "php": return .code
        default:
            if lower.contains("nginx") { return .nginx }
            if lower.hasPrefix(".env") { return .ini }
            return .plain
        }
    }
}

struct CodeOutlineItem: Identifiable, Equatable {
    let line: Int
    let title: String
    let depth: Int
    var id: String { "\(line)-\(title)" }
}

enum CodeSyntaxHighlighter {
    private struct Rule {
        let regex: NSRegularExpression
        let color: NSColor
    }

    private static let maxHighlightUTF16 = 260_000

    private static let commentColor = NSColor.systemGray
    private static let stringColor = NSColor.systemGreen
    private static let keywordColor = NSColor.systemPurple
    private static let keyColor = NSColor.systemBlue
    private static let numberColor = NSColor.systemOrange
    private static let errorColor = NSColor.systemRed
    private static let warnColor = NSColor.systemOrange
    private static let infoColor = NSColor.systemTeal

    private static func makeRegex(_ pattern: String, options: NSRegularExpression.Options = [.anchorsMatchLines]) -> NSRegularExpression {
        try! NSRegularExpression(pattern: pattern, options: options)
    }

    private static let commonString = makeRegex(#""(?:\\.|[^"\\])*"|'(?:\\.|[^'\\])*'"#)
    private static let hashComment = makeRegex(#"#.*$"#)
    private static let slashComment = makeRegex(#"//.*$"#)
    private static let dashComment = makeRegex(#"--.*$"#)
    private static let numberLiteral = makeRegex(#"\b\d+(?:\.\d+)?(?:ms|s|m|h|d|k|K|M|G|%)?\b"#)

    private static let nginxKeywords = makeRegex(#"\b(http|server|location|upstream|events|stream|include|proxy_pass|proxy_set_header|listen|server_name|root|index|try_files|return|rewrite|ssl_certificate|ssl_certificate_key|worker_processes|worker_connections|error_log|access_log|gzip|add_header|set|if)\b"#)
    private static let yamlKey = makeRegex(#"^\s*-?\s*([A-Za-z0-9_.\-/]+)\s*:"#)
    private static let jsonKey = makeRegex(#""([^"\\]|\\.)*"\s*(?=:)"#)
    private static let jsonBoolNull = makeRegex(#"\b(true|false|null)\b"#)
    private static let shellKeywords = makeRegex(#"\b(if|then|else|elif|fi|for|in|do|done|while|until|case|esac|function|export|local|return|exit|set|unset|echo|printf|cd|source)\b"#)
    private static let shellVar = makeRegex(#"\$\{?[A-Za-z_][A-Za-z0-9_]*\}?|\$[0-9@*?#]"#)
    private static let dockerKeywords = makeRegex(#"^(FROM|RUN|CMD|LABEL|EXPOSE|ENV|ADD|COPY|ENTRYPOINT|VOLUME|USER|WORKDIR|ARG|ONBUILD|STOPSIGNAL|HEALTHCHECK|SHELL)\b"#, options: [.anchorsMatchLines, .caseInsensitive])
    private static let iniSection = makeRegex(#"^\s*\[[^\]]+\]"#)
    private static let iniKey = makeRegex(#"^\s*([A-Za-z0-9_.\-]+)\s*="#)
    private static let sqlKeywords = makeRegex(#"\b(SELECT|FROM|WHERE|JOIN|LEFT|RIGHT|INNER|OUTER|ON|GROUP|BY|ORDER|LIMIT|OFFSET|INSERT|INTO|VALUES|UPDATE|SET|DELETE|CREATE|TABLE|ALTER|DROP|INDEX|AS|AND|OR|NOT|NULL|DISTINCT|COUNT|SUM|AVG|MAX|MIN|UNION|HAVING|CASE|WHEN|THEN|ELSE|END)\b"#, options: [.anchorsMatchLines, .caseInsensitive])
    private static let codeKeywords = makeRegex(#"\b(func|fn|def|class|struct|enum|interface|type|protocol|import|from|export|return|if|else|elif|for|while|switch|case|break|continue|match|let|var|const|mut|pub|private|public|async|await|try|catch|throw|defer|guard|nil|null|None|true|false|True|False)\b"#)
    private static let logTimestamp = makeRegex(#"\b\d{4}[-/]\d{2}[-/]\d{2}[T ]\d{2}:\d{2}:\d{2}(?:\.\d+)?(?:Z|[+-]\d{2}:?\d{2})?\b"#)
    private static let logError = makeRegex(#"\b(ERROR|FATAL|PANIC|CRITICAL|ERR|Exception|Traceback)\b"#)
    private static let logWarn = makeRegex(#"\b(WARN|WARNING|DEPRECATED)\b"#)
    private static let logInfo = makeRegex(#"\b(INFO|DEBUG|TRACE|NOTICE|OK)\b"#)

    private static func rules(for language: CodeLanguage) -> [Rule] {
        switch language {
        case .plain:
            return []
        case .nginx:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: nginxKeywords, color: keywordColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .yaml:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: jsonBoolNull, color: keywordColor),
                Rule(regex: yamlKey, color: keyColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .json:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: jsonBoolNull, color: keywordColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: jsonKey, color: keyColor),
            ]
        case .shell:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: shellKeywords, color: keywordColor),
                Rule(regex: shellVar, color: keyColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .dockerfile:
            return [
                Rule(regex: dockerKeywords, color: keywordColor),
                Rule(regex: shellVar, color: keyColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .ini:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: iniSection, color: keywordColor),
                Rule(regex: iniKey, color: keyColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .sql:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: sqlKeywords, color: keywordColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: dashComment, color: commentColor),
            ]
        case .code:
            return [
                Rule(regex: numberLiteral, color: numberColor),
                Rule(regex: codeKeywords, color: keywordColor),
                Rule(regex: commonString, color: stringColor),
                Rule(regex: slashComment, color: commentColor),
                Rule(regex: hashComment, color: commentColor),
            ]
        case .log:
            return [
                Rule(regex: logTimestamp, color: keyColor),
                Rule(regex: logInfo, color: infoColor),
                Rule(regex: logWarn, color: warnColor),
                Rule(regex: logError, color: errorColor),
            ]
        }
    }

    static func highlight(_ storage: NSTextStorage, language: CodeLanguage, font: NSFont, chrome: ThemeChrome? = nil) {
        let fullRange = NSRange(location: 0, length: storage.length)
        storage.beginEditing()
        storage.setAttributes([
            .font: font,
            .foregroundColor: chrome?.nsEditorText ?? NSColor.textColor
        ], range: fullRange)

        if language != .plain, storage.length <= maxHighlightUTF16 {
            let text = storage.string
            for rule in rules(for: language) {
                let color: NSColor
                if let chrome {
                    if rule.color == commentColor { color = chrome.nsSyntaxComment }
                    else if rule.color == stringColor { color = chrome.nsSyntaxString }
                    else if rule.color == keywordColor { color = chrome.nsSyntaxKeyword }
                    else if rule.color == keyColor { color = chrome.nsSyntaxKey }
                    else if rule.color == numberColor { color = chrome.nsSyntaxNumber }
                    else if rule.color == errorColor { color = chrome.nsSyntaxError }
                    else if rule.color == warnColor { color = chrome.nsSyntaxWarn }
                    else if rule.color == infoColor { color = chrome.nsSyntaxInfo }
                    else { color = rule.color }
                } else {
                    color = rule.color
                }
                rule.regex.enumerateMatches(in: text, options: [], range: fullRange) { match, _, _ in
                    guard let match else { return }
                    let range = match.numberOfRanges > 1 && match.range(at: 1).location != NSNotFound
                        ? match.range(at: 1)
                        : match.range
                    storage.addAttribute(.foregroundColor, value: color, range: range)
                }
            }
        }
        storage.endEditing()
    }

    static func extractOutline(from text: String, language: CodeLanguage) -> [CodeOutlineItem] {
        var items: [CodeOutlineItem] = []
        let lines = text.split(separator: "\n", omittingEmptySubsequences: false)
        for (idx, rawLine) in lines.enumerated() {
            let lineNo = idx + 1
            let line = String(rawLine)
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed.isEmpty || trimmed.hasPrefix("#") || trimmed.hasPrefix("//") { continue }
            let indent = line.prefix(while: { $0 == " " || $0 == "\t" }).count

            switch language {
            case .nginx:
                if trimmed.hasSuffix("{") {
                    let label = trimmed.dropLast().trimmingCharacters(in: .whitespaces)
                    if !label.isEmpty {
                        items.append(CodeOutlineItem(line: lineNo, title: label, depth: indent > 0 ? 1 : 0))
                    }
                }
            case .yaml:
                if indent <= 2, let colon = trimmed.firstIndex(of: ":"), !trimmed.hasPrefix("-") {
                    let key = String(trimmed[..<colon]).trimmingCharacters(in: .whitespaces)
                    if !key.isEmpty {
                        items.append(CodeOutlineItem(line: lineNo, title: key, depth: indent > 0 ? 1 : 0))
                    }
                }
            case .ini:
                if trimmed.hasPrefix("[") && trimmed.hasSuffix("]") {
                    items.append(CodeOutlineItem(line: lineNo, title: trimmed, depth: 0))
                }
            case .dockerfile:
                if trimmed.uppercased().hasPrefix("FROM ") || trimmed.uppercased().hasPrefix("STAGE ") {
                    items.append(CodeOutlineItem(line: lineNo, title: trimmed, depth: 0))
                }
            case .json:
                if indent <= 2, trimmed.hasPrefix("\""), trimmed.contains(": {") || trimmed.contains(": [") {
                    if let endQuote = trimmed.dropFirst().firstIndex(of: "\"") {
                        let key = String(trimmed[trimmed.index(after: trimmed.startIndex)..<endQuote])
                        items.append(CodeOutlineItem(line: lineNo, title: key, depth: 0))
                    }
                }
            case .shell, .code, .sql:
                let prefixes = ["func ", "fn ", "def ", "class ", "struct ", "enum ", "function ", "CREATE TABLE ", "CREATE OR REPLACE "]
                if prefixes.contains(where: { trimmed.hasPrefix($0) || trimmed.uppercased().hasPrefix($0) }) {
                    items.append(CodeOutlineItem(line: lineNo, title: String(trimmed.prefix(48)), depth: indent > 0 ? 1 : 0))
                }
            case .log, .plain:
                break
            }
            if items.count >= 120 { break }
        }
        return items
    }
}

final class LineNumberRulerView: NSRulerView {
    private weak var textView: NSTextView?
    var highlightedLine: Int? {
        didSet { needsDisplay = true }
    }
    var gutterBackgroundColor: NSColor = NSColor.controlBackgroundColor.withAlphaComponent(0.75)
    var lineNumberColor: NSColor = NSColor.secondaryLabelColor
    var highlightColor: NSColor = NSColor.controlAccentColor

    init(textView: NSTextView) {
        self.textView = textView
        super.init(scrollView: textView.enclosingScrollView, orientation: .verticalRuler)
        self.clientView = textView
        self.ruleThickness = 46
    }

    required init(coder: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func drawHashMarksAndLabels(in rect: NSRect) {
        gutterBackgroundColor.setFill()
        rect.fill()

        NSColor.separatorColor.setFill()
        NSRect(x: bounds.width - 1, y: rect.minY, width: 1, height: rect.height).fill()

        guard let textView,
              let layoutManager = textView.layoutManager,
              let textContainer = textView.textContainer else { return }

        let visibleRect = textView.visibleRect
        let glyphRange = layoutManager.glyphRange(forBoundingRect: visibleRect, in: textContainer)
        let charRange = layoutManager.characterRange(forGlyphRange: glyphRange, actualGlyphRange: nil)

        let text = textView.string as NSString
        var lineNumber = 1
        var scanIndex = 0
        while scanIndex < charRange.location {
            let lineRange = text.lineRange(for: NSRange(location: scanIndex, length: 0))
            scanIndex = NSMaxRange(lineRange)
            lineNumber += 1
        }

        let font = NSFont.monospacedDigitSystemFont(ofSize: 10.5, weight: .regular)
        let containerOrigin = textView.textContainerOrigin
        var index = charRange.location
        let end = NSMaxRange(charRange)

        while index <= end {
            let lineRange = text.lineRange(for: NSRange(location: min(index, text.length), length: 0))
            let lineGlyphRange = layoutManager.glyphRange(forCharacterRange: lineRange, actualCharacterRange: nil)
            let lineRect: NSRect
            if lineGlyphRange.length > 0 {
                lineRect = layoutManager.lineFragmentRect(forGlyphAt: lineGlyphRange.location, effectiveRange: nil, withoutAdditionalLayout: true)
            } else {
                lineRect = layoutManager.extraLineFragmentRect
            }

            let y = lineRect.minY + containerOrigin.y - visibleRect.minY
            if y + lineRect.height >= rect.minY && y <= rect.maxY {
                let isHighlighted = highlightedLine == lineNumber
                let attrs: [NSAttributedString.Key: Any] = [
                    .font: font,
                    .foregroundColor: isHighlighted ? highlightColor : lineNumberColor
                ]
                let label = "\(lineNumber)" as NSString
                let size = label.size(withAttributes: attrs)
                let drawPoint = NSPoint(
                    x: ruleThickness - size.width - 8,
                    y: y + max(0, (lineRect.height - size.height) / 2)
                )
                label.draw(at: drawPoint, withAttributes: attrs)
            }

            let nextIndex = NSMaxRange(lineRange)
            if nextIndex <= index || nextIndex > text.length {
                break
            }
            index = nextIndex
            lineNumber += 1
        }
    }
}

struct SyntaxCodeEditorView: NSViewRepresentable {
    @Environment(\.orbitThemeChrome) private var chrome
    @Binding var text: String
    let language: CodeLanguage
    let isEditable: Bool
    let highlightedLine: Int?
    let jumpToken: Int

    func makeCoordinator() -> Coordinator {
        Coordinator(self)
    }

    func makeNSView(context: Context) -> NSScrollView {
        let scrollView = NSScrollView()
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = chrome.nsEditorBg

        let textView = NSTextView()
        textView.isRichText = false
        textView.allowsUndo = true
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticTextReplacementEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isEditable = isEditable
        textView.isSelectable = true
        textView.drawsBackground = true
        textView.backgroundColor = chrome.nsEditorBg
        textView.textColor = chrome.nsEditorText
        textView.insertionPointColor = chrome.nsEditorCaret
        textView.textContainerInset = NSSize(width: 8, height: 8)
        textView.font = TerminalRenderSettings.codeEditorFont(size: 12.5)
        textView.isHorizontallyResizable = false
        textView.isVerticallyResizable = true
        textView.autoresizingMask = [.width]
        textView.textContainer?.widthTracksTextView = true
        textView.delegate = context.coordinator

        scrollView.documentView = textView

        let ruler = LineNumberRulerView(textView: textView)
        ruler.gutterBackgroundColor = chrome.nsEditorGutterBg
        ruler.lineNumberColor = chrome.nsSyntaxComment
        ruler.highlightColor = NSColor(chrome.accentColor)
        scrollView.verticalRulerView = ruler
        scrollView.hasVerticalRuler = true
        scrollView.rulersVisible = true

        context.coordinator.textView = textView
        context.coordinator.rulerView = ruler
        context.coordinator.lastChrome = chrome

        NotificationCenter.default.addObserver(
            context.coordinator,
            selector: #selector(Coordinator.boundsDidChange(_:)),
            name: NSView.boundsDidChangeNotification,
            object: scrollView.contentView
        )
        scrollView.contentView.postsBoundsChangedNotifications = true

        textView.string = text
        context.coordinator.applyHighlighting(language: language)
        return scrollView
    }

    func updateNSView(_ scrollView: NSScrollView, context: Context) {
        guard let textView = context.coordinator.textView else { return }
        context.coordinator.parent = self
        textView.isEditable = isEditable
        context.coordinator.rulerView?.highlightedLine = highlightedLine

        let chromeChanged = context.coordinator.lastChrome != chrome
        if chromeChanged {
            context.coordinator.lastChrome = chrome
            scrollView.backgroundColor = chrome.nsEditorBg
            textView.backgroundColor = chrome.nsEditorBg
            textView.textColor = chrome.nsEditorText
            textView.insertionPointColor = chrome.nsEditorCaret
            context.coordinator.rulerView?.gutterBackgroundColor = chrome.nsEditorGutterBg
            context.coordinator.rulerView?.lineNumberColor = chrome.nsSyntaxComment
            context.coordinator.rulerView?.highlightColor = NSColor(chrome.accentColor)
            context.coordinator.rulerView?.needsDisplay = true
        }

        let desiredFont = TerminalRenderSettings.codeEditorFont(size: 12.5)
        let fontChanged = textView.font != desiredFont
        if fontChanged {
            textView.font = desiredFont
        }

        let languageChanged = context.coordinator.lastLanguage != language
        if textView.string != text && !context.coordinator.isUpdatingFromTextView {
            let selectedRanges = textView.selectedRanges
            textView.string = text
            context.coordinator.applyHighlighting(language: language)
            let maxLen = (text as NSString).length
            let safeRanges = selectedRanges.compactMap { val -> NSValue? in
                let r = val.rangeValue
                let loc = min(r.location, maxLen)
                let len = min(r.length, maxLen - loc)
                return NSValue(range: NSRange(location: loc, length: len))
            }
            if !safeRanges.isEmpty {
                textView.selectedRanges = safeRanges
            }
            context.coordinator.rulerView?.needsDisplay = true
        } else if languageChanged || chromeChanged || fontChanged {
            context.coordinator.applyHighlighting(language: language)
        }

        if context.coordinator.lastJumpToken != jumpToken, let targetLine = highlightedLine {
            context.coordinator.lastJumpToken = jumpToken
            context.coordinator.scrollToLine(targetLine)
        }
    }

    final class Coordinator: NSObject, NSTextViewDelegate {
        var parent: SyntaxCodeEditorView
        weak var textView: NSTextView?
        weak var rulerView: LineNumberRulerView?
        var isUpdatingFromTextView = false
        var lastLanguage: CodeLanguage = .plain
        var lastChrome: ThemeChrome?
        var lastJumpToken: Int = 0
        private var highlightWorkItem: DispatchWorkItem?

        init(_ parent: SyntaxCodeEditorView) {
            self.parent = parent
        }

        deinit {
            NotificationCenter.default.removeObserver(self)
        }

        @objc func boundsDidChange(_ notification: Notification) {
            rulerView?.needsDisplay = true
        }

        func textDidChange(_ notification: Notification) {
            guard let textView else { return }
            isUpdatingFromTextView = true
            parent.text = textView.string
            isUpdatingFromTextView = false
            rulerView?.needsDisplay = true
            scheduleHighlight()
        }

        private func scheduleHighlight() {
            highlightWorkItem?.cancel()
            let lang = parent.language
            let item = DispatchWorkItem { [weak self] in
                self?.applyHighlighting(language: lang)
            }
            highlightWorkItem = item
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.08, execute: item)
        }

        func applyHighlighting(language: CodeLanguage) {
            lastLanguage = language
            guard let textView, let storage = textView.textStorage else { return }
            let font = TerminalRenderSettings.codeEditorFont(size: 12.5)
            CodeSyntaxHighlighter.highlight(storage, language: language, font: font, chrome: parent.chrome)
            rulerView?.needsDisplay = true
        }

        func scrollToLine(_ line: Int) {
            guard let textView else { return }
            let ns = textView.string as NSString
            var current = 1
            var location = 0
            while current < line && location < ns.length {
                let r = ns.lineRange(for: NSRange(location: location, length: 0))
                location = NSMaxRange(r)
                current += 1
            }
            let targetRange = ns.lineRange(for: NSRange(location: min(location, ns.length), length: 0))
            textView.setSelectedRange(NSRange(location: targetRange.location, length: 0))
            textView.scrollRangeToVisible(targetRange)
            rulerView?.needsDisplay = true
        }
    }
}
