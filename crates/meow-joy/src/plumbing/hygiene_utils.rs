// [LAYER: PLUMBING]
//! Pure stateless workspace build-cache hygiene parsers, safety path guards, and Cargo artifact helpers.
//! Hard Invariant: 0% I/O, `#![forbid(unsafe_code)]`, zero imports from domain/core/infra/ui.

/// Primary prefix for atomic same-volume staging directories used during crash-safe sweeps.
pub const SWEEP_TRASH_PREFIX: &str = ".meow-sweep-trash-";
/// Legacy staging prefix from earlier HEAV3NS-MICRO sweeps, still recovered automatically.
pub const LEGACY_SWEEP_TRASH_PREFIX: &str = ".heav3ns-sweep-trash-";

/// Returns `true` if `name` is a crash-recovery staging directory left by an interrupted sweep.
pub fn is_sweep_trash_dir_name(name: &str) -> bool {
    (name.starts_with(SWEEP_TRASH_PREFIX) && name.len() > SWEEP_TRASH_PREFIX.len())
        || (name.starts_with(LEGACY_SWEEP_TRASH_PREFIX)
            && name.len() > LEGACY_SWEEP_TRASH_PREFIX.len())
}

/// Formats a byte count into a concise human-readable string (e.g., `27.0 GB`, `564 MB`, `3.4 MB`).
pub fn format_bytes_human(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.1} GB", b / GB)
    } else if b >= 100.0 * MB {
        format!("{:.0} MB", b / MB)
    } else if b >= MB {
        format!("{:.1} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Returns `true` if `name` is a well-known ephemeral build/compiler/tooling cache directory.
pub fn is_known_cache_dir_name(name: &str) -> bool {
    matches!(
        name,
        "target"
            | ".build"
            | "dist"
            | "build"
            | ".next"
            | ".nuxt"
            | ".svelte-kit"
            | ".turbo"
            | ".parcel-cache"
            | ".vite"
            | ".astro"
            | ".wrangler"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | ".gradle"
            | ".cache"
    )
}

/// Returns `true` if `name` is a well-known ephemeral incremental cache or OS metadata file.
pub fn is_known_cache_file_name(name: &str) -> bool {
    matches!(name, ".DS_Store" | "Thumbs.db")
        || name.ends_with(".tsbuildinfo")
        || name.ends_with(".hprof")
}

/// Returns `true` if `name` is a large dependency or local dev state directory kept by default.
pub fn is_protected_dev_dir_name(name: &str) -> bool {
    matches!(
        name,
        "node_modules" | ".venv" | "venv" | ".galxai-local" | ".local-state" | ".direnv"
    )
}

/// Sibling marker files required to prove a generic directory name (like `target` or `dist`)
/// is genuinely a tool-generated build cache rather than user source code.
pub fn required_project_markers_for_cache_dir(dir_name: &str) -> &'static [&'static str] {
    match dir_name {
        "target" => &["Cargo.toml"],
        ".build" => &["Package.swift"],
        "dist" | "build" | ".next" | ".nuxt" | ".svelte-kit" | ".vite" | ".turbo"
        | ".parcel-cache" | ".astro" => &[
            "package.json",
            "tsconfig.json",
            "vite.config.ts",
            "vite.config.js",
            "vite.config.mjs",
            "next.config.js",
            "next.config.mjs",
            "next.config.ts",
            "astro.config.mjs",
            "astro.config.ts",
            "svelte.config.js",
            "nuxt.config.ts",
        ],
        ".wrangler" => &[
            "wrangler.toml",
            "wrangler.jsonc",
            "wrangler.json",
            "package.json",
        ],
        ".gradle" => &[
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ],
        _ => &[],
    }
}

/// Validates that a relative path candidate is strictly confined inside a workspace and never
/// targets repository metadata, source trees, or parent traversal segments.
/// Zero-allocation byte/segment scanner safe for tight directory-walk hot loops.
pub fn is_safe_relative_sweep_path(rel: &str) -> bool {
    let trimmed = rel.trim();
    let bytes = trimmed.as_bytes();
    if bytes.is_empty()
        || bytes[0] == b'/'
        || bytes[0] == b'\\'
        || bytes.contains(&0)
        || trimmed == "."
        || trimmed == ".."
    {
        return false;
    }
    let mut first: Option<&str> = None;
    let mut seg_count = 0usize;
    for seg in trimmed.split(['/', '\\']) {
        if seg.is_empty() {
            continue;
        }
        if seg == "." || seg == ".." || seg == ".git" {
            return false;
        }
        if first.is_none() {
            first = Some(seg);
        }
        seg_count += 1;
    }
    let Some(first) = first else {
        return false;
    };
    if matches!(
        first,
        ".git"
            | ".heav3ns"
            | ".meow-joy"
            | ".agents"
            | ".env"
            | ".github"
            | ".meow-cache"
            | ".meow-state"
    ) {
        return false;
    }
    if seg_count == 1 && matches!(first, "src" | "docs" | "native" | "tests" | "bin") {
        return false;
    }
    true
}

/// Parses POSIX `df -Pk <path>` output into `(available_bytes, total_bytes)`.
pub fn parse_df_pk_output(stdout: &str) -> Option<(u64, u64)> {
    let data_line = stdout
        .lines()
        .skip(1)
        .map(str::trim)
        .find(|line| !line.is_empty())?;
    let cols: Vec<&str> = data_line.split_whitespace().collect();
    let pct_idx = cols.iter().rposition(|tok| tok.ends_with('%'))?;
    if pct_idx < 3 {
        return None;
    }
    let avail_kb = cols[pct_idx - 1].parse::<u64>().ok()?;
    let total_kb = cols[pct_idx - 3].parse::<u64>().ok()?;
    Some((avail_kb.saturating_mul(1024), total_kb.saturating_mul(1024)))
}

/// Classifies filesystem disk pressure into `"critical"`, `"high"`, `"elevated"`, or `"healthy"`.
pub fn classify_disk_pressure_slug(
    free_bytes: u64,
    total_bytes: u64,
    low_disk_free_bytes: u64,
) -> &'static str {
    if total_bytes == 0 {
        return "healthy";
    }
    const TWO_GIB: u64 = 2 * 1024 * 1024 * 1024;
    let free_pct_x100 = ((free_bytes as u128) * 10_000 / (total_bytes as u128)) as u64;
    if free_bytes < TWO_GIB || free_pct_x100 < 200 {
        "critical"
    } else if free_bytes < low_disk_free_bytes || free_pct_x100 < 500 {
        "high"
    } else if free_bytes < low_disk_free_bytes.saturating_mul(2) || free_pct_x100 < 1_000 {
        "elevated"
    } else {
        "healthy"
    }
}

/// Pure schedule check determining whether a scheduled hygiene sweep is due.
pub fn is_schedule_interval_elapsed(
    last_sweep_at_ms: u64,
    now_ms: u64,
    interval_secs: u64,
    cooldown_until_ms: u64,
) -> bool {
    if cooldown_until_ms > now_ms {
        return false;
    }
    if last_sweep_at_ms == 0 {
        return true;
    }
    let interval_ms = interval_secs.saturating_mul(1_000);
    now_ms.saturating_sub(last_sweep_at_ms) >= interval_ms
}

/// Parses POSIX `du -sk <dir>` output (`<kilobytes>\t<path>`) into exact allocated bytes.
pub fn parse_du_sk_output(stdout: &str) -> Option<u64> {
    let first_line = stdout.lines().map(str::trim).find(|l| !l.is_empty())?;
    let kb_tok = first_line.split_whitespace().next()?;
    let kb = kb_tok.parse::<u64>().ok()?;
    Some(kb.saturating_mul(1024))
}

/// Parses `lsof -a -p <pid> -d cwd -Fn` output and extracts the `n<path>` working directory.
pub fn parse_lsof_cwd_output(stdout: &str) -> Option<String> {
    stdout
        .lines()
        .find_map(|line| line.strip_prefix('n'))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(String::from)
}

/// Zero-allocation parser for batched `lsof -a -p pid1,pid2,... -d cwd -Fn` output.
/// Pairs each `p<pid>` header with its subsequent `n<cwd>` path record.
pub fn parse_lsof_batched_cwds(stdout: &str) -> Vec<(&str, &str)> {
    let mut out = Vec::new();
    let mut current_pid: Option<&str> = None;
    for line in stdout.lines() {
        if let Some(pid) = line.strip_prefix('p') {
            let trimmed = pid.trim();
            current_pid = if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            };
        } else if let Some(cwd) = line.strip_prefix('n') {
            let trimmed = cwd.trim();
            if let (Some(pid), false) = (current_pid, trimmed.is_empty()) {
                out.push((pid, trimmed));
            }
        }
    }
    out
}

/// Computes deterministic capped exponential backoff in milliseconds for consecutive failures.
pub fn compute_failure_backoff_ms(
    consecutive_failures: u32,
    base_backoff_ms: u64,
    max_backoff_ms: u64,
) -> u64 {
    if consecutive_failures == 0 {
        return 0;
    }
    let shift = consecutive_failures.saturating_sub(1).min(8);
    let mult = 1u64.checked_shl(shift).unwrap_or(256);
    base_backoff_ms.saturating_mul(mult).min(max_backoff_ms)
}

/// Extracts the embedded `staged_at_ms` timestamp from an external staged trash directory name
/// formatted as `<ws_hash>-<pid>-<staged_at_ms>-<seq>`.
/// Immune to POSIX `rename()` preserving the source directory's old mtime!
pub fn parse_staged_trash_timestamp_ms(name: &str) -> Option<u64> {
    let mut parts = name.rsplitn(4, '-');
    let _seq = parts.next()?.parse::<u64>().ok()?;
    let staged_ms = parts.next()?.parse::<u64>().ok()?;
    let _pid = parts.next()?.parse::<u32>().ok()?;
    let ws_hash = parts.next()?;
    if ws_hash.is_empty() {
        return None;
    }
    Some(staged_ms)
}

/// Returns `true` when `path` looks like an OS ephemeral temporary directory (e.g. `/tmp`,
/// `/private/tmp`, `/var/folders/.../T/`, or Windows `\AppData\Local\Temp\`).
pub fn is_ephemeral_temp_workspace_path(path: &str) -> bool {
    let trimmed = path.trim();
    trimmed.starts_with("/tmp/")
        || trimmed == "/tmp"
        || trimmed.starts_with("/private/tmp/")
        || trimmed == "/private/tmp"
        || trimmed.starts_with("/var/folders/")
        || trimmed.starts_with("/private/var/folders/")
        || trimmed.contains("/T/.tmp")
        || trimmed.contains("\\AppData\\Local\\Temp\\")
}

/// Parses a Cargo hashed artifact filename inside `target/*/deps/` into `(crate_stem, extension_key)`.
pub fn parse_rust_hashed_artifact_stem(file_name: &str) -> Option<(String, String)> {
    let (base, ext) = match file_name.rfind('.') {
        Some(dot) if dot > 0 => (&file_name[..dot], &file_name[dot + 1..]),
        _ => (file_name, ""),
    };
    let dash = base.rfind('-')?;
    let stem = &base[..dash];
    let hash = &base[dash + 1..];
    if stem.is_empty() || hash.len() != 16 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    Some((stem.to_string(), ext.to_string()))
}

/// Extracts the 16-char Cargo hash suffix from `<stem>-<16hex>[.<ext>]`.
pub fn extract_cargo_hash_suffix(file_name: &str) -> Option<&str> {
    let base = match file_name.rfind('.') {
        Some(dot) if dot > 0 => &file_name[..dot],
        _ => file_name,
    };
    let dash = base.rfind('-')?;
    let hash = &base[dash + 1..];
    if hash.len() == 16 && hash.chars().all(|c| c.is_ascii_hexdigit()) {
        Some(hash)
    } else {
        None
    }
}

/// Parses the 16-hex-char Cargo hash suffix directly into a `u64` with zero heap allocation.
#[inline]
pub fn parse_cargo_hash_u64(file_name: &str) -> Option<u64> {
    let hex = extract_cargo_hash_suffix(file_name)?;
    u64::from_str_radix(hex, 16).ok()
}

/// Normalizes and validates a relative path for `protected_paths` matching.
pub fn normalize_protected_rel_path(raw: &str) -> Option<String> {
    let cleaned = raw
        .trim()
        .replace('\\', "/")
        .trim_start_matches("./")
        .trim_matches('/')
        .to_string();
    if cleaned.is_empty()
        || cleaned.contains("..")
        || cleaned.starts_with('/')
        || cleaned.contains('\0')
    {
        return None;
    }
    Some(cleaned)
}

#[inline]
fn rel_matches_protected_clean(norm: &str, clean_p: &str) -> bool {
    if norm == clean_p {
        return true;
    }
    norm.len() > clean_p.len()
        && norm.as_bytes()[clean_p.len()] == b'/'
        && norm.starts_with(clean_p)
}

/// Returns `true` if `rel_path` matches or lies inside any configured `protected_paths` entry.
/// Zero-allocation fast path when `rel_path` and `protected_paths` use normalized `/` separators.
pub fn is_path_protected(rel_path: &str, protected_paths: &[String]) -> bool {
    if protected_paths.is_empty() {
        return false;
    }
    let trimmed = rel_path.trim();
    let owned;
    let norm = if trimmed.contains('\\') {
        owned = trimmed.replace('\\', "/");
        owned.trim_start_matches("./").trim_matches('/')
    } else {
        trimmed.trim_start_matches("./").trim_matches('/')
    };
    if norm.is_empty() {
        return false;
    }
    protected_paths.iter().any(|p| {
        if !p.contains('\\')
            && !p.starts_with("./")
            && !p.starts_with('/')
            && !p.ends_with('/')
            && !p.contains("..")
            && !p.contains('\0')
            && !p.is_empty()
            && p.trim() == p
        {
            rel_matches_protected_clean(norm, p)
        } else {
            let Some(clean_p) = normalize_protected_rel_path(p) else {
                return false;
            };
            rel_matches_protected_clean(norm, &clean_p)
        }
    })
}
