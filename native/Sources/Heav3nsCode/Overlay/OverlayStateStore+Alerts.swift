// [LAYER: UI]
import Foundation

enum OverlayAlertSeverity: Equatable {
    case starting
    case warning
    case error
}

enum OverlayAlertKind: Equatable {
    case runtimeStarting
    case runtimeDisconnected
    case quotaExhausted
    case rateLimited
    case authRequired
    case contextOverflow
    case timeout
    case providerError
}

struct OverlayRuntimeAlert: Equatable {
    let kind: OverlayAlertKind
    let severity: OverlayAlertSeverity
    let title: String
    let detail: String
    let remediation: String
    let providerId: String?
    let providerLabel: String?
    let modelId: String?
    let recommendedFallbackProvider: String?
    let recommendedFallbackLabel: String?
    let recommendedFallbackModel: String?
    let failedPrompt: String?
    let canRetry: Bool

    var pillRoleBadge: String {
        switch kind {
        case .runtimeStarting: return "STARTING"
        case .runtimeDisconnected: return "OFFLINE"
        case .quotaExhausted: return "OUT OF QUOTA"
        case .rateLimited: return "RATE LIMITED"
        case .authRequired: return "AUTH NEEDED"
        case .contextOverflow: return "CONTEXT FULL"
        case .timeout: return "TIMED OUT"
        case .providerError: return "RUN FAILED"
        }
    }

    var pillHeadline: String {
        switch kind {
        case .runtimeStarting:
            return title
        case .runtimeDisconnected:
            return "Runtime offline · Click to restart"
        case .quotaExhausted:
            let p = providerLabel ?? providerId ?? "Provider"
            return "Out of quota on \(p)"
        case .rateLimited:
            let p = providerLabel ?? providerId ?? "Provider"
            return "Rate-limited on \(p)"
        case .authRequired:
            let p = providerLabel ?? providerId ?? "Provider"
            return "Sign-in needed for \(p)"
        case .contextOverflow:
            return "Context window full · Compact or switch"
        case .timeout:
            return "Timed out · Click to retry"
        case .providerError:
            return title
        }
    }

    static func recommendedFallback(
        excluding failedProvider: String?,
        options: [OverlayModelOption]
    ) -> (provider: String, label: String, model: String)? {
        let excluded = failedProvider?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() ?? ""
        let priority = [
            "xai-auth",
            "openai-codex",
            "claude-subscription-directsdk-experimental",
            "ollama",
            "apple-playground"
        ]
        var readyByProvider = [String: OverlayModelOption]()
        for opt in options where opt.configured && opt.provider.lowercased() != excluded {
            if readyByProvider[opt.provider] == nil {
                readyByProvider[opt.provider] = opt
            }
        }
        for preferred in priority {
            if let match = readyByProvider[preferred] {
                return (match.provider, match.providerLabel, match.model)
            }
        }
        if let first = options.first(where: { $0.configured && $0.provider.lowercased() != excluded }) {
            return (first.provider, first.providerLabel, first.model)
        }
        return nil
    }

    static func classifyFailure(
        failureObj: [String: Any]?,
        rawError: String?,
        activeProvider: String,
        activeModel: String,
        availableModels: [OverlayModelOption],
        failedPrompt: String?
    ) -> OverlayRuntimeAlert {
        let providerId = (failureObj?["provider"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? activeProvider
        let providerLabel = (failureObj?["providerLabel"] as? String).flatMap { $0.isEmpty ? nil : $0 }
            ?? WorkspaceModelSelection.displayName(for: providerId)
        let modelId = (failureObj?["model"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? activeModel
        let rawMsg = (failureObj?["message"] as? String) ?? rawError ?? "Run failed without details."
        let cleanDetail = RuntimeClient.redactSensitiveText(rawMsg)
        let lower = cleanDetail.lowercased()
        let rawCategory = (failureObj?["category"] as? String)?.lowercased() ?? ""

        let kind: OverlayAlertKind
        let severity: OverlayAlertSeverity
        let defaultTitle: String
        let defaultRemediation: String
        let canRetry: Bool

        if rawCategory == "budget"
            || lower.contains("spent_balance_or_quota")
            || lower.contains("insufficient_quota")
            || lower.contains("out of quota")
            || lower.contains("quota")
            || lower.contains("credit")
            || lower.contains("402")
            || lower.contains("billing")
            || lower.contains("spending limit")
        {
            kind = .quotaExhausted
            severity = .error
            defaultTitle = "Out of Quota on \(providerLabel)"
            defaultRemediation = "Switch to another provider/model (such as xAI Grok OAuth, ChatGPT Codex, or Local Ollama) or add billing credits."
            canRetry = false
        } else if rawCategory == "rate_limit"
            || lower.contains("rate_limited")
            || lower.contains("429")
            || lower.contains("rate limit")
            || lower.contains("too many requests")
        {
            kind = .rateLimited
            severity = .warning
            defaultTitle = "Rate-Limited on \(providerLabel)"
            defaultRemediation = "Retry in a moment or switch to another connected account or provider."
            canRetry = true
        } else if rawCategory == "authentication"
            || rawCategory == "authorization"
            || lower.contains("llm_auth_rejected")
            || lower.contains("401")
            || lower.contains("403")
            || lower.contains("unauthorized")
            || lower.contains("api key")
        {
            kind = .authRequired
            severity = .error
            defaultTitle = "Authentication Failed for \(providerLabel)"
            defaultRemediation = "Open Settings to sign in with OAuth or enter a valid API key."
            canRetry = false
        } else if rawCategory == "context_overflow"
            || lower.contains("context_window")
            || lower.contains("maximum context")
        {
            kind = .contextOverflow
            severity = .warning
            defaultTitle = "Context Limit Reached on \(modelId)"
            defaultRemediation = "Run /compact in chat or switch to a larger-context model."
            canRetry = true
        } else if rawCategory == "timeout"
            || lower.contains("timed out")
            || lower.contains("timeout")
        {
            kind = .timeout
            severity = .warning
            defaultTitle = "Request Timed Out on \(providerLabel)"
            defaultRemediation = "Check your connection and retry, or switch to a faster model."
            canRetry = true
        } else {
            kind = .providerError
            severity = .error
            defaultTitle = "Run Failed on \(providerLabel)"
            defaultRemediation = "Review the error message, verify Settings, or retry."
            canRetry = true
        }

        let title = (failureObj?["title"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? defaultTitle
        let remediation = (failureObj?["remediation"] as? String).flatMap { $0.isEmpty ? nil : $0 } ?? defaultRemediation
        let fallback = recommendedFallback(excluding: providerId, options: availableModels)
        let effectiveRetry = (failureObj?["retryable"] as? Bool) ?? canRetry

        return OverlayRuntimeAlert(
            kind: kind,
            severity: severity,
            title: title,
            detail: String(cleanDetail.prefix(260)),
            remediation: remediation,
            providerId: providerId,
            providerLabel: providerLabel,
            modelId: modelId,
            recommendedFallbackProvider: fallback?.provider,
            recommendedFallbackLabel: fallback?.label,
            recommendedFallbackModel: fallback?.model,
            failedPrompt: failedPrompt,
            canRetry: effectiveRetry
        )
    }
}

extension OverlayStateStore {
    func setRuntimeAlert(_ alert: OverlayRuntimeAlert?) {
        guard runtimeAlert != alert else { return }
        runtimeAlert = alert
        notify()
    }

    func setLastSubmittedPrompt(_ prompt: String?) {
        lastSubmittedPrompt = prompt
    }

    func setRuntimeWaitSeconds(_ seconds: Int) {
        let clamped = max(0, seconds)
        guard runtimeWaitSeconds != clamped else { return }
        runtimeWaitSeconds = clamped
        notify()
    }

    func clearTransientFailureAlerts() {
        guard let current = runtimeAlert else { return }
        switch current.kind {
        case .quotaExhausted, .rateLimited, .authRequired, .contextOverflow, .timeout, .providerError:
            runtimeAlert = nil
            notify()
        case .runtimeStarting, .runtimeDisconnected:
            break
        }
    }
}
