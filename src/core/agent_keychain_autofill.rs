// [LAYER: CORE]
//! Origin-Bound Delegated Blind Form-Fill Engine extending [`AgentKeychain`].
//! Enables non-technical users to let an agent safely populate sensitive applications
//! (e.g., Supplemental Security Income at `https://www.ssa.gov/ssi`) using opaque `kch://` handles:
//! - Strictly HTTPS, anti-phishing canonical origin binding (no `ssa.gov.evil.com`, no `xn--`, no `user@host`)
//! - Strict handle whitelist (zero wildcards) + field-type matching (no SSN in `comment`/`search` box)
//! - Auto-grants matching scoped `autofill:<host>` leases on single user consent
//! - Always locks `require_human_submit_review = true` (agent stages, human reviews & clicks Submit)
//! - Returns ZERO plaintext to the LLM or session history; revokes instantly on quarantine/session-end.

use crate::core::agent_keychain::AgentKeychain;
use crate::domain::types::autofill_grant_types::{
    BlindFillReceipt, DelegatedFillGrant, DEFAULT_AUTOFILL_GRANT_TTL_MS, DEFAULT_AUTOFILL_MAX_FILLS,
};
use crate::domain::types::keychain_types::{SecretLeaseState, MAX_SECRET_LEASE_TTL_MS};
use crate::plumbing::autofill_origin_guard::{
    field_matches_secret_shape, is_builtin_verified_gov_host, origin_matches_grant,
    parse_canonical_https_origin,
};
use crate::plumbing::hash_and_math::now_ms;
use crate::plumbing::secret_envelope::ZeroizingSecretBytes;
use serde_json::{json, Value};

impl AgentKeychain {
    /// Pre-flight HTTPS origin safety & phishing check for user-facing consent prompts.
    pub fn check_autofill_origin(url: &str) -> Result<Value, String> {
        let Some((host, path)) = parse_canonical_https_origin(url) else {
            return Err(format!(
                "AUTOFILL_UNTRUSTED_ORIGIN: '{url}' is not a valid canonical HTTPS origin (HTTP, user@host, IP literals, punycode, and non-443 ports are refused)."
            ));
        };
        let is_gov = is_builtin_verified_gov_host(&host);
        Ok(json!({
            "originUrl": url,
            "canonicalHost": host,
            "path": path,
            "isVerifiedGovOrigin": is_gov,
            "requiresExplicitConsent": true,
            "submitAlwaysRequiresHumanReview": true,
        }))
    }

    /// Creates a scoped, origin-bound, session-limited [`DelegatedFillGrant`] for one bot/session,
    /// automatically granting matching `autofill:<canonical_host>` leases for the listed handles.
    #[allow(clippy::too_many_arguments)]
    pub fn grant_autofill(
        &self,
        bot_id: &str,
        session_id: &str,
        allowed_origin_url: &str,
        allowed_handles: Vec<String>,
        purpose_summary: &str,
        ttl_ms: Option<u64>,
        max_fills: Option<u32>,
    ) -> Result<DelegatedFillGrant, String> {
        let Some((canonical_host, _)) = parse_canonical_https_origin(allowed_origin_url) else {
            return Err(format!(
                "AUTOFILL_UNTRUSTED_ORIGIN: '{allowed_origin_url}' is not a valid canonical HTTPS origin."
            ));
        };
        if allowed_handles.is_empty() {
            return Err("AUTOFILL_EMPTY_HANDLES: Specify at least one explicit 'kch://...' handle (no wildcards).".to_string());
        }
        let mut clean_handles = Vec::with_capacity(allowed_handles.len());
        for raw_h in allowed_handles {
            let h = raw_h.trim();
            if h.is_empty() || h.contains('*') || !h.starts_with("kch://") {
                return Err(format!(
                    "AUTOFILL_INVALID_HANDLE: '{raw_h}' must be an exact 'kch://...' handle (wildcards forbidden)."
                ));
            }
            if self.inspect_shape(h).is_none() {
                return Err(format!("KEYCHAIN_SLOT_NOT_FOUND: Unknown handle '{h}'"));
            }
            if !clean_handles.contains(&h.to_string()) {
                clean_handles.push(h.to_string());
            }
        }

        let target_scope = format!("autofill:{canonical_host}");
        for h in &clean_handles {
            let _ = self.grant_lease(
                h,
                bot_id,
                session_id,
                ttl_ms.or(Some(DEFAULT_AUTOFILL_GRANT_TTL_MS)),
                max_fills.or(Some(DEFAULT_AUTOFILL_MAX_FILLS)),
                vec![target_scope.clone()],
            )?;
        }

        let now = now_ms();
        let ttl = ttl_ms
            .unwrap_or(DEFAULT_AUTOFILL_GRANT_TTL_MS)
            .clamp(5_000, MAX_SECRET_LEASE_TTL_MS);
        let cap = max_fills.unwrap_or(DEFAULT_AUTOFILL_MAX_FILLS).max(1);
        let grant_id = self.next_grant_id();
        let grant = DelegatedFillGrant {
            grant_id: grant_id.clone(),
            bot_id: bot_id.to_string(),
            session_id: session_id.to_string(),
            allowed_origin_url: allowed_origin_url.trim().to_string(),
            is_verified_gov_origin: is_builtin_verified_gov_host(&canonical_host),
            canonical_host,
            allowed_handles: clean_handles,
            state: SecretLeaseState::Active,
            remaining_fills: cap,
            max_fills: cap,
            require_human_submit_review: true,
            purpose_summary: if purpose_summary.trim().is_empty() {
                "User-authorized delegated form fill".to_string()
            } else {
                purpose_summary.trim().to_string()
            },
            granted_at_ms: now,
            expires_at_ms: now.saturating_add(ttl),
            revoked_reason: None,
        };
        self.with_grants_mut(|grants, _| {
            grants.insert(grant.grant_id.clone(), grant.clone());
        });
        Ok(grant)
    }

    pub(crate) fn next_grant_id(&self) -> String {
        self.with_grants_mut(|_, seq| {
            *seq += 1;
            format!("dfg-{}", *seq)
        })
    }

    pub fn list_autofill_grants(&self, bot_filter: Option<&str>) -> Vec<DelegatedFillGrant> {
        let now = now_ms();
        self.with_grants_mut(|grants, _| {
            for g in grants.values_mut() {
                if g.state == SecretLeaseState::Active && now >= g.expires_at_ms {
                    g.state = SecretLeaseState::Expired;
                    g.revoked_reason = Some("Grant TTL elapsed".to_string());
                }
            }
            let mut out: Vec<DelegatedFillGrant> = grants
                .values()
                .filter(|g| bot_filter.is_none_or(|b| g.bot_id == b))
                .cloned()
                .collect();
            out.sort_by(|a, b| b.granted_at_ms.cmp(&a.granted_at_ms));
            out
        })
    }

    pub fn revoke_autofill_grant(&self, grant_id: &str, reason: &str) -> bool {
        self.with_grants_mut(|grants, _| {
            if let Some(g) = grants.get_mut(grant_id) {
                if g.state == SecretLeaseState::Active {
                    g.state = SecretLeaseState::Revoked;
                    g.revoked_reason = Some(reason.to_string());
                    return true;
                }
            }
            false
        })
    }

    fn get_autofill_grant(&self, grant_id: &str) -> Option<DelegatedFillGrant> {
        let now = now_ms();
        self.with_grants_mut(|grants, _| {
            if let Some(g) = grants.get_mut(grant_id) {
                if g.state == SecretLeaseState::Active && now >= g.expires_at_ms {
                    g.state = SecretLeaseState::Expired;
                    g.revoked_reason = Some("Grant TTL elapsed".to_string());
                }
            }
            grants.get(grant_id).cloned()
        })
    }

    fn consume_autofill_grant_use(&self, grant_id: &str) -> Result<u32, String> {
        self.with_grants_mut(|grants, _| {
            let Some(g) = grants.get_mut(grant_id) else {
                return Err(format!("AUTOFILL_GRANT_NOT_FOUND: '{grant_id}'"));
            };
            if g.state != SecretLeaseState::Active || g.remaining_fills == 0 {
                return Err(format!("AUTOFILL_GRANT_EXHAUSTED: '{grant_id}'"));
            }
            g.remaining_fills -= 1;
            if g.remaining_fills == 0 {
                g.state = SecretLeaseState::Exhausted;
            }
            Ok(g.remaining_fills)
        })
    }

    /// Host-only blind autofill transaction enforcing ALL 7 security invariants fail-closed:
    /// 1. Grant exists, belongs to `(bot_id, session_id)`, is `Active`, unexpired, and has `remaining_fills > 0`
    /// 2. Live target URL passes strict canonical HTTPS parsing & matches `grant.allowed_origin_url`
    /// 3. Requested `handle` is explicitly whitelisted inside `grant.allowed_handles`
    /// 4. Target `field_purpose` matches the handle's `format_kind` (defeats field-type confusion!)
    /// 5. Underlying `AgentSecretLease` authorizes `"autofill:<canonical_host>"`
    /// 6. Decrements `remaining_fills` atomically (transitions to `Exhausted` at 0)
    /// 7. Returns `(BlindFillReceipt, ZeroizingSecretBytes)` — callers MUST type directly on the host
    ///    and immediately drop/zeroize without ever returning plaintext to LLM/logs/session!
    pub fn prepare_blind_autofill(
        &self,
        grant_id: &str,
        bot_id: &str,
        session_id: &str,
        live_target_url: &str,
        field_purpose: &str,
        handle: &str,
    ) -> Result<(BlindFillReceipt, ZeroizingSecretBytes), String> {
        let Some((live_host, _)) = parse_canonical_https_origin(live_target_url) else {
            return Err(format!(
                "AUTOFILL_UNTRUSTED_ORIGIN: Live URL '{live_target_url}' failed canonical HTTPS verification."
            ));
        };
        let grant = self
            .get_autofill_grant(grant_id)
            .ok_or_else(|| format!("AUTOFILL_GRANT_NOT_FOUND: Unknown grant '{grant_id}'"))?;
        if grant.bot_id != bot_id || grant.session_id != session_id {
            return Err(
                "AUTOFILL_IDENTITY_MISMATCH: Grant belongs to a different bot or session."
                    .to_string(),
            );
        }
        if grant.state != SecretLeaseState::Active || now_ms() >= grant.expires_at_ms {
            return Err(format!(
                "AUTOFILL_GRANT_INACTIVE: Grant '{grant_id}' is expired, exhausted, or revoked. Your stored documents and secrets remain unchanged."
            ));
        }
        if !origin_matches_grant(live_target_url, &grant.allowed_origin_url) {
            return Err(format!(
                "AUTOFILL_ORIGIN_MISMATCH: Live URL '{live_target_url}' does not match granted origin '{}' — blocked to prevent phishing exfiltration.",
                grant.allowed_origin_url
            ));
        }
        if !grant.allowed_handles.iter().any(|h| h == handle) {
            return Err(format!(
                "AUTOFILL_HANDLE_NOT_GRANTED: Handle '{handle}' is not authorized by grant '{grant_id}'."
            ));
        }
        let desc = self
            .inspect_shape(handle)
            .ok_or_else(|| format!("KEYCHAIN_SLOT_NOT_FOUND: '{handle}'"))?;
        if !field_matches_secret_shape(field_purpose, &desc.shape.format_kind) {
            return Err(format!(
                "AUTOFILL_FIELD_TYPE_MISMATCH: Refusing to fill '{}' (shape='{}') into incompatible field '{field_purpose}'.",
                handle, desc.shape.format_kind
            ));
        }

        let target_scope = format!("autofill:{live_host}");
        let plain_z = self.materialize_for_host(handle, bot_id, session_id, &target_scope)?;
        let byte_length = plain_z.len();
        let remaining_fills = self.consume_autofill_grant_use(grant_id)?;

        Ok((
            BlindFillReceipt {
                grant_id: grant_id.to_string(),
                handle: handle.to_string(),
                format_kind: desc.shape.format_kind,
                canonical_host: live_host,
                field_purpose: field_purpose.to_string(),
                byte_length,
                remaining_fills,
                submit_requires_human_review: true,
                zero_plaintext_exposed: true,
                note: "Field staged blindly on verified HTTPS origin. Final legal submission requires explicit human review and confirmation.".to_string(),
            },
            plain_z,
        ))
    }
}
