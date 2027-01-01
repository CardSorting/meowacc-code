// [LAYER: DOMAIN]
//! Bounded domain types, parsers, and formatters for xAI OAuth subscription usage
//! (`/v1/user` -> transient `x-userid` -> `/v1/billing?format=credits`, zero identity retention).

use crate::plumbing::xai_media::encode_safe_csv_cell;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const MAX_USER_ID_LEN: usize = 256;
const MAX_LABEL_LEN: usize = 80;
const MAX_TIMESTAMP_LEN: usize = 64;
const MAX_CENTS: u64 = 1_000_000_000_000;
const MAX_HISTORY_PERIODS: usize = 24;
const MAX_JSON_DEPTH: usize = 12;
const MAX_JSON_ARRAY_ITEMS: usize = 64;
const MAX_JSON_OBJECT_KEYS: usize = 64;
const MAX_JSON_NODES: usize = 2048;

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XaiUsagePeriod {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct XaiUsageHistoryEntry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<XaiUsagePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_year: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub billing_month: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub included_used_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_demand_used_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total_used_cents: Option<u64>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct XaiUsageSnapshot {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subscription_tier: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credit_usage_percent: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current_period: Option<XaiUsagePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub monthly_limit_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub used_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_demand_cap_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_demand_used_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prepaid_balance_cents: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_demand_enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub is_unified_billing_user: Option<bool>,
    #[serde(default)]
    pub history: Vec<XaiUsageHistoryEntry>,
}

fn assert_bounded_json(value: &Value, depth: usize, nodes: &mut usize) -> Result<(), String> {
    *nodes += 1;
    if depth > MAX_JSON_DEPTH || *nodes > MAX_JSON_NODES {
        return Err("xAI usage returned an over-complex response.".to_string());
    }
    match value {
        Value::Array(items) => {
            if items.len() > MAX_JSON_ARRAY_ITEMS {
                return Err("xAI usage returned too many response entries.".to_string());
            }
            for item in items {
                assert_bounded_json(item, depth + 1, nodes)?;
            }
        }
        Value::Object(map) => {
            if map.len() > MAX_JSON_OBJECT_KEYS {
                return Err("xAI usage returned too many response fields.".to_string());
            }
            for item in map.values() {
                assert_bounded_json(item, depth + 1, nodes)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn bounded_label(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?.trim();
    if s.is_empty()
        || s.len() > MAX_LABEL_LEN
        || s.bytes().any(|b| b <= 0x1f || b == 0x7f)
    {
        return None;
    }
    Some(s.to_string())
}

fn bounded_timestamp(v: Option<&Value>) -> Option<String> {
    let s = v?.as_str()?.trim();
    if s.len() < 20 || s.len() > MAX_TIMESTAMP_LEN {
        return None;
    }
    let b = s.as_bytes();
    if b[4] != b'-' || b[7] != b'-' || b[10] != b'T' || b[13] != b':' || b[16] != b':' {
        return None;
    }
    if !s
        .bytes()
        .all(|c| c.is_ascii_digit() || matches!(c, b'-' | b':' | b'T' | b'Z' | b'.' | b'+'))
    {
        return None;
    }
    Some(s.to_string())
}

fn bounded_percent(v: Option<&Value>) -> Option<f64> {
    let n = v?.as_f64()?;
    if n.is_finite() && (0.0..=100.0).contains(&n) {
        Some(n)
    } else {
        None
    }
}

fn bounded_cents(v: Option<&Value>) -> Option<u64> {
    let obj = v?.as_object()?;
    let val = match obj.get("val") {
        None => 0u64,
        Some(inner) => inner.as_u64()?,
    };
    (val <= MAX_CENTS).then_some(val)
}

fn parse_usage_period(v: Option<&Value>) -> Option<XaiUsagePeriod> {
    let obj = v?.as_object()?;
    let period = XaiUsagePeriod {
        period_type: bounded_label(obj.get("type")),
        start: bounded_timestamp(obj.get("start")),
        end: bounded_timestamp(obj.get("end")),
    };
    if period.period_type.is_none() && period.start.is_none() && period.end.is_none() {
        None
    } else {
        Some(period)
    }
}

/// Validates and extracts the transient header-safe `userId` from `/v1/user` (never persisted).
pub fn parse_xai_user_id(value: &Value) -> Result<String, String> {
    let mut nodes = 0usize;
    assert_bounded_json(value, 0, &mut nodes)?;
    let raw = value
        .as_object()
        .and_then(|o| o.get("userId"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if raw.is_empty()
        || raw.len() > MAX_USER_ID_LEN
        || !raw.bytes().all(|b| (0x21..=0x7e).contains(&b))
    {
        return Err(
            "xAI account identity could not be verified; billing was not requested.".to_string(),
        );
    }
    Ok(raw.to_string())
}

/// Parses bounded, allowlisted fields from `/v1/billing?format=credits` without retaining raw data.
pub fn parse_xai_usage_snapshot(value: &Value) -> Result<XaiUsageSnapshot, String> {
    let mut nodes = 0usize;
    assert_bounded_json(value, 0, &mut nodes)?;
    let root = value
        .as_object()
        .ok_or_else(|| "xAI usage returned an invalid response.".to_string())?;
    let mut snap = XaiUsageSnapshot {
        subscription_tier: bounded_label(root.get("subscriptionTier")),
        on_demand_enabled: root.get("onDemandEnabled").and_then(Value::as_bool),
        ..Default::default()
    };
    let Some(cfg_val) = root.get("config") else {
        return Ok(snap);
    };
    if cfg_val.is_null() {
        return Ok(snap);
    }
    let cfg = cfg_val
        .as_object()
        .ok_or_else(|| "xAI usage returned an invalid config block.".to_string())?;
    snap.credit_usage_percent = bounded_percent(cfg.get("creditUsagePercent"));
    snap.current_period = parse_usage_period(cfg.get("currentPeriod"));
    if snap.current_period.is_none() {
        let start = bounded_timestamp(cfg.get("billingPeriodStart"));
        let end = bounded_timestamp(cfg.get("billingPeriodEnd"));
        if start.is_some() || end.is_some() {
            snap.current_period = Some(XaiUsagePeriod {
                period_type: None,
                start,
                end,
            });
        }
    }
    snap.monthly_limit_cents = bounded_cents(cfg.get("monthlyLimit"));
    snap.used_cents = bounded_cents(cfg.get("used"));
    snap.on_demand_cap_cents = bounded_cents(cfg.get("onDemandCap"));
    snap.on_demand_used_cents = bounded_cents(cfg.get("onDemandUsed"));
    snap.prepaid_balance_cents = bounded_cents(cfg.get("prepaidBalance"));
    snap.is_unified_billing_user = cfg.get("isUnifiedBillingUser").and_then(Value::as_bool);

    if let Some(hist_val) = cfg.get("history") {
        let arr = hist_val
            .as_array()
            .ok_or_else(|| "xAI usage returned invalid billing history.".to_string())?;
        if arr.len() > MAX_HISTORY_PERIODS {
            return Err("xAI usage returned too many billing history periods.".to_string());
        }
        for item in arr {
            let Some(obj) = item.as_object() else {
                continue;
            };
            let (billing_year, billing_month) = obj
                .get("billingCycle")
                .and_then(Value::as_object)
                .and_then(|c| {
                    let y = c.get("year")?.as_u64()? as u32;
                    let m = c.get("month")?.as_u64()? as u32;
                    ((2000..=2200).contains(&y) && (1..=12).contains(&m)).then_some((Some(y), Some(m)))
                })
                .unwrap_or((None, None));
            let entry = XaiUsageHistoryEntry {
                period: parse_usage_period(obj.get("period")),
                billing_year,
                billing_month,
                included_used_cents: bounded_cents(obj.get("includedUsed")),
                on_demand_used_cents: bounded_cents(obj.get("onDemandUsed")),
                total_used_cents: bounded_cents(obj.get("totalUsed")),
            };
            if entry.period.is_some()
                || entry.billing_year.is_some()
                || entry.included_used_cents.is_some()
                || entry.on_demand_used_cents.is_some()
                || entry.total_used_cents.is_some()
            {
                snap.history.push(entry);
            }
        }
    }
    Ok(snap)
}

impl XaiUsageSnapshot {
    pub fn effective_percent(&self) -> Option<f64> {
        if let Some(p) = self.credit_usage_percent {
            return Some(p);
        }
        if let (Some(used), Some(limit)) = (self.used_cents, self.monthly_limit_cents) {
            if limit > 0 {
                return Some(((used as f64 / limit as f64) * 100.0).min(100.0));
            }
        }
        None
    }

    /// Compact single-line badge suitable for status bars and native UI pills (zero PII).
    pub fn render_status_badge(&self) -> String {
        let mut parts = Vec::new();
        if let Some(pct) = self.effective_percent() {
            parts.push(format!("{pct:.1}% used"));
        } else if let (Some(u), Some(l)) = (self.used_cents, self.monthly_limit_cents) {
            parts.push(format!("{}/{}", format_cents(u), format_cents(l)));
        } else if let Some(prepaid) = self.prepaid_balance_cents {
            parts.push(format!("{} prepaid", format_cents(prepaid)));
        } else {
            parts.push("usage available".to_string());
        }
        if let Some(tier) = self.subscription_tier.as_deref() {
            parts.insert(0, tier.to_string());
        }
        if let Some(end) = self.current_period.as_ref().and_then(|p| p.end.as_deref()) {
            let date_part = end.get(..10).unwrap_or(end);
            parts.push(format!("resets {date_part}"));
        }
        format!("xAI {}", parts.join(" · "))
    }

    /// Human-readable multi-line usage report containing only validated allowlisted fields.
    pub fn render_text(&self) -> String {
        let mut lines = vec!["xAI subscription usage (revision-pinned OAuth billing):".to_string()];
        if let Some(ref tier) = self.subscription_tier {
            lines.push(format!("Subscription: {tier}"));
        }
        if let Some(pct) = self.effective_percent() {
            lines.push(format!("Included usage: {pct:.1}%"));
        }
        if self.used_cents.is_some() || self.monthly_limit_cents.is_some() {
            let used_s = self
                .used_cents
                .map(|c| format!("{} used", format_cents(c)))
                .unwrap_or_else(|| "usage unavailable".to_string());
            let lim_s = self
                .monthly_limit_cents
                .map(|c| format!(" of {}", format_cents(c)))
                .unwrap_or_default();
            lines.push(format!("Included credits: {used_s}{lim_s}"));
        }
        if let Some(ref p) = self.current_period {
            if let Some(ref s) = p.start {
                lines.push(format!("Period start: {s}"));
            }
            if let Some(ref e) = p.end {
                lines.push(format!("Reset: {e}"));
            }
        }
        if self.on_demand_used_cents.is_some() || self.on_demand_cap_cents.is_some() {
            let used_s = self
                .on_demand_used_cents
                .map(|c| format!("{} used", format_cents(c)))
                .unwrap_or_else(|| "usage unavailable".to_string());
            let cap_s = self
                .on_demand_cap_cents
                .map(|c| format!(" of {}", format_cents(c)))
                .unwrap_or_default();
            lines.push(format!("On-demand credits: {used_s}{cap_s}"));
        }
        if let Some(prepaid) = self.prepaid_balance_cents {
            lines.push(format!("Prepaid balance: {}", format_cents(prepaid)));
        }
        if let Some(od) = self.on_demand_enabled {
            lines.push(format!(
                "On-demand billing: {}",
                if od { "enabled" } else { "disabled" }
            ));
        }
        if let Some(unified) = self.is_unified_billing_user {
            lines.push(format!(
                "Usage pool: {}",
                if unified { "unified" } else { "standard" }
            ));
        }
        if !self.history.is_empty() {
            lines.push(format!("Validated history periods: {}", self.history.len()));
        }
        if lines.len() == 1 {
            lines.push("No supported usage fields were returned.".to_string());
        }
        lines.join("\n")
    }

    /// Exports an allowlisted, spreadsheet-formula-safe CRLF CSV snapshot (zero identity/raw fields).
    pub fn render_csv(&self) -> String {
        let mut rows: Vec<Vec<(String, bool)>> = vec![vec![
            ("record_type", false),
            ("period_type", false),
            ("period_start", false),
            ("period_end", false),
            ("billing_year", false),
            ("billing_month", false),
            ("subscription_tier", false),
            ("credit_usage_percent", false),
            ("monthly_limit_cents", false),
            ("included_used_cents", false),
            ("on_demand_cap_cents", false),
            ("on_demand_used_cents", false),
            ("total_used_cents", false),
            ("prepaid_balance_cents", false),
            ("on_demand_enabled", false),
            ("is_unified_billing_user", false),
        ]
        .into_iter()
        .map(|(s, t)| (s.to_string(), t))
        .collect()];

        let cur = vec![
            ("current".to_string(), false),
            (
                self.current_period
                    .as_ref()
                    .and_then(|p| p.period_type.clone())
                    .unwrap_or_default(),
                true,
            ),
            (
                self.current_period
                    .as_ref()
                    .and_then(|p| p.start.clone())
                    .unwrap_or_default(),
                true,
            ),
            (
                self.current_period
                    .as_ref()
                    .and_then(|p| p.end.clone())
                    .unwrap_or_default(),
                true,
            ),
            (String::new(), false),
            (String::new(), false),
            (self.subscription_tier.clone().unwrap_or_default(), true),
            (
                self.credit_usage_percent
                    .map(|p| p.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (
                self.monthly_limit_cents
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (
                self.used_cents.map(|v| v.to_string()).unwrap_or_default(),
                false,
            ),
            (
                self.on_demand_cap_cents
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (
                self.on_demand_used_cents
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (String::new(), false),
            (
                self.prepaid_balance_cents
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (
                self.on_demand_enabled
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
            (
                self.is_unified_billing_user
                    .map(|v| v.to_string())
                    .unwrap_or_default(),
                false,
            ),
        ];
        if cur[1..].iter().any(|(cell, _)| !cell.is_empty()) {
            rows.push(cur);
        }
        for entry in &self.history {
            rows.push(vec![
                ("history".to_string(), false),
                (
                    entry
                        .period
                        .as_ref()
                        .and_then(|p| p.period_type.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (
                    entry
                        .period
                        .as_ref()
                        .and_then(|p| p.start.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (
                    entry
                        .period
                        .as_ref()
                        .and_then(|p| p.end.clone())
                        .unwrap_or_default(),
                    true,
                ),
                (
                    entry.billing_year.map(|v| v.to_string()).unwrap_or_default(),
                    false,
                ),
                (
                    entry.billing_month.map(|v| v.to_string()).unwrap_or_default(),
                    false,
                ),
                (String::new(), false),
                (String::new(), false),
                (String::new(), false),
                (
                    entry
                        .included_used_cents
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    false,
                ),
                (String::new(), false),
                (
                    entry
                        .on_demand_used_cents
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    false,
                ),
                (
                    entry
                        .total_used_cents
                        .map(|v| v.to_string())
                        .unwrap_or_default(),
                    false,
                ),
                (String::new(), false),
                (String::new(), false),
                (String::new(), false),
            ]);
        }
        let mut out = rows
            .into_iter()
            .map(|r| {
                r.into_iter()
                    .map(|(val, is_text)| encode_safe_csv_cell(&val, is_text))
                    .collect::<Vec<_>>()
                    .join(",")
            })
            .collect::<Vec<_>>()
            .join("\r\n");
        out.push_str("\r\n");
        out
    }
}

fn format_cents(cents: u64) -> String {
    format!("${:.2}", cents as f64 / 100.0)
}
