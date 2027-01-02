// [LAYER: PLUMBING]
//! Comment-free `syn`/`quote` AST token normalization and string-literal extraction helpers
//! keeping `rust_ast_scanner.rs` compact (`< 800` lines) and zero-comment-evasion clean (0% I/O).

use proc_macro2::{TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::Visit;

pub fn has_cfg_test_attr(attrs: &[syn::Attribute]) -> bool {
    attrs.iter().any(|a| {
        a.path().is_ident("cfg")
            && a.meta
                .require_list()
                .ok()
                .is_some_and(|l| l.tokens.to_string().contains("test"))
    })
}

/// Converts any `syn` AST node into a comment-free, whitespace-normalized Rust token string.
pub fn ast_tokens_normalized(node: &impl ToTokens) -> String {
    let raw = node.to_token_stream().to_string();
    let mut s = raw
        .replace(" :: ", "::")
        .replace(" . ", ".")
        .replace(" (", "(")
        .replace("( ", "(")
        .replace(" )", ")")
        .replace("! ", "!")
        .replace(" ,", ",")
        .replace(" { ", "{")
        .replace(" }", "}");
    while s.contains("  ") {
        s = s.replace("  ", " ");
    }
    s
}

struct StrLitCollector {
    lits: Vec<String>,
}

impl<'ast> Visit<'ast> for StrLitCollector {
    fn visit_attribute(&mut self, _node: &'ast syn::Attribute) {}
    fn visit_expr_lit(&mut self, node: &'ast syn::ExprLit) {
        if let syn::Lit::Str(s) = &node.lit {
            self.lits.push(s.value());
        }
    }
    fn visit_macro(&mut self, node: &'ast syn::Macro) {
        collect_macro_str_lits(node.tokens.clone(), &mut self.lits);
    }
}

fn collect_macro_str_lits(stream: TokenStream, out: &mut Vec<String>) {
    for tt in stream {
        match tt {
            TokenTree::Group(g) => collect_macro_str_lits(g.stream(), out),
            TokenTree::Literal(lit) => {
                if let Ok(s) = syn::parse_str::<syn::LitStr>(&lit.to_string()) {
                    out.push(s.value());
                }
            }
            _ => {}
        }
    }
}

pub fn collect_fn_string_literals(block: &syn::Block) -> Vec<String> {
    let mut c = StrLitCollector { lits: Vec::new() };
    c.visit_block(block);
    c.lits
}

pub fn has_epistemic_trust_fence(fn_tokens: &str, str_lits: &[String]) -> bool {
    let tok_low = fn_tokens.to_ascii_lowercase();
    if tok_low.contains("wrap_with_epistemic_fence")
        || tok_low.contains("build_fenced_context_bundle")
    {
        return true;
    }
    str_lits.iter().any(|s| {
        let low = s.to_ascii_lowercase();
        low.contains("<epistemic_context")
            || low.contains("<untrusted_handoff")
            || low.contains("trust=\"untrusted")
            || low.contains("verify against authoritative")
    })
}

pub fn has_arm_d_verification_literal(str_lits: &[String], fn_tokens: &str) -> bool {
    let tok_low = fn_tokens.to_ascii_lowercase();
    if tok_low.contains("wrap_with_epistemic_fence")
        || tok_low.contains("mandatory_epistemic_directive")
    {
        return true;
    }
    str_lits.iter().any(|s| {
        let low = s.to_ascii_lowercase();
        low.contains("ground truth")
            || low.contains("verify against")
            || low.contains("cross-check")
            || low.contains("authoritative spec")
    })
}

pub fn is_internal_lifecycle_enqueue_fn(fn_name: &str) -> bool {
    matches!(
        fn_name,
        "start_mission"
            | "start_mission_governed"
            | "pm_handoff"
            | "schedule_routine_next_tick"
            | "reconcile_active_jobs"
            | "unpark_mission_jobs"
            | "resolve_escalation"
            | "on_mission_job_settled"
            | "maybe_enqueue_arbiter_opening_gate"
            | "enqueue_arbiter_closing_gate"
            | "request_arbiter_remediation"
            | "enqueue_bot_job"
    )
}

pub fn is_trusted_governance_actor_arg(arg: &syn::Expr) -> bool {
    if let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(s),
        ..
    }) = arg
    {
        let actor = s.value();
        return matches!(
            actor.as_str(),
            "studio-main" | "orchestration-governor" | "system" | "human-operator"
        );
    }
    false
}
