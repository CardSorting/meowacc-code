// [LAYER: UI]
//! Multiplexed stdio JSON-RPC dispatcher for `meowaccChess` (Pooled ELO & Online Matchmaking).
//! Routes through `AgentEngine::default_meowacc_store()` so credentials never cross the IPC boundary.

use crate::core::engine::AgentEngine;
use crate::ui::worker_handlers::emit_jsonl_line;
use serde_json::{json, Value};
use std::io;
use std::sync::{Arc, Mutex};

pub(crate) fn spawn_meowacc_chess_rpc(
    params: &Value,
    req_id: String,
    stdout_lock: &Arc<Mutex<io::Stdout>>,
    spawned_turns: &mut Vec<tokio::task::JoinHandle<()>>,
) {
    let out_task = Arc::clone(stdout_lock);
    let params_owned = params.clone();

    let handle = tokio::spawn(async move {
        let store = AgentEngine::default_meowacc_store();
        let action = params_owned["action"]
            .as_str()
            .unwrap_or("overview")
            .trim()
            .to_string();
        let endpoint = params_owned["endpoint"].as_str().map(ToString::to_string);

        let result: Result<Value, String> = match action.as_str() {
            "overview" => store.chess_overview(endpoint.as_deref()).await,
            "leaderboard" => {
                let pool = params_owned["pool"].as_str();
                let include_provisional = params_owned["includeProvisional"]
                    .as_bool()
                    .unwrap_or(true);
                let limit = params_owned["limit"].as_u64().unwrap_or(50) as usize;
                store
                    .chess_leaderboard(endpoint.as_deref(), pool, include_provisional, limit)
                    .await
            }
            "profile" => store.chess_my_profile(endpoint.as_deref()).await,
            "queueJoin" => {
                let pool = params_owned["pool"].as_str();
                let tc = params_owned["timeControl"]
                    .as_str()
                    .or_else(|| params_owned["time_control"].as_str());
                let min_d = params_owned["minRatingDelta"].as_i64().map(|v| v as i32);
                let max_d = params_owned["maxRatingDelta"].as_i64().map(|v| v as i32);
                store
                    .chess_join_queue(endpoint.as_deref(), pool, tc, min_d, max_d)
                    .await
            }
            "queueStatus" => store.chess_queue_status(endpoint.as_deref()).await,
            "queueCancel" => store.chess_cancel_queue(endpoint.as_deref()).await,
            "matchGet" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_get_match(endpoint.as_deref(), mid).await
            }
            "move" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                let uci = params_owned["uci"].as_str().unwrap_or("");
                let claim_draw = params_owned["claimDraw"].as_bool().unwrap_or(false);
                let expected_ply = params_owned["expectedPly"]
                    .as_u64()
                    .or_else(|| params_owned["expected_ply"].as_u64())
                    .map(|v| v as u32);
                store
                    .chess_submit_move(endpoint.as_deref(), mid, uci, claim_draw, expected_ply)
                    .await
            }
            "challengeCreate" => {
                let pool = params_owned["pool"].as_str();
                let tc = params_owned["timeControl"]
                    .as_str()
                    .or_else(|| params_owned["time_control"].as_str());
                let rated = params_owned["rated"].as_bool().unwrap_or(true);
                store
                    .chess_create_challenge(endpoint.as_deref(), pool, tc, rated)
                    .await
            }
            "challengeAccept" => {
                let code = params_owned["code"].as_str().unwrap_or("");
                store
                    .chess_accept_challenge(endpoint.as_deref(), code)
                    .await
            }
            "challengeCancel" => {
                let code = params_owned["code"].as_str().unwrap_or("");
                store
                    .chess_cancel_challenge(endpoint.as_deref(), code)
                    .await
            }
            "resign" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_resign_match(endpoint.as_deref(), mid).await
            }
            "abort" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_abort_match(endpoint.as_deref(), mid).await
            }
            "drawOffer" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_offer_draw(endpoint.as_deref(), mid).await
            }
            "drawRespond" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                let accept = params_owned["accept"].as_bool().unwrap_or(false);
                store
                    .chess_respond_draw(endpoint.as_deref(), mid, accept)
                    .await
            }
            "claimTimeout" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_claim_timeout(endpoint.as_deref(), mid).await
            }
            "rematch" => {
                let mid = params_owned["matchId"]
                    .as_str()
                    .or_else(|| params_owned["match_id"].as_str())
                    .unwrap_or("");
                store.chess_request_rematch(endpoint.as_deref(), mid).await
            }
            "openArena" => {
                let pool = params_owned["pool"].as_str();
                match store.build_chess_arena_url(endpoint.as_deref(), pool) {
                    Ok(url) => {
                        emit_jsonl_line(
                            &out_task,
                            &json!({ "v": 1, "event": "browser", "url": url }),
                        );
                        Ok(json!({ "opened": true, "url": url }))
                    }
                    Err(e) => Err(e),
                }
            }
            other => Err(format!("Unsupported meowaccChess action: {other}")),
        };

        match result {
            Ok(res) => emit_jsonl_line(
                &out_task,
                &json!({ "v": 1, "kind": "response", "id": req_id, "result": res }),
            ),
            Err(err) => emit_jsonl_line(
                &out_task,
                &json!({ "v": 1, "kind": "response", "id": req_id, "error": { "code": -32000, "message": err } }),
            ),
        }
    });
    spawned_turns.push(handle);
}
