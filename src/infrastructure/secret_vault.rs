// [LAYER: INFRASTRUCTURE]
//! OS Keychain / Credential Vault adapter (`PC-04`, ported from `HEAV3NS-OVER`) implementing [`ISecretVault`].
//! - macOS: `/usr/bin/security` under service `com.heav3ns.micro.secrets` (zero extra crates).
//! - Linux: `secret-tool` when available.
//! - Headless/CI safe: `HEAV3NS_SECRET_BACKEND=keychain|file|env`; never pops Keychain modals during
//!   `cfg(test)` or `CI=true`. Supports transparent `"keychain:<slot>"` sentinel references in `config.json`.

use crate::domain::interfaces::ISecretVault;
use std::process::Command;

pub const KEYCHAIN_SERVICE_NAME: &str = "com.heav3ns.micro.secrets";
pub const VAULT_REF_PREFIX: &str = "keychain:";

/// Concrete OS Keychain / Secret Service adapter implementing [`ISecretVault`].
#[derive(Debug, Clone)]
pub struct OsSecretVault {
    service_name: String,
}

impl Default for OsSecretVault {
    fn default() -> Self {
        Self {
            service_name: KEYCHAIN_SERVICE_NAME.to_string(),
        }
    }
}

impl OsSecretVault {
    pub fn new(service_name: impl Into<String>) -> Self {
        Self {
            service_name: service_name.into(),
        }
    }

    /// Returns the active secret custody backend mode (`keychain`, `env`, or `file`).
    pub fn active_backend_mode() -> &'static str {
        if let Ok(raw) = std::env::var("HEAV3NS_SECRET_BACKEND") {
            match raw.trim().to_ascii_lowercase().as_str() {
                "keychain" | "vault" | "os_keychain" => return "keychain",
                "env" | "env_only" => return "env",
                "file" | "posix_0600_file" => return "file",
                _ => {}
            }
        }
        if cfg!(test) || std::env::var("CI").is_ok() {
            return "file";
        }
        #[cfg(target_os = "macos")]
        {
            if Self::has_usable_macos_default_keychain() {
                return "keychain";
            }
        }
        "file"
    }

    /// Probes whether macOS has a usable default keychain file on disk without triggering a GUI modal.
    #[cfg(target_os = "macos")]
    pub fn has_usable_macos_default_keychain() -> bool {
        let Ok(out) = Command::new("/usr/bin/security")
            .arg("default-keychain")
            .output()
        else {
            return false;
        };
        if !out.status.success() {
            return false;
        }
        Self::parse_default_keychain_output(&String::from_utf8_lossy(&out.stdout))
            .is_some_and(|p| std::path::Path::new(&p).is_file())
    }

    #[cfg(target_os = "macos")]
    fn parse_default_keychain_output(stdout: &str) -> Option<String> {
        stdout
            .lines()
            .map(|l| l.trim().trim_matches('"'))
            .find(|l| !l.is_empty())
            .map(str::to_string)
    }

    pub fn is_vault_ref(value: &str) -> bool {
        value.starts_with(VAULT_REF_PREFIX) && value.len() > VAULT_REF_PREFIX.len()
    }

    pub fn make_vault_ref(account: &str) -> String {
        format!("{VAULT_REF_PREFIX}{account}")
    }

    pub fn parse_vault_ref(value: &str) -> Option<&str> {
        value
            .strip_prefix(VAULT_REF_PREFIX)
            .filter(|s| !s.trim().is_empty())
    }

    /// Resolves a raw config value through `vault` if it carries a `"keychain:<slot>"` sentinel.
    pub fn resolve_value_with(vault: &dyn ISecretVault, raw: &str) -> Option<String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(acct) = Self::parse_vault_ref(trimmed) {
            return vault.get_secret(acct).ok().flatten();
        }
        Some(trimmed.to_string())
    }
}

impl ISecretVault for OsSecretVault {
    fn backend_name(&self) -> &'static str {
        Self::active_backend_mode()
    }

    fn store_secret(&self, account: &str, secret: &str) -> Result<(), String> {
        let acct = account.trim();
        if acct.is_empty() || secret.trim().is_empty() {
            return Err("secret vault account and secret must be non-empty".to_string());
        }
        #[cfg(target_os = "macos")]
        {
            if !Self::has_usable_macos_default_keychain() {
                return Err(format!(
                    "no usable default macOS keychain found for '{acct}'; use POSIX 0600 fallback"
                ));
            }
            use std::io::Write;
            use std::process::Stdio;
            // Pipe command via `security -i` stdin so the plaintext secret NEVER appears in `ps aux` / argv!
            let escape_arg = |s: &str| {
                let mut out = String::with_capacity(s.len() + 2);
                out.push('"');
                for ch in s.chars() {
                    if ch == '\\' || ch == '"' {
                        out.push('\\');
                    }
                    out.push(ch);
                }
                out.push('"');
                out
            };
            let line = format!(
                "add-generic-password -U -s {} -a {} -w {}\n",
                escape_arg(&self.service_name),
                escape_arg(acct),
                escape_arg(secret)
            );
            let mut child = Command::new("/usr/bin/security")
                .arg("-i")
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("failed spawning macOS security CLI: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                let write_res = stdin.write_all(line.as_bytes());
                // Wipe command buffer containing plaintext secret before awaiting child.
                let mut owned_bytes = line.into_bytes();
                crate::plumbing::secret_envelope::zeroize_bytes(&mut owned_bytes);
                write_res.map_err(|e| format!("macOS security stdin write failed: {e}"))?;
            } else {
                let mut owned_bytes = line.into_bytes();
                crate::plumbing::secret_envelope::zeroize_bytes(&mut owned_bytes);
            }
            let status = child
                .wait_with_output()
                .map_err(|e| format!("failed waiting on macOS security CLI: {e}"))?;
            if !status.status.success() {
                let stderr = String::from_utf8_lossy(&status.stderr);
                return Err(format!(
                    "macOS Keychain store failed for '{acct}': {}",
                    stderr.trim()
                ));
            }
            Ok(())
        }
        #[cfg(target_os = "linux")]
        {
            use std::io::Write;
            use std::process::Stdio;
            let mut child = Command::new("secret-tool")
                .args([
                    "store",
                    "--label",
                    "HEAV3NS-MICRO Secret",
                    "service",
                    &self.service_name,
                    "account",
                    acct,
                ])
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .spawn()
                .map_err(|e| format!("failed spawning secret-tool: {e}"))?;
            if let Some(mut stdin) = child.stdin.take() {
                stdin
                    .write_all(secret.as_bytes())
                    .map_err(|e| format!("secret-tool stdin write failed: {e}"))?;
            }
            let out = child
                .wait_with_output()
                .map_err(|e| format!("secret-tool wait failed: {e}"))?;
            if !out.status.success() {
                return Err(format!(
                    "secret-tool store failed: {}",
                    String::from_utf8_lossy(&out.stderr).trim()
                ));
            }
            return Ok(());
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Err(format!("OS secret vault unavailable on this platform for '{acct}'"))
        }
    }

    fn get_secret(&self, account: &str) -> Result<Option<String>, String> {
        let acct = account.trim();
        if acct.is_empty() {
            return Ok(None);
        }
        #[cfg(target_os = "macos")]
        {
            if !Self::has_usable_macos_default_keychain() {
                return Ok(None);
            }
            let out = Command::new("/usr/bin/security")
                .args([
                    "find-generic-password",
                    "-s",
                    &self.service_name,
                    "-a",
                    acct,
                    "-w",
                ])
                .output()
                .map_err(|e| format!("failed spawning macOS security CLI: {e}"))?;
            if !out.status.success() {
                return Ok(None);
            }
            let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
            Ok(if val.is_empty() { None } else { Some(val) })
        }
        #[cfg(target_os = "linux")]
        {
            let out = Command::new("secret-tool")
                .args(["lookup", "service", &self.service_name, "account", acct])
                .output()
                .map_err(|e| format!("failed spawning secret-tool: {e}"))?;
            if !out.status.success() {
                return Ok(None);
            }
            let val = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Ok(if val.is_empty() { None } else { Some(val) });
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Ok(None)
        }
    }

    fn delete_secret(&self, account: &str) -> Result<bool, String> {
        let acct = account.trim();
        if acct.is_empty() {
            return Ok(false);
        }
        #[cfg(target_os = "macos")]
        {
            if !Self::has_usable_macos_default_keychain() {
                return Ok(false);
            }
            let out = Command::new("/usr/bin/security")
                .args([
                    "delete-generic-password",
                    "-s",
                    &self.service_name,
                    "-a",
                    acct,
                ])
                .output()
                .map_err(|e| format!("failed spawning macOS security CLI: {e}"))?;
            Ok(out.status.success())
        }
        #[cfg(target_os = "linux")]
        {
            let out = Command::new("secret-tool")
                .args(["clear", "service", &self.service_name, "account", acct])
                .output()
                .map_err(|e| format!("failed spawning secret-tool: {e}"))?;
            return Ok(out.status.success());
        }
        #[cfg(not(any(target_os = "macos", target_os = "linux")))]
        {
            Ok(false)
        }
    }
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;

    #[test]
    fn parses_security_default_keychain_output() {
        let parsed = OsSecretVault::parse_default_keychain_output(
            "    \"/Users/example/Library/Keychains/login.keychain-db\"\n",
        );
        assert_eq!(
            parsed.as_deref(),
            Some("/Users/example/Library/Keychains/login.keychain-db")
        );
        assert_eq!(OsSecretVault::parse_default_keychain_output("   \n"), None);
    }
}
