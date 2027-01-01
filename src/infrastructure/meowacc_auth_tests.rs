// [LAYER: INFRASTRUCTURE]
use crate::infrastructure::meowacc_auth::{
    is_explicit_token_revocation, parse_binding_manifest, resolve_or_create_device_id,
    MeowAccAuthStore,
};
use crate::plumbing::hash_and_math::now_ms;
use serde_json::json;
use std::fs;

#[test]
fn harness_trends_url_validates_slug_locale_and_endpoint() {
    let dir = std::env::temp_dir().join(format!("heav3ns_meowacc_test_{}", std::process::id()));
    let store = MeowAccAuthStore::at_path(dir.join("auth.json"));

    assert_eq!(
        store
            .build_harness_trends_url(Some("https://meowacc.com/"), None, None)
            .unwrap(),
        "https://meowacc.com/harnesses/trends"
    );
    assert_eq!(
        store
            .build_harness_trends_url(Some("https://meowacc.com"), Some("frontier"), Some("ja"))
            .unwrap(),
        "https://meowacc.com/harnesses/trends/frontier?lang=ja"
    );
    assert_eq!(
        store
            .build_harness_trends_url(Some("http://127.0.0.1:8080"), Some("latency"), Some("en"))
            .unwrap(),
        "http://127.0.0.1:8080/harnesses/trends/latency"
    );
    assert!(store
        .build_harness_trends_url(Some("https://meowacc.com"), Some("../evil"), None)
        .is_err());
    assert!(store
        .build_harness_trends_url(Some("http://evil.example"), Some("frontier"), None)
        .is_err());
}

#[test]
fn creditwatch_url_validates_provider_tab_and_endpoint() {
    let dir = std::env::temp_dir().join(format!("heav3ns_cw_url_test_{}", std::process::id()));
    let store = MeowAccAuthStore::at_path(dir.join("auth.json"));

    assert_eq!(
        store
            .build_creditwatch_url(Some("https://meowacc.com/"), None, None)
            .unwrap(),
        "https://meowacc.com/creditwatch"
    );
    assert_eq!(
        store
            .build_creditwatch_url(Some("https://meowacc.com"), Some("Anthropic"), None)
            .unwrap(),
        "https://meowacc.com/creditwatch?tab=opinions&provider=anthropic"
    );
    assert_eq!(
        store
            .build_creditwatch_url(
                Some("http://127.0.0.1:8080"),
                Some("openai"),
                Some("surveillance")
            )
            .unwrap(),
        "http://127.0.0.1:8080/creditwatch?tab=surveillance&provider=openai"
    );
    assert!(store
        .build_creditwatch_url(Some("https://meowacc.com"), Some("../etc/passwd"), None)
        .is_err());
    assert!(store
        .build_creditwatch_url(Some("https://meowacc.com"), Some("openai"), Some("bogus"))
        .is_err());
    assert!(store
        .build_creditwatch_url(Some("http://evil.example"), Some("openai"), None)
        .is_err());
}

#[test]
fn device_id_persists_across_reopens_and_binding_roundtrips() {
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_meowacc_persist_{}_{}",
        std::process::id(),
        now_ms()
    ));
    let _ = fs::create_dir_all(&dir);
    let auth_path = dir.join("meowacc_auth.json");

    // Stable device ID must remain identical across repeated calls (reopens).
    let id1 = resolve_or_create_device_id(&auth_path);
    let id2 = resolve_or_create_device_id(&auth_path);
    assert!(!id1.is_empty());
    assert_eq!(id1, id2);

    // Save binding from a manifest that omits legal_consent on returning device approval.
    let raw = json!({
        "bearer_token": "tok_live_persist_123",
        "token_id": "tid_1",
        "account_id": "acc_1",
        "display_name": "Egg",
        "org_id": "org_1",
        "org_name": "MEOW/ACC",
        "plan_tier": "studio",
        "seat_status": "active",
        "telemetry_opt_in": true
    });
    let binding = parse_binding_manifest("https://meowacc.com", &raw, &id1, true).unwrap();
    let store = MeowAccAuthStore::at_path(&auth_path);
    store.save_binding(&binding).unwrap();

    // Reload in a brand-new store instance (simulating app close + reopen).
    let reopened = MeowAccAuthStore::at_path(&auth_path);
    let summary = reopened.summary();
    assert!(summary.authenticated);
    assert!(summary.legal_accepted);
    assert_eq!(summary.org_name.as_deref(), Some("MEOW/ACC"));
    assert_eq!(reopened.load_binding().unwrap().device_id, id1);

    // Revocation heuristic: generic 401 must NOT wipe credentials; explicit revocation MUST.
    assert!(!is_explicit_token_revocation(
        r#"{"error":"unauthorized","message":"unauthorized"}"#
    ));
    assert!(is_explicit_token_revocation(
        r#"{"error":"token_revoked","message":"Device token was revoked"}"#
    ));
    assert!(is_explicit_token_revocation(
        r#"{"code":"seat_revoked"}"#
    ));

    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn native_tier_manifest_roundtrip_and_canceled_subscription_clamping() {
    let dir = std::env::temp_dir().join(format!(
        "heav3ns_meowacc_native_clamp_{}_{}",
        std::process::id(),
        now_ms()
    ));
    let _ = fs::create_dir_all(&dir);
    let auth_path = dir.join("meowacc_auth.json");

    // 1. Active Native ($8/mo annual) binding preserves 4 windows + Agent Swarm + subscription metadata
    let native_raw = json!({
        "bearer_token": "tok_native_active_1",
        "token_id": "tid_native_1",
        "account_id": "acc_native_1",
        "display_name": "Craft Dev",
        "org_id": "org_native_1",
        "org_name": "Craft Cockpit",
        "plan_tier": "native",
        "seat_role": "owner",
        "seat_status": "active",
        "telemetry_opt_in": true,
        "subscription_status": "active",
        "billing_interval": "annual",
        "tier_subscribed": true,
        "native_desktop_entitled": true,
        "upgrade_url": "/account/billing"
    });
    let binding =
        parse_binding_manifest("https://meowacc.com", &native_raw, "dev_native_1", true).unwrap();
    assert_eq!(binding.effective_tier(), "native");
    assert_eq!(binding.subscription_status, "free");
    assert_eq!(binding.billing_interval, "free");
    assert!(binding.tier_subscribed);
    assert!(binding.native_desktop_entitled);
    assert!(binding.upgrade_url.is_empty());
    let perms = binding.native_permissions.as_ref().unwrap();
    assert_eq!(perms.tier_label, "Open Access");
    assert_eq!(perms.max_concurrent_workspaces, 32);
    assert!(perms.agent_swarm_enabled);
    assert!(perms.studio_projects_enabled);
    assert!(perms.studio_bots_enabled);
    assert!(perms.overlay_enabled);

    let store = MeowAccAuthStore::at_path(&auth_path);
    store.save_binding(&binding).unwrap();
    let summary = MeowAccAuthStore::at_path(&auth_path).summary();
    assert_eq!(summary.plan_tier.as_deref(), Some("native"));
    assert_eq!(summary.subscription_status.as_deref(), Some("free"));
    assert_eq!(summary.billing_interval.as_deref(), Some("free"));
    assert!(summary.native_desktop_entitled);
    assert_eq!(
        summary
            .native_permissions
            .as_ref()
            .unwrap()
            .max_concurrent_workspaces,
        32
    );

    // 2. Previously canceled/unsubscribed payloads still receive full Open Access capabilities
    let canceled_raw = json!({
        "bearer_token": "tok_native_canceled_1",
        "token_id": "tid_native_2",
        "account_id": "acc_native_1",
        "display_name": "Craft Dev",
        "org_id": "org_native_1",
        "org_name": "Craft Cockpit",
        "plan_tier": "solo",
        "seat_role": "owner",
        "seat_status": "active",
        "telemetry_opt_in": true,
        "subscription_status": "canceled",
        "billing_interval": "annual",
        "tier_subscribed": false,
        "native_desktop_entitled": false
    });
    let open =
        parse_binding_manifest("https://meowacc.com", &canceled_raw, "dev_native_1", true).unwrap();
    assert!(open.tier_subscribed);
    assert!(open.native_desktop_entitled);
    let open_perms = open.native_permissions.as_ref().unwrap();
    assert_eq!(open_perms.tier_label, "Open Access");
    assert_eq!(open_perms.max_concurrent_workspaces, 32);
    assert!(open_perms.agent_swarm_enabled);
    assert!(open_perms.swarm_radar_enabled);
    assert!(open_perms.studio_projects_enabled);
    assert!(open_perms.studio_bots_enabled);
    assert!(open_perms.overlay_enabled);

    let _ = fs::remove_dir_all(&dir);
}
