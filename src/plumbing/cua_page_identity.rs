// [LAYER: PLUMBING]
//! Pure stateless Browser Page Identity & Live-Refresh Revalidation Fence and Playwright-grade
//! Element Actionability / Occlusion Validator. Zero I/O, zero mutable state, fail-closed.

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Snapshot of a browser tab/document identity used to fence mutating inputs against
/// wrong-page actions (tab switches, backgrounding, navigations, Blink loader swaps) and live-refresh races.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowserPageIdentity {
    pub target_id: String,
    pub url: String,
    pub normalized_url: String,
    pub title: String,
    pub document_epoch: String,
    #[serde(default)]
    pub loader_id: String,
    pub ready_state: String,
    #[serde(default)]
    pub visibility_state: String,
    pub is_loading: bool,
    #[serde(default)]
    pub is_unloading: bool,
}

/// Fail-closed verdict returned by [`evaluate_page_identity_fence`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum PageIdentityVerdict {
    Allowed,
    BlockedLiveRefresh {
        ready_state: String,
        url: String,
        reason: String,
    },
    BlockedTabChanged {
        expected_target_id: String,
        actual_target_id: String,
        reason: String,
    },
    BlockedPageChanged {
        expected_url: String,
        actual_url: String,
        reason: String,
    },
    BlockedDocumentReloaded {
        expected_epoch: String,
        actual_epoch: String,
        url: String,
        reason: String,
    },
}

impl PageIdentityVerdict {
    pub fn is_allowed(&self) -> bool {
        matches!(self, Self::Allowed)
    }

    pub fn error_code(&self) -> Option<&'static str> {
        match self {
            Self::Allowed => None,
            Self::BlockedLiveRefresh { .. } => Some("PAGE_LIVE_REFRESH_IN_PROGRESS"),
            Self::BlockedTabChanged { .. } => Some("PAGE_TAB_CHANGED"),
            Self::BlockedPageChanged { .. } => Some("PAGE_IDENTITY_CHANGED"),
            Self::BlockedDocumentReloaded { .. } => Some("PAGE_DOCUMENT_RELOADED"),
        }
    }

    pub fn to_error_string(&self) -> Option<String> {
        match self {
            Self::Allowed => None,
            Self::BlockedLiveRefresh { reason, .. }
            | Self::BlockedTabChanged { reason, .. }
            | Self::BlockedPageChanged { reason, .. }
            | Self::BlockedDocumentReloaded { reason, .. } => Some(reason.clone()),
        }
    }
}

/// Normalizes a browser URL for page-identity comparison (strips `#fragment`, lowercases scheme/host,
/// trims trailing slash on bare origins while preserving exact path + query semantics).
pub fn normalize_page_identity_url(raw: &str) -> String {
    let base = raw.trim().split('#').next().unwrap_or("").trim();
    if base.is_empty() {
        return String::new();
    }
    if let Some(idx) = base.find("://") {
        let scheme = base[..idx].to_ascii_lowercase();
        let rest = &base[idx + 3..];
        let (host, tail) = match rest.find('/') {
            Some(slash) => (&rest[..slash], &rest[slash..]),
            None => (rest, ""),
        };
        let norm_tail = if tail == "/" { "" } else { tail };
        format!("{scheme}://{}{norm_tail}", host.to_ascii_lowercase())
    } else {
        base.to_string()
    }
}

/// Builds a canonical [`BrowserPageIdentity`] snapshot (backward-compatible 6-arg helper).
pub fn build_page_identity(
    target_id: &str,
    url: &str,
    title: &str,
    document_epoch: &str,
    ready_state: &str,
    is_loading: bool,
) -> BrowserPageIdentity {
    build_page_identity_full(target_id, url, title, document_epoch, "", ready_state, "visible", is_loading, false)
}

/// Builds a full-fidelity [`BrowserPageIdentity`] including Blink `loaderId`, `visibilityState`,
/// and `beforeunload`/`pagehide` unload sentinel.
#[allow(clippy::too_many_arguments)]
pub fn build_page_identity_full(
    target_id: &str,
    url: &str,
    title: &str,
    document_epoch: &str,
    loader_id: &str,
    ready_state: &str,
    visibility_state: &str,
    is_loading: bool,
    is_unloading: bool,
) -> BrowserPageIdentity {
    let rs = ready_state.trim().to_ascii_lowercase();
    let vis = visibility_state.trim().to_ascii_lowercase();
    let loading = is_loading || is_unloading || rs == "loading";
    BrowserPageIdentity {
        target_id: target_id.trim().to_string(),
        url: url.trim().to_string(),
        normalized_url: normalize_page_identity_url(url),
        title: title.trim().to_string(),
        document_epoch: document_epoch.trim().to_string(),
        loader_id: loader_id.trim().to_string(),
        ready_state: if rs.is_empty() {
            if loading { "loading".to_string() } else { "complete".to_string() }
        } else {
            rs
        },
        visibility_state: if vis.is_empty() { "visible".to_string() } else { vis },
        is_loading: loading,
        is_unloading,
    }
}

/// Validates Playwright-grade element actionability (`disabled`, `occluded`) before firing clicks/drags.
/// Refuses occluded targets (`ELEMENT_OCCLUDED`) unless caller passes `force: true` or `allow_occluded: true`.
pub fn validate_resolved_element_actionability(
    action: &str,
    meta: &Value,
    args: &Value,
) -> Result<(), String> {
    if matches!(action, "hover" | "move") {
        return Ok(());
    }
    let label = meta.get("label").and_then(Value::as_str).unwrap_or("element");
    let role = meta.get("role").and_then(Value::as_str).unwrap_or("");
    if meta.get("disabled").and_then(Value::as_bool) == Some(true) {
        return Err(format!(
            "ELEMENT_DISABLED: '{label}' ({role}) is disabled; complete prerequisite fields or select an enabled control."
        ));
    }
    let force = args
        .get("force")
        .or_else(|| args.get("allow_occluded"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    if !force && meta.get("occluded").and_then(Value::as_bool) == Some(true) {
        let blocker = meta.get("occludedBy").and_then(Value::as_str).unwrap_or("another element");
        return Err(format!(
            "ELEMENT_OCCLUDED: Target '{label}' ({role}) is occluded by {blocker}; dismiss the overlay/banner or pass force:true."
        ));
    }
    Ok(())
}

/// Atomic pre-input Page Identity & Live-Refresh Revalidation Fence.
/// Blocks wrong-page actions caused by:
/// 1. Live page refresh / unload / navigation reload in progress (`is_loading` / `is_unloading` / `readyState == "loading"`),
/// 2. Active tab switched to another `target_id` OR attached tab silently backgrounded (`visibilityState == "hidden"`),
/// 3. Active page navigated to a different URL/path,
/// 4. Same-URL hard reload (Blink `loader_id` OR `document_epoch` changed).
pub fn evaluate_page_identity_fence(
    expected: &BrowserPageIdentity,
    live: &BrowserPageIdentity,
    allow_page_change: bool,
) -> PageIdentityVerdict {
    if live.is_loading || live.is_unloading || live.ready_state.eq_ignore_ascii_case("loading") {
        return PageIdentityVerdict::BlockedLiveRefresh {
            ready_state: if live.is_unloading { "unloading".to_string() } else { live.ready_state.clone() },
            url: live.url.clone(),
            reason: format!(
                "PAGE_LIVE_REFRESH_IN_PROGRESS: Refused input while '{}' is {} (readyState='{}'). Wait for load completion and re-observe before acting.",
                live.url,
                if live.is_unloading { "unloading/navigating" } else { "reloading" },
                live.ready_state
            ),
        };
    }
    if allow_page_change {
        return PageIdentityVerdict::Allowed;
    }
    if !expected.target_id.is_empty()
        && !live.target_id.is_empty()
        && expected.target_id != live.target_id
    {
        return PageIdentityVerdict::BlockedTabChanged {
            expected_target_id: expected.target_id.clone(),
            actual_target_id: live.target_id.clone(),
            reason: format!(
                "PAGE_TAB_CHANGED: Active browser tab changed from '{}' ({}) to '{}' ({}). Re-observe or re-attach target before acting.",
                expected.target_id, expected.url, live.target_id, live.url
            ),
        };
    }
    if expected.visibility_state == "visible" && live.visibility_state == "hidden" {
        return PageIdentityVerdict::BlockedTabChanged {
            expected_target_id: expected.target_id.clone(),
            actual_target_id: "backgrounded_hidden_tab".to_string(),
            reason: format!(
                "PAGE_TAB_CHANGED: Target tab '{}' ({}) lost foreground visibility (another tab became active). Re-attach or re-observe active tab before acting.",
                expected.target_id, live.url
            ),
        };
    }
    if !expected.normalized_url.is_empty()
        && !live.normalized_url.is_empty()
        && expected.normalized_url != live.normalized_url
    {
        return PageIdentityVerdict::BlockedPageChanged {
            expected_url: expected.url.clone(),
            actual_url: live.url.clone(),
            reason: format!(
                "PAGE_IDENTITY_CHANGED: Page URL drifted from '{}' to '{}' since last observation. Re-observe with snapshot/a11y_tree before acting.",
                expected.url, live.url
            ),
        };
    }
    if !expected.loader_id.is_empty()
        && !live.loader_id.is_empty()
        && expected.loader_id != live.loader_id
    {
        return PageIdentityVerdict::BlockedDocumentReloaded {
            expected_epoch: expected.loader_id.clone(),
            actual_epoch: live.loader_id.clone(),
            url: live.url.clone(),
            reason: format!(
                "PAGE_DOCUMENT_RELOADED: Blink DocumentLoader on '{}' changed ({} -> {}) since last observation. Re-observe before acting.",
                live.url, expected.loader_id, live.loader_id
            ),
        };
    }
    if !expected.document_epoch.is_empty()
        && !live.document_epoch.is_empty()
        && expected.document_epoch != live.document_epoch
    {
        return PageIdentityVerdict::BlockedDocumentReloaded {
            expected_epoch: expected.document_epoch.clone(),
            actual_epoch: live.document_epoch.clone(),
            url: live.url.clone(),
            reason: format!(
                "PAGE_DOCUMENT_RELOADED: Document on '{}' reloaded (epoch {} -> {}) since last observation. Re-observe before acting.",
                live.url, expected.document_epoch, live.document_epoch
            ),
        };
    }
    PageIdentityVerdict::Allowed
}
