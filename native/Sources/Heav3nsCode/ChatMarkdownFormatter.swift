// [LAYER: PLUMBING]
import AppKit

/// Deterministic, zero-dependency Markdown formatter for native AppKit chat transcripts.
/// Produces identical `NSAttributedString` values for both layout measurement and rendering.
enum ChatMarkdownFormatter {
    private static let sharedBodyParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 3.5; p.paragraphSpacing = 5
        return p.copy() as! NSParagraphStyle
    }()
    private static let sharedListParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 3.0; p.paragraphSpacing = 3.5; p.firstLineHeadIndent = 6; p.headIndent = 18
        return p.copy() as! NSParagraphStyle
    }()
    private static let sharedQuoteParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 3.0; p.paragraphSpacing = 4; p.firstLineHeadIndent = 10; p.headIndent = 18
        return p.copy() as! NSParagraphStyle
    }()
    private static let sharedCodeParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.lineSpacing = 2.5; p.paragraphSpacing = 2; p.firstLineHeadIndent = 10; p.headIndent = 10
        return p.copy() as! NSParagraphStyle
    }()
    private static let sharedLangParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.paragraphSpacingBefore = 4; p.paragraphSpacing = 2; p.firstLineHeadIndent = 10
        return p.copy() as! NSParagraphStyle
    }()
    private static let sharedRuleParagraph: NSParagraphStyle = {
        let p = NSMutableParagraphStyle()
        p.paragraphSpacingBefore = 4; p.paragraphSpacing = 4
        return p.copy() as! NSParagraphStyle
    }()

    static func format(_ text: String, baseSize: CGFloat = 13.5, secondary: Bool = false) -> NSAttributedString {
        let trimmed = text
        guard !trimmed.isEmpty else { return NSAttributedString(string: "") }

        let baseColor: NSColor = secondary ? .secondaryLabelColor : .labelColor
        let baseFont = NSFont.systemFont(ofSize: baseSize, weight: .regular)
        let boldFont = NSFont.systemFont(ofSize: baseSize, weight: .semibold)
        let italicFont = NSFontManager.shared.convert(baseFont, toHaveTrait: .italicFontMask)
        let monoFont = NSFont.monospacedSystemFont(ofSize: max(11, baseSize - 1.5), weight: .regular)
        let codePillBg = NSColor.quaternaryLabelColor.withAlphaComponent(0.45)

        let bodyParagraph = sharedBodyParagraph
        let listParagraph = sharedListParagraph
        let quoteParagraph = sharedQuoteParagraph
        let codeParagraph = sharedCodeParagraph

        let out = NSMutableAttributedString()
        let lines = trimmed.split(separator: "\n", omittingEmptySubsequences: false).map(String.init)
        var idx = 0
        var inCodeFence = false
        var fenceLang = ""
        var fenceLines = [String]()

        func appendNewlineIfNeeded() {
            if out.length > 0 {
                out.append(NSAttributedString(string: "\n", attributes: [.font: baseFont, .paragraphStyle: bodyParagraph]))
            }
        }

        func flushCodeFence() {
            let code = fenceLines.joined(separator: "\n")
            appendNewlineIfNeeded()
            if !fenceLang.isEmpty {
                out.append(NSAttributedString(string: fenceLang.uppercased() + "\n", attributes: [
                    .font: NSFont.monospacedSystemFont(ofSize: 9.5, weight: .semibold),
                    .foregroundColor: NSColor.secondaryLabelColor,
                    .backgroundColor: NSColor.quaternaryLabelColor.withAlphaComponent(0.35),
                    .paragraphStyle: sharedLangParagraph
                ]))
            }
            let highlighted = CodeOutline.highlight(code, diff: fenceLang.lowercased() == "diff", fontSize: max(11, baseSize - 1.5))
            let mutableCode = NSMutableAttributedString(attributedString: highlighted)
            let fullRange = NSRange(location: 0, length: mutableCode.length)
            mutableCode.addAttribute(.paragraphStyle, value: codeParagraph, range: fullRange)
            if fenceLang.lowercased() != "diff" {
                mutableCode.addAttribute(.backgroundColor, value: NSColor.quaternaryLabelColor.withAlphaComponent(0.32), range: fullRange)
            }
            out.append(mutableCode)
            fenceLines.removeAll(keepingCapacity: true)
            fenceLang = ""
        }

        while idx < lines.count {
            let line = lines[idx]
            let stripped = line.trimmingCharacters(in: .whitespaces)

            if stripped.hasPrefix("```") {
                if inCodeFence {
                    flushCodeFence()
                    inCodeFence = false
                } else {
                    inCodeFence = true
                    fenceLang = String(stripped.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                    fenceLines.removeAll(keepingCapacity: true)
                }
                idx += 1
                continue
            }

            if inCodeFence {
                fenceLines.append(line)
                idx += 1
                continue
            }

            if stripped.isEmpty {
                idx += 1
                continue
            }

            if stripped == "---" || stripped == "***" || stripped == "___" {
                appendNewlineIfNeeded()
                out.append(NSAttributedString(string: "────────────────────────", attributes: [
                    .font: NSFont.systemFont(ofSize: 10),
                    .foregroundColor: NSColor.tertiaryLabelColor,
                    .paragraphStyle: sharedRuleParagraph
                ]))
                idx += 1
                continue
            }

            if let heading = parseHeading(stripped) {
                appendNewlineIfNeeded()
                let headingSize = max(baseSize + 0.5, baseSize + CGFloat(max(0, 4 - heading.level)) * 1.1)
                let headingFont = NSFont.systemFont(ofSize: headingSize, weight: .semibold)
                let headingPara = NSMutableParagraphStyle()
                headingPara.lineSpacing = 2.5
                headingPara.paragraphSpacingBefore = out.length > 0 ? 7 : 0
                headingPara.paragraphSpacing = 3
                let inline = formatInline(heading.text, font: headingFont, boldFont: headingFont, italicFont: italicFont, monoFont: monoFont, color: baseColor, codePillBg: codePillBg, paragraph: headingPara)
                out.append(inline)
                idx += 1
                continue
            }

            if stripped.hasPrefix("> ") || stripped == ">" {
                appendNewlineIfNeeded()
                let quoteText = stripped.hasPrefix("> ") ? String(stripped.dropFirst(2)) : ""
                let prefix = NSAttributedString(string: "▎ ", attributes: [
                    .font: boldFont,
                    .foregroundColor: NSColor.controlAccentColor.withAlphaComponent(0.75),
                    .paragraphStyle: quoteParagraph
                ])
                out.append(prefix)
                out.append(formatInline(quoteText, font: baseFont, boldFont: boldFont, italicFont: italicFont, monoFont: monoFont, color: .secondaryLabelColor, codePillBg: codePillBg, paragraph: quoteParagraph))
                idx += 1
                continue
            }

            if let bullet = parseListItem(stripped) {
                appendNewlineIfNeeded()
                let marker = NSAttributedString(string: bullet.marker + " ", attributes: [
                    .font: boldFont,
                    .foregroundColor: NSColor.controlAccentColor.withAlphaComponent(0.85),
                    .paragraphStyle: listParagraph
                ])
                out.append(marker)
                out.append(formatInline(bullet.body, font: baseFont, boldFont: boldFont, italicFont: italicFont, monoFont: monoFont, color: baseColor, codePillBg: codePillBg, paragraph: listParagraph))
                idx += 1
                continue
            }

            appendNewlineIfNeeded()
            out.append(formatInline(line, font: baseFont, boldFont: boldFont, italicFont: italicFont, monoFont: monoFont, color: baseColor, codePillBg: codePillBg, paragraph: bodyParagraph))
            idx += 1
        }

        if inCodeFence && !fenceLines.isEmpty {
            flushCodeFence()
        }

        return out
    }

    private static func parseHeading(_ line: String) -> (level: Int, text: String)? {
        var hashes = 0
        for ch in line {
            if ch == "#" { hashes += 1 } else { break }
        }
        guard (1...4).contains(hashes) else { return nil }
        let rest = line.dropFirst(hashes)
        guard rest.first == " " else { return nil }
        return (hashes, rest.dropFirst().trimmingCharacters(in: .whitespaces))
    }

    private static func parseListItem(_ line: String) -> (marker: String, body: String)? {
        if line.hasPrefix("- ") || line.hasPrefix("* ") || line.hasPrefix("• ") {
            return ("•", String(line.dropFirst(2)))
        }
        var digits = ""
        for ch in line {
            if ch.isNumber { digits.append(ch) } else { break }
        }
        if !digits.isEmpty, digits.count <= 3 {
            let afterDigits = line.dropFirst(digits.count)
            if afterDigits.hasPrefix(". ") {
                return ("\(digits).", String(afterDigits.dropFirst(2)))
            }
        }
        return nil
    }

    private static func formatInline(
        _ text: String,
        font: NSFont,
        boldFont: NSFont,
        italicFont: NSFont,
        monoFont: NSFont,
        color: NSColor,
        codePillBg: NSColor,
        paragraph: NSParagraphStyle
    ) -> NSAttributedString {
        let baseAttrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: color,
            .paragraphStyle: paragraph
        ]
        let out = NSMutableAttributedString()
        var i = text.startIndex

        while i < text.endIndex {
            let ch = text[i]

            if ch == "`" {
                let next = text.index(after: i)
                if let end = text[next...].firstIndex(of: "`"), end > next {
                    let code = String(text[next..<end])
                    out.append(NSAttributedString(string: " \(code) ", attributes: [
                        .font: monoFont,
                        .foregroundColor: NSColor.labelColor,
                        .backgroundColor: codePillBg,
                        .paragraphStyle: paragraph
                    ]))
                    i = text.index(after: end)
                    continue
                }
            }

            if ch == "*" && text.index(after: i) < text.endIndex && text[text.index(after: i)] == "*" {
                let start = text.index(i, offsetBy: 2)
                if let range = text[start...].range(of: "**"), range.lowerBound > start {
                    let inner = String(text[start..<range.lowerBound])
                    out.append(NSAttributedString(string: inner, attributes: [
                        .font: boldFont,
                        .foregroundColor: color,
                        .paragraphStyle: paragraph
                    ]))
                    i = range.upperBound
                    continue
                }
            }

            if ch == "[" {
                let start = text.index(after: i)
                if let closeBracket = text[start...].firstIndex(of: "]"),
                   text.index(after: closeBracket) < text.endIndex,
                   text[text.index(after: closeBracket)] == "(" {
                    let urlStart = text.index(closeBracket, offsetBy: 2)
                    if let closeParen = text[urlStart...].firstIndex(of: ")") {
                        let label = String(text[start..<closeBracket])
                        out.append(NSAttributedString(string: label, attributes: [
                            .font: boldFont,
                            .foregroundColor: NSColor.linkColor,
                            .underlineStyle: NSUnderlineStyle.single.rawValue,
                            .paragraphStyle: paragraph
                        ]))
                        i = text.index(after: closeParen)
                        continue
                    }
                }
            }

            if ch == "*" {
                let start = text.index(after: i)
                if let end = text[start...].firstIndex(of: "*"), end > start {
                    let inner = String(text[start..<end])
                    out.append(NSAttributedString(string: inner, attributes: [
                        .font: italicFont,
                        .foregroundColor: color,
                        .paragraphStyle: paragraph
                    ]))
                    i = text.index(after: end)
                    continue
                }
            }

            var nextSpecial = text.index(after: i)
            while nextSpecial < text.endIndex {
                let c = text[nextSpecial]
                if c == "`" || c == "*" || c == "[" { break }
                nextSpecial = text.index(after: nextSpecial)
            }
            out.append(NSAttributedString(string: String(text[i..<nextSpecial]), attributes: baseAttrs))
            i = nextSpecial
        }

        return out
    }
}
