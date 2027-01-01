// [LAYER: PLUMBING]
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// True Git `racy-git.txt` predicate: returns `true` iff a timestamp `modified` observed at wall time
/// `now` cannot safely distinguish same-tick overwrites without content hashing.
/// - Sub-second nanosecond timestamps (APFS/ext4/xfs, `subsec_nanos() != 0`) distinguish rapid writes.
/// - Coarse 1-second timestamps (`subsec_nanos() == 0`) are racy when `now - modified < 2s` (or clock skew).
/// - Missing timestamps (`None`) always fail closed (`true`).
#[inline]
pub fn is_mtime_racy_at(modified: Option<SystemTime>, now: SystemTime) -> bool {
    let Some(m) = modified else {
        return true;
    };
    let Ok(dur) = m.duration_since(UNIX_EPOCH) else {
        return true;
    };
    if dur.subsec_nanos() != 0 {
        return false;
    }
    now.duration_since(m)
        .map(|age| age < Duration::from_secs(2))
        .unwrap_or(true)
}

/// Comprehensive, zero-I/O ignore predicate for workspace directory traversals
/// (search, grep, tree, symbol indexing, file maps, workspace revision, and CAS snapshots).
/// Prevents agent tools from ever descending into multi-GB build caches, dependency trees,
/// local dev state stores, or atomic sweep-trash staging directories.
pub fn is_ignored_workspace_dir(name: &str) -> bool {
    if crate::plumbing::hygiene_utils::is_sweep_trash_dir_name(name) {
        return true;
    }
    matches!(
        name,
        ".git"
            | ".meow-cache"
            | ".meow-state"
            | "node_modules"
            | "target"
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
            | ".galxai-local"
            | ".local-state"
            | "__pycache__"
            | ".pytest_cache"
            | ".mypy_cache"
            | ".ruff_cache"
            | ".tox"
            | ".venv"
            | "venv"
            | ".gradle"
            | ".cache"
            | ".direnv"
            | "vendor"
            | "coverage"
    )
}

/// Fast extension-based binary file classifier so grep and symbol scans never allocate
/// megabytes of RAM reading compiled artifacts, archives, databases, or media blobs.
pub fn is_likely_binary_extension(file_name: &str) -> bool {
    let Some((_, raw_ext)) = file_name.rsplit_once('.') else {
        return false;
    };
    let raw_bytes = raw_ext.as_bytes();
    if raw_bytes.is_empty() || raw_bytes.len() > 16 {
        return false;
    }
    let mut stack_buf = [0u8; 16];
    for (dst, &b) in stack_buf.iter_mut().zip(raw_bytes.iter()) {
        *dst = b.to_ascii_lowercase();
    }
    let ext = match std::str::from_utf8(&stack_buf[..raw_bytes.len()]) {
        Ok(s) => s,
        Err(_) => return false,
    };
    matches!(
        ext,
        "rlib"
            | "rmeta"
            | "o"
            | "a"
            | "so"
            | "dylib"
            | "dll"
            | "exe"
            | "wasm"
            | "pyc"
            | "pyo"
            | "class"
            | "jar"
            | "png"
            | "jpg"
            | "jpeg"
            | "gif"
            | "webp"
            | "bmp"
            | "ico"
            | "icns"
            | "pdf"
            | "zip"
            | "tar"
            | "gz"
            | "bz2"
            | "xz"
            | "zst"
            | "7z"
            | "rar"
            | "mp3"
            | "mp4"
            | "mov"
            | "avi"
            | "wav"
            | "flac"
            | "ttf"
            | "otf"
            | "woff"
            | "woff2"
            | "sqlite"
            | "sqlite3"
            | "db"
            | "db-wal"
            | "db-shm"
            | "pack"
            | "idx"
            | "bin"
            | "dat"
            | "hprof"
            | "parquet"
            | "arrow"
            | "onnx"
            | "safetensors"
            | "gguf"
    )
}

/// O(1) NUL-byte content sniffer over a file header prefix (typically 512 bytes) to skip
/// extensionless binary executables or corrupted blobs before reading full file contents.
pub fn buffer_looks_binary(prefix: &[u8]) -> bool {
    let check_len = prefix.len().min(512);
    prefix[..check_len].contains(&0)
}

/// Strict, deterministic I/O budget preventing unbounded directory traversals, runaway
/// grep reads, and OOM crashes on massive or pathological workspaces.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TraversalBudget {
    pub max_entries: usize,
    pub max_files_read: usize,
    pub max_bytes_read: u64,
    pub visited_entries: usize,
    pub files_read: usize,
    pub bytes_read: u64,
    pub exhausted: bool,
}

impl TraversalBudget {
    pub const fn new(max_entries: usize, max_files_read: usize, max_bytes_read: u64) -> Self {
        Self {
            max_entries,
            max_files_read,
            max_bytes_read,
            visited_entries: 0,
            files_read: 0,
            bytes_read: 0,
            exhausted: false,
        }
    }

    pub const fn for_grep() -> Self {
        Self::new(25_000, 2_500, 64 * 1024 * 1024)
    }

    pub const fn for_find() -> Self {
        Self::new(25_000, 0, 0)
    }

    pub const fn for_source_collect() -> Self {
        Self::new(20_000, 1_500, 64 * 1024 * 1024)
    }

    pub const fn for_file_map() -> Self {
        Self::new(15_000, 0, 0)
    }

    #[inline]
    pub fn try_visit_entry(&mut self) -> bool {
        if self.exhausted || self.visited_entries >= self.max_entries {
            self.exhausted = true;
            return false;
        }
        self.visited_entries += 1;
        true
    }

    #[inline]
    pub fn try_read_file(&mut self, byte_len: u64) -> bool {
        if self.exhausted {
            return false;
        }
        if self.max_files_read > 0 && self.files_read >= self.max_files_read {
            self.exhausted = true;
            return false;
        }
        if self.max_bytes_read > 0 && self.bytes_read.saturating_add(byte_len) > self.max_bytes_read
        {
            self.exhausted = true;
            return false;
        }
        self.files_read += 1;
        self.bytes_read = self.bytes_read.saturating_add(byte_len);
        true
    }

    #[inline]
    pub const fn is_exhausted(&self) -> bool {
        self.exhausted
    }
}

/// Parses `.gitignore` content into simple directory exclusions (`dir_names`, `rel_prefixes`)
/// AND explicit negation overrides (`negated_names`, `negated_prefixes`) so `!important/`
/// directives are strictly respected.
pub fn parse_gitignore_dir_rules(
    content: &str,
) -> (Vec<String>, Vec<String>, Vec<String>, Vec<String>) {
    let mut dir_names = Vec::new();
    let mut rel_prefixes = Vec::new();
    let mut negated_names = Vec::new();
    let mut negated_prefixes = Vec::new();
    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty()
            || line.starts_with('#')
            || line.contains('*')
            || line.contains('?')
            || line.contains('[')
        {
            continue;
        }
        let (is_negated, body) = match line.strip_prefix('!') {
            Some(rest) => (true, rest.trim()),
            None => (false, line),
        };
        let anchored = body.starts_with('/');
        let is_dir_only = body.ends_with('/');
        let cleaned = body.trim_matches('/').trim_start_matches("./");
        if cleaned.is_empty() || cleaned.contains("..") {
            continue;
        }
        if is_negated {
            if cleaned.contains('/') || anchored {
                negated_prefixes.push(cleaned.to_string());
            } else {
                negated_names.push(cleaned.to_string());
            }
        } else if cleaned.contains('/') || anchored {
            if is_dir_only || anchored {
                rel_prefixes.push(cleaned.to_string());
            }
        } else if is_dir_only {
            dir_names.push(cleaned.to_string());
        }
    }
    for v in [
        &mut dir_names,
        &mut rel_prefixes,
        &mut negated_names,
        &mut negated_prefixes,
    ] {
        v.sort();
        v.dedup();
    }
    (dir_names, rel_prefixes, negated_names, negated_prefixes)
}

/// Convenience wrapper returning `(dir_names, rel_prefixes)` for simple callers.
pub fn parse_gitignore_dir_patterns(content: &str) -> (Vec<String>, Vec<String>) {
    let (d, p, neg_d, neg_p) = parse_gitignore_dir_rules(content);
    let filtered_d = d.into_iter().filter(|x| !neg_d.contains(x)).collect();
    let filtered_p = p.into_iter().filter(|x| !neg_p.contains(x)).collect();
    (filtered_d, filtered_p)
}

#[inline]
fn rel_matches_dir_prefix(clean_rel: &str, prefix: &str) -> bool {
    clean_rel == prefix
        || (clean_rel.len() > prefix.len()
            && clean_rel.as_bytes()[prefix.len()] == b'/'
            && clean_rel.starts_with(prefix))
}

/// Returns `true` if a directory `(name, rel_path)` matches parsed `.gitignore` directory rules
/// and is NOT exempted by a `!negation` rule. Zero-allocation hot-path matcher.
pub fn matches_gitignore_dir_with_negations(
    name: &str,
    rel_path: &str,
    dir_names: &[String],
    rel_prefixes: &[String],
    negated_names: &[String],
    negated_prefixes: &[String],
) -> bool {
    let clean_rel = rel_path.trim_matches('/');
    if negated_names.iter().any(|n| n == name)
        || negated_prefixes
            .iter()
            .any(|p| rel_matches_dir_prefix(clean_rel, p))
    {
        return false;
    }
    if dir_names.iter().any(|d| d == name) {
        return true;
    }
    rel_prefixes
        .iter()
        .any(|p| rel_matches_dir_prefix(clean_rel, p))
}

/// Returns `true` if a directory `(name, rel_path)` matches parsed `.gitignore` directory rules.
pub fn matches_gitignore_dir(
    name: &str,
    rel_path: &str,
    dir_names: &[String],
    rel_prefixes: &[String],
) -> bool {
    matches_gitignore_dir_with_negations(name, rel_path, dir_names, rel_prefixes, &[], &[])
}

/// Computes a deterministic whitespace-normalized semantic FNV-1a-32 fingerprint over UTF-8 text
/// (trimming per-line leading/trailing whitespace and ignoring blank lines) so cyclic rewrite
/// detection catches `A -> B -> A' -> B'` oscillations even when indentation or trailing spaces jitter.
pub fn semantic_text_fingerprint(bytes: &[u8]) -> u32 {
    const FNV_OFFSET: u32 = 0x811c_9dc5;
    const FNV_PRIME: u32 = 0x0100_0193;
    let mut hash = FNV_OFFSET;
    let Ok(text) = std::str::from_utf8(bytes) else {
        for &b in bytes {
            hash ^= b as u32;
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        return hash;
    };
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        for &b in trimmed.as_bytes() {
            hash ^= b as u32;
            hash = hash.wrapping_mul(FNV_PRIME);
        }
        hash ^= b'\n' as u32;
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    hash
}

/// Locates the closest matching line window (±4 lines) in `original` for a failed patch `target`
/// so edit tools can return actionable line-numbered context instead of forcing blind re-read spirals.
pub fn find_closest_patch_anchor(original: &str, target: &str) -> Option<String> {
    let target_lines: Vec<&str> = target
        .lines()
        .map(str::trim)
        .filter(|l| l.len() >= 4)
        .take(8)
        .collect();
    if target_lines.is_empty() {
        return None;
    }
    let orig_lines: Vec<&str> = original.lines().collect();
    if orig_lines.is_empty() || orig_lines.len() > 25_000 {
        return None;
    }

    let mut best_line: Option<usize> = None;
    let mut best_score = 0usize;
    for (idx, line) in orig_lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.len() < 4 {
            continue;
        }
        let mut score = 0usize;
        for tl in &target_lines {
            if trimmed == *tl {
                score += 6;
            } else if trimmed.contains(*tl) || tl.contains(trimmed) {
                score += 3;
            }
        }
        if score > best_score {
            best_score = score;
            best_line = Some(idx);
        }
    }

    let anchor = best_line.filter(|_| best_score >= 3)?;
    let start = anchor.saturating_sub(4);
    let end = (anchor + 5).min(orig_lines.len());
    let mut snippet = Vec::with_capacity(end - start);
    for (offset, line) in orig_lines[start..end].iter().enumerate() {
        let line_no = start + offset + 1;
        let clamped = if line.len() > 160 {
            let mut cut = 160;
            while cut > 0 && !line.is_char_boundary(cut) {
                cut -= 1;
            }
            &line[..cut]
        } else {
            line
        };
        snippet.push(format!("{line_no:>5} | {clamped}"));
    }
    Some(format!(
        "Closest match near line {}:\n{}",
        anchor + 1,
        snippet.join("\n")
    ))
}
