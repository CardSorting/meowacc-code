// [LAYER: CORE]
use crate::core::engine::AgentEngine;
use crate::core::request_queue::discover_skills_cached;
use crate::domain::interfaces::runtime_port::core_runtime;
use crate::domain::swarm::classify_task_for_legion;
use serde_json::{json, Value};

impl AgentEngine {
    pub(crate) fn slash_help_text() -> String {
        [
            "Available slash commands:",
            "  /mode [posture]     - Inspect or step 5-stop posture (ask|accept-edits|plan|auto-review|full-access)",
            "  /plan               - Inspect active MEOW/ACC plan, seat/window limits, and allowed postures",
            "  /preview-request    - Zero-side-effect outbound wire manifest & byte accounting",
            "  /receipts [last] [json] - Inspect prose-free turn audit receipts (heav3ns.receipt/v1)",
            "  /turn [inspect|undo]- Inspect latest turn receipt & KV-pin or undo last turn",
            "  /undo [--force]     - Path-scoped CAS turn rollback (protects post-turn manual edits)",
            "  /restore <snap_id>  - Restore full workspace tree from CAS snapshot ID",
            "  /context [json]     - Visual token budget HUD, KV-cache prefix, and tool routing",
            "  /prompt [mode]      - Inspect active system prompt (prefix|compact|specialist|json)",
            "  /stats              - Session, arena, cache, and token statistics",
            "  /vfs                - Show staged Virtual File System changes",
            "  /diff               - Render unified diff of staged VFS, CAS turn, or session changes",
            "  /commit | /discard  - Commit or discard staged VFS mutations",
            "  /tools              - List core, unlocked (8-LRU), and deferred built-in tools (31 total)",
            "  /memory [query]     - List or search persistent LUMI-MEMORY/1 facts",
            "  /skills | /soul     - Inspect SKILL.md manifests, Skill Tree DAG, and Soul persona",
            "  /forge <prompt>     - Synthesize a new custom skill into the Skill Tree DAG",
            "  /doctor             - Audit Computer Use SLA health, CAS status, and DAG integrity",
            "  /computer [action]  - Capture or inspect Set-of-Marks Virtual Display state",
            "  /spatial [target]   - Audit spatial grounding health or ground a UI selector",
            "  /browser [url]      - Navigate or snapshot interactive Set-of-Marks DOM tree",
            "  /vision [path]      - Decode binary image header metadata or generate test SVG",
            "  /legion | /swarm    - Classify task into The Legion 7-specialist swarm DAG",
            "  /compact            - Force rolling LUMI-CONTEXT/1 compaction",
            "  /provider [id|list] - Inspect or switch across 65+ sovereign providers & wire dialects",
            "  /profile [id|list]  - Inspect or switch Agent Profile & Joyzoning CI policy (/ci, /joy)",
            "  /model [name|auto]  - Inspect or switch active model (or same-provider auto routing)",
            "  /reasoning [level]  - Inspect or set reasoning effort (low|medium|high|xhigh|off)",
            "  /snapshot           - Capture holistic session + VFS + CAS disk snapshot",
            "  /snapshots          - List captured snapshots and CAS checkpoints",
            "  /rewind [snap-N|N]  - Rewind session + workspace disk to snapshot or drop last N msgs",
            "  /clear              - Clear conversation messages and reset arena",
            "  /health             - Runtime health, workspace revision, posture, and queue diagnostics",
            "  /resilience         - Live Equilibrium, Lifecycle, Liveness, Bus, Obs, and Air-Gap status",
        ]
        .join("\n")
    }

    pub(crate) fn handle_extended_slash_command(&self, cmd: &str, arg: &str) -> Option<String> {
        let reply = match cmd {
            "/help" => Self::slash_help_text(),
            "/guide" | "/quickstart" => [
                "HEAV3NS-MICRO Quickstart Guide:",
                "  1. Configure AI Provider (or zero-config local Ollama):",
                "     - OpenAI / Anthropic / Gemini / DeepSeek / OpenRouter env keys supported",
                "     - Or zero-key Ollama: heav3ns-micro --provider ollama -m llama3.2",
                "  2. Posture & Audit Commands:",
                "     /mode            - Cycle 5-stop posture (Ask -> Accept Edits -> Plan -> Auto-Review -> Full Access)",
                "     /preview-request - Inspect exact outbound JSON bytes & KV-cache fingerprint",
                "     /receipts        - View prose-free CAS turn receipts (heav3ns.receipt/v1)",
                "     /undo            - Roll back last turn's file mutations with conflict detection",
                "     /diff            - Render unified LCS diff (works even outside git repos)",
            ]
            .join("\n"),
            "/demo" => [
                "HEAV3NS-MICRO Zero-Key Guided Tour:",
                "  Run `heav3ns-micro demo` to verify Arena Slab, VFS Sandbox, CAS Receipts, and Flight Suite offline.",
            ]
            .join("\n"),
            "/memory" => {
                let mem = self.memory().lock().unwrap_or_else(|e| e.into_inner());
                if arg.is_empty() {
                    mem.format_memory_envelope()
                        .unwrap_or_else(|| "Memory store is empty.".to_string())
                } else {
                    serde_json::to_string_pretty(&mem.search_memories(arg)).unwrap_or_default()
                }
            }
            "/skills" => {
                let skills = discover_skills_cached(self.workspace_root());
                let dag = self
                    .tools()
                    .skill_catalog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .evaluate_dag();
                serde_json::to_string_pretty(
                    &json!({ "workspaceSkills": skills, "skillTreeDag": dag }),
                )
                .unwrap_or_default()
            }
            "/soul" => {
                let cat = self
                    .tools()
                    .skill_catalog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                serde_json::to_string_pretty(
                    &json!({ "activeSoul": cat.active_soul, "competencies": cat.competency_scores }),
                )
                .unwrap_or_default()
            }
            "/forge" => {
                let prompt = if arg.is_empty() {
                    "sovereign-custom-operator"
                } else {
                    arg
                };
                let mut cat = self
                    .tools()
                    .skill_catalog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                match cat.forge_skill(&json!({ "prompt": prompt })) {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(e) => format!("Skill forge error: {e}"),
                }
            }
            "/doctor" => {
                let disp_health = self
                    .tools()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .audit_health();
                let dag = self
                    .tools()
                    .skill_catalog
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .evaluate_dag();
                let cas_snaps = self
                    .cas
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .snapshots()
                    .len();
                serde_json::to_string_pretty(&json!({
                    "posture": self.current_posture().slug(),
                    "prefixStatus": *self.last_prefix_status.lock().unwrap_or_else(|e| e.into_inner()),
                    "casSnapshots": cas_snaps,
                    "displayHealth": disp_health,
                    "skillTreeAcyclic": dag.get("acyclic"),
                    "skillNodeCount": dag.get("nodeCount")
                }))
                .unwrap_or_default()
            }
            "/computer" => self.handle_computer_slash(arg),
            "/browser" => {
                let mut disp = self
                    .tools()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let req = if arg.is_empty() {
                    json!({ "action": "snapshot" })
                } else {
                    json!({ "action": "navigate", "url": arg })
                };
                match disp.execute_browser_action(&req) {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(e) => format!("Browser action error: {e}"),
                }
            }
            "/vision" => {
                if arg.is_empty() {
                    let svg = crate::plumbing::vision_and_dom::generate_synthetic_svg(
                        800,
                        600,
                        "HEAV3NS-MICRO Vision",
                    );
                    let meta = crate::plumbing::vision_and_dom::decode_image_metadata(
                        svg.as_bytes(),
                    )
                    .unwrap_or_default();
                    serde_json::to_string_pretty(&meta).unwrap_or_default()
                } else {
                    match core_runtime().inspect_workspace_image(self.workspace_root(), arg) {
                        Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                        Err(e) => format!("Vision inspect error: {e}"),
                    }
                }
            }
            "/spatial" => {
                if arg.is_empty() {
                    serde_json::to_string_pretty(&self.tools().spatial_engine.audit_health())
                        .unwrap_or_default()
                } else {
                    let contract = crate::domain::types::spatial_types::SpatialActionContract {
                        action_name: "click".into(),
                        target_selector: Some(arg.to_string()),
                        ..Default::default()
                    };
                    let disp = self
                        .tools()
                        .display_state
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    let fresh = crate::core::spatial_engine::SpatialInteractionEngine::extract_scene_from_display(&disp);
                    let mut med = self
                        .tools()
                        .spatial_engine
                        .mediator
                        .lock()
                        .unwrap_or_else(|e| e.into_inner());
                    med.update_scene(fresh);
                    serde_json::to_string_pretty(&med.ground_action(&contract)).unwrap_or_default()
                }
            }
            "/legion" | "/swarm" => {
                let obj = if arg.is_empty() {
                    "Audit, harden, and verify workspace architecture"
                } else {
                    arg
                };
                serde_json::to_string_pretty(&classify_task_for_legion(obj, &[], None, 5))
                    .unwrap_or_default()
            }
            "/models" => {
                AgentEngine::trigger_model_catalog_auto_refresh();
                let cat = AgentEngine::model_catalog_snapshot();
                let prov = self.config_snapshot().provider;
                let filter = arg.to_ascii_lowercase();
                let items: Vec<Value> = if !filter.is_empty() && filter != "refresh" {
                    cat.entries
                        .values()
                        .filter(|e| e.id.contains(&filter))
                        .take(15)
                        .map(|e| json!({ "id": e.id, "ctx": e.context_length, "inPerM": e.input_per_million, "outPerM": e.output_per_million, "cachePerM": e.cached_per_million }))
                        .collect()
                } else {
                    cat.newest_models_for_provider(&prov, 10)
                        .into_iter()
                        .map(|e| json!({ "id": e.id, "ctx": e.context_length, "inPerM": e.input_per_million, "outPerM": e.output_per_million, "cachePerM": e.cached_per_million }))
                        .collect()
                };
                serde_json::to_string_pretty(&json!({
                    "source": cat.source,
                    "fetchedAtMs": cat.fetched_at_ms,
                    "totalModels": cat.entries.len(),
                    "provider": prov,
                    "models": items
                }))
                .unwrap_or_default()
            }
            "/profile" | "/profiles" => {
                let trimmed = arg.trim();
                if trimmed.is_empty() || trimmed == "list" {
                    serde_json::to_string_pretty(&json!({
                        "activeProfile": self.active_profile(),
                        "availableProfiles": self.list_profiles(),
                    }))
                    .unwrap_or_default()
                } else {
                    match self.set_profile(trimmed) {
                        Ok(p) => serde_json::to_string_pretty(&json!({
                            "switched": true,
                            "activeProfile": p,
                            "posture": self.current_posture().slug(),
                        }))
                        .unwrap_or_default(),
                        Err(e) => e,
                    }
                }
            }
            "/ci" | "/joy" => {
                let joy = self.joy_engine();
                crate::core::joy_tools::handle_joy_slash_command(
                    self.workspace_root(),
                    arg,
                    joy.as_ref(),
                    || self.run_ci_gate_now(),
                )
            }
            "/pressure" | "/majo" => {
                let joy = self.joy_engine();
                let root_s = self.workspace_root().to_string_lossy().into_owned();
                let tokens: Vec<&str> = arg.split_whitespace().collect();
                crate::core::joy_tools::handle_joy_pressure_slash(&root_s, &tokens, joy.as_ref())
            }
            "/resilience" => {
                serde_json::to_string_pretty(&self.resilience_overview_json()).unwrap_or_default()
            }
            "/sweep" | "/hygiene" => self.hygiene.handle_slash_command(
                self.workspace_root(),
                arg,
                || self.cas.lock().unwrap_or_else(|e| e.into_inner()).reconcile().is_ok(),
            ),
            _ => return None,
        };
        Some(reply)
    }

    fn handle_computer_slash(&self, arg: &str) -> String {
        let mut sub_parts = arg.splitn(2, char::is_whitespace);
        let sub_cmd = sub_parts.next().unwrap_or("").trim().to_ascii_lowercase();
        let sub_arg = sub_parts.next().unwrap_or("").trim();
        match sub_cmd.as_str() {
            "observe" => {
                serde_json::to_string_pretty(&self.tools().computer_orchestrator.observe())
                    .unwrap_or_default()
            }
            "interpret" => {
                let obs = self.tools().computer_orchestrator.observe();
                serde_json::to_string_pretty(&self.tools().computer_orchestrator.interpret(&obs))
                    .unwrap_or_default()
            }
            "patterns" => {
                let kstore = self
                    .tools()
                    .computer_orchestrator
                    .knowledge_store
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                serde_json::to_string_pretty(
                    &json!({ "patterns": kstore.list_patterns(), "procedures": kstore.list_procedures() }),
                )
                .unwrap_or_default()
            }
            "consult" => {
                use crate::domain::interfaces::ISwarmIntelligenceConsultant;
                let obs = self.tools().computer_orchestrator.observe();
                let goal = if sub_arg.is_empty() {
                    "Analyze active window"
                } else {
                    sub_arg
                };
                let mut req =
                    crate::domain::types::swarm_intelligence_types::SwarmConsultationRequest::new(
                        "consult-slash",
                        goal,
                        &obs.app_name,
                        &obs.window_title,
                    );
                req.modal_blocking = obs.modal_detected;
                req.candidate_target_ids = obs.elements.iter().map(|e| e.id.clone()).collect();
                serde_json::to_string_pretty(&self.tools().computer_orchestrator.consult(&req))
                    .unwrap_or_default()
            }
            "orchestrate" => {
                let target = if sub_arg.is_empty() {
                    None
                } else {
                    Some(sub_arg.to_string())
                };
                let contract = crate::domain::types::spatial_types::SpatialActionContract {
                    action_name: "click".into(),
                    target_selector: target,
                    ..Default::default()
                };
                match self
                    .tools()
                    .computer_orchestrator
                    .execute_closed_loop_cycle("Slash command orchestration", &contract)
                {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(e) => format!("Computer orchestration error: {e}"),
                }
            }
            _ => {
                let mut disp = self
                    .tools()
                    .display_state
                    .lock()
                    .unwrap_or_else(|e| e.into_inner());
                let action = if arg.is_empty() { "capture" } else { arg };
                match disp.execute_action(&json!({ "action": action })) {
                    Ok(v) => serde_json::to_string_pretty(&v).unwrap_or_default(),
                    Err(e) => format!("Computer action error: {e}"),
                }
            }
        }
    }
}
