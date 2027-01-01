// [LAYER: PLUMBING]
//! Pure path normalization, directory depth, relative import resolution, and fuzzy matching utilities.
//! Pass 6 hardened: zero-allocation path classifiers, ASCII zero-alloc wildcard matching,
//! single-scratch-buffer import & Rust module resolution (eliminating 15-25 String allocs per import).

use std::borrow::Cow;
use std::collections::HashSet;

#[inline]
pub fn normalize_slashes(raw: &str) -> String {
    if raw.contains('\\') {
        raw.replace('\\', "/")
    } else {
        raw.to_string()
    }
}

#[inline]
fn normalize_slashes_cow(raw: &str) -> Cow<'_, str> {
    if raw.contains('\\') {
        Cow::Owned(raw.replace('\\', "/"))
    } else {
        Cow::Borrowed(raw)
    }
}

pub fn extension_of(path: &str) -> String {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    match file_name.rfind('.') {
        Some(idx) if idx > 0 => {
            let ext_body = &file_name[idx + 1..];
            let mut out = String::with_capacity(1 + ext_body.len());
            out.push('.');
            for b in ext_body.bytes() {
                out.push(b.to_ascii_lowercase() as char);
            }
            out
        }
        _ => String::new(),
    }
}

/// Zero-allocation directory depth calculation.
pub fn compute_directory_depth(relative_path: &str) -> usize {
    let trimmed = relative_path
        .trim_start_matches("./")
        .trim_start_matches(".\\")
        .trim_matches(['/', '\\']);
    if trimmed.is_empty() {
        return 0;
    }
    trimmed
        .split(['/', '\\'])
        .filter(|s| !s.is_empty())
        .count()
        .saturating_sub(1)
}

/// Zero-allocation parent traversal (`..`) counter.
pub fn count_parent_traversals(specifier: &str) -> usize {
    specifier
        .split(['/', '\\'])
        .take_while(|seg| *seg == ".." || *seg == ".")
        .filter(|seg| *seg == "..")
        .count()
}

#[inline]
pub fn is_relative_specifier(specifier: &str) -> bool {
    specifier.starts_with("./")
        || specifier.starts_with("../")
        || specifier == "."
        || specifier == ".."
}

pub fn resolve_relative_specifier(from_file: &str, specifier: &str) -> Option<String> {
    if !is_relative_specifier(specifier) {
        return None;
    }
    let clean_from = normalize_slashes_cow(from_file);
    let mut stack: Vec<&str> = clean_from
        .trim_start_matches("./")
        .split('/')
        .filter(|s| !s.is_empty())
        .collect();
    if !stack.is_empty() {
        stack.pop();
    }
    let clean_spec = normalize_slashes_cow(specifier);
    for seg in clean_spec.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                stack.pop()?;
            }
            other => stack.push(other),
        }
    }
    Some(stack.join("/"))
}

const RESOLVE_EXTENSIONS: &[&str] = &[
    ".ts", ".tsx", ".mts", ".cts", ".js", ".jsx", ".mjs", ".cjs", ".rs", ".py", ".go", ".json",
];

const BARREL_FILES: &[&str] = &[
    "index.ts",
    "index.tsx",
    "index.mts",
    "index.js",
    "index.jsx",
    "index.mjs",
    "index.cjs",
    "mod.rs",
    "__init__.py",
];

/// Resolves a relative import or Rust `crate::`/`super::` import against the workspace file set
/// using a single reusable scratch `String` buffer instead of up to 25 per-probe allocations.
pub fn resolve_workspace_import_target(
    from_file: &str,
    specifier: &str,
    known_files: &HashSet<String>,
) -> Option<String> {
    if let Some(target) = resolve_rust_module_specifier(from_file, specifier, known_files) {
        return Some(target);
    }

    let base = if is_relative_specifier(specifier) {
        resolve_relative_specifier(from_file, specifier)?
    } else if let Some(alias) = resolve_zone_alias_specifier(specifier) {
        alias
    } else {
        return None;
    };

    if known_files.contains(&base) {
        return Some(base);
    }

    let mut scratch = String::with_capacity(base.len() + 16);

    // Handle TypeScript NodeNext `.js`/`.mjs`/`.cjs`/`.jsx` -> `.ts`/`.tsx`/`.mts`/`.cts` mapping
    const NODENEXT_MAPPINGS: &[(&str, &[&str])] = &[
        (".js", &[".ts", ".tsx", ".mts", ".mjs"]),
        (".mjs", &[".mts", ".ts"]),
        (".cjs", &[".cts", ".ts"]),
        (".jsx", &[".tsx", ".ts"]),
    ];
    for &(suffix, targets) in NODENEXT_MAPPINGS {
        if let Some(stem) = base.strip_suffix(suffix) {
            scratch.clear();
            scratch.push_str(stem);
            let stem_len = scratch.len();
            for &ext in targets {
                scratch.truncate(stem_len);
                scratch.push_str(ext);
                if known_files.contains(&scratch) {
                    return Some(scratch);
                }
            }
        }
    }

    scratch.clear();
    scratch.push_str(&base);
    let base_len = scratch.len();

    for &ext in RESOLVE_EXTENSIONS {
        scratch.truncate(base_len);
        scratch.push_str(ext);
        if known_files.contains(&scratch) {
            return Some(scratch);
        }
    }

    scratch.truncate(base_len);
    scratch.push('/');
    let slash_len = scratch.len();
    for &barrel in BARREL_FILES {
        scratch.truncate(slash_len);
        scratch.push_str(barrel);
        if known_files.contains(&scratch) {
            return Some(scratch);
        }
    }

    None
}

fn resolve_zone_alias_specifier(specifier: &str) -> Option<String> {
    const ALIASES: &[(&str, &str)] = &[
        ("@domain/", "src/domain/"),
        ("@core/", "src/core/"),
        ("@infrastructure/", "src/infrastructure/"),
        ("@infra/", "src/infrastructure/"),
        ("@plumbing/", "src/plumbing/"),
        ("@utils/", "src/plumbing/"),
        ("@ui/", "src/ui/"),
    ];
    for &(prefix, replacement) in ALIASES {
        if let Some(rest) = specifier.strip_prefix(prefix) {
            let mut out = String::with_capacity(replacement.len() + rest.len());
            out.push_str(replacement);
            out.push_str(rest);
            return Some(out);
        }
    }
    None
}

/// Zero-per-segment-clone Rust module resolver (`crate::`/`super::`/`self::`) using a single scratch buffer.
fn resolve_rust_module_specifier(
    from_file: &str,
    specifier: &str,
    known_files: &HashSet<String>,
) -> Option<String> {
    if !from_file.ends_with(".rs") {
        return None;
    }
    let raw = specifier.trim();
    let clean_from = normalize_slashes_cow(from_file);
    let mut base_parts: Vec<&str> = Vec::with_capacity(8);

    if let Some(rest) = raw.strip_prefix("crate::") {
        base_parts.push("src");
        base_parts.extend(rest.split("::"));
    } else if let Some(rest) = raw.strip_prefix("super::") {
        base_parts.extend(clean_from.split('/'));
        if !base_parts.is_empty() {
            base_parts.pop();
        }
        if clean_from.ends_with("/mod.rs") && !base_parts.is_empty() {
            base_parts.pop();
        }
        let mut rem = rest;
        while let Some(next) = rem.strip_prefix("super::") {
            if !base_parts.is_empty() {
                base_parts.pop();
            }
            rem = next;
        }
        base_parts.extend(rem.split("::"));
    } else if let Some(rest) = raw.strip_prefix("self::") {
        base_parts.extend(clean_from.split('/'));
        if !base_parts.is_empty() {
            base_parts.pop();
        }
        base_parts.extend(rest.split("::"));
    } else {
        return None;
    }

    if base_parts.len() < 2 {
        return None;
    }

    let mut scratch = String::with_capacity(64);
    for len in (2..=base_parts.len()).rev() {
        scratch.clear();
        for (i, seg) in base_parts[..len].iter().enumerate() {
            if i > 0 {
                scratch.push('/');
            }
            scratch.push_str(seg);
        }
        let joined_len = scratch.len();
        scratch.push_str(".rs");
        if known_files.contains(&scratch) {
            return Some(scratch);
        }
        scratch.truncate(joined_len);
        scratch.push_str("/mod.rs");
        if known_files.contains(&scratch) {
            return Some(scratch);
        }
    }
    None
}

pub fn matches_glob_pattern(clean_path: &str, pattern: &str) -> bool {
    let pat_cow = normalize_slashes_cow(pattern);
    let clean_pat = pat_cow.trim_matches('/');
    if !clean_pat.contains('*') {
        return clean_path == clean_pat
            || (clean_path.len() > clean_pat.len()
                && clean_path.as_bytes()[clean_pat.len()] == b'/'
                && clean_path.starts_with(clean_pat));
    }
    let path_segs: Vec<&str> = clean_path.split('/').filter(|s| !s.is_empty()).collect();
    let pat_segs: Vec<&str> = clean_pat.split('/').filter(|s| !s.is_empty()).collect();
    glob_segments_match(&path_segs, &pat_segs)
}

fn glob_segments_match(path: &[&str], pat: &[&str]) -> bool {
    if pat.is_empty() {
        return true;
    }
    if pat[0] == "**" {
        if pat.len() == 1 {
            return true;
        }
        for i in 0..=path.len() {
            if glob_segments_match(&path[i..], &pat[1..]) {
                return true;
            }
        }
        return false;
    }
    if path.is_empty() {
        return false;
    }
    if segment_wildcard_match(path[0], pat[0]) {
        glob_segments_match(&path[1..], &pat[1..])
    } else {
        false
    }
}

fn segment_wildcard_match(text: &str, pattern: &str) -> bool {
    // Zero-allocation ASCII byte fast path (99.9%+ of real workspace paths).
    if text.is_ascii() && pattern.is_ascii() {
        let t = text.as_bytes();
        let p = pattern.as_bytes();
        let (mut ti, mut pi) = (0usize, 0usize);
        let (mut star_idx, mut match_idx) = (None, 0usize);
        while ti < t.len() {
            if pi < p.len() && p[pi] == t[ti] {
                ti += 1;
                pi += 1;
            } else if pi < p.len() && p[pi] == b'*' {
                star_idx = Some(pi);
                match_idx = ti;
                pi += 1;
            } else if let Some(s) = star_idx {
                pi = s + 1;
                match_idx += 1;
                ti = match_idx;
            } else {
                return false;
            }
        }
        while pi < p.len() && p[pi] == b'*' {
            pi += 1;
        }
        return pi == p.len();
    }

    let t: Vec<char> = text.chars().collect();
    let p: Vec<char> = pattern.chars().collect();
    let (mut ti, mut pi) = (0usize, 0usize);
    let (mut star_idx, mut match_idx) = (None, 0usize);
    while ti < t.len() {
        if pi < p.len() && p[pi] == t[ti] {
            ti += 1;
            pi += 1;
        } else if pi < p.len() && p[pi] == '*' {
            star_idx = Some(pi);
            match_idx = ti;
            pi += 1;
        } else if let Some(s) = star_idx {
            pi = s + 1;
            match_idx += 1;
            ti = match_idx;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == '*' {
        pi += 1;
    }
    pi == p.len()
}

/// Zero-allocation barrel filename detector.
#[inline]
pub fn is_barrel_file_name(rel_path: &str) -> bool {
    let fname = rel_path.rsplit(['/', '\\']).next().unwrap_or(rel_path);
    let stem = fname.split('.').next().unwrap_or("");
    matches!(stem, "index" | "__init__" | "mod")
}

#[inline]
fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let h = haystack.as_bytes();
    let n = needle_lower.as_bytes();
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len())
        .any(|w| w.iter().zip(n).all(|(&a, &b)| a.to_ascii_lowercase() == b))
}

/// Zero-allocation test file path classifier.
pub fn is_test_file_path(rel_path: &str) -> bool {
    let mut last_seg = "";
    for seg in rel_path.split(['/', '\\']) {
        if seg.eq_ignore_ascii_case("tests")
            || seg.eq_ignore_ascii_case("test")
            || seg.eq_ignore_ascii_case("__tests__")
        {
            return true;
        }
        if !seg.is_empty() {
            last_seg = seg;
        }
    }
    contains_ascii_ci(last_seg, ".test.")
        || contains_ascii_ci(last_seg, ".tests.")
        || contains_ascii_ci(last_seg, ".spec.")
        || contains_ascii_ci(last_seg, "_test.")
        || contains_ascii_ci(last_seg, "_tests.")
        || contains_ascii_ci(last_seg, "_spec.")
}

/// Zero-allocation example/doc/bench path classifier.
#[inline]
pub fn is_example_or_doc_path(rel_path: &str) -> bool {
    let first = rel_path.split(['/', '\\']).next().unwrap_or("");
    matches!(first, "examples" | "workflows" | "spec" | "docs" | "benches")
        && rel_path.len() > first.len()
}

/// Zero-allocation entrypoint script path classifier.
#[inline]
pub fn is_entrypoint_script_path(rel_path: &str) -> bool {
    let first = rel_path.split(['/', '\\']).next().unwrap_or("");
    matches!(first, "bin" | "scripts") && rel_path.len() > first.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_relative_and_rust_imports() {
        let mut files = HashSet::new();
        files.insert("src/domain/models.rs".to_string());
        files.insert("src/domain/interfaces/mod.rs".to_string());
        files.insert("src/plumbing/math.ts".to_string());

        assert_eq!(
            resolve_workspace_import_target(
                "src/core/engine.rs",
                "crate::domain::models::Zone",
                &files
            ),
            Some("src/domain/models.rs".to_string())
        );
        assert_eq!(
            resolve_workspace_import_target(
                "src/core/engine.rs",
                "crate::domain::interfaces",
                &files
            ),
            Some("src/domain/interfaces/mod.rs".to_string())
        );
        assert_eq!(
            resolve_workspace_import_target("src/core/app.ts", "../plumbing/math.js", &files),
            Some("src/plumbing/math.ts".to_string())
        );
    }

    #[test]
    fn counts_parent_traversals() {
        assert_eq!(count_parent_traversals("../../../../foo"), 4);
        assert_eq!(count_parent_traversals("../../../foo"), 3);
        assert_eq!(count_parent_traversals("./local"), 0);
    }
}
