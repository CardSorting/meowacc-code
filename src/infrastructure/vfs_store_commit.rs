// [LAYER: INFRASTRUCTURE]
use crate::domain::interfaces::{ISessionPersistence, IWorkspacePromptProbe};
use crate::domain::types::skill_types::WorkspacePromptFacts;
use crate::plumbing::secret_redactor::{DeterministicSecretRedactor, SafetyPolicy};
use crate::plumbing::text_tokens::truncate_text_to_token_budget;
use crate::plumbing::vision_and_dom::sanitize_trojan_unicode;
use meow_joy::infrastructure::sharded_cache::{
    DEFAULT_SHARD_COUNT, ShardedLruCache, SingleFlightGroup,
};
use meow_joy::infrastructure::state_io::write_bytes_atomic_with_backup;
use meow_joy::plumbing::jsonb::{decode_glxb_blob, encode_glxb_blob, is_jsonb_magic};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

/// Filesystem adapter implementing [`ISessionPersistence`].
#[derive(Debug, Clone, Default)]
pub struct FileSessionPersistence;

impl ISessionPersistence for FileSessionPersistence {
    fn save_jsonl(&self, path: &Path, payload: &str) -> Result<bool, String> {
        if fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err("Refusing symlink session persistence target".to_string());
        }
        // Sovereign GLXB v3 winner-take-all zlib + FNV-32 integrity-checked envelope + `.bak` shadow backup
        let (encoded, _) = encode_glxb_blob(payload.as_bytes())?;
        write_bytes_atomic_with_backup(path, &encoded, true)?;
        Ok(true)
    }

    fn load_jsonl(&self, path: &Path) -> Result<String, String> {
        use std::io::Read;
        const MAX_SESSION_JSONL_BYTES: u64 = 32 * 1024 * 1024;
        if fs::symlink_metadata(path)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err("Refusing symlink session persistence source".to_string());
        }
        let read_bounded = |p: &Path| -> Result<Vec<u8>, String> {
            let file = fs::File::open(p).map_err(|e| e.to_string())?;
            let mut buf = Vec::new();
            file.take(MAX_SESSION_JSONL_BYTES + 1)
                .read_to_end(&mut buf)
                .map_err(|e| e.to_string())?;
            if buf.len() as u64 > MAX_SESSION_JSONL_BYTES {
                return Err("Session persistence file exceeds 32 MiB cap".to_string());
            }
            Ok(buf)
        };
        let decode_payload = |buf: Vec<u8>| -> Result<String, String> {
            if is_jsonb_magic(&buf) {
                let raw = decode_glxb_blob(&buf)?;
                String::from_utf8(raw).map_err(|e| e.to_string())
            } else {
                String::from_utf8(buf).map_err(|e| e.to_string())
            }
        };
        let buf = read_bounded(path)?;
        match decode_payload(buf) {
            Ok(text) => Ok(text),
            Err(primary_err) => {
                // Automatic `.bak` shadow recovery if primary file suffered header OR payload corruption
                let bak = PathBuf::from(format!("{}.bak", path.display()));
                let bak_is_symlink = fs::symlink_metadata(&bak)
                    .map(|m| m.file_type().is_symlink())
                    .unwrap_or(false);
                if !bak_is_symlink {
                    if let Ok(bak_buf) = read_bounded(&bak) {
                        if let Ok(recovered) = decode_payload(bak_buf) {
                            return Ok(recovered);
                        }
                    }
                }
                Err(primary_err)
            }
        }
    }
}

/// Fast, 16-shard LRU + N->1 Single-Flight workspace manifest, Joyzoning topology, and governance
/// rule probe implementing [`IWorkspacePromptProbe`].
#[derive(Debug, Clone, Default)]
pub struct WorkspacePromptProbe;

impl WorkspacePromptProbe {
    pub fn probe_cached(workspace_root: &Path) -> WorkspacePromptFacts {
        static CACHE: OnceLock<ShardedLruCache<(u64, WorkspacePromptFacts)>> = OnceLock::new();
        static FLIGHT: OnceLock<SingleFlightGroup<WorkspacePromptFacts>> = OnceLock::new();
        let cache = CACHE.get_or_init(|| {
            ShardedLruCache::new(DEFAULT_SHARD_COUNT, 128, 8 * 1024 * 1024)
        });
        let flight = FLIGHT.get_or_init(|| {
            SingleFlightGroup::new(DEFAULT_SHARD_COUNT, 64, Duration::from_secs(10))
        });
        let stamp = Self::metadata_stamp(workspace_root);
        let key = workspace_root.to_string_lossy().into_owned();
        if let Some((cached_stamp, facts)) = cache.get(&key) {
            if cached_stamp == stamp {
                return facts;
            }
        }
        let flight_key = format!("{key}:{stamp}");
        flight
            .execute(&flight_key, || {
                let fresh = Self.probe_workspace(workspace_root);
                let approx = 1024 + fresh.workspace_files.len() * 64;
                cache.insert(key.clone(), (stamp, fresh.clone()), approx);
                Ok(fresh)
            })
            .unwrap_or_else(|_| Self.probe_workspace(workspace_root))
    }

    fn metadata_stamp(workspace_root: &Path) -> u64 {
        let watched = [
            "Cargo.toml",
            "package.json",
            "pyproject.toml",
            "Package.swift",
            "native/Package.swift",
            "go.mod",
            "tsconfig.json",
            "Makefile",
            "joyzoning.json",
            "stability.config.json",
            "spider.spec.json",
            ".joy",
            "SOUL.md",
            ".cursorrules",
            "CLAUDE.md",
            ".clinerules",
            ".windsurfrules",
        ];
        let mut acc = 1469598103934665603u64;
        for rel in &watched {
            acc = acc.wrapping_mul(1099511628211);
            if let Ok(meta) = fs::metadata(workspace_root.join(rel)) {
                acc ^= meta.len().wrapping_add(1);
                if let Ok(modified) = meta.modified() {
                    if let Ok(dur) = modified.duration_since(std::time::UNIX_EPOCH) {
                        acc ^= dur.as_nanos() as u64;
                    }
                }
            }
        }
        acc
    }

    fn read_sanitized_governance(
        workspace_root: &Path,
    ) -> (Option<String>, Vec<String>, Vec<String>) {
        let candidates = [
            "SOUL.md",
            ".cursorrules",
            "CLAUDE.md",
            ".clinerules",
            ".windsurfrules",
        ];
        let mut collected = Vec::new();
        let mut sources = Vec::new();
        let mut warnings = Vec::new();
        for name in &candidates {
            let p = workspace_root.join(name);
            if fs::symlink_metadata(&p)
                .map(|m| m.file_type().is_symlink())
                .unwrap_or(true)
            {
                continue;
            }
            let Ok(raw) =
                crate::infrastructure::search_tools::read_text_file_bounded(&p, 256 * 1024)
            else {
                continue;
            };
            let clean = sanitize_trojan_unicode(&raw);
            let threats = SafetyPolicy::scan_for_threats(&clean, "context");
            if !threats.is_empty() {
                warnings.push(format!("{name} (quarantined: {})", threats.join(", ")));
                continue;
            }
            let redacted = DeterministicSecretRedactor::redact(&clean);
            let filtered: Vec<&str> = redacted
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty() && !l.starts_with("<!--"))
                .take(18)
                .collect();
            if !filtered.is_empty() {
                sources.push((*name).to_string());
                collected.push(format!("[{name}]\n{}", filtered.join("\n")));
            }
        }
        let digest = if collected.is_empty() {
            None
        } else {
            Some(truncate_text_to_token_budget(&collected.join("\n"), 240))
        };
        (digest, sources, warnings)
    }
}

impl IWorkspacePromptProbe for WorkspacePromptProbe {
    fn probe_workspace(&self, workspace_root: &Path) -> WorkspacePromptFacts {
        let manifests: Vec<String> = [
            "Cargo.toml",
            "Package.swift",
            "native/Package.swift",
            "package.json",
            "pyproject.toml",
            "go.mod",
            "tsconfig.json",
            "Makefile",
        ]
        .iter()
        .filter(|rel| workspace_root.join(rel).is_file())
        .map(|rel| (*rel).to_string())
        .collect();

        let (governance_digest, governance_sources, mut governance_warnings) =
            Self::read_sanitized_governance(workspace_root);

        let mut joyzoning_detected = workspace_root.join(".joy").is_dir();
        for cfg_name in [
            "stability.config.json",
            "spider.spec.json",
            "joyzoning.json",
        ] {
            let p = workspace_root.join(cfg_name);
            if p.is_file() {
                match fs::read_to_string(&p) {
                    Ok(raw) if serde_json::from_str::<serde_json::Value>(&raw).is_ok() => {
                        joyzoning_detected = true;
                    }
                    _ => governance_warnings.push(format!(
                        "{cfg_name} (malformed JSON; Joyzoning opt-in ignored)"
                    )),
                }
            }
        }

        let shell = std::env::var("SHELL")
            .ok()
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| "/bin/sh".to_string());

        let (workspace_files, workspace_files_truncated) =
            crate::infrastructure::search_tools::collect_workspace_file_map(workspace_root, 4, 40);

        WorkspacePromptFacts {
            manifests,
            joyzoning_detected,
            os: std::env::consts::OS.to_string(),
            shell,
            governance_digest,
            governance_sources,
            governance_warnings,
            joy_methodology_path:
                crate::infrastructure::joy_ci_gate::JoyCiGateRunner::resolve_joy_methodology_dir(),
            workspace_files,
            workspace_files_truncated,
        }
    }
}
