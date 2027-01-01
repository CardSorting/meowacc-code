// [LAYER: INFRASTRUCTURE]
//! Sovereign HTTP bridge from the local HEAV3NS-MICRO desktop runtime to the
//! MEOW/ACC Pooled Chess ELO & Online Matchmaking Arena (`/api/chess/v1/*`).
//! Keeps bearer credentials strictly inside `MeowAccAuthStore` (never exposed to Swift UI).

use serde_json::{json, Value};
use std::sync::OnceLock;
use std::time::Duration;

use crate::infrastructure::meowacc_auth::{resolve_default_endpoint, MeowAccAuthStore};
use crate::infrastructure::ssrf_http::{build_fail_closed_http_client, read_bounded_http_body};

const MAX_CHESS_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

static CHESS_HTTP_CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();

fn shared_chess_client() -> Result<&'static reqwest::Client, String> {
    CHESS_HTTP_CLIENT
        .get_or_init(|| {
            build_fail_closed_http_client(
                Duration::from_secs(5),
                Some(Duration::from_secs(12)),
                4,
                false,
            )
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn validate_chess_endpoint(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().trim_end_matches('/');
    if trimmed.is_empty() || trimmed.contains('@') || trimmed.chars().any(char::is_whitespace) {
        return Err("Invalid MEOW/ACC endpoint URL.".to_string());
    }
    let parsed = reqwest::Url::parse(trimmed)
        .map_err(|_| "Invalid MEOW/ACC endpoint URL.".to_string())?;
    let host = parsed.host_str().unwrap_or("").to_ascii_lowercase();
    let is_loopback = parsed.scheme() == "http"
        && matches!(host.as_str(), "127.0.0.1" | "localhost" | "[::1]" | "::1");
    let is_prod = parsed.scheme() == "https"
        && matches!(host.as_str(), "meowacc.com" | "www.meowacc.com")
        && parsed.port().is_none();
    if (!is_prod && !is_loopback) || !parsed.username().is_empty() || parsed.password().is_some() {
        return Err(format!(
            "Unsupported MEOW/ACC endpoint '{trimmed}'. Only meowacc.com or local loopback is permitted."
        ));
    }
    crate::plumbing::egress_guard::enforce_local_only_egress(trimmed)?;
    Ok(trimmed.to_string())
}

fn validate_match_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 128
        || trimmed.contains("..")
        || !trimmed
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.'))
    {
        return Err("Invalid chess match identifier.".to_string());
    }
    Ok(trimmed.to_string())
}

fn validate_challenge_code(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_ascii_uppercase();
    if trimmed.len() < 4
        || trimmed.len() > 16
        || !trimmed.bytes().all(|b| b.is_ascii_alphanumeric())
    {
        return Err("Invalid friend challenge code (use 4–16 letters/digits).".to_string());
    }
    Ok(trimmed)
}

fn validate_uci_move(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    let b = trimmed.as_bytes();
    if b.len() != 4 && b.len() != 5 {
        return Err("Invalid UCI chess move.".to_string());
    }
    let valid_sq = |f: u8, r: u8| (b'a'..=b'h').contains(&f) && (b'1'..=b'8').contains(&r);
    if !valid_sq(b[0], b[1]) || !valid_sq(b[2], b[3]) || (b[0] == b[2] && b[1] == b[3]) {
        return Err("Invalid UCI chess move squares.".to_string());
    }
    if b.len() == 5 && !matches!(b[4], b'q' | b'r' | b'b' | b'n') {
        return Err("Invalid UCI promotion piece (use q, r, b, or n).".to_string());
    }
    Ok(trimmed)
}

fn validate_pool_slug(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "bullet" => Ok("bullet"),
        "blitz" => Ok("blitz"),
        "rapid" => Ok("rapid"),
        other => Err(format!(
            "Unsupported chess rating pool '{other}'. Use bullet, blitz, or rapid."
        )),
    }
}

fn extract_error_message(status: reqwest::StatusCode, body: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<Value>(body) {
        if let Some(msg) = parsed["message"].as_str().filter(|s| !s.trim().is_empty()) {
            return msg.to_string();
        }
        if let Some(err) = parsed["error"].as_str().filter(|s| !s.trim().is_empty()) {
            return err.to_string();
        }
    }
    format!("MEOW/ACC Chess Arena returned HTTP {}", status.as_u16())
}

impl MeowAccAuthStore {
    fn resolve_chess_base_and_token(
        &self,
        endpoint_override: Option<&str>,
        require_auth: bool,
    ) -> Result<(String, Option<String>), String> {
        let binding = self.load_binding();
        let raw_endpoint = endpoint_override
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
            .or_else(|| binding.as_ref().map(|b| b.endpoint_url.clone()))
            .unwrap_or_else(resolve_default_endpoint);
        let base = validate_chess_endpoint(&raw_endpoint)?;
        let token = binding
            .map(|b| b.bearer_token)
            .filter(|t| !t.trim().is_empty());
        if require_auth && token.is_none() {
            return Err("Sign in to MEOW/ACC to play Online Ranked Chess and climb the ELO pools.".to_string());
        }
        Ok((base, token))
    }

    async fn send_chess_request(
        &self,
        method: reqwest::Method,
        path: &str,
        endpoint_override: Option<&str>,
        require_auth: bool,
        body: Option<Value>,
    ) -> Result<Value, String> {
        let (base, token) = self.resolve_chess_base_and_token(endpoint_override, require_auth)?;
        let url = format!("{base}{path}");
        let mut req = shared_chess_client()?
            .request(method, &url)
            .header("Accept", "application/json");
        if let Some(tok) = token {
            req = req.header("Authorization", format!("Bearer {tok}"));
        }
        if let Some(payload) = body {
            req = req.json(&payload);
        }
        let resp = req
            .send()
            .await
            .map_err(|e| format!("Could not reach MEOW/ACC Chess Arena: {e}"))?;
        let status = resp.status();
        let (body_bytes, _) =
            read_bounded_http_body(resp, MAX_CHESS_RESPONSE_BYTES, "Chess Arena", false).await?;
        let text = String::from_utf8(body_bytes)
            .map_err(|e| format!("Chess Arena returned non-UTF-8 response: {e}"))?;
        if !status.is_success() {
            return Err(extract_error_message(status, &text));
        }
        serde_json::from_str::<Value>(&text)
            .map_err(|e| format!("Invalid JSON returned by Chess Arena: {e}"))
    }

    pub fn build_chess_arena_url(
        &self,
        endpoint_override: Option<&str>,
        pool: Option<&str>,
    ) -> Result<String, String> {
        let (base, _) = self.resolve_chess_base_and_token(endpoint_override, false)?;
        if let Some(p) = pool.map(str::trim).filter(|s| !s.is_empty()) {
            let valid = validate_pool_slug(p)?;
            Ok(format!("{base}/chess/leaderboard?pool={valid}"))
        } else {
            Ok(format!("{base}/chess"))
        }
    }

    pub async fn chess_overview(&self, endpoint: Option<&str>) -> Result<Value, String> {
        self.send_chess_request(
            reqwest::Method::GET,
            "/api/chess/v1/overview",
            endpoint,
            false,
            None,
        )
        .await
    }

    pub async fn chess_leaderboard(
        &self,
        endpoint: Option<&str>,
        pool: Option<&str>,
        include_provisional: bool,
        limit: usize,
    ) -> Result<Value, String> {
        let pool_slug = match pool.map(str::trim).filter(|s| !s.is_empty()) {
            Some(p) => validate_pool_slug(p)?,
            None => "blitz",
        };
        let clamped_limit = limit.clamp(1, 200);
        let path = format!(
            "/api/chess/v1/leaderboard?pool={pool_slug}&include_provisional={include_provisional}&limit={clamped_limit}"
        );
        self.send_chess_request(reqwest::Method::GET, &path, endpoint, false, None)
            .await
    }

    pub async fn chess_my_profile(&self, endpoint: Option<&str>) -> Result<Value, String> {
        self.send_chess_request(
            reqwest::Method::GET,
            "/api/chess/v1/profile/me",
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_join_queue(
        &self,
        endpoint: Option<&str>,
        pool: Option<&str>,
        time_control: Option<&str>,
        min_rating_delta: Option<i32>,
        max_rating_delta: Option<i32>,
    ) -> Result<Value, String> {
        let mut body = json!({});
        if let Some(p) = pool.map(str::trim).filter(|s| !s.is_empty()) {
            body["pool"] = json!(validate_pool_slug(p)?);
        }
        if let Some(tc) = time_control.map(str::trim).filter(|s| !s.is_empty()) {
            body["time_control"] = json!(tc);
        }
        if let Some(min_d) = min_rating_delta {
            body["min_rating_delta"] = json!(min_d);
        }
        if let Some(max_d) = max_rating_delta {
            body["max_rating_delta"] = json!(max_d);
        }
        self.send_chess_request(
            reqwest::Method::POST,
            "/api/chess/v1/queue/join",
            endpoint,
            true,
            Some(body),
        )
        .await
    }

    pub async fn chess_queue_status(&self, endpoint: Option<&str>) -> Result<Value, String> {
        self.send_chess_request(
            reqwest::Method::GET,
            "/api/chess/v1/queue/status",
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_cancel_queue(&self, endpoint: Option<&str>) -> Result<Value, String> {
        self.send_chess_request(
            reqwest::Method::POST,
            "/api/chess/v1/queue/cancel",
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_get_match(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::GET,
            &format!("/api/chess/v1/matches/{id}"),
            endpoint,
            false,
            None,
        )
        .await
    }

    pub async fn chess_submit_move(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
        uci: &str,
        claim_draw: bool,
        expected_ply: Option<u32>,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        let trimmed = validate_uci_move(uci)?;
        let mut body = json!({ "uci": trimmed, "claim_draw": claim_draw });
        if let Some(ply) = expected_ply {
            body["expected_ply"] = json!(ply);
        }
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/move"),
            endpoint,
            true,
            Some(body),
        )
        .await
    }

    pub async fn chess_create_challenge(
        &self,
        endpoint: Option<&str>,
        pool: Option<&str>,
        time_control: Option<&str>,
        rated: bool,
    ) -> Result<Value, String> {
        let mut body = json!({ "rated": rated });
        if let Some(p) = pool.map(str::trim).filter(|s| !s.is_empty()) {
            body["pool"] = json!(validate_pool_slug(p)?);
        }
        if let Some(tc) = time_control.map(str::trim).filter(|s| !s.is_empty()) {
            body["time_control"] = json!(tc);
        }
        self.send_chess_request(
            reqwest::Method::POST,
            "/api/chess/v1/challenges",
            endpoint,
            true,
            Some(body),
        )
        .await
    }

    pub async fn chess_accept_challenge(
        &self,
        endpoint: Option<&str>,
        code: &str,
    ) -> Result<Value, String> {
        let valid = validate_challenge_code(code)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/challenges/{valid}/accept"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_cancel_challenge(
        &self,
        endpoint: Option<&str>,
        code: &str,
    ) -> Result<Value, String> {
        let valid = validate_challenge_code(code)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/challenges/{valid}/cancel"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_resign_match(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/resign"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_abort_match(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/abort"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_offer_draw(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/draw/offer"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_respond_draw(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
        accept: bool,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/draw/respond"),
            endpoint,
            true,
            Some(json!({ "accept": accept })),
        )
        .await
    }

    pub async fn chess_claim_timeout(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/claim-timeout"),
            endpoint,
            true,
            None,
        )
        .await
    }

    pub async fn chess_request_rematch(
        &self,
        endpoint: Option<&str>,
        match_id: &str,
    ) -> Result<Value, String> {
        let id = validate_match_id(match_id)?;
        self.send_chess_request(
            reqwest::Method::POST,
            &format!("/api/chess/v1/matches/{id}/rematch"),
            endpoint,
            true,
            None,
        )
        .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chess_endpoint_match_id_and_pool_validation_is_strict() {
        let dir = std::env::temp_dir().join(format!("heav3ns_chess_bridge_{}", std::process::id()));
        let store = MeowAccAuthStore::at_path(dir.join("auth.json"));

        assert_eq!(
            store
                .build_chess_arena_url(Some("https://meowacc.com/"), Some("blitz"))
                .unwrap(),
            "https://meowacc.com/chess/leaderboard?pool=blitz"
        );
        assert_eq!(
            store
                .build_chess_arena_url(Some("http://127.0.0.1:8080"), None)
                .unwrap(),
            "http://127.0.0.1:8080/chess"
        );
        assert!(store
            .build_chess_arena_url(Some("https://evil.example"), Some("blitz"))
            .is_err());
        assert!(store
            .build_chess_arena_url(Some("https://meowacc.com"), Some("hyperbullet"))
            .is_err());
        assert!(validate_match_id("cm_abc123").is_ok());
        assert!(validate_match_id("../etc/passwd").is_err());
        assert!(validate_match_id("cm_1/resign").is_err());
        assert_eq!(validate_uci_move("E2E4").unwrap(), "e2e4");
        assert_eq!(validate_uci_move("e7e8Q").unwrap(), "e7e8q");
        assert!(validate_uci_move("e2e2").is_err());
        assert!(validate_uci_move("z9a1").is_err());
        assert!(validate_uci_move("e7e8k").is_err());
        assert_eq!(validate_challenge_code(" ab12cd ").unwrap(), "AB12CD");
        assert!(validate_challenge_code("ab.cd").is_err());
        assert!(validate_challenge_code("abc").is_err());
    }
}
