// [LAYER: PLUMBING]
import Foundation

/// Pure, deterministic cursor-aware transcript merger for chat prompt voice dictation.
/// Preserves existing text before/after the cursor, handles smart whitespace boundaries,
/// supports multi-segment rollovers for long dictation (>60s), and guarantees exact undo on cancel.
struct SpeechTranscriptComposer: Equatable {
    struct Update: Equatable {
        let text: String
        let cursorUTF16: Int
    }

    private(set) var isActive: Bool = false
    private(set) var originalText: String = ""
    private(set) var originalSelection: NSRange = NSRange(location: 0, length: 0)
    private var prefix: String = ""
    private var suffix: String = ""
    private var committedSegments: [String] = []
    private var activeSegment: String = ""

    mutating func begin(existingText: String, selectedRange: NSRange) {
        let ns = existingText as NSString
        let total = ns.length
        let loc = max(0, min(selectedRange.location, total))
        let len = max(0, min(selectedRange.length, total - loc))
        let safeRange = NSRange(location: loc, length: len)

        originalText = existingText
        originalSelection = safeRange
        prefix = ns.substring(to: loc)
        suffix = ns.substring(from: loc + len)
        committedSegments = []
        activeSegment = ""
        isActive = true
    }

    /// Applies the latest partial recognition string for the active segment without clobbering surrounding draft text.
    mutating func applyPartial(_ segment: String) -> Update {
        guard isActive else {
            return Update(text: originalText, cursorUTF16: originalSelection.location)
        }
        activeSegment = segment.trimmingCharacters(in: .whitespacesAndNewlines)
        return render()
    }

    /// Commits a finalized segment (e.g. across Apple's ~60s speech segment boundary) while keeping dictation active.
    mutating func commitCurrentSegment(_ finalSegment: String) -> Update {
        guard isActive else {
            return Update(text: originalText, cursorUTF16: originalSelection.location)
        }
        let trimmed = finalSegment.trimmingCharacters(in: .whitespacesAndNewlines)
        if !trimmed.isEmpty {
            committedSegments.append(trimmed)
        }
        activeSegment = ""
        return render()
    }

    /// Commits all dictated text and exits dictation mode cleanly.
    mutating func finishCommit() -> Update {
        let finalUpdate = render()
        isActive = false
        return finalUpdate
    }

    /// Cancels dictation and restores the exact pre-dictation draft text and selection.
    mutating func cancel() -> (text: String, selection: NSRange) {
        let restored = (originalText, originalSelection)
        isActive = false
        committedSegments = []
        activeSegment = ""
        return restored
    }

    var dictatedText: String {
        var parts = committedSegments
        if !activeSegment.isEmpty { parts.append(activeSegment) }
        return parts.joined(separator: " ")
    }

    private func render() -> Update {
        let spoken = dictatedText
        guard !spoken.isEmpty else {
            let combined = prefix + suffix
            return Update(text: combined, cursorUTF16: (prefix as NSString).length)
        }

        let leadingSpace: String
        if let last = prefix.last, !last.isWhitespace, !"([{“'\"`/\n".contains(last) {
            leadingSpace = " "
        } else {
            leadingSpace = ""
        }

        let trailingSpace: String
        if let first = suffix.first, !first.isWhitespace, !")]}”'\".,!?;:\n".contains(first) {
            trailingSpace = " "
        } else {
            trailingSpace = ""
        }

        let head = prefix + leadingSpace + spoken
        let full = head + trailingSpace + suffix
        return Update(text: full, cursorUTF16: (head as NSString).length)
    }

    /// Maps raw PCM float samples into a responsive 0.0...1.0 visual level using perceptual dB scaling.
    static func normalizedRMSLevel(from samples: UnsafePointer<Float>, count: Int) -> Float {
        guard count > 0 else { return 0 }
        var sumSquares: Double = 0
        for i in 0..<count {
            let v = Double(samples[i])
            if v.isFinite {
                sumSquares += v * v
            }
        }
        let rms = sqrt(sumSquares / Double(count))
        guard rms > 1e-6 else { return 0 }
        let db = 20.0 * log10(rms)
        // Map quiet speech (-52 dB) through loud speech (-8 dB) smoothly to 0...1
        let normalized = (db + 52.0) / 44.0
        return Float(max(0.0, min(1.0, normalized)))
    }

    static func formatElapsed(_ seconds: Int) -> String {
        let clamped = max(0, seconds)
        return String(format: "%d:%02d", clamped / 60, clamped % 60)
    }
}

/// Pure, deterministic voice-activity silence detector for optional hands-free auto-commit.
/// Only triggers after real speech has been detected, preventing premature stop before the user begins speaking.
struct SpeechVoiceActivityTracker: Equatable {
    private(set) var hasDetectedSpeech: Bool = false
    private(set) var lastSpeechTimestamp: TimeInterval? = nil
    let speechLevelThreshold: Float

    init(speechLevelThreshold: Float = 0.16) {
        self.speechLevelThreshold = speechLevelThreshold
    }

    mutating func reset() {
        hasDetectedSpeech = false
        lastSpeechTimestamp = nil
    }

    mutating func observe(level: Float, hasTranscriptText: Bool, at timestamp: TimeInterval) {
        if level >= speechLevelThreshold || hasTranscriptText {
            if level >= speechLevelThreshold {
                hasDetectedSpeech = true
                lastSpeechTimestamp = timestamp
            } else if hasTranscriptText && !hasDetectedSpeech {
                hasDetectedSpeech = true
                lastSpeechTimestamp = timestamp
            }
        }
    }

    func shouldAutoCommit(at now: TimeInterval, silenceTimeoutSeconds: TimeInterval) -> Bool {
        guard hasDetectedSpeech, let last = lastSpeechTimestamp, silenceTimeoutSeconds > 0 else { return false }
        return (now - last) >= silenceTimeoutSeconds
    }
}

/// Curated software-engineering + MEOW/ACC contextual vocabulary for SFSpeechRecognizer biasing.
enum SpeechDeveloperVocabulary {
    static let baseTerms: [String] = [
        "MEOWACC", "HEAV3NS", "Joyzoning", "Kuroha", "Haku", "Sora", "Yoru", "Mikan", "Nori",
        "Swift", "SwiftUI", "AppKit", "Xcode", "Rust", "Cargo", "TypeScript", "JavaScript", "Python",
        "JSON", "YAML", "TOML", "SQL", "GraphQL", "OAuth", "PKCE", "CLI", "SDK", "API", "REST", "gRPC",
        "GitHub", "Git", "Dockerfile", "Kubernetes", "PostgreSQL", "SQLite", "Cloudflare", "Wrangler",
        "macOS", "VoiceOver", "CoreGraphics", "AVAudioEngine", "async", "await", "refactor", "linter",
        "FEN", "PGN", "Perft", "Staunton", "checkmate", "en passant"
    ]

    static func contextualStrings(workspaceName: String? = nil) -> [String] {
        var terms = baseTerms
        if let name = workspaceName?.trimmingCharacters(in: .whitespacesAndNewlines), !name.isEmpty {
            terms.insert(name, at: 0)
            for token in name.split(whereSeparator: { !$0.isLetter && !$0.isNumber }).map(String.init) where token.count >= 3 {
                if !terms.contains(token) { terms.append(token) }
            }
        }
        return terms
    }
}

/// Pure Markdown-to-Spoken-Text sanitizer for natural Text-to-Speech playback of agent responses.
/// Strips code fences, raw file URLs, markdown syntax, and noisy symbols while preserving crisp human prose.
enum SpeechTextSanitizer {
    static func sanitizeForSpeech(_ markdown: String, maxCharacters: Int = 6_000) -> String {
        guard !markdown.isEmpty else { return "" }

        var outputLines = [String]()
        var inCodeFence = false
        var fenceLang = ""

        for rawLine in markdown.components(separatedBy: .newlines) {
            let trimmed = rawLine.trimmingCharacters(in: .whitespaces)
            if trimmed.hasPrefix("```") {
                if !inCodeFence {
                    inCodeFence = true
                    fenceLang = String(trimmed.dropFirst(3)).trimmingCharacters(in: .whitespaces)
                } else {
                    inCodeFence = false
                    let summary = fenceLang.isEmpty ? "Code block omitted." : "\(fenceLang) code block omitted."
                    outputLines.append(summary)
                    fenceLang = ""
                }
                continue
            }
            if inCodeFence { continue }
            // Skip pure horizontal rules or markdown table separator rows
            if trimmed.isEmpty || isRuleOrTableSeparator(trimmed) { continue }

            var line = trimmed
            // Strip leading markdown headings (#, ##, ###), blockquotes (>), and list bullets (-, *, 1.)
            while line.hasPrefix("#") || line.hasPrefix(">") {
                line = String(line.dropFirst()).trimmingCharacters(in: .whitespaces)
            }
            if line.hasPrefix("- ") || line.hasPrefix("* ") || line.hasPrefix("• ") {
                line = String(line.dropFirst(2))
            }

            // Convert markdown links [label](url) -> label
            line = stripMarkdownLinks(line)
            // Remove bare URLs so TTS doesn't spell out https://...
            line = stripRawURLs(line)
            // Strip inline formatting markers (` * _ ~)
            line = line
                .replacingOccurrences(of: "`", with: "")
                .replacingOccurrences(of: "**", with: "")
                .replacingOccurrences(of: "__", with: "")
                .replacingOccurrences(of: "~~", with: "")
                .replacingOccurrences(of: "|", with: ", ")

            let collapsed = line.split(whereSeparator: \.isWhitespace).joined(separator: " ")
            if !collapsed.isEmpty {
                outputLines.append(collapsed)
            }
        }

        let joined = outputLines.joined(separator: ". ")
            .replacingOccurrences(of: ".. ", with: ". ")
            .replacingOccurrences(of: ":. ", with: ": ")
            .replacingOccurrences(of: "?. ", with: "? ")
            .replacingOccurrences(of: "!. ", with: "! ")
            .trimmingCharacters(in: .whitespacesAndNewlines)

        if joined.count <= maxCharacters { return joined }
        let prefix = String(joined.prefix(maxCharacters))
        if let lastDot = prefix.lastIndex(of: ".") {
            return String(prefix[...lastDot]) + " End of spoken summary."
        }
        return prefix + "…"
    }

    private static func isRuleOrTableSeparator(_ line: String) -> Bool {
        let stripped = line.replacingOccurrences(of: " ", with: "")
        guard !stripped.isEmpty else { return true }
        return stripped.allSatisfy { "-_=|:".contains($0) }
    }

    private static let markdownLinkRegex = try? NSRegularExpression(pattern: "\\[([^\\]]+)\\]\\(([^\\)]+)\\)")
    private static let rawURLRegex = try? NSRegularExpression(pattern: "(https?|file)://\\S+")

    private static func stripMarkdownLinks(_ input: String) -> String {
        guard input.contains("]("), let regex = markdownLinkRegex else {
            return input
        }
        let range = NSRange(input.startIndex..., in: input)
        return regex.stringByReplacingMatches(in: input, range: range, withTemplate: "$1")
    }

    private static func stripRawURLs(_ input: String) -> String {
        guard input.contains("://"), let regex = rawURLRegex else {
            return input
        }
        let range = NSRange(input.startIndex..., in: input)
        return regex.stringByReplacingMatches(in: input, range: range, withTemplate: "")
    }
}
