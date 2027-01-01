// [LAYER: CORE]
//! Zenith Passes 21–23 Adversarial Tests: Web Accessibility (WCAG 2.2 / WAI-ARIA / AccName 1.2 /
//! CDP `Accessibility.getFullAXTree` + OOPIF Stitching + Priority-Stratified Pruning +
//! Sensitive Secret Redaction + Target-Scoped Ref Isolation + Incremental `a11y_diff` +
//! `a11y_audit` + Self-Healing `nearestCandidates` + WCAG 1.3.5 `autocomplete` Form Fusion +
//! `Plan` Posture Whitelist + Batch Ref Invalidation).

use crate::core::cua_batch_operation::step_targets_raw_som_id_only;
use crate::core::engine::AgentEngine;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::types::posture_eval::evaluate_tool_posture;
use crate::domain::types::posture_types::AuthorizationVerdict;
use crate::domain::types::runtime::{AgentConfig, ExecutionAuthorityLevel, ExecutionPosture};
use crate::domain::types::tool_schedule::ScheduledToolCall;
use crate::infrastructure::chrome_cdp_a11y::{a11y_ref_exists_in_other_target, cache_a11y_snapshot_for_target, clear_a11y_target_cache_for_test, invalidate_a11y_target_cache, lookup_cached_a11y_node_for_target};
use crate::plumbing::cdp_a11y_action_scripts::{build_a11y_wait_predicate_script, build_aria_select_option_script, build_landmark_jump_script};
use crate::plumbing::cdp_a11y_scripts::{build_a11y_enriched_som_script, build_a11y_role_resolve_script};
use crate::plumbing::cua_outcome_fingerprint::{extract_fingerprint_from_snapshot, TransitionSignal};
use crate::plumbing::form_field_classifier::{canonicalize_form_field_with_autocomplete, classify_field_sensitivity_with_autocomplete, FieldSensitivity};
use crate::plumbing::vision_and_dom::snapshot_html_dom;
use crate::plumbing::web_a11y_cdp::{normalize_cdp_ax_tree, normalize_cdp_ax_tree_scoped};
use crate::plumbing::web_a11y_diff::{audit_wcag_operability, diff_a11y_snapshots};
use crate::plumbing::web_a11y_query::{diagnose_a11y_actionability, normalize_dom_snapshot_to_a11y, query_a11y_nodes, suggest_nearest_a11y_candidates};
use crate::plumbing::web_a11y_tree::{normalize_a11y_ref, A11yQueryFilter, A11ySnapshotOptions};
use serde_json::{json, Map, Value};

#[test]
fn cdp_ax_tree_normalizes_related_nodes_landmarks_headings_skip_links_live_regions_and_yaml() {
    let raw_nodes = vec![
        json!({ "nodeId": "1", "ignored": false, "role": { "value": "RootWebArea" }, "name": { "value": "Billing" }, "childIds": ["2", "3", "4", "9"] }),
        json!({ "nodeId": "2", "ignored": true, "role": { "value": "generic" }, "childIds": [] }),
        json!({ "nodeId": "3", "ignored": false, "role": { "value": "navigation" }, "name": { "value": "Primary" }, "backendDOMNodeId": 101, "childIds": ["5", "6"] }),
        json!({ "nodeId": "5", "ignored": false, "role": { "value": "link" }, "name": { "value": "Skip to main content" }, "backendDOMNodeId": 102, "properties": [{ "name": "url", "value": { "value": "#main" } }] }),
        json!({ "nodeId": "6", "ignored": false, "role": { "value": "link" }, "name": { "value": "Settings" }, "backendDOMNodeId": 103, "properties": [{ "name": "current", "value": { "value": "page" } }, { "name": "keyshortcuts", "value": { "value": "Alt+S" } }] }),
        json!({ "nodeId": "4", "ignored": false, "role": { "value": "main" }, "name": { "value": "Checkout" }, "backendDOMNodeId": 104, "childIds": ["7", "8"] }),
        json!({ "nodeId": "7", "ignored": false, "role": { "value": "heading" }, "name": { "value": "Payment Details" }, "properties": [{ "name": "level", "value": { "value": 1 } }] }),
        // Real Chrome CDP encodes errormessage, describedby, controls via `value.relatedNodes`!
        json!({
            "nodeId": "8",
            "ignored": false,
            "role": { "value": "textbox" },
            "name": { "value": "Billing Email" },
            "backendDOMNodeId": 108,
            "properties": [
                { "name": "required", "value": { "value": true } },
                { "name": "invalid", "value": { "value": "true" } },
                { "name": "errormessage", "value": { "type": "idref", "relatedNodes": [{ "backendDOMNodeId": 208, "idref": "email-err", "text": "Enter a valid email" }] } },
                { "name": "describedby", "value": { "type": "nodeList", "relatedNodes": [{ "idref": "email-hint", "text": "Used for invoices" }] } },
                { "name": "controls", "value": { "type": "idrefList", "relatedNodes": [{ "idref": "email-suggestions" }] } }
            ]
        }),
        json!({
            "nodeId": "9",
            "ignored": false,
            "role": { "value": "status" },
            "name": { "value": "Draft saved" },
            "properties": [{ "name": "live", "value": { "value": "polite" } }]
        }),
    ];

    let snap = normalize_cdp_ax_tree(&raw_nodes, "https://app.example.com/billing", "Billing", 120);
    assert_eq!(snap.total_raw_nodes, 9);
    assert_eq!(snap.landmarks.len(), 2);
    assert_eq!(snap.headings.len(), 1);
    assert_eq!(snap.headings[0].level, 1);
    assert_eq!(snap.skip_links.len(), 1);
    assert_eq!(snap.live_regions.len(), 1);
    assert_eq!(snap.live_regions[0].text, "Draft saved");
    assert_eq!(snap.validation_errors.len(), 1);
    assert_eq!(snap.validation_errors[0]["errorMessage"], "Enter a valid email");
    assert_eq!(snap.discovered_shortcuts.len(), 1);
    assert_eq!(snap.discovered_shortcuts[0]["shortcut"], "Alt+S");
    assert!(snap.aria_yaml.contains("- navigation \"Primary\""));
    assert!(snap.aria_yaml.contains("[current=page]"));
    assert!(snap.aria_yaml.contains("[invalid]"));
    assert!(snap.aria_yaml.contains("[key=\"Alt+S\"]"));

    // Playwright-style getByRole query scoped by landmark & invalid state
    let hits = query_a11y_nodes(
        &snap.nodes,
        &A11yQueryFilter {
            role: Some("input".into()), // alias -> textbox
            landmark: Some("main".into()),
            invalid: Some(true),
            ..Default::default()
        },
    );
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].name, "Billing Email");
    assert_eq!(hits[0].description, "Used for invoices");
    assert_eq!(hits[0].controls, "email-suggestions");
    assert_eq!(hits[0].backend_dom_node_id, Some(108));
    let diag = diagnose_a11y_actionability(hits[0]);
    assert_eq!(diag["actionable"], true);
    assert_eq!(diag["invalid"], true);
    assert_eq!(diag["required"], true);
    assert_eq!(diag["recommendedAction"], "fix_validation_error");

    // Self-healing nearestCandidates when a query typo returns 0 exact matches!
    let nearest = suggest_nearest_a11y_candidates(&snap.nodes, Some("textbox"), Some("Biling Emal"), Some("main"), 3);
    assert!(!nearest.is_empty(), "typo query must suggest nearest accessible node");
    assert_eq!(nearest[0]["name"], "Billing Email");
}

#[test]
fn priority_stratified_pruning_prevents_mega_nav_from_starving_main_modal_and_errors() {
    let mut raw_nodes = vec![
        json!({ "nodeId": "root", "ignored": false, "role": { "value": "RootWebArea" }, "childIds": ["nav", "main", "dlg", "toast"] }),
    ];
    let mut nav_children = Vec::new();
    for i in 0..120 {
        let id = format!("nav-link-{i}");
        nav_children.push(json!(id));
        raw_nodes.push(json!({
            "nodeId": id,
            "ignored": false,
            "role": { "value": "link" },
            "name": { "value": format!("Category Link {i}") },
            "backendDOMNodeId": 1000 + i
        }));
    }
    raw_nodes.push(json!({ "nodeId": "nav", "ignored": false, "role": { "value": "navigation" }, "name": { "value": "Mega Menu" }, "childIds": nav_children }));
    raw_nodes.push(json!({ "nodeId": "main", "ignored": false, "role": { "value": "main" }, "childIds": ["cta"] }));
    raw_nodes.push(json!({ "nodeId": "cta", "ignored": false, "role": { "value": "button" }, "name": { "value": "Publish App" }, "backendDOMNodeId": 5001, "properties": [{ "name": "focused", "value": { "value": true } }] }));
    raw_nodes.push(json!({ "nodeId": "dlg", "ignored": false, "role": { "value": "dialog" }, "name": { "value": "Confirm Release" }, "properties": [{ "name": "modal", "value": { "value": true } }], "childIds": ["dlg-ok"] }));
    raw_nodes.push(json!({ "nodeId": "dlg-ok", "ignored": false, "role": { "value": "button" }, "name": { "value": "Confirm Now" }, "backendDOMNodeId": 5002 }));
    raw_nodes.push(json!({ "nodeId": "toast", "ignored": false, "role": { "value": "alert" }, "name": { "value": "Build uploaded" }, "properties": [{ "name": "live", "value": { "value": "assertive" } }] }));

    // Cap at 40 nodes: naive DFS would keep only 40 Mega Menu links and drop main/dialog/alert!
    let snap = normalize_cdp_ax_tree(&raw_nodes, "https://play.example.com", "Console", 40);
    assert!(snap.truncated, "must report truncation when 120+ nodes are capped to 40");
    assert!(!snap.omitted_by_landmark.is_empty(), "must report omitted counts by landmark");
    assert!(snap.nodes.iter().any(|n| n.name == "Publish App"), "focused main CTA must NEVER be starved by Mega Menu");
    assert!(snap.nodes.iter().any(|n| n.name == "Confirm Now"), "active modal CTA must NEVER be starved by Mega Menu");
    assert_eq!(snap.active_modal.as_deref(), Some("Confirm Release"));
    assert_eq!(snap.live_regions.len(), 1);
    assert!(snap.focused_ref.is_some());
}

#[test]
fn cdp_oopif_stitching_and_fail_closed_password_redaction() {
    let main_nodes = vec![
        json!({ "nodeId": "1", "ignored": false, "role": { "value": "RootWebArea" }, "childIds": ["2"] }),
        json!({
            "nodeId": "2",
            "ignored": false,
            "role": { "value": "textbox" },
            "name": { "value": "Account Password" },
            "value": { "value": "SuperSecretPass!99" },
            "backendDOMNodeId": 77,
            "properties": [
                { "name": "protected", "value": { "value": true } },
                { "name": "autocomplete", "value": { "value": "current-password" } }
            ]
        }),
    ];
    let oopif_nodes = vec![
        json!({ "nodeId": "1", "ignored": false, "role": { "value": "RootWebArea" }, "childIds": ["2"] }),
        json!({
            "nodeId": "2",
            "ignored": false,
            "role": { "value": "textbox" },
            "name": { "value": "Card CVV" },
            "value": { "value": "942" },
            "backendDOMNodeId": 88,
            "properties": [{ "name": "autocomplete", "value": { "value": "cc-csc" } }]
        }),
    ];
    let snap = normalize_cdp_ax_tree_scoped(
        &main_nodes,
        &[("stripe-oopif-1".to_string(), oopif_nodes)],
        "https://checkout.example.com",
        "Checkout",
        &A11ySnapshotOptions::default(),
    );
    assert_eq!(snap.frame_count, 2);
    assert!(!snap.aria_yaml.contains("SuperSecretPass!99"), "password value MUST NEVER appear in ariaYaml");
    assert!(!snap.aria_yaml.contains("942"), "CVV value MUST NEVER appear in ariaYaml");
    let pw = snap.nodes.iter().find(|n| n.name == "Account Password").expect("pw node");
    assert!(pw.sensitive);
    assert_eq!(pw.value, "[REDACTED_SECRET]");
    let cvv = snap.nodes.iter().find(|n| n.name == "Card CVV").expect("cvv node");
    assert!(cvv.sensitive);
    assert_eq!(cvv.value, "[REDACTED_SECRET]");
    assert_eq!(cvv.frame_id, "stripe-oopif-1");
}

#[test]
fn target_scoped_a11y_cache_prevents_cross_tab_ref_collision_and_normalizes_refs() {
    clear_a11y_target_cache_for_test();
    assert_eq!(normalize_a11y_ref("@ax-12"), "ax-12");
    assert_eq!(normalize_a11y_ref("@e7"), "ax-7");
    assert_eq!(normalize_a11y_ref("e3"), "ax-3");

    let snap_a = normalize_cdp_ax_tree(
        &[
            json!({ "nodeId": "1", "role": { "value": "RootWebArea" }, "childIds": ["2"] }),
            json!({ "nodeId": "2", "role": { "value": "button" }, "name": { "value": "Delete Account" }, "backendDOMNodeId": 301 }),
        ],
        "https://tab-a.example.com",
        "Tab A",
        64,
    );
    let (ep1, prev1) = cache_a11y_snapshot_for_target("tab-A", snap_a);
    assert_eq!(ep1, 1);
    assert!(prev1.is_none());
    assert_eq!(
        lookup_cached_a11y_node_for_target("tab-A", "@e1").unwrap().name,
        "Delete Account"
    );
    // Tab B MUST NEVER see Tab A's ax-1!
    assert!(lookup_cached_a11y_node_for_target("tab-B", "ax-1").is_none());
    assert!(a11y_ref_exists_in_other_target("tab-B", "ax-1"));

    invalidate_a11y_target_cache("tab-A");
    assert!(lookup_cached_a11y_node_for_target("tab-A", "ax-1").is_none());
}

#[test]
fn offline_html_snapshot_fixes_nested_hidden_nested_landmark_nested_labels_and_wrapping_labels() {
    let html = r##"
    <html>
      <head><title>WCAG Portal</title></head>
      <body>
        <nav aria-label="Top Navigation">
          <a href="#main-content">Skip to main content</a>
          <a href="/home" aria-current="page">Home</a>
        </nav>
        <div hidden>
          <div><span>Inner div must NOT pop outer hidden!</span></div>
          <button id="still-hidden-btn">Ghost After Nested Div</button>
        </div>
        <div inert>
          <button id="ghost-btn">Ghost Behind Modal</button>
        </div>
        <div role="main">
          <div><p>Wrapper inside div[role=main]</p></div>
          <h1>Account Settings</h1>
          <label for="email-input"><span>Work</span> Email</label>
          <span id="email-err">Email is required</span>
          <input id="email-input" type="email" autocomplete="email" aria-errormessage="email-err" aria-invalid="true" required />
          <label>Support Phone <input id="phone-input" type="tel" autocomplete="tel" /></label>
          <input id="pw-input" type="password" value="my-raw-secret" autocomplete="current-password" />
          <button id="save-btn" aria-keyshortcuts="Control+S"><span>Save</span> Changes</button>
          <div role="status" aria-live="polite">All systems operational</div>
        </div>
      </body>
    </html>"##;

    let snap = snapshot_html_dom(html, "https://portal.example.com/settings", 64);
    let els = snap["interactiveElements"].as_array().expect("interactiveElements");
    assert!(!els.iter().any(|e| e["id"] == "still-hidden-btn"), "nested div inside <div hidden> must NOT pop hidden_stack!");
    assert!(!els.iter().any(|e| e["id"] == "ghost-btn"), "inert subtree must be excluded");

    let email = els.iter().find(|e| e["id"] == "email-input").expect("email input");
    assert_eq!(email["label"], "Work Email", "nested <span> inside <label for=...> must resolve full AccName");
    assert_eq!(email["landmark"], "main", "nested <div> inside <div role=main> must NOT pop landmark_stack!");
    assert_eq!(email["errorMessage"], "Email is required");
    assert_eq!(email["autocomplete"], "email");

    let phone = els.iter().find(|e| e["id"] == "phone-input").expect("phone input");
    assert_eq!(phone["label"], "Support Phone", "wrapping <label> must resolve AccName");

    let pw = els.iter().find(|e| e["id"] == "pw-input").expect("pw input");
    assert_eq!(pw["sensitive"], true);
    assert_eq!(pw["value"], "[REDACTED_SECRET]");
    assert!(!snap["ariaYaml"].as_str().unwrap().contains("my-raw-secret"));

    let save = els.iter().find(|e| e["id"] == "save-btn").expect("save btn");
    assert_eq!(save["label"], "Save Changes");
    assert_eq!(save["keyShortcuts"], "Control+S");
}

#[test]
fn incremental_a11y_diff_and_wcag_operability_audit_detect_changes_modals_and_blockers() {
    let html_before = r##"<html><head><title>Form</title></head><body><main><h1>Profile</h1><button id="menu" aria-expanded="false">Options</button><input id="email" type="email" aria-label="Email" /></main></body></html>"##;
    let html_after = r##"<html><head><title>Form</title></head><body><main><h1>Profile</h1><h3>Skipped H2</h3><button id="menu" aria-expanded="true">Options</button><input id="email" type="email" aria-label="Email" aria-invalid="true" aria-errormessage="err1" /><span id="err1">Invalid email</span><div role="status" aria-live="polite">Validation failed</div></main><dialog open aria-label="Fix Errors"><button>OK</button></dialog></body></html>"##;

    let s0 = normalize_dom_snapshot_to_a11y(&snapshot_html_dom(html_before, "https://app.test/profile", 64));
    let s1 = normalize_dom_snapshot_to_a11y(&snapshot_html_dom(html_after, "https://app.test/profile", 64));
    let diff = diff_a11y_snapshots(&s0, &s1);
    assert!(diff.has_changes);
    assert!(diff.changed.iter().any(|c| c.name == "Options" && c.changes.iter().any(|s| s.contains("expanded"))));
    assert!(diff.changed.iter().any(|c| c.name == "Email" && c.changes.iter().any(|s| s.contains("invalid"))));
    assert_eq!(diff.new_live_regions.len(), 1);
    assert_eq!(diff.new_live_regions[0].text, "Validation failed");
    assert_eq!(diff.modal_opened.as_deref(), Some("Fix Errors"));
    assert!(diff.delta_yaml.contains("~ button \"Options\""));

    let audit = audit_wcag_operability(&s1);
    assert_eq!(audit.active_modal.as_deref(), Some("Fix Errors"));
    assert_eq!(audit.recommended_strategy, "resolve_active_modal_via_a11y_ref");
    assert_eq!(audit.invalid_count, 1);
    assert!(!audit.heading_warnings.is_empty(), "h1 -> h3 skip must emit heading warning");
}

#[test]
fn plan_posture_allows_readonly_a11y_and_blocks_mutating_jump_landmark_and_batch_guards_stale_refs() {
    let a11y_tree_args = json!({ "action": "a11y_tree" });
    let a11y_diff_args = json!({ "action": "a11y_diff" });
    let a11y_audit_args = json!({ "action": "a11y_audit" });
    let jump_args = json!({ "action": "jump_landmark", "landmark": "main" });

    assert_eq!(evaluate_tool_posture(ExecutionPosture::Plan, "browser_use", &a11y_tree_args, false, None, &[]).verdict, AuthorizationVerdict::Allow);
    assert_eq!(evaluate_tool_posture(ExecutionPosture::Plan, "browser_use", &a11y_diff_args, false, None, &[]).verdict, AuthorizationVerdict::Allow);
    assert_eq!(evaluate_tool_posture(ExecutionPosture::Plan, "browser_use", &a11y_audit_args, false, None, &[]).verdict, AuthorizationVerdict::Allow);
    assert_ne!(evaluate_tool_posture(ExecutionPosture::Plan, "browser_use", &jump_args, false, None, &[]).verdict, AuthorizationVerdict::Allow, "jump_landmark mutates scroll/focus and must be blocked in Plan posture");

    // Batch stale-ref guard blocks raw a11y_ref-only steps after navigation, but allows role+name!
    let raw_ref_step: Map<String, Value> = serde_json::from_value(json!({ "action": "click", "a11y_ref": "ax-4" })).unwrap();
    let semantic_step: Map<String, Value> = serde_json::from_value(json!({ "action": "click", "a11y_ref": "ax-4", "role": "button", "name": "Next" })).unwrap();
    assert!(step_targets_raw_som_id_only(&raw_ref_step));
    assert!(!step_targets_raw_som_id_only(&semantic_step));

    // WCAG 1.3.5 autocomplete classification works even on non-English labels!
    assert_eq!(canonicalize_form_field_with_autocomplete("Correo electrónico", "textbox", Some("email")), "contact_email");
    assert_eq!(classify_field_sensitivity_with_autocomplete("Contraseña", "textbox", Some("current-password"), None), FieldSensitivity::SecretVault);
    assert_eq!(classify_field_sensitivity_with_autocomplete("Teléfono", "textbox", Some("tel"), None), FieldSensitivity::PiiVault);
}

#[test]
fn state_fingerprint_and_cdp_scripts_cover_aria_transitions_wait_for_and_shadow_combobox() {
    let before = json!({
        "url": "https://app.example.com",
        "interactiveElements": [{ "role": "button", "label": "Menu", "enabled": true, "expanded": false, "busy": false }],
        "liveRegions": [],
        "textDigest": "Dashboard"
    });
    let after_expand = json!({
        "url": "https://app.example.com",
        "interactiveElements": [{ "role": "button", "label": "Menu", "enabled": true, "expanded": true, "busy": false }],
        "liveRegions": [],
        "textDigest": "Dashboard"
    });
    let after_toast = json!({
        "url": "https://app.example.com",
        "interactiveElements": [{ "role": "button", "label": "Menu", "enabled": true, "expanded": true, "busy": false }],
        "liveRegions": [{ "role": "status", "politeness": "polite", "text": "Saved changes" }],
        "textDigest": "Dashboard"
    });
    let fp0 = extract_fingerprint_from_snapshot(&before);
    let fp1 = extract_fingerprint_from_snapshot(&after_expand);
    let fp2 = extract_fingerprint_from_snapshot(&after_toast);
    assert!(fp0.diff_signals(&fp1).contains(&TransitionSignal::AriaStateChanged));
    assert!(fp1.diff_signals(&fp2).contains(&TransitionSignal::LiveRegionAnnounced));

    let som = build_a11y_enriched_som_script(80);
    assert!(som.contains("aria-keyshortcuts") && som.contains("aria-controls") && som.contains("isInertOrHidden"));
    let resolve = build_a11y_role_resolve_script(None, None, Some("Save"), Some("button"), Some("dialog"), 0, true, false);
    assert!(resolve.contains("matchesLandmark") && resolve.contains("normRole"));
    let jump = build_landmark_jump_script(Some("main"), None, None, true, 0);
    assert!(jump.contains("skip_link") && jump.contains("shadowRoot"));
    let combo = build_aria_select_option_script(None, Some("Country"), Some("main"), "Canada");
    assert!(combo.contains("aria-controls") && combo.contains("aria_combobox_opened_and_selected"));
    let wait = build_a11y_wait_predicate_script("", "", "", "button", "Publish", "main", "enabled");
    assert!(wait.contains("no_busy") && wait.contains("modal_closed") && wait.contains("live_text"));
}

#[tokio::test]
async fn browser_use_tool_executes_a11y_tree_diff_audit_query_and_landmarks_end_to_end() {
    crate::ensure_core_runtime();
    let dir = std::env::temp_dir().join(format!("heav3ns_a11y_e2e_{}", crate::plumbing::hash_and_math::now_ms()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let prov = core_runtime().create_scripted_provider(Vec::new());
    let eng = AgentEngine::new(dir.clone(), AgentConfig::default(), prov);

    let html_v1 = r##"<html><head><title>Demo</title></head><body><nav aria-label="Main Nav"><a href="#m">Skip to main content</a></nav><main id="m"><h1>Checkout</h1><button aria-label="Pay Now" aria-expanded="false">Pay Now</button></main></body></html>"##;
    let html_v2 = r##"<html><head><title>Demo</title></head><body><nav aria-label="Main Nav"><a href="#m">Skip to main content</a></nav><main id="m"><h1>Checkout</h1><button aria-label="Pay Now" aria-expanded="true">Pay Now</button><div role="status" aria-live="polite">Payment authorized</div></main></body></html>"##;

    let calls = vec![
        ScheduledToolCall { id: "a1".into(), name: "browser_use".into(), args: json!({ "action": "a11y_tree", "html": html_v1, "url": "https://shop.example.com" }) },
        ScheduledToolCall { id: "a2".into(), name: "browser_use".into(), args: json!({ "action": "a11y_query", "html": html_v1, "role": "button", "name": "Pay Now", "landmark": "main" }) },
        ScheduledToolCall { id: "a3".into(), name: "browser_use".into(), args: json!({ "action": "landmarks", "html": html_v1 }) },
        ScheduledToolCall { id: "a4".into(), name: "browser_use".into(), args: json!({ "action": "a11y_diff", "previous_html": html_v1, "html": html_v2, "url": "https://shop.example.com" }) },
        ScheduledToolCall { id: "a5".into(), name: "browser_use".into(), args: json!({ "action": "a11y_audit", "html": html_v2, "url": "https://shop.example.com" }) },
    ];

    let recs = eng.tools.execute_batch(&calls, &dir, ExecutionAuthorityLevel::Autonomous, None).await;
    assert_eq!(recs.len(), 5);
    assert!(recs[0].success, "a11y_tree failed: {:?}", recs[0].output);
    assert!(recs[0].output["ariaYaml"].as_str().unwrap().contains("Pay Now"));
    assert!(recs[1].success, "a11y_query failed: {:?}", recs[1].output);
    assert_eq!(recs[1].output["matchCount"], 1);
    assert!(recs[2].success, "landmarks failed: {:?}", recs[2].output);
    assert_eq!(recs[2].output["landmarks"].as_array().unwrap().len(), 2);
    assert!(recs[3].success, "a11y_diff failed: {:?}", recs[3].output);
    assert_eq!(recs[3].output["diff"]["hasChanges"], true);
    assert_eq!(recs[3].output["diff"]["newLiveRegions"][0]["text"], "Payment authorized");
    assert!(recs[4].success, "a11y_audit failed: {:?}", recs[4].output);
    assert!(recs[4].output["audit"]["operabilityScore"].as_u64().unwrap() >= 80);

    // WCAG 1.3.5 autocomplete form_audit works even on non-English labels!
    let es_html = r##"<html><body><main><form>
      <label for="f1">Correo electrónico</label><input id="f1" type="text" autocomplete="email" required />
      <label for="f2">Contraseña</label><input id="f2" type="text" autocomplete="current-password" required />
      <label for="f3">Empresa</label><input id="f3" type="text" autocomplete="organization" required />
    </form></main></body></html>"##;
    let audit_calls = vec![ScheduledToolCall {
        id: "f1".into(),
        name: "browser_use".into(),
        args: json!({ "action": "form_audit", "html": es_html, "url": "https://portal.es/signup" }),
    }];
    let audit_recs = eng.tools.execute_batch(&audit_calls, &dir, ExecutionAuthorityLevel::Autonomous, None).await;
    assert!(audit_recs[0].success, "form_audit failed: {:?}", audit_recs[0].output);
    let entries = audit_recs[0].output["entries"].as_array().expect("form audit entries");
    assert_eq!(entries.len(), 3);
    assert_eq!(entries[0]["canonicalKey"], "contact_email");
    assert_eq!(entries[0]["sensitivity"], "pii_vault");
    assert_eq!(entries[1]["canonicalKey"], "account_password");
    assert_eq!(entries[1]["sensitivity"], "secret_vault");
    assert_eq!(entries[2]["canonicalKey"], "organization_name");
    assert_eq!(entries[2]["sensitivity"], "knowledge_pool");

    let _ = std::fs::remove_dir_all(&dir);
}

#[cfg(all(target_os = "macos", feature = "desktop-cua"))]
#[test]
fn macos_tier2_ax_resolver_supports_a11y_ref_role_name_and_nth() {
    use crate::infrastructure::chrome_macos_fallback_helpers::{invalidate_snapshot_cache, register_macos_a11y_ref_map, resolve_ax_target, store_cached_snapshot};
    use std::collections::HashMap;

    invalidate_snapshot_cache();
    let mock_ax = json!({
        "url": "https://console.example.com/apps",
        "title": "Apps",
        "interactiveCount": 3,
        "interactiveElements": [
            { "somId": 1, "id": "web-ax-1", "role": "button", "label": "Save", "center": [100, 200], "bounds": [80, 185, 40, 30], "enabled": true },
            { "somId": 2, "id": "web-ax-2", "role": "button", "label": "Save", "center": [300, 400], "bounds": [280, 385, 40, 30], "enabled": true },
            { "somId": 3, "id": "web-ax-3", "role": "textfield", "label": "Save Notes", "center": [500, 600], "bounds": [450, 585, 100, 30], "enabled": true }
        ],
        "textDigest": "Apps"
    });
    let _ = store_cached_snapshot("https://console.example.com/apps".into(), mock_ax);
    let mut rmap = HashMap::new();
    rmap.insert("ax-2".to_string(), 2);
    register_macos_a11y_ref_map(rmap);

    // 1. Resolve via @ax-2 / e2 normalized ref!
    let (x1, y1, m1) = resolve_ax_target(&json!({ "a11y_ref": "@e2" }), None).expect("resolve @e2");
    assert_eq!((x1, y1), (300.0, 400.0));
    assert_eq!(m1["somId"], 2);

    // 2. Resolve via Playwright-style role + name + nth=1!
    let (x2, y2, m2) = resolve_ax_target(&json!({ "role": "btn", "name": "Save", "nth": 1 }), None).expect("resolve role+name+nth");
    assert_eq!((x2, y2), (300.0, 400.0));
    assert_eq!(m2["somId"], 2);

    // 3. Resolve textbox alias ("input") vs button cleanly!
    let (x3, y3, m3) = resolve_ax_target(&json!({ "role": "input", "name": "Save" }), None).expect("resolve input Save");
    assert_eq!((x3, y3), (500.0, 600.0));
    assert_eq!(m3["somId"], 3);

    invalidate_snapshot_cache();
}
