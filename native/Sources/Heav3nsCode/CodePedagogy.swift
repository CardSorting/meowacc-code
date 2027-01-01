// [LAYER: PLUMBING]
import AppKit

struct FilePedagogyOverview: Equatable {
    let zoneTitle: String
    let zoneSummary: String
    let readingOrderTip: String
}

struct SymbolLesson {
    let category: String
    let analogy: String
    let conceptExplanation: String
    let inferredPurpose: String
    let docComment: String?
    let inputsSummary: String?
    let outputSummary: String?
    let referenceCount: Int
    let contextNotes: [String]
    let snippet: String
    let changeAnalysis: SymbolChangeAnalysis?
}

struct SymbolChangeAnalysis: Equatable {
    let addedCount: Int
    let removedCount: Int
    let diffHunk: String
    let passIntent: String
    let viabilitySignals: [String]
    let mentorTakeaway: String
}

/// Pure, stateless pedagogical analyzer that translates raw source declarations, doc comments,
/// layer tags, and signatures into beginner-friendly mental models.
enum CodePedagogy {
    static func fileOverview(source: String, path: String, declarations: [CodeDeclaration]) -> FilePedagogyOverview {
        let head = String(source.prefix(400))
        let lowerPath = path.lowercased()
        let (zoneTitle, zoneSummary): (String, String)
        if head.contains("[LAYER: UI]") || lowerPath.contains("/ui/") || lowerPath.contains("window") || lowerPath.contains("view") {
            zoneTitle = "Interface (UI) File"
            zoneSummary = "Draws screens, buttons, and visual layout, and translates your clicks or keystrokes into app actions."
        } else if head.contains("[LAYER: DOMAIN]") || lowerPath.contains("/domain/") {
            zoneTitle = "Core Rules (Domain) File"
            zoneSummary = "Defines the pure rules, data shapes, and contracts of the app—no disk, network, or UI code."
        } else if head.contains("[LAYER: INFRASTRUCTURE]") || lowerPath.contains("/infrastructure/") {
            zoneTitle = "Adapter (Infrastructure) File"
            zoneSummary = "Connects the app to the outside world—reading files, running Git/shell commands, or calling web APIs."
        } else if head.contains("[LAYER: CORE]") || lowerPath.contains("/core/") {
            zoneTitle = "Coordinator (Core) File"
            zoneSummary = "Orchestrates multi-step workflows by combining domain rules with infrastructure adapters."
        } else if head.contains("[LAYER: PLUMBING]") || lowerPath.contains("/plumbing/") || lowerPath.contains("/utils/") {
            zoneTitle = "Helper (Plumbing) File"
            zoneSummary = "Provides small, self-contained utility functions reused across many parts of the app."
        } else {
            zoneTitle = "Source File"
            zoneSummary = "Defines building blocks and actions that power this part of the project."
        }

        let hasComponents = declarations.contains { $0.friendlyCategory == "Component" }
        let hasActions = declarations.contains { $0.friendlyCategory == "Action" }
        let readingTip: String
        if hasComponents && hasActions {
            readingTip = "Start with Components first to see what data exists, then read Actions to see what changes it."
        } else if hasActions {
            readingTip = "Read Actions from top to bottom—earlier actions are usually the main entry points."
        } else {
            readingTip = "Scan the items on the left to see the high-level shape of this file."
        }
        return FilePedagogyOverview(zoneTitle: zoneTitle, zoneSummary: zoneSummary, readingOrderTip: readingTip)
    }

    static func lesson(for decl: CodeDeclaration, in source: String, fileDiff: String = "", allDeclarations: [CodeDeclaration] = []) -> SymbolLesson {
        let lines = source.components(separatedBy: "\n")
        let lineIdx = max(0, min(decl.line - 1, max(0, lines.count - 1)))
        let doc = extractDocComment(above: lineIdx, in: lines)
        let fullLine = lines.indices.contains(lineIdx) ? lines[lineIdx] : decl.title
        let (inputs, output) = parseSignatureIO(from: fullLine)
        let refs = countReferences(of: decl.name, in: source)
        let snippetEnd = min(lines.count, lineIdx + 6)
        let snippet = lines.isEmpty ? decl.title : lines[lineIdx..<snippetEnd].joined(separator: "\n")
        let changeAnalysis = analyzeSymbolChange(for: decl, allDeclarations: allDeclarations, totalLines: lines.count, fileDiff: fileDiff, referenceCount: refs)

        return SymbolLesson(
            category: decl.friendlyCategory,
            analogy: analogy(for: decl.friendlyCategory),
            conceptExplanation: conceptExplanation(for: decl.friendlyCategory),
            inferredPurpose: inferPurpose(name: decl.name, category: decl.friendlyCategory),
            docComment: doc,
            inputsSummary: inputs,
            outputSummary: output,
            referenceCount: refs,
            contextNotes: contextNotes(for: decl, referenceCount: refs),
            snippet: snippet,
            changeAnalysis: changeAnalysis
        )
    }

    static func changedSymbolNames(in fileDiff: String, declarations: [CodeDeclaration], totalLines: Int) -> Set<String> {
        guard !fileDiff.isEmpty, !declarations.isEmpty else { return [] }
        var out = Set<String>()
        for decl in declarations {
            if analyzeSymbolChange(for: decl, allDeclarations: declarations, totalLines: totalLines, fileDiff: fileDiff, referenceCount: 0) != nil {
                out.insert(decl.name.isEmpty ? decl.title : decl.name)
            }
        }
        return out
    }

    static func analyzeSymbolChange(
        for decl: CodeDeclaration,
        allDeclarations: [CodeDeclaration],
        totalLines: Int,
        fileDiff: String,
        referenceCount: Int
    ) -> SymbolChangeAnalysis? {
        guard !fileDiff.isEmpty else { return nil }
        let startLine = max(1, decl.line)
        let nextLine = allDeclarations.map(\.line).filter { $0 > startLine }.min() ?? (totalLines + 1)
        let endLine = max(startLine, nextLine - 1)

        var added = 0
        var removed = 0
        var hunkLines = [String]()
        var currentNewLine = 0
        var inHunk = false
        var currentHunkHeader: String?
        var headerEmitted = false

        for rawLine in fileDiff.components(separatedBy: "\n") {
            if rawLine.hasPrefix("@@ ") {
                inHunk = true
                currentHunkHeader = rawLine
                headerEmitted = false
                if let plusRange = rawLine.range(of: "+") {
                    let numStr = rawLine[plusRange.upperBound...].prefix(while: { $0.isNumber })
                    currentNewLine = Int(numStr) ?? 1
                }
                continue
            }
            guard inHunk else { continue }
            if rawLine.hasPrefix("diff ") { inHunk = false; continue }
            let inScope = currentNewLine >= startLine && currentNewLine <= endLine
            if rawLine.hasPrefix("+") && !rawLine.hasPrefix("+++") {
                if inScope {
                    if !headerEmitted, let h = currentHunkHeader { hunkLines.append(h); headerEmitted = true }
                    hunkLines.append(rawLine)
                    added += 1
                }
                currentNewLine += 1
            } else if rawLine.hasPrefix("-") && !rawLine.hasPrefix("---") {
                if inScope {
                    if !headerEmitted, let h = currentHunkHeader { hunkLines.append(h); headerEmitted = true }
                    hunkLines.append(rawLine)
                    removed += 1
                }
            } else if rawLine.hasPrefix(" ") {
                if inScope && headerEmitted && hunkLines.count < 16 {
                    hunkLines.append(rawLine)
                }
                currentNewLine += 1
            }
        }

        guard added > 0 || removed > 0 else { return nil }
        let joinedHunk = hunkLines.prefix(18).joined(separator: "\n")
        let lowerDiff = joinedHunk.lowercased()

        let passIntent: String
        if lowerDiff.contains("guard ") || lowerDiff.contains("isfinite") || lowerDiff.contains("clamp") || lowerDiff.contains("hasprefix") || lowerDiff.contains("unwrap_or") {
            passIntent = "Defensive Hardening Pass — adds explicit boundary checks so invalid or edge-case inputs fail safely instead of corrupting state."
        } else if lowerDiff.contains("dispatchqueue") || lowerDiff.contains("async") || lowerDiff.contains("await") || lowerDiff.contains("lock") {
            passIntent = "Responsiveness & Concurrency Pass — moves work off the main thread or synchronizes shared state to avoid UI freezes and race conditions."
        } else if lowerDiff.contains("dispose") || lowerDiff.contains("invalidate") || lowerDiff.contains("removeobserver") || lowerDiff.contains("deinit") {
            passIntent = "Lifecycle Hygiene Pass — cleanly releases resources, timers, or observers when a view or window closes."
        } else if lowerDiff.contains("ishidden") || lowerDiff.contains("tooltip") || lowerDiff.contains("controlsize") || lowerDiff.contains("attributedstring") || lowerDiff.contains("constraint") {
            passIntent = "Interface & Ergonomics Pass — refines visual hierarchy, layout, or interactive clarity for the user."
        } else if removed == 0 {
            passIntent = "Additive Capability Pass — introduces new behavior cleanly without deleting existing code paths."
        } else {
            passIntent = "Targeted Refinement Pass — updates existing behavior in place (+\(added) / -\(removed) lines) while preserving the surrounding structure."
        }

        var signals = [String]()
        signals.append("Localized footprint: +\(added) added, -\(removed) removed inside lines \(startLine)–\(endLine).")
        if referenceCount == 0 {
            signals.append("Low blast radius: entry point or externally triggered (0 internal callers in this file).")
        } else if referenceCount <= 3 {
            signals.append("Contained blast radius: referenced \(referenceCount)× in this file — straightforward to trace all callers.")
        } else {
            signals.append("High-leverage hub: referenced \(referenceCount)× in this file — keeping its signature stable preserves all callers.")
        }
        if lowerDiff.contains("guard ") || lowerDiff.contains("else { return") {
            signals.append("Early-exit safety: returns cleanly before mutating state if preconditions aren't met.")
        }
        if lowerDiff.contains("weak self") {
            signals.append("Memory-safe closure: uses `[weak self]` to avoid retain cycles.")
        }

        let takeaway = "Mentor tip: Read the `-` lines first to see the old assumption, then read the `+` lines to see what invariant the new code enforces. Ask yourself what input would have broken the old version."

        return SymbolChangeAnalysis(
            addedCount: added,
            removedCount: removed,
            diffHunk: joinedHunk,
            passIntent: passIntent,
            viabilitySignals: signals,
            mentorTakeaway: takeaway
        )
    }

    static func analogy(for category: String) -> String {
        switch category {
        case "Component": return "Think of it like a LEGO blueprint — it defines a reusable shape and its pieces."
        case "Action": return "Think of it like a recipe step — a named task the app can run whenever needed."
        case "Section": return "Think of it like a book chapter — extra abilities grouped neatly onto an existing component."
        case "Contract": return "Think of it like a wall-outlet standard — any component plugging in promises to fit."
        case "Module": return "Think of it like a labeled drawer — keeps related code neatly organized together."
        default: return "Think of it like a labeled bookmark the rest of the file can refer back to."
        }
    }

    static func conceptExplanation(for category: String) -> String {
        switch category {
        case "Component":
            return "A Component (class, struct, or enum) groups related data and behaviors together into a single building block."
        case "Action":
            return "An Action (function or method) performs one specific job when triggered—like saving a file, handling a click, or computing a result."
        case "Section":
            return "A Section (extension or impl block) adds organized groups of actions onto an existing component."
        case "Contract":
            return "A Contract (protocol, trait, or interface) lists required abilities without dictating how each component implements them."
        case "Module":
            return "A Module namespaces related components and actions so large projects stay easy to navigate."
        default:
            return "A named definition declared in this file that other parts of the code can reference."
        }
    }

    static func inferPurpose(name: String, category: String) -> String {
        let clean = name.isEmpty ? "this item" : name
        let low = clean.lowercased()
        if category == "Component" {
            if low.hasSuffix("window") || low.hasSuffix("modal") || low.hasSuffix("panel") { return "Manages a macOS window or dialog sheet that the user interacts with." }
            if low.hasSuffix("view") || low.hasSuffix("cell") || low.hasSuffix("button") { return "Draws a visual piece of the interface on screen." }
            if low.hasSuffix("store") || low.hasSuffix("cache") || low.hasSuffix("registry") { return "Stores and retrieves saved state or lookup data." }
            if low.hasSuffix("client") || low.hasSuffix("runner") || low.hasSuffix("manager") { return "Coordinates background work or external tools/services." }
            if low.hasSuffix("state") || low.hasSuffix("config") || low.hasSuffix("policy") { return "Holds structured settings or live state for a feature." }
            return "Defines the data structure and responsibilities for \(clean)."
        }
        if low.hasPrefix("load") || low.hasPrefix("fetch") || low.hasPrefix("read") || low.hasPrefix("get") || low.hasPrefix("resolve") {
            return "Reads, looks up, or loads data needed by the app."
        }
        if low.hasPrefix("save") || low.hasPrefix("write") || low.hasPrefix("store") || low.hasPrefix("persist") {
            return "Saves changes so they are not lost."
        }
        if low.hasPrefix("render") || low.hasPrefix("draw") || low.hasPrefix("update") || low.hasPrefix("refresh") || low.hasPrefix("apply") || low.hasPrefix("show") {
            return "Updates what is displayed or active on screen."
        }
        if low.hasPrefix("parse") || low.hasPrefix("format") || low.hasPrefix("build") || low.hasPrefix("create") || low.hasPrefix("make") {
            return "Transforms raw input into structured data or formatted output."
        }
        if low.hasPrefix("handle") || low.hasPrefix("on") || low.hasPrefix("toggle") || low.hasPrefix("open") || low.hasPrefix("close") || low.hasPrefix("jump") || low.hasPrefix("select") {
            return "Responds to a user click, shortcut, or navigation event."
        }
        if low.hasPrefix("check") || low.hasPrefix("verify") || low.hasPrefix("validate") || low.hasPrefix("is") || low.hasPrefix("can") {
            return "Checks a condition or safety rule before proceeding."
        }
        if low.hasPrefix("test") {
            return "Automated test that verifies a specific behavior works correctly."
        }
        return "Performs the '\(clean)' operation within this file."
    }

    static func extractDocComment(above lineIndex: Int, in lines: [String]) -> String? {
        guard lineIndex > 0 else { return nil }
        var collected = [String]()
        var i = lineIndex - 1
        while i >= 0 && collected.count < 4 {
            let trimmed = lines[i].trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("///") {
                collected.append(String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces))
            } else if trimmed.hasPrefix("//") && !trimmed.contains("[LAYER:") {
                collected.append(String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces))
            } else if trimmed.hasPrefix("# ") && !trimmed.contains("[LAYER:") {
                collected.append(String(trimmed.dropFirst(2)).trimmingCharacters(in: .whitespaces))
            } else {
                break
            }
            i -= 1
        }
        let joined = collected.reversed().filter { !$0.isEmpty }.joined(separator: " ")
        return joined.isEmpty ? nil : joined
    }

    static func parseSignatureIO(from line: String) -> (inputs: String?, output: String?) {
        var inputs: String?
        var output: String?
        if let open = line.firstIndex(of: "("), let close = line[open...].firstIndex(of: ")") {
            let inside = line[line.index(after: open)..<close].trimmingCharacters(in: .whitespaces)
            inputs = inside.isEmpty ? "None (takes no parameters)" : String(inside.prefix(110))
            let after = line[line.index(after: close)...]
            if let arrow = after.range(of: "->") {
                let rawOut = after[arrow.upperBound...]
                    .split(separator: "{", maxSplits: 1)
                    .first?
                    .trimmingCharacters(in: .whitespaces) ?? ""
                if !rawOut.isEmpty { output = String(rawOut.prefix(80)) }
            }
        }
        return (inputs, output)
    }

    @inline(__always)
    private static func isAsciiWordByte(_ b: UInt8) -> Bool {
        (b >= 0x30 && b <= 0x39) || (b >= 0x41 && b <= 0x5A) || (b >= 0x61 && b <= 0x7A) || b == 0x5F
    }

    static func countReferences(of name: String, in source: String) -> Int {
        guard name.count >= 2 else { return 0 }
        let needle = Array(name.utf8)
        let nLen = needle.count
        let hay = Array(source.utf8)
        guard hay.count >= nLen else { return 0 }
        let first = needle[0]
        let lastStart = hay.count - nLen
        var matches = 0
        var i = 0
        while i <= lastStart {
            if hay[i] == first {
                var ok = true
                var j = 1
                while j < nLen {
                    if hay[i + j] != needle[j] { ok = false; break }
                    j += 1
                }
                if ok {
                    let leftBoundary = (i == 0) || !isAsciiWordByte(hay[i - 1])
                    let rightIdx = i + nLen
                    let rightBoundary = (rightIdx == hay.count) || !isAsciiWordByte(hay[rightIdx])
                    if leftBoundary && rightBoundary {
                        matches += 1
                        i = rightIdx
                        continue
                    }
                }
            }
            i += 1
        }
        return max(0, matches - 1)
    }

    private static func contextNotes(for item: CodeDeclaration, referenceCount: Int) -> [String] {
        let lower = item.title.lowercased()
        var notes = [String]()
        if lower.contains("private ") || lower.contains("fileprivate ") {
            notes.append("Internal helper — only used inside this file.")
        } else if lower.contains("public ") || lower.contains("pub ") || lower.contains("export ") {
            notes.append("Shared — other files in the project can call this.")
        } else {
            notes.append("Module-internal — usable by sibling files in this target.")
        }
        if lower.contains("async ") {
            notes.append("Runs asynchronously so the interface stays responsive.")
        }
        if lower.contains("@objc") {
            notes.append("Connected directly to a UI button, menu item, or shortcut.")
        }
        if lower.contains("override ") {
            notes.append("Customizes default system or parent-class behavior.")
        }
        if referenceCount == 0 {
            notes.append("Entry point or externally triggered (0 other mentions in this file).")
        } else {
            notes.append("Referenced \(referenceCount) other time\(referenceCount == 1 ? "" : "s") in this file.")
        }
        return notes
    }
}
