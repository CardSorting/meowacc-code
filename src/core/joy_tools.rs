// [LAYER: CORE]
//! Decoupled `MEOW-JOY` agent tool dispatchers (`spider_check`, `meow_joy`) and `/joy` slash
//! command orchestrator. Routes 100% through the pure `IJoyEngine` (`meow-joy/v1` protocol)
//! Domain contract with zero direct dependency on `meow-joy` internals.

use crate::domain::interfaces::IJoyEngine;
use crate::domain::profiles::CiGateReceipt;
use serde_json::{json, Map, Value};
use std::path::Path;

fn map_to_protocol_params(args: &Map<String, Value>, cwd: &Path) -> Value {
    let mut obj = args.clone();
    obj.insert(
        "rootDir".to_string(),
        Value::String(cwd.to_string_lossy().into_owned()),
    );
    // Resolve relative `outDir` / `archiveDir` strictly against `cwd` so callers never write to process CWD.
    for key in ["outDir", "out", "archiveDir"] {
        if let Some(raw) = obj.get(key).and_then(Value::as_str).map(str::trim) {
            if !raw.is_empty() && !Path::new(raw).is_absolute() {
                let joined = cwd.join(raw);
                obj.insert(
                    key.to_string(),
                    Value::String(joined.to_string_lossy().into_owned()),
                );
            }
        }
    }
    Value::Object(obj)
}

/// Maps `meow_joy` tool `action` values to canonical `meow-joy/v1` protocol method names.
pub fn resolve_joy_protocol_method(action: &str) -> Result<&'static str, String> {
    match action.trim().to_ascii_lowercase().as_str() {
        "" | "check" | "audit" => Ok("check"),
        "spider_check" | "spider.check" => Ok("spider.check"),
        "docs_check" | "docs-check" | "docs.check" | "docs" => Ok("docs.check"),
        "visual_plan" | "visual.plan" => Ok("visual.plan"),
        "visual_render" | "visual.render" => Ok("visual.render"),
        "visual_sweep" | "visual.sweep" => Ok("visual.sweep"),
        "visual_verify_archive" | "visual.verify-archive" | "visual_verify" => {
            Ok("visual.verify-archive")
        }
        "skills_list" | "skills.list" => Ok("skills.list"),
        "skills_get" | "skills.get" | "skills_show" => Ok("skills.get"),
        "skills_deploy" | "skills.deploy" => Ok("skills.deploy"),
        "doctor" => Ok("doctor"),
        "init" => Ok("init"),
        "trust_scan" | "trust.scan" => Ok("trust.scan"),
        "trust_diff" | "trust.diff" => Ok("trust.diff"),
        "trust_zenith_review" | "trust.zenith-review" | "trust_review" | "zenith_review" => {
            Ok("trust.zenith-review")
        }
        "trust_rules" | "trust.rules" => Ok("trust.rules"),
        "trust_report" | "trust.report" => Ok("trust.report"),
        "trust_ledger" | "trust.ledger" => Ok("trust.ledger"),
        "trust_verify" | "trust.verify" => Ok("trust.verify"),
        "trust_decide" | "trust.decide" => Ok("trust.decide"),
        "trust_deploy" | "trust.deploy" => Ok("trust.deploy"),
        "heal" => Ok("heal"),
        "explain" => Ok("explain"),
        "arch_baseline" | "arch.baseline" => Ok("arch.baseline"),
        "arch_diff" | "arch.diff" => Ok("arch.diff"),
        "arch_explain" | "arch.explain" => Ok("arch.explain"),
        "arch_remediate" | "arch.remediate" => Ok("arch.remediate"),
        "arch_verify" | "arch.verify" => Ok("arch.verify"),
        "arch_history" | "arch.history" => Ok("arch.history"),
        "arch_decide" | "arch.decide" => Ok("arch.decide"),
        "sweep_scan" | "sweep.scan" => Ok("sweep.scan"),
        "sweep_history" | "sweep.history" => Ok("sweep.history"),
        "zenith_list" | "zenith.list" => Ok("zenith.list"),
        "zenith_status" | "zenith.status" => Ok("zenith.status"),
        "pressure_invoke" | "pressure.invoke" | "majo" | "downward_pressure" => {
            Ok("pressure.invoke")
        }
        "pressure_status" | "pressure.status" => Ok("pressure.status"),
        "pressure_list" | "pressure.list" => Ok("pressure.list"),
        "pressure_scenario" | "pressure.scenario" => Ok("pressure.scenario"),
        "pressure_tribunal" | "pressure.tribunal" => Ok("pressure.tribunal"),
        "pressure_finding" | "pressure.finding" => Ok("pressure.finding"),
        "pressure_dispose" | "pressure.dispose" => Ok("pressure.dispose"),
        "pressure_verify" | "pressure.verify" => Ok("pressure.verify"),
        "pressure_recursive" | "pressure.recursive" => Ok("pressure.recursive"),
        "pressure_ceiling" | "pressure.ceiling" => Ok("pressure.ceiling"),
        "pressure_gate" | "pressure.gate" => Ok("pressure.gate"),
        "pressure_terminate" | "pressure.terminate" => Ok("pressure.terminate"),
        "pressure_dossier" | "pressure.dossier" => Ok("pressure.dossier"),
        "pressure_deploy" | "pressure.deploy" => Ok("pressure.deploy"),
        "cache_stats" | "cache.stats" => Ok("cache.stats"),
        "cache_clear" | "cache.clear" => Ok("cache.clear"),
        "hello" | "capabilities" => Ok("hello"),
        other => Err(format!(
            "Unsupported meow_joy action '{other}'. Use check | doctor | init | docs_check | trust_scan | trust_diff | trust_zenith_review | trust_rules | trust_report | trust_ledger | trust_verify | trust_decide | trust_deploy | pressure_invoke | pressure_status | pressure_list | pressure_scenario | pressure_tribunal | pressure_finding | pressure_dispose | pressure_verify | pressure_recursive | pressure_ceiling | pressure_gate | pressure_terminate | pressure_dossier | pressure_deploy | visual_plan | visual_render | visual_sweep | visual_verify_archive | skills_list | skills_get | skills_deploy | heal | explain | arch_baseline | arch_diff | arch_explain | arch_remediate | arch_verify | arch_history | arch_decide | sweep_scan | sweep_history | zenith_list | zenith_status | cache_stats | cache_clear."
        )),
    }
}

/// Executes the built-in `spider_check` tool via the decoupled `IJoyEngine` contract.
pub fn dispatch_spider_check_tool(
    args: &Map<String, Value>,
    cwd: &Path,
    joy: &dyn IJoyEngine,
) -> Result<(Value, bool), String> {
    let params = map_to_protocol_params(args, cwd);
    let result = joy.invoke("spider.check", params)?;
    Ok((result, false))
}

/// Executes the built-in `meow_joy` tool via the decoupled `IJoyEngine` contract.
pub fn dispatch_meow_joy_tool(
    args: &Map<String, Value>,
    cwd: &Path,
    joy: &dyn IJoyEngine,
) -> Result<(Value, bool), String> {
    let action = args
        .get("action")
        .and_then(Value::as_str)
        .unwrap_or("check");
    let method = resolve_joy_protocol_method(action)?;
    let mut params = map_to_protocol_params(args, cwd);
    // Strip outer tool-routing `action` key so it never shadows inner protocol fields (e.g. `pressure.dispose`).
    if let Some(obj) = params.as_object_mut() {
        obj.remove("action");
    }
    let mut result = joy.invoke(method, params)?;
    if let Some(obj) = result.as_object_mut() {
        obj.entry("transport".to_string())
            .or_insert_with(|| Value::String(joy.transport_name().to_string()));
    }
    Ok((result, false))
}

fn invoke_text_or_err(joy: &dyn IJoyEngine, method: &str, params: Value, label: &str) -> String {
    match joy.invoke(method, params) {
        Ok(v) => v["text"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| serde_json::to_string_pretty(&v).unwrap_or_default()),
        Err(e) => format!("MEOW-JOY {label} error: {e}"),
    }
}

fn handle_joy_check_slash(root_str: &str, rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let mut params = json!({ "rootDir": root_str });
    if let Some(theme) = rest.first() {
        params["theme"] = Value::String((*theme).to_string());
    }
    match joy.invoke("check", params) {
        Ok(v) => {
            let s = &v["summary"];
            let ver = v["version"].as_str().unwrap_or("0.1.0");
            let status = s["status"].as_str().unwrap_or("UNKNOWN");
            let files = s["totalFiles"].as_u64().unwrap_or(0);
            let errs = s["violationCount"].as_u64().unwrap_or(0);
            let warns = s["advisoryCount"].as_u64().unwrap_or(0);
            let stab = s["stabilityScore"].as_f64().unwrap_or(0.0);
            let rot = s["rotIndex"].as_f64().unwrap_or(0.0);
            let ms = v["telemetry"]["totalMs"].as_f64().unwrap_or(0.0);
            let text = v["text"].as_str().unwrap_or("");
            format!(
                "[meow-joy v{ver} ({}) · {status}] files={files} errors={errs} warnings={warns} stability={stab:.1}% rot={rot:.1}% ({ms:.1}ms)\n{text}",
                joy.transport_name()
            )
        }
        Err(e) => format!("MEOW-JOY check error: {e}"),
    }
}

fn handle_joy_visual_slash(
    workspace_root: &Path,
    root_str: &str,
    rest: &[&str],
    joy: &dyn IJoyEngine,
) -> String {
    let sub_v = rest.first().copied().unwrap_or("plan").to_ascii_lowercase();
    match sub_v.as_str() {
        "plan" => invoke_text_or_err(joy, "visual.plan", json!({ "rootDir": root_str }), "visual plan"),
        "render" => {
            let out_rel = rest
                .get(1)
                .copied()
                .filter(|t| !t.starts_with("--"))
                .unwrap_or("docs/visuals");
            let out_abs = if Path::new(out_rel).is_absolute() {
                out_rel.to_string()
            } else {
                workspace_root.join(out_rel).to_string_lossy().into_owned()
            };
            let theme = if rest.contains(&"--light") { "light" } else { "dark" };
            let mut params = json!({
                "rootDir": root_str,
                "outDir": out_abs,
                "theme": theme,
                "writeGuide": true,
            });
            if let Some(ver) = rest
                .iter()
                .position(|t| *t == "--version")
                .and_then(|pos| rest.get(pos + 1))
            {
                params["version"] = Value::String((*ver).to_string());
            }
            invoke_text_or_err(joy, "visual.render", params, "visual render")
        }
        "sweep" => {
            let apply = rest.iter().any(|t| matches!(*t, "--apply" | "apply"));
            let orphans = rest.iter().any(|t| matches!(*t, "--orphans" | "--include-orphans"));
            match joy.invoke(
                "visual.sweep",
                json!({
                    "rootDir": root_str,
                    "apply": apply,
                    "includeOrphans": orphans,
                    "reason": "slash-joy-visual-sweep",
                }),
            ) {
                Ok(v) => {
                    let mut out = v["text"].as_str().unwrap_or("").to_string();
                    if !apply {
                        out.push_str("\n(Dry-run preview; pass `/joy visual sweep --apply` to archive & seal.)");
                    }
                    out
                }
                Err(e) => format!("MEOW-JOY visual sweep error: {e}"),
            }
        }
        "verify" | "verify-archive" => invoke_text_or_err(
            joy,
            "visual.verify-archive",
            json!({ "rootDir": root_str }),
            "visual verify-archive",
        ),
        _ => "Usage: /joy visual [plan | render [outDir] [--version vX.Y.Z] [--light] | sweep [--apply] [--orphans] | verify]".to_string(),
    }
}

fn handle_joy_skills_slash(root_str: &str, rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let sub_s = rest.first().copied().unwrap_or("list").to_ascii_lowercase();
    match sub_s.as_str() {
        "list" => invoke_text_or_err(joy, "skills.list", json!({}), "skills list"),
        "show" | "get" => {
            let Some(name) = rest.get(1).copied() else {
                return "Usage: /joy skills show <trust-integrity|visual-docs|dogfood-qa|zenith-long-horizon|pressure-cooker>".to_string();
            };
            let refs = rest.iter().any(|t| matches!(*t, "--references" | "--refs"));
            invoke_text_or_err(
                joy,
                "skills.get",
                json!({ "name": name, "includeReferences": refs }),
                "skills show",
            )
        }
        "deploy" => {
            let name = rest
                .get(1)
                .copied()
                .filter(|t| !t.starts_with("--"))
                .unwrap_or("all");
            let scaffold = rest.contains(&"--scaffold");
            let force = rest.contains(&"--force");
            invoke_text_or_err(
                joy,
                "skills.deploy",
                json!({ "rootDir": root_str, "name": name, "scaffold": scaffold, "force": force }),
                "skills deploy",
            )
        }
        other => invoke_text_or_err(joy, "skills.get", json!({ "name": other }), "skills"),
    }
}

fn handle_joy_arch_slash(root_str: &str, rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let sub_arch = rest.first().copied().unwrap_or("baseline").to_ascii_lowercase();
    let (method, params) = match sub_arch.as_str() {
        "baseline" => {
            let save = rest.iter().any(|t| matches!(*t, "--save" | "save"));
            ("arch.baseline", json!({ "rootDir": root_str, "save": save }))
        }
        "diff" => ("arch.diff", json!({ "rootDir": root_str })),
        "explain" => {
            let q = rest.get(1..).map(|s| s.join(" ")).unwrap_or_default();
            if q.trim().is_empty() {
                return "Usage: /joy arch explain <symbol-or-subsystem>".to_string();
            }
            ("arch.explain", json!({ "rootDir": root_str, "query": q }))
        }
        "remediate" => ("arch.remediate", json!({ "rootDir": root_str })),
        "history" => ("arch.history", json!({ "rootDir": root_str })),
        _ => {
            return "Usage: /joy arch [baseline [--save] | diff | explain <name> | remediate | history]".to_string();
        }
    };
    invoke_text_or_err(joy, method, params, method)
}

fn handle_joy_zenith_slash(rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let sub_z = rest.first().copied().unwrap_or("list").to_ascii_lowercase();
    match sub_z.as_str() {
        "list" => match joy.invoke("zenith.list", json!({})) {
            Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
            Err(e) => format!("MEOW-JOY zenith list error: {e}"),
        },
        "status" => {
            let Some(id) = rest.get(1).copied() else {
                return "Usage: /joy zenith status <session-id>".to_string();
            };
            match joy.invoke("zenith.status", json!({ "id": id })) {
                Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                Err(e) => format!("MEOW-JOY zenith status error: {e}"),
            }
        }
        _ => "Usage: /joy zenith [list | status <id>]".to_string(),
    }
}

/// Handles `/joy` and `/ci` interactive slash commands through `IJoyEngine`.
/// Empty args preserve legacy behavior by returning the active CI gate receipt JSON.
pub fn handle_joy_slash_command(
    workspace_root: &Path,
    arg: &str,
    joy: &dyn IJoyEngine,
    run_ci_gate: impl FnOnce() -> CiGateReceipt,
) -> String {
    let trimmed = arg.trim();
    if trimmed.is_empty() {
        let receipt = run_ci_gate();
        return serde_json::to_string_pretty(&receipt).unwrap_or_default();
    }

    let mut parts = trimmed.split_whitespace();
    let sub = parts.next().unwrap_or("").to_ascii_lowercase();
    let rest: Vec<&str> = parts.collect();
    let root_str = workspace_root.to_string_lossy().into_owned();

    match sub.as_str() {
        "check" | "audit" => handle_joy_check_slash(&root_str, &rest, joy),
        "docs" | "docs-check" | "docs_check" => {
            invoke_text_or_err(joy, "docs.check", json!({ "rootDir": root_str }), "docs-check")
        }
        "visual" | "visuals" => handle_joy_visual_slash(workspace_root, &root_str, &rest, joy),
        "skills" | "skill" => handle_joy_skills_slash(&root_str, &rest, joy),
        "doctor" => invoke_text_or_err(joy, "doctor", json!({ "rootDir": root_str }), "doctor"),
        "init" => {
            let scaffold = !rest.contains(&"--no-scaffold");
            let force = rest.contains(&"--force");
            invoke_text_or_err(
                joy,
                "init",
                json!({ "rootDir": root_str, "scaffold": scaffold, "force": force }),
                "init",
            )
        }
        "trust" => handle_joy_trust_slash(&root_str, &rest, joy),
        "pressure" | "majo" => handle_joy_pressure_slash(&root_str, &rest, joy),
        "heal" => {
            let apply = rest.iter().any(|t| matches!(*t, "--apply" | "apply"));
            let do_rot = rest.iter().any(|t| matches!(*t, "--rot" | "rot"));
            let dry_run = !apply;
            match joy.invoke(
                "heal",
                json!({ "rootDir": root_str, "headers": true, "rot": do_rot, "dryRun": dry_run }),
            ) {
                Ok(v) => {
                    let mut out = v["text"].as_str().unwrap_or("").to_string();
                    if dry_run {
                        out.push_str("\n(Dry-run preview; pass `/joy heal --apply` to write changes.)");
                    }
                    out
                }
                Err(e) => format!("MEOW-JOY heal error: {e}"),
            }
        }
        "explain" => {
            let code = rest.first().copied().unwrap_or("ZENITH");
            invoke_text_or_err(joy, "explain", json!({ "code": code }), "explain")
        }
        "arch" => handle_joy_arch_slash(&root_str, &rest, joy),
        "sweep" => invoke_text_or_err(joy, "sweep.scan", json!({ "rootDir": root_str }), "sweep"),
        "zenith" => handle_joy_zenith_slash(&rest, joy),
        "status" | "cache" => match joy.invoke("hello", json!({})) {
            Ok(v) => serde_json::to_string_pretty(&json!({
                "transport": joy.transport_name(),
                "engine": v,
            }))
            .unwrap_or_default(),
            Err(e) => format!("MEOW-JOY status error: {e}"),
        },
        _ => "Usage: /joy [doctor | init [--force] | check [strict|zenith|relaxed|safety] | docs | trust [scan|diff|review|rules|ledger|report|deploy] | pressure [invoke|status|list|gate|dossier|deploy] | visual [plan|render|sweep|verify] | skills [list|show <name>|deploy [all]] | heal [--apply] [--rot] | explain <code> | arch [baseline|diff|explain <q>|remediate|history] | sweep | zenith [list|status <id>] | status]".to_string(),
    }
}

fn handle_joy_trust_slash(root_str: &str, rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let sub = rest.first().copied().unwrap_or("scan").to_ascii_lowercase();
    let (method, params) = match sub.as_str() {
        "scan" => {
            let save = rest.iter().any(|t| matches!(*t, "--save" | "save"));
            let mode = rest
                .iter()
                .position(|t| *t == "--mode")
                .and_then(|i| rest.get(i + 1))
                .copied()
                .unwrap_or("full-audit");
            (
                "trust.scan",
                json!({ "rootDir": root_str, "mode": mode, "save": save }),
            )
        }
        "diff" => ("trust.diff", json!({ "rootDir": root_str })),
        "review" | "zenith-review" | "zenith_review" => {
            ("trust.zenith-review", json!({ "rootDir": root_str }))
        }
        "rules" => {
            let mut p = json!({});
            if let Some(cat) = rest.get(1).copied().filter(|t| !t.starts_with("--")) {
                p["category"] = Value::String(cat.to_string());
            }
            ("trust.rules", p)
        }
        "ledger" => ("trust.ledger", json!({ "rootDir": root_str })),
        "report" => {
            let aud = rest
                .get(1)
                .copied()
                .filter(|t| !t.starts_with("--"))
                .unwrap_or("engineering");
            (
                "trust.report",
                json!({ "rootDir": root_str, "audience": aud }),
            )
        }
        "deploy" => {
            let scaffold = rest.contains(&"--scaffold");
            let force = rest.contains(&"--force");
            (
                "trust.deploy",
                json!({ "rootDir": root_str, "scaffold": scaffold, "force": force }),
            )
        }
        _ => {
            return "Usage: /joy trust [scan [--mode <m>] [--save] | diff | review | rules [category] | ledger | report [engineering|executive|external] | deploy [--scaffold] [--force]]".to_string();
        }
    };
    match joy.invoke(method, params) {
        Ok(v) => v["text"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from)
            .unwrap_or_else(|| serde_json::to_string_pretty(&v).unwrap_or_default()),
        Err(e) => format!("MEOW-JOY {method} error: {e}"),
    }
}

/// Handles `/pressure` (or `/joy pressure` / `/majo`) slash commands via `IJoyEngine`.
pub fn handle_joy_pressure_slash(root_str: &str, rest: &[&str], joy: &dyn IJoyEngine) -> String {
    let sub = rest.first().copied().unwrap_or("invoke").to_ascii_lowercase();
    let (method, params) = match sub.as_str() {
        "invoke" | "majo" | "start" => {
            let level = rest
                .iter()
                .position(|t| *t == "--level")
                .and_then(|i| rest.get(i + 1))
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(4);
            let mut p = json!({ "rootDir": root_str, "level": level });
            if let Some(id) = rest
                .iter()
                .position(|t| *t == "--id")
                .and_then(|i| rest.get(i + 1))
            {
                p["id"] = Value::String((*id).to_string());
            }
            ("pressure.invoke", p)
        }
        "list" => ("pressure.list", json!({})),
        "status" => {
            let Some(sid) = rest.get(1).copied() else {
                return "Usage: /pressure status <session-id>".to_string();
            };
            ("pressure.status", json!({ "sessionId": sid }))
        }
        "gate" => {
            let Some(sid) = rest.get(1).copied() else {
                return "Usage: /pressure gate <session-id>".to_string();
            };
            ("pressure.gate", json!({ "sessionId": sid }))
        }
        "dossier" => {
            let Some(sid) = rest.get(1).copied() else {
                return "Usage: /pressure dossier <session-id>".to_string();
            };
            ("pressure.dossier", json!({ "sessionId": sid }))
        }
        "deploy" => {
            let scaffold = rest.contains(&"--scaffold");
            let force = rest.contains(&"--force");
            (
                "pressure.deploy",
                json!({ "rootDir": root_str, "scaffold": scaffold, "force": force }),
            )
        }
        _ => {
            return "Usage: /pressure [invoke [--level 1..4] [--id <id>] | list | status <id> | gate <id> | dossier <id> | deploy [--scaffold] [--force]]".to_string();
        }
    };
    invoke_text_or_err(joy, method, params, method)
}
