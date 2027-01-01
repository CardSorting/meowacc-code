// [LAYER: PLUMBING]
//! Pure stateless `.gitignore` directory-pruning helper for fast bounded workspace CAS scans.
//! Extracts concrete top-level and leaf directory ignores so massive gitignored asset/build trees
//! (e.g., `staging/`, `android/build/`, `dist/`, `.wrangler/`) never stall pre-turn snapshots.

/// Parses a root `.gitignore` body into normalized directory-ignore tokens.
/// Returns two lists:
/// - `dir_names`: single-segment directory names ignored anywhere in the tree (e.g., `"staging"`, `"build"`).
/// - `anchored_prefixes`: root-anchored relative prefixes (e.g., `"staging/assets"`, `"web/dist"`).
///
/// Conservative by design: ignores comments, negations (`!`), and wildcard patterns (`*`, `?`, `[`)
/// so CAS never accidentally skips tracked source files when complex glob rules exist.
pub fn parse_gitignore_ignored_dirs(content: &str) -> (Vec<String>, Vec<String>) {
    let mut dir_names = Vec::new();
    let mut anchored_prefixes = Vec::new();
    let mut negated: Vec<String> = Vec::new();

    for raw in content.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix('!') {
            let norm = rest.trim().trim_start_matches('/').trim_end_matches('/');
            if !norm.is_empty() {
                negated.push(norm.to_string());
            }
            continue;
        }
        // Skip wildcard/character-class globs so we only prune deterministic literal directories.
        if trimmed.contains('*') || trimmed.contains('?') || trimmed.contains('[') {
            continue;
        }
        let anchored = trimmed.starts_with('/');
        let trailing_slash = trimmed.ends_with('/');
        let norm = trimmed.trim_start_matches('/').trim_end_matches('/');
        if norm.is_empty() || norm == "." || norm == ".." {
            continue;
        }
        // Only prune entries that clearly denote directories (trailing `/`) or multi-segment paths
        // without file extensions (e.g. `staging/assets`), never matching regular source files.
        if norm.contains('/') {
            if (trailing_slash || !looks_like_file_extension(norm))
                && !anchored_prefixes.iter().any(|p| p == norm) {
                    anchored_prefixes.push(norm.to_string());
                }
        } else if trailing_slash && !anchored {
            if !dir_names.iter().any(|d| d == norm) {
                dir_names.push(norm.to_string());
            }
        } else if trailing_slash && anchored
            && !anchored_prefixes.iter().any(|p| p == norm) {
                anchored_prefixes.push(norm.to_string());
            }
    }

    // Remove any rule explicitly negated later in the `.gitignore` file.
    if !negated.is_empty() {
        dir_names.retain(|d| !negated.iter().any(|n| n == d || n.starts_with(&format!("{d}/"))));
        anchored_prefixes.retain(|p| {
            !negated
                .iter()
                .any(|n| n == p || n.starts_with(&format!("{p}/")) || p.starts_with(&format!("{n}/")))
        });
    }

    (dir_names, anchored_prefixes)
}

fn looks_like_file_extension(path: &str) -> bool {
    let leaf = path.rsplit('/').next().unwrap_or(path);
    match leaf.rsplit_once('.') {
        Some((stem, ext)) => !stem.is_empty() && !ext.is_empty() && ext.len() <= 8,
        None => false,
    }
}

/// Returns true if a directory name matches a parsed `.gitignore` directory rule.
/// Also checks root-anchored single-segment directory rules (safe when pruning large top-level dirs).
pub fn is_gitignore_pruned_dir(name: &str, dir_names: &[String], anchored_prefixes: &[String]) -> bool {
    if dir_names.iter().any(|d| d == name) {
        return true;
    }
    anchored_prefixes.iter().any(|p| p == name)
}

/// Returns true if a workspace-relative file path falls under any root-anchored `.gitignore` prefix.
pub fn is_gitignore_pruned_rel_path(rel_path: &str, anchored_prefixes: &[String]) -> bool {
    let clean = rel_path.trim_start_matches('/');
    anchored_prefixes
        .iter()
        .any(|p| clean == p || clean.starts_with(&format!("{p}/")))
}

#[cfg(test)]
mod tests {
    use super::{is_gitignore_pruned_dir, is_gitignore_pruned_rel_path, parse_gitignore_ignored_dirs};

    #[test]
    fn parses_directory_and_anchored_rules_conservatively() {
        let gi = r#"
# Compiled game assets
staging/
/web/dist/
staging/assets
*.glb
!keep/
keep/
foo.log
"#;
        let (dirs, prefixes) = parse_gitignore_ignored_dirs(gi);
        assert!(dirs.contains(&"staging".to_string()));
        assert!(!dirs.contains(&"keep".to_string()));
        assert!(prefixes.contains(&"web/dist".to_string()));
        assert!(prefixes.contains(&"staging/assets".to_string()));
        assert!(!prefixes.iter().any(|p| p.contains("foo.log")));
        assert!(is_gitignore_pruned_dir("staging", &dirs, &prefixes));
        assert!(is_gitignore_pruned_rel_path("web/dist/app.js", &prefixes));
        assert!(!is_gitignore_pruned_rel_path("src/main.rs", &prefixes));
    }
}
