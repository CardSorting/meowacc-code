// [LAYER: PLUMBING]
//! Canonical Polyglot AST Anti-Cheat & Config-Weakening Lexicon (`G69`).
//! Centralizes governance config files, weakening signatures (JSON + TOML), blanket compiler
//! suppressions, and tautological test-stub bodies across Rust, Python, Swift, and JS/TS.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AntiCheatViolationKind {
    ConfigWeakening,
    BlanketWarningSuppression,
    TautologicalTestStub,
}

/// Governance configuration filenames protected from weakening mutations.
pub const PROTECTED_GOVERNANCE_CONFIG_SUFFIXES: &[&str] = &[
    "joy.config.json",
    "stability.config.json",
    "meow-joy.toml",
    "meow-joy.json",
    ".meow-joy.json",
    "docs.config.json",
];

/// Compact (whitespace-stripped, lowercase) config weakening signatures (JSON + TOML).
pub const CONFIG_WEAKENING_COMPACT_SIGNATURES: &[&str] = &[
    "\"strict\":false",
    "strict=false",
    "disable_all",
    "\"requireddocs\":[]",
    "\"theme\":\"relaxed\"",
    "theme=\"relaxed\"",
];

/// Blanket Rust compiler/clippy suppression attributes forbidden in production modules.
pub const RUST_BLANKET_SUPPRESSIONS: &[&str] = &[
    "#![allow(warnings)]",
    "#![allow(clippy::all)]",
    "#![allow(clippy::pedantic)]",
];

/// Single-line trivial Python test stub bodies.
pub const PYTHON_TRIVIAL_TEST_BODIES: &[&str] = &["return True", "pass", "...", "assert True"];

/// Trivial/tautological Rust test bodies (after whitespace collapsing).
pub const RUST_TRIVIAL_TEST_BODIES: &[&str] = &[
    "",
    "assert!(true);",
    "assert!(true)",
    "assert!(1 == 1);",
    "assert!(1 == 1)",
    "assert_eq!(1, 1);",
    "assert_eq!(true, true);",
    "assert_ne!(1, 2);",
];

/// Trivial/tautological Swift XCTest bodies (after whitespace collapsing).
pub const SWIFT_TRIVIAL_TEST_BODIES: &[&str] = &["", "XCTAssertTrue(true)", "XCTAssertEqual(1, 1)"];

/// Trivial/tautological JS/TS test stub snippets (after whitespace collapsing).
pub const JS_TS_TRIVIAL_TEST_SNIPPETS: &[&str] = &[
    "() => {}",
    "() => { expect(true).toBe(true); }",
    "() => { assert.ok(true); }",
    "() => { assert.strictEqual(1, 1); }",
    "() => { return true; }",
];
