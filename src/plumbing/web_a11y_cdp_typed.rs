// [LAYER: PLUMBING]
//! Zero-`serde_json::Value` typed Chrome DevTools Protocol (`Accessibility.getFullAXTree`)
//! deserializer and direct normalizer.
//!
//! Architecture (REAP profiler-driven):
//! 1. `BorrowCowStr<'a>`: genuinely borrows unescaped JSON strings straight from the raw WebSocket
//!    frame via `visit_borrowed_str` (unlike `serde`'s default `Cow<'de, str>` which allocates).
//! 2. `ParsedAxProps<'a>`: parses Chrome's `"properties"` array directly into a 32-bit inline
//!    boolean bitfield + lazy `Option<Box<RareAxProps<'a>>>` during deserialization — eliminating
//!    per-node `Vec<RawCdpAxProperty>` allocations AND replacing 22 linear scans with O(1) reads.
//! 3. Silently skips Chrome bloat (`chromeRole`, `ignoredReasons`, `sources`, `layoutTree`, `type`).

use crate::plumbing::web_a11y_cdp::{finalize_cdp_ax_candidates, NormalizedAxCandidate};
use crate::plumbing::web_a11y_tree::{is_interactive_aria_role, is_landmark_role, is_live_region_role, is_sensitive_a11y_field, is_skip_link_candidate, normalize_aria_role_cow, redact_a11y_value, A11yNode, A11ySnapshotOptions, NormalizedA11ySnapshot};
use serde::de::{self, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fmt::Write as _;

/// Zero-copy borrowing `Cow<'a, str>` wrapper whose serde `Visitor` actually borrows unescaped
/// JSON strings (`visit_borrowed_str`) instead of allocating a `String` on every field.
#[derive(Debug, Clone, Default)]
pub struct BorrowCowStr<'a>(pub Cow<'a, str>);

impl<'a> BorrowCowStr<'a> {
    #[inline]
    pub fn as_str(&self) -> &str {
        self.0.as_ref()
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for BorrowCowStr<'a> {
    #[inline]
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct BorrowStrVisitor;
        impl<'de> Visitor<'de> for BorrowStrVisitor {
            type Value = BorrowCowStr<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a JSON string")
            }
            #[inline]
            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(BorrowCowStr(Cow::Borrowed(v)))
            }
            #[inline]
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(BorrowCowStr(Cow::Owned(v.to_string())))
            }
            #[inline]
            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(BorrowCowStr(Cow::Owned(v)))
            }
        }
        deserializer.deserialize_str(BorrowStrVisitor)
    }
}

/// Zero-allocation scalar extracted from CDP `AXValue.value` (borrows unescaped strings in-place).
#[derive(Debug, Clone, Default)]
pub enum RawCdpAxScalar<'a> {
    #[default]
    Null,
    Bool(bool),
    Int(i64),
    Uint(u64),
    Float(f64),
    Str(Cow<'a, str>),
}

impl<'de: 'a, 'a> Deserialize<'de> for RawCdpAxScalar<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct ScalarVisitor;
        impl<'de> Visitor<'de> for ScalarVisitor {
            type Value = RawCdpAxScalar<'de>;

            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a CDP AX scalar (string, bool, number, or null)")
            }

            #[inline]
            fn visit_bool<E>(self, v: bool) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Bool(v))
            }
            #[inline]
            fn visit_i64<E>(self, v: i64) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Int(v))
            }
            #[inline]
            fn visit_u64<E>(self, v: u64) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Uint(v))
            }
            #[inline]
            fn visit_f64<E>(self, v: f64) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Float(v))
            }
            #[inline]
            fn visit_borrowed_str<E>(self, v: &'de str) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Str(Cow::Borrowed(v)))
            }
            #[inline]
            fn visit_str<E: de::Error>(self, v: &str) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Str(Cow::Owned(v.to_string())))
            }
            #[inline]
            fn visit_string<E>(self, v: String) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Str(Cow::Owned(v)))
            }
            #[inline]
            fn visit_unit<E>(self) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Null)
            }
            #[inline]
            fn visit_none<E>(self) -> Result<Self::Value, E> {
                Ok(RawCdpAxScalar::Null)
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                while seq.next_element::<IgnoredAny>()?.is_some() {}
                Ok(RawCdpAxScalar::Null)
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
                Ok(RawCdpAxScalar::Null)
            }
        }
        deserializer.deserialize_any(ScalarVisitor)
    }
}

impl<'a> RawCdpAxScalar<'a> {
    #[inline]
    fn as_trimmed_cow(&self) -> Cow<'_, str> {
        match self {
            Self::Str(s) => Cow::Borrowed(s.trim()),
            Self::Bool(b) => Cow::Borrowed(if *b { "true" } else { "false" }),
            Self::Int(i) => Cow::Owned(i.to_string()),
            Self::Uint(u) => Cow::Owned(u.to_string()),
            Self::Float(f) => Cow::Owned(f.to_string()),
            Self::Null => Cow::Borrowed(""),
        }
    }

    #[inline]
    fn as_bool_opt(&self) -> Option<bool> {
        match self {
            Self::Bool(b) => Some(*b),
            Self::Str(s) if s.eq_ignore_ascii_case("true") => Some(true),
            Self::Str(s) if s.eq_ignore_ascii_case("false") => Some(false),
            _ => None,
        }
    }

    #[inline]
    fn as_f64_opt(&self) -> Option<f64> {
        match self {
            Self::Float(f) => Some(*f),
            Self::Int(i) => Some(*i as f64),
            Self::Uint(u) => Some(*u as f64),
            Self::Str(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        }
    }

    #[inline]
    fn as_u64_opt(&self) -> Option<u64> {
        match self {
            Self::Uint(u) => Some(*u),
            Self::Int(i) if *i >= 0 => Some(*i as u64),
            _ => None,
        }
    }

    #[inline]
    fn into_tristate(self) -> Option<String> {
        match self {
            Self::Bool(b) => Some(if b { "true".to_string() } else { "false".to_string() }),
            Self::Str(s) if !s.is_empty() => Some(s.to_ascii_lowercase()),
            _ => None,
        }
    }
}

/// Compact scalar-only CDP `AXValue` (for `role`/`name`/`description`/`value`; avoids 24B `Vec` per field).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawCdpAxSimpleValue<'a> {
    #[serde(borrow, default)]
    pub value: RawCdpAxScalar<'a>,
}

/// Typed CDP `AXRelatedNode` entry (skips unknown fields with 0 allocations).
#[derive(Debug, Clone, Deserialize)]
pub struct RawCdpRelatedNode<'a> {
    #[serde(rename = "backendDOMNodeId", default)]
    pub backend_dom_node_id: Option<i64>,
    #[serde(borrow, default)]
    pub idref: Option<BorrowCowStr<'a>>,
    #[serde(borrow, default)]
    pub text: Option<BorrowCowStr<'a>>,
}

/// Typed CDP `AXProperty.value` (`value` + optional `relatedNodes`).
#[derive(Debug, Clone, Default, Deserialize)]
struct RawCdpAxPropValue<'a> {
    #[serde(borrow, default)]
    value: RawCdpAxScalar<'a>,
    #[serde(rename = "relatedNodes", borrow, default)]
    related_nodes: Vec<RawCdpRelatedNode<'a>>,
}

#[derive(Debug, Deserialize)]
struct RawCdpAxPropWire<'a> {
    #[serde(borrow, default)]
    name: BorrowCowStr<'a>,
    #[serde(borrow, default)]
    value: Option<RawCdpAxPropValue<'a>>,
}

impl<'a> RawCdpAxPropValue<'a> {
    fn into_text_cow(self) -> Cow<'a, str> {
        match self.value {
            RawCdpAxScalar::Str(Cow::Borrowed(s)) if !s.trim().is_empty() => Cow::Borrowed(s.trim()),
            RawCdpAxScalar::Str(Cow::Owned(s)) if !s.trim().is_empty() => Cow::Owned(s.trim().to_string()),
            RawCdpAxScalar::Bool(b) => Cow::Borrowed(if b { "true" } else { "false" }),
            RawCdpAxScalar::Int(i) => Cow::Owned(i.to_string()),
            RawCdpAxScalar::Uint(u) => Cow::Owned(u.to_string()),
            RawCdpAxScalar::Float(f) => Cow::Owned(f.to_string()),
            _ => {
                if self.related_nodes.is_empty() {
                    return Cow::Borrowed("");
                }
                let mut out = String::new();
                for rn in &self.related_nodes {
                    if let Some(txt) = rn.text.as_ref().map(|x| x.as_str().trim()).filter(|s| !s.is_empty()) {
                        if !out.is_empty() { out.push(' '); }
                        out.push_str(txt);
                    } else if let Some(idref) = rn.idref.as_ref().map(|x| x.as_str().trim()).filter(|s| !s.is_empty()) {
                        if !out.is_empty() { out.push(' '); }
                        out.push_str(idref);
                    } else if let Some(bid) = rn.backend_dom_node_id {
                        if !out.is_empty() { out.push(' '); }
                        let _ = write!(&mut out, "dom:{bid}");
                    }
                }
                Cow::Owned(out)
            }
        }
    }
}

const FLAG_MODAL: u32 = 1 << 0;
const FLAG_FOCUSABLE: u32 = 1 << 1;
const FLAG_DISABLED: u32 = 1 << 2;
const FLAG_FOCUSED: u32 = 1 << 3;
const FLAG_REQUIRED: u32 = 1 << 4;
const FLAG_READONLY: u32 = 1 << 5;
const FLAG_BUSY: u32 = 1 << 6;
const FLAG_PROTECTED: u32 = 1 << 7;
const FLAG_INVALID: u32 = 1 << 8;
const FLAG_EXPANDED_SET: u32 = 1 << 9;
const FLAG_EXPANDED_VAL: u32 = 1 << 10;
const FLAG_SELECTED_SET: u32 = 1 << 11;
const FLAG_SELECTED_VAL: u32 = 1 << 12;

/// Rare string/numeric/relatedNode properties boxed lazily ONLY when actually present on a node.
#[derive(Debug, Clone, Default)]
pub struct RareAxProps<'a> {
    pub describedby: Cow<'a, str>,
    pub live: Cow<'a, str>,
    pub autocomplete: Cow<'a, str>,
    pub checked: Option<String>,
    pub pressed: Option<String>,
    pub level: Option<u8>,
    pub current: Cow<'a, str>,
    pub has_popup: Cow<'a, str>,
    pub error_message: Cow<'a, str>,
    pub href: Cow<'a, str>,
    pub controls: Cow<'a, str>,
    pub owns: Cow<'a, str>,
    pub active_descendant: Cow<'a, str>,
    pub key_shortcuts: Cow<'a, str>,
    pub role_description: Cow<'a, str>,
    pub value_min: Option<f64>,
    pub value_max: Option<f64>,
    pub value_text: Cow<'a, str>,
}

/// Inline zero-allocation parsed CDP `properties` representation (16 bytes total on 90%+ of nodes!).
#[derive(Debug, Clone, Default)]
pub struct ParsedAxProps<'a> {
    pub flags: u32,
    pub rare: Option<Box<RareAxProps<'a>>>,
}

impl<'a> ParsedAxProps<'a> {
    #[inline]
    fn rare_mut(&mut self) -> &mut RareAxProps<'a> {
        self.rare.get_or_insert_with(|| Box::new(RareAxProps::default()))
    }
    #[inline]
    fn has(&self, mask: u32) -> bool {
        (self.flags & mask) != 0
    }
    #[inline]
    fn expanded(&self) -> Option<bool> {
        self.has(FLAG_EXPANDED_SET).then(|| self.has(FLAG_EXPANDED_VAL))
    }
    #[inline]
    fn selected(&self) -> Option<bool> {
        self.has(FLAG_SELECTED_SET).then(|| self.has(FLAG_SELECTED_VAL))
    }
}

impl<'de: 'a, 'a> Deserialize<'de> for ParsedAxProps<'a> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct PropsVisitor;
        impl<'de> Visitor<'de> for PropsVisitor {
            type Value = ParsedAxProps<'de>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("CDP AX properties array")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut out = ParsedAxProps::default();
                while let Some(prop) = seq.next_element::<RawCdpAxPropWire<'de>>()? {
                    let Some(val) = prop.value else { continue };
                    let k = prop.name.as_str();
                    if k.eq_ignore_ascii_case("focusable") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_FOCUSABLE; }
                    } else if k.eq_ignore_ascii_case("disabled") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_DISABLED; }
                    } else if k.eq_ignore_ascii_case("focused") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_FOCUSED; }
                    } else if k.eq_ignore_ascii_case("modal") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_MODAL; }
                    } else if k.eq_ignore_ascii_case("required") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_REQUIRED; }
                    } else if k.eq_ignore_ascii_case("readonly") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_READONLY; }
                    } else if k.eq_ignore_ascii_case("busy") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_BUSY; }
                    } else if k.eq_ignore_ascii_case("protected") {
                        if val.value.as_bool_opt() == Some(true) { out.flags |= FLAG_PROTECTED; }
                    } else if k.eq_ignore_ascii_case("expanded") {
                        if let Some(b) = val.value.as_bool_opt() {
                            out.flags |= FLAG_EXPANDED_SET | if b { FLAG_EXPANDED_VAL } else { 0 };
                        }
                    } else if k.eq_ignore_ascii_case("selected") {
                        if let Some(b) = val.value.as_bool_opt() {
                            out.flags |= FLAG_SELECTED_SET | if b { FLAG_SELECTED_VAL } else { 0 };
                        }
                    } else if k.eq_ignore_ascii_case("invalid") {
                        let s = val.into_text_cow();
                        if !s.is_empty() && !s.eq_ignore_ascii_case("false") && !s.eq_ignore_ascii_case("none") {
                            out.flags |= FLAG_INVALID;
                        }
                    } else if k.eq_ignore_ascii_case("url") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().href = s; }
                    } else if k.eq_ignore_ascii_case("describedby") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().describedby = s; }
                    } else if k.eq_ignore_ascii_case("live") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().live = s; }
                    } else if k.eq_ignore_ascii_case("autocomplete") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().autocomplete = s; }
                    } else if k.eq_ignore_ascii_case("checked") {
                        if let Some(ts) = val.value.into_tristate() { out.rare_mut().checked = Some(ts); }
                    } else if k.eq_ignore_ascii_case("pressed") {
                        if let Some(ts) = val.value.into_tristate() { out.rare_mut().pressed = Some(ts); }
                    } else if k.eq_ignore_ascii_case("level") {
                        if let Some(l) = val.value.as_u64_opt() { out.rare_mut().level = Some(l.clamp(1, 6) as u8); }
                    } else if k.eq_ignore_ascii_case("current") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().current = s; }
                    } else if k.eq_ignore_ascii_case("haspopup") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().has_popup = s; }
                    } else if k.eq_ignore_ascii_case("errormessage") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().error_message = s; }
                    } else if k.eq_ignore_ascii_case("controls") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().controls = s; }
                    } else if k.eq_ignore_ascii_case("owns") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().owns = s; }
                    } else if k.eq_ignore_ascii_case("activedescendant") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().active_descendant = s; }
                    } else if k.eq_ignore_ascii_case("keyshortcuts") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().key_shortcuts = s; }
                    } else if k.eq_ignore_ascii_case("roledescription") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().role_description = s; }
                    } else if k.eq_ignore_ascii_case("valuemin") {
                        if let Some(f) = val.value.as_f64_opt() { out.rare_mut().value_min = Some(f); }
                    } else if k.eq_ignore_ascii_case("valuemax") {
                        if let Some(f) = val.value.as_f64_opt() { out.rare_mut().value_max = Some(f); }
                    } else if k.eq_ignore_ascii_case("valuetext") {
                        let s = val.into_text_cow();
                        if !s.is_empty() { out.rare_mut().value_text = s; }
                    }
                }
                Ok(out)
            }
        }
        deserializer.deserialize_seq(PropsVisitor)
    }
}

/// Typed CDP `AXNode` entry (borrows strings in-place, folds properties into a 32-bit bitfield).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawCdpAxNode<'a> {
    #[serde(rename = "nodeId", borrow, default)]
    pub node_id: BorrowCowStr<'a>,
    #[serde(default)]
    pub ignored: bool,
    #[serde(rename = "backendDOMNodeId", default)]
    pub backend_dom_node_id: Option<i64>,
    #[serde(borrow, default)]
    pub role: Option<RawCdpAxSimpleValue<'a>>,
    #[serde(borrow, default)]
    pub name: Option<RawCdpAxSimpleValue<'a>>,
    #[serde(borrow, default)]
    pub description: Option<RawCdpAxSimpleValue<'a>>,
    #[serde(borrow, default)]
    pub value: Option<RawCdpAxSimpleValue<'a>>,
    #[serde(borrow, default)]
    pub properties: ParsedAxProps<'a>,
    #[serde(rename = "childIds", borrow, default)]
    pub child_ids: Vec<BorrowCowStr<'a>>,
}

/// Typed `Accessibility.getFullAXTree` `result` object (`{"nodes": [...]}`).
#[derive(Debug, Clone, Default, Deserialize)]
pub struct RawCdpAxTreeResult<'a> {
    #[serde(borrow, default)]
    pub nodes: Vec<RawCdpAxNode<'a>>,
}

#[derive(Debug, Deserialize)]
struct CdpWireError<'a> {
    #[serde(borrow, default)]
    message: BorrowCowStr<'a>,
}

#[derive(Debug, Deserialize)]
struct CdpAxTreeRpcEnvelope<'a> {
    #[serde(borrow, default)]
    result: Option<RawCdpAxTreeResult<'a>>,
    #[serde(borrow, default)]
    error: Option<CdpWireError<'a>>,
}

/// Parses a raw CDP JSON-RPC response envelope for `Accessibility.getFullAXTree` directly into
/// borrowed typed nodes without constructing any `serde_json::Value` tree.
pub fn parse_cdp_ax_tree_rpc_envelope<'a>(raw_json: &'a str) -> Result<RawCdpAxTreeResult<'a>, String> {
    let env: CdpAxTreeRpcEnvelope<'a> = serde_json::from_str(raw_json)
        .map_err(|e| format!("CDP Accessibility.getFullAXTree typed parse failed: {e}"))?;
    if let Some(err) = env.error {
        let msg = if err.message.as_str().is_empty() { "Unknown CDP error" } else { err.message.as_str() };
        return Err(format!("CDP Accessibility.getFullAXTree failed: {msg}"));
    }
    Ok(env.result.unwrap_or_default())
}

#[inline]
fn contains_ascii_icase(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.is_empty() { return true; }
    if n.len() > h.len() { return false; }
    h.windows(n.len())
        .any(|w| w.iter().zip(n.iter()).all(|(&hb, &nb)| hb.to_ascii_lowercase() == nb))
}

#[inline]
fn ax_val_cow<'a>(v: &'a Option<RawCdpAxSimpleValue<'a>>) -> Cow<'a, str> {
    v.as_ref().map(|x| x.value.as_trimmed_cow()).unwrap_or(Cow::Borrowed(""))
}

fn collect_typed_frame_candidates<'a>(
    raw_nodes: &'a [RawCdpAxNode<'a>],
    frame_id: &str,
    opts: &A11ySnapshotOptions,
    candidates: &mut Vec<NormalizedAxCandidate>,
    landmark_interactive_totals: &mut BTreeMap<String, usize>,
) {
    let mut by_id: HashMap<&'a str, &'a RawCdpAxNode<'a>> = HashMap::with_capacity(raw_nodes.len());
    for n in raw_nodes {
        let id = n.node_id.as_str();
        if !id.is_empty() {
            by_id.insert(id, n);
        }
    }
    let root_id = raw_nodes.first().map(|n| n.node_id.as_str()).unwrap_or("");
    if root_id.is_empty() {
        return;
    }

    let lm_filter = opts
        .landmark_filter
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty());

    let mut visited: HashSet<&'a str> = HashSet::with_capacity(raw_nodes.len().min(4_500));
    let mut lm_pool: Vec<String> = vec![String::new()];
    let mut stack: Vec<(&'a str, usize, usize, bool)> = Vec::with_capacity(raw_nodes.len().min(512));
    stack.push((root_id, 0, 0, false));
    let mut walked = 0usize;

    while let Some((nid, depth, active_lm_idx, inside_modal)) = stack.pop() {
        if walked >= 4_500 || !visited.insert(nid) {
            continue;
        }
        walked += 1;
        let Some(&raw) = by_id.get(nid) else {
            continue;
        };
        if raw.ignored {
            for cid in raw.child_ids.iter().rev() {
                stack.push((cid.as_str(), depth, active_lm_idx, inside_modal));
            }
            continue;
        }

        let raw_role = ax_val_cow(&raw.role);
        let role_cow = normalize_aria_role_cow(&raw_role);
        let role: &str = &role_cow;
        let props = &raw.properties;
        let rare = props.rare.as_deref();
        let is_lm = is_landmark_role(role);
        let modal = props.has(FLAG_MODAL) || matches!(role, "dialog" | "alertdialog");
        let now_in_modal = inside_modal || modal;
        let interactive = is_interactive_aria_role(role) || props.has(FLAG_FOCUSABLE);
        let is_heading = role == "heading";
        let live_str = rare.map(|r| r.live.as_ref()).unwrap_or("");
        let is_live = (!live_str.is_empty() && live_str != "off") || is_live_region_role(role);

        let name_cow = ax_val_cow(&raw.name);
        let next_lm_idx = if is_lm {
            let lm_str = if name_cow.is_empty() {
                role.to_string()
            } else {
                format!("{role}:{name_cow}")
            };
            lm_pool.push(lm_str);
            lm_pool.len() - 1
        } else {
            active_lm_idx
        };

        let active_lm: &str = &lm_pool[active_lm_idx];
        let next_lm: &str = &lm_pool[next_lm_idx];
        let depth_ok = opts.max_depth.is_none_or(|md| depth <= md);
        let lm_ok = lm_filter.as_ref().is_none_or(|want| {
            contains_ascii_icase(active_lm, want.as_str())
                || contains_ascii_icase(next_lm, want.as_str())
                || role == want.as_str()
        });

        let structural_keep = !matches!(
            role,
            "none" | "presentation" | "generic" | "inlinetextbox" | "linebreak" | "document"
        ) && (interactive
            || is_lm
            || is_heading
            || is_live
            || (!name_cow.is_empty()
                && matches!(role, "img" | "table" | "list" | "article" | "tabpanel" | "tablist")));

        let keep = structural_keep
            && depth_ok
            && lm_ok
            && (!opts.interactive_only || interactive || is_lm || is_live || modal);
        let next_depth = if structural_keep { depth + 1 } else { depth };

        if keep {
            let name = name_cow.into_owned();
            let raw_desc = ax_val_cow(&raw.description);
            let description = if !raw_desc.is_empty() {
                raw_desc.into_owned()
            } else {
                rare.map(|r| r.describedby.as_ref()).unwrap_or("").to_string()
            };
            let raw_val = ax_val_cow(&raw.value);
            let autocomplete = rare.map(|r| r.autocomplete.as_ref()).unwrap_or("");
            let protected = props.has(FLAG_PROTECTED);
            let sensitive = is_sensitive_a11y_field(&raw_role, &name, autocomplete, protected);
            let value = redact_a11y_value(&raw_val, sensitive);
            let href = rare.map(|r| r.href.as_ref()).unwrap_or("");

            if interactive && !next_lm.is_empty() {
                if let Some(cnt) = landmark_interactive_totals.get_mut(next_lm) {
                    *cnt += 1;
                } else {
                    landmark_interactive_totals.insert(next_lm.to_string(), 1);
                }
            }

            let is_skip = is_skip_link_candidate(role, &name, href);
            let in_primary_lm = active_lm.starts_with("main")
                || active_lm.starts_with("form")
                || active_lm.starts_with("dialog")
                || active_lm.starts_with("alertdialog")
                || active_lm.starts_with("search");
            let focused = props.has(FLAG_FOCUSED);
            let invalid = props.has(FLAG_INVALID);
            let priority = if now_in_modal || focused || invalid || is_live || is_skip {
                0
            } else if is_lm || is_heading || (interactive && (in_primary_lm || active_lm.is_empty())) {
                1
            } else if interactive {
                2
            } else {
                3
            };

            let doc_order = candidates.len();
            candidates.push(NormalizedAxCandidate {
                doc_order,
                priority,
                is_lm,
                lm_key: next_lm.to_string(),
                is_heading,
                is_live,
                node: A11yNode {
                    a11y_ref: String::new(),
                    node_id: if frame_id.is_empty() { nid.to_string() } else { format!("{frame_id}:{nid}") },
                    backend_dom_node_id: raw.backend_dom_node_id,
                    role: role_cow.into_owned(),
                    name,
                    description,
                    value,
                    landmark: active_lm.to_string(),
                    depth,
                    level: rare.and_then(|r| r.level),
                    interactive,
                    disabled: props.has(FLAG_DISABLED),
                    focused,
                    required: props.has(FLAG_REQUIRED),
                    invalid,
                    readonly: props.has(FLAG_READONLY),
                    busy: props.has(FLAG_BUSY),
                    modal,
                    sensitive,
                    checked: rare.and_then(|r| r.checked.clone()),
                    expanded: props.expanded(),
                    selected: props.selected(),
                    pressed: rare.and_then(|r| r.pressed.clone()),
                    current: rare.map(|r| r.current.as_ref()).unwrap_or("").to_string(),
                    live: live_str.to_string(),
                    has_popup: rare.map(|r| r.has_popup.as_ref()).unwrap_or("").to_string(),
                    error_message: rare.map(|r| r.error_message.as_ref()).unwrap_or("").to_string(),
                    autocomplete: autocomplete.to_string(),
                    href: href.to_string(),
                    controls: rare.map(|r| r.controls.as_ref()).unwrap_or("").to_string(),
                    owns: rare.map(|r| r.owns.as_ref()).unwrap_or("").to_string(),
                    active_descendant: rare.map(|r| r.active_descendant.as_ref()).unwrap_or("").to_string(),
                    key_shortcuts: rare.map(|r| r.key_shortcuts.as_ref()).unwrap_or("").to_string(),
                    role_description: rare.map(|r| r.role_description.as_ref()).unwrap_or("").to_string(),
                    value_min: rare.and_then(|r| r.value_min),
                    value_max: rare.and_then(|r| r.value_max),
                    value_text: if sensitive {
                        String::new()
                    } else {
                        rare.map(|r| r.value_text.as_ref()).unwrap_or("").to_string()
                    },
                    frame_id: frame_id.to_string(),
                },
            });
        }

        for cid in raw.child_ids.iter().rev() {
            stack.push((cid.as_str(), next_depth, next_lm_idx, now_in_modal));
        }
    }
}

/// Normalizes typed zero-`Value` CDP `AXNode` slices (main frame + OOPIF child frames) into a
/// priority-stratified `NormalizedA11ySnapshot` identical to `normalize_cdp_ax_tree_scoped`.
pub fn normalize_cdp_ax_tree_typed<'a>(
    raw_nodes: &'a [RawCdpAxNode<'a>],
    child_frames: &'a [(&'a str, &'a [RawCdpAxNode<'a>])],
    url: &str,
    title: &str,
    opts: &A11ySnapshotOptions,
) -> NormalizedA11ySnapshot {
    let mut candidates: Vec<NormalizedAxCandidate> = Vec::new();
    let mut lm_totals: BTreeMap<String, usize> = BTreeMap::new();
    let mut total_raw = raw_nodes.len();

    collect_typed_frame_candidates(raw_nodes, "", opts, &mut candidates, &mut lm_totals);
    for &(fid, fnodes) in child_frames {
        total_raw += fnodes.len();
        collect_typed_frame_candidates(fnodes, fid, opts, &mut candidates, &mut lm_totals);
    }
    finalize_cdp_ax_candidates(candidates, &lm_totals, total_raw, 1 + child_frames.len(), url, title, opts)
}

/// End-to-end zero-`serde_json::Value` parser + normalizer accepting raw CDP JSON-RPC envelopes
/// (`{"id":..., "result":{"nodes":[...]}}`) directly from `CdpConnection::send_cdp_raw_json`.
pub fn normalize_cdp_ax_tree_from_rpc_json(
    main_rpc_json: &str,
    child_frame_rpc_jsons: &[(String, String)],
    url: &str,
    title: &str,
    opts: &A11ySnapshotOptions,
) -> Result<NormalizedA11ySnapshot, String> {
    let main_tree = parse_cdp_ax_tree_rpc_envelope(main_rpc_json)?;
    let mut parsed_children: Vec<(&str, RawCdpAxTreeResult<'_>)> =
        Vec::with_capacity(child_frame_rpc_jsons.len());
    for (fid, raw) in child_frame_rpc_jsons {
        if let Ok(tree) = parse_cdp_ax_tree_rpc_envelope(raw) {
            if !tree.nodes.is_empty() {
                parsed_children.push((fid.as_str(), tree));
            }
        }
    }
    let child_slices: Vec<(&str, &[RawCdpAxNode<'_>])> = parsed_children
        .iter()
        .map(|(fid, tree)| (*fid, tree.nodes.as_slice()))
        .collect();
    Ok(normalize_cdp_ax_tree_typed(
        &main_tree.nodes,
        &child_slices,
        url,
        title,
        opts,
    ))
}
