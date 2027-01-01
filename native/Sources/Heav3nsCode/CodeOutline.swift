// [LAYER: PLUMBING]
import AppKit

struct CodeDeclaration: Equatable {
    let title: String
    let range: NSRange
    var name: String = ""
    var line: Int = 1

    var friendlyCategory: String {
        let lower = title.lowercased()
        if lower.contains("func ") || lower.contains("fn ") || lower.contains("function ") || lower.contains("def ") { return "Action" }
        if lower.contains("class ") || lower.contains("struct ") || lower.contains("actor ") || lower.contains("enum ") { return "Component" }
        if lower.contains("protocol ") || lower.contains("trait ") || lower.contains("interface ") { return "Contract" }
        if lower.contains("extension ") || lower.contains("impl ") { return "Section" }
        if lower.contains("mod ") { return "Module" }
        return "Item"
    }

    var symbolName: String {
        switch friendlyCategory {
        case "Action": return "function"
        case "Component": return "cube"
        case "Contract": return "doc.plaintext"
        case "Section": return "square.stack"
        case "Module": return "folder"
        default: return "tag"
        }
    }

    var friendlyMenuTitle: String {
        let display = name.isEmpty ? title : name
        return "\(friendlyCategory): \(display)  ·  Line \(line)"
    }
}

/// A bounded lexical outline and two-tier diff highlighter for the displayed page, never presented as a language-server index.
enum CodeOutline {
    private static let swiftDeclRegex = try? NSRegularExpression(pattern: #"(?m)^\s*(?:(?:public|private|fileprivate|internal|open|final|static|class|override|mutating|nonisolated|indirect)\s+)*(?:struct|class|enum|protocol|extension|actor|func)\s+([\w.]+)"#)
    private static let jsDeclRegex = try? NSRegularExpression(pattern: #"(?m)^\s*(?:(?:export|default|declare|abstract|async)\s+)*(?:class|interface|type|enum|function|const|let)\s+([\w$]+)"#)
    private static let pyDeclRegex = try? NSRegularExpression(pattern: #"(?m)^\s*(?:async\s+)?(?:class|def)\s+(\w+)"#)
    private static let rsDeclRegex = try? NSRegularExpression(pattern: #"(?m)^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:extern\s+"[^"]+"\s+)?(?:struct|enum|trait|impl|fn|type|mod)\s+(\w+)"#)
    private static let goDeclRegex = try? NSRegularExpression(pattern: #"(?m)^\s*(?:func(?:\s*\([^)]+\))?|type)\s+(\w+)"#)

    private static let syntaxRules: [(NSRegularExpression, NSColor, Int)] = {
        let specs: [(String, NSColor, Int)] = [
            (#"\b[A-Z][A-Za-z0-9_]*\b"#, .systemTeal, 0),
            (#"\b(?:0x[0-9a-fA-F_]+|\d[\d_]*(?:\.\d[\d_]*)?)\b"#, .systemOrange, 0),
            (#"\b(?:import|from|use|crate|mod|pub|fn|impl|trait|match|mut|where|for|in|loop|while|class|struct|enum|protocol|extension|actor|func|function|async|await|return|let|var|const|if|else|guard|switch|case|default|private|fileprivate|internal|public|open|final|static|override|export|type|interface|def|self|Self|nil|null|undefined|true|false|Some|None|Ok|Err|try|catch|throw|throws|defer|weak|unowned)\b"#, .systemPurple, 1),
            (#"(?:@[A-Za-z_][A-Za-z0-9_]*|#\[[^\]]+\]|(?m)^\s*#(?:if|else|endif|pragma|include|define)\b)"#, .systemPink, 0),
            (#"\"[^\"\n\\]*(?:\\.[^\"\n\\]*)*\""#, .systemRed, 0),
            (#"(?m)(?://[^\n]*|/\*[^*\n]*\*+(?:[^/*\n][^*\n]*\*+)*/|^\s*#(?!\[|if|else|endif|pragma|include|define)[^\n]*)"#, .secondaryLabelColor, 2)
        ]
        return specs.compactMap { pat, col, style in
            (try? NSRegularExpression(pattern: pat)).map { ($0, col, style) }
        }
    }()

    private static let sharedCodeParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 3.0
        return p.copy() as! NSParagraphStyle
    }()

    private static let sharedDiffParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 2.5
        p.headIndent = 14
        p.firstLineHeadIndent = 0
        return p.copy() as! NSParagraphStyle
    }()

    static func declarations(in text: String, path: String) -> [CodeDeclaration] {
        let ext = (path as NSString).pathExtension.lowercased()
        let regexOpt: NSRegularExpression?
        switch ext {
        case "swift": regexOpt = swiftDeclRegex
        case "ts", "tsx", "js", "jsx", "mjs", "cjs": regexOpt = jsDeclRegex
        case "py": regexOpt = pyDeclRegex
        case "rs": regexOpt = rsDeclRegex
        case "go": regexOpt = goDeclRegex
        default: return []
        }
        guard let regex = regexOpt else { return [] }
        let nsText = text as NSString
        var lineStarts = [0]
        var searchStart = 0
        while searchStart < nsText.length {
            let nl = nsText.range(of: "\n", options: [], range: NSRange(location: searchStart, length: nsText.length - searchStart))
            if nl.location == NSNotFound { break }
            lineStarts.append(nl.location + 1)
            searchStart = nl.location + 1
        }
        func lineNumber(for offset: Int) -> Int {
            var lo = 0, hi = lineStarts.count - 1
            while lo <= hi {
                let mid = (lo + hi) / 2
                if lineStarts[mid] <= offset { lo = mid + 1 } else { hi = mid - 1 }
            }
            return max(1, hi + 1)
        }
        return regex.matches(in: text, range: NSRange(location: 0, length: nsText.length)).prefix(100).map { match in
            let full = nsText.substring(with: match.range).trimmingCharacters(in: .whitespacesAndNewlines)
            let nameRange = match.range(at: 1)
            let symName = nameRange.location != NSNotFound ? nsText.substring(with: nameRange) : full
            return CodeDeclaration(title: full, range: nameRange, name: symName, line: lineNumber(for: match.range.location))
        }
    }

    static func diffSummary(_ text: String) -> (added: Int, removed: Int, files: [String]) {
        var added = 0
        var removed = 0
        var files = [String]()
        for line in text.components(separatedBy: "\n") {
            if line.hasPrefix("+++ ") {
                let raw = String(line.dropFirst(4)).trimmingCharacters(in: .whitespaces)
                let cleaned = raw.hasPrefix("b/") ? String(raw.dropFirst(2)) : raw
                if !cleaned.isEmpty && cleaned != "/dev/null" && !files.contains(cleaned) {
                    files.append(cleaned)
                }
            } else if line.hasPrefix("+") && !line.hasPrefix("+++") {
                added += 1
            } else if line.hasPrefix("-") && !line.hasPrefix("---") {
                removed += 1
            }
        }
        return (added, removed, files)
    }

    static func boundedDiffPreview(_ text: String, maxLines: Int = 18) -> (preview: String, omittedLines: Int) {
        let utf8 = text.utf8
        var newlineCount = 0
        var cutIndex: String.UTF8View.Index?
        var idx = utf8.startIndex
        while idx < utf8.endIndex {
            if utf8[idx] == 0x0A {
                newlineCount += 1
                if newlineCount == maxLines && cutIndex == nil {
                    cutIndex = idx
                }
            }
            idx = utf8.index(after: idx)
        }
        let totalLines = newlineCount + 1
        guard totalLines > maxLines, let cut = cutIndex else { return (text, 0) }
        let omitted = totalLines - maxLines
        return ("\(text[..<cut])\n@@ … \(omitted) more line(s) — click to expand full diff @@", omitted)
    }

    /// Compresses a unified diff to only its changed (`+`/`-`) lines and concise hunk context
    /// so streaming diff cards highlight what actually changed in brief.
    static func compressedDiffPreview(_ text: String, maxChangedLines: Int = 8) -> (preview: String, omittedLines: Int, totalChangedLines: Int) {
        let lines = text.components(separatedBy: "\n")
        var out = [String]()
        var shownChanged = 0
        var totalChanged = 0
        var pendingHunkHeader: String?

        for line in lines {
            if line.hasPrefix("diff --git ") || line.hasPrefix("index ") || line.hasPrefix("--- ") || line.hasPrefix("+++ ") || line.hasPrefix("\\ ") {
                continue
            }
            if line.hasPrefix("@@") {
                if let range = line.range(of: "@@", options: .backwards), range.upperBound < line.endIndex {
                    let symbol = line[range.upperBound...].trimmingCharacters(in: .whitespaces)
                    pendingHunkHeader = symbol.isEmpty ? nil : "@@ \(symbol) @@"
                } else {
                    pendingHunkHeader = nil
                }
                continue
            }
            let isChange = (line.hasPrefix("+") && !line.hasPrefix("+++")) || (line.hasPrefix("-") && !line.hasPrefix("---"))
            guard isChange else { continue }
            totalChanged += 1
            if shownChanged < maxChangedLines {
                if let header = pendingHunkHeader {
                    out.append(header)
                    pendingHunkHeader = nil
                } else if shownChanged > 0 && out.last?.hasPrefix("@@") == false && pendingHunkHeader != nil {
                    out.append("@@ … @@")
                }
                out.append(line)
                shownChanged += 1
            }
        }

        if totalChanged == 0 {
            let fallback = boundedDiffPreview(text, maxLines: maxChangedLines)
            return (fallback.preview, fallback.omittedLines, 0)
        }
        let omitted = max(0, totalChanged - shownChanged)
        if omitted > 0 {
            out.append("@@ … \(omitted) more changed line(s) — click to expand full diff @@")
        }
        return (out.joined(separator: "\n"), omitted, totalChanged)
    }

    static func highlight(_ text: String, diff: Bool, fontSize: CGFloat = 12) -> NSAttributedString {
        let baseFont = NSFont.monospacedSystemFont(ofSize: fontSize, weight: .regular)
        let boldFont = NSFont.monospacedSystemFont(ofSize: fontSize, weight: .semibold)
        let result = NSMutableAttributedString(string: text, attributes: [.font: baseFont, .foregroundColor: NSColor.labelColor])
        if !diff {
            result.addAttribute(.paragraphStyle, value: sharedCodeParagraph, range: NSRange(location: 0, length: result.length))
            let italicFont = NSFontManager.shared.convert(baseFont, toHaveTrait: .italicFontMask)
            let fullRange = NSRange(location: 0, length: result.length)
            for (regex, color, fontKind) in syntaxRules {
                let font: NSFont? = fontKind == 1 ? boldFont : (fontKind == 2 ? italicFont : nil)
                for match in regex.matches(in: text, range: fullRange) {
                    result.addAttribute(.foregroundColor, value: color, range: match.range)
                    if let font { result.addAttribute(.font, value: font, range: match.range) }
                }
            }
            return result
        }

        let lines = text.components(separatedBy: "\n")
        result.addAttribute(.paragraphStyle, value: sharedDiffParagraph, range: NSRange(location: 0, length: result.length))
        var lineOffsets = [Int]()
        lineOffsets.reserveCapacity(lines.count)
        var currentOffset = 0
        for line in lines {
            lineOffsets.append(currentOffset)
            currentOffset += (line as NSString).length + 1
        }

        func applyIntraLineHighlight(oldLine: String, oldOffset: Int, newLine: String, newOffset: Int) {
            let oldSlice = Array((oldLine as NSString).substring(from: 1).utf16)
            let newSlice = Array((newLine as NSString).substring(from: 1).utf16)
            var p = 0
            while p < oldSlice.count && p < newSlice.count && oldSlice[p] == newSlice[p] { p += 1 }
            var s = 0
            while s < (oldSlice.count - p) && s < (newSlice.count - p) && oldSlice[oldSlice.count - 1 - s] == newSlice[newSlice.count - 1 - s] { s += 1 }
            let oldChangeLen = oldSlice.count - p - s
            if oldChangeLen > 0 {
                let r = NSRange(location: oldOffset + 1 + p, length: oldChangeLen)
                result.addAttribute(.backgroundColor, value: NSColor.systemRed.withAlphaComponent(0.32), range: r)
                result.addAttribute(.font, value: boldFont, range: r)
            }
            let newChangeLen = newSlice.count - p - s
            if newChangeLen > 0 {
                let r = NSRange(location: newOffset + 1 + p, length: newChangeLen)
                result.addAttribute(.backgroundColor, value: NSColor.systemGreen.withAlphaComponent(0.35), range: r)
                result.addAttribute(.font, value: boldFont, range: r)
            }
        }

        var i = 0
        while i < lines.count {
            let line = lines[i]
            let offset = lineOffsets[i]
            let lineRange = NSRange(location: offset, length: (line as NSString).length)

            if line.hasPrefix("diff --git ") || line.hasPrefix("--- ") || line.hasPrefix("+++ ") || line.hasPrefix("index ") {
                result.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: lineRange)
                result.addAttribute(.font, value: boldFont, range: lineRange)
                result.addAttribute(.backgroundColor, value: NSColor.labelColor.withAlphaComponent(0.05), range: lineRange)
                i += 1
            } else if line.hasPrefix("@@ …") {
                result.addAttribute(.foregroundColor, value: NSColor.secondaryLabelColor, range: lineRange)
                result.addAttribute(.font, value: NSFont.monospacedSystemFont(ofSize: max(10, fontSize - 0.5), weight: .medium), range: lineRange)
                result.addAttribute(.backgroundColor, value: NSColor.labelColor.withAlphaComponent(0.04), range: lineRange)
                i += 1
            } else if line.hasPrefix("@@") {
                result.addAttribute(.foregroundColor, value: NSColor.systemBlue, range: lineRange)
                result.addAttribute(.font, value: boldFont, range: lineRange)
                result.addAttribute(.backgroundColor, value: NSColor.systemBlue.withAlphaComponent(0.10), range: lineRange)
                i += 1
            } else if line.hasPrefix("\\ ") {
                result.addAttribute(.foregroundColor, value: NSColor.tertiaryLabelColor, range: lineRange)
                i += 1
            } else if line.hasPrefix("-") && !line.hasPrefix("---") {
                var delEnd = i
                while delEnd < lines.count && lines[delEnd].hasPrefix("-") && !lines[delEnd].hasPrefix("---") {
                    let r = NSRange(location: lineOffsets[delEnd], length: (lines[delEnd] as NSString).length)
                    result.addAttribute(.foregroundColor, value: NSColor.systemRed, range: r)
                    result.addAttribute(.backgroundColor, value: NSColor.systemRed.withAlphaComponent(0.09), range: r)
                    if r.length > 0 { result.addAttribute(.font, value: boldFont, range: NSRange(location: r.location, length: 1)) }
                    delEnd += 1
                }
                var addEnd = delEnd
                while addEnd < lines.count && lines[addEnd].hasPrefix("+") && !lines[addEnd].hasPrefix("+++") {
                    let r = NSRange(location: lineOffsets[addEnd], length: (lines[addEnd] as NSString).length)
                    result.addAttribute(.foregroundColor, value: NSColor.systemGreen, range: r)
                    result.addAttribute(.backgroundColor, value: NSColor.systemGreen.withAlphaComponent(0.09), range: r)
                    if r.length > 0 { result.addAttribute(.font, value: boldFont, range: NSRange(location: r.location, length: 1)) }
                    addEnd += 1
                }
                let pairedCount = min(delEnd - i, addEnd - delEnd)
                if pairedCount > 0 && pairedCount <= 16 {
                    for k in 0..<pairedCount {
                        applyIntraLineHighlight(
                            oldLine: lines[i + k], oldOffset: lineOffsets[i + k],
                            newLine: lines[delEnd + k], newOffset: lineOffsets[delEnd + k]
                        )
                    }
                }
                i = addEnd
            } else if line.hasPrefix("+") && !line.hasPrefix("+++") {
                result.addAttribute(.foregroundColor, value: NSColor.systemGreen, range: lineRange)
                result.addAttribute(.backgroundColor, value: NSColor.systemGreen.withAlphaComponent(0.09), range: lineRange)
                if lineRange.length > 0 { result.addAttribute(.font, value: boldFont, range: NSRange(location: lineRange.location, length: 1)) }
                i += 1
            } else {
                i += 1
            }
        }
        return result
    }

    /// Highlights a live-streaming diff prefix without polluting intra-line diffing,
    /// washes the active write-head line, and appends a styled teal editor caret (`▌`).
    static func streamingDiffAttributed(_ slice: String, hasMore: Bool, fontSize: CGFloat = 11) -> NSAttributedString {
        let highlighted = NSMutableAttributedString(attributedString: highlight(slice, diff: true, fontSize: fontSize))
        guard hasMore else { return highlighted }
        let nsSlice = slice as NSString
        if nsSlice.length > 0 {
            let lastNewline = nsSlice.range(of: "\n", options: .backwards)
            let lineStart = lastNewline.location == NSNotFound ? 0 : lastNewline.location + 1
            let activeRange = NSRange(location: lineStart, length: nsSlice.length - lineStart)
            if activeRange.length > 0 {
                highlighted.addAttribute(.backgroundColor, value: NSColor.systemTeal.withAlphaComponent(0.11), range: activeRange)
            }
        }
        let caret = NSAttributedString(
            string: "▌",
            attributes: [
                .font: NSFont.monospacedSystemFont(ofSize: fontSize + 0.5, weight: .bold),
                .foregroundColor: NSColor.systemTeal
            ]
        )
        highlighted.append(caret)
        return highlighted
    }
}
