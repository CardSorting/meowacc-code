// [LAYER: PLUMBING]
//! Canonical Privacy Exfiltration & Mass-Deletion Lexicon for TITAN Padded-Room Security.
//! Evaluated after Unicode confusable folding & zero-width stripping via `normalize_evasion_collapsed`.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PrivacyExfilKind {
    HardSecretExfiltration,
    ClipboardOrOsaSensitiveQuery,
    RawPrivateKeyMaterial,
}

/// Hard-blocked outbound file upload / credential query commands (non-bypassable).
pub const HARD_SECRET_EXFIL_PATTERNS: &[&str] = &[
    "curl -d @",
    "curl --data @",
    "curl --data-binary @",
    "curl --data-raw @",
    "curl -f ",
    "curl --form ",
    "wget --post-file",
    "sendmail ",
    "security find-generic-password",
    "security find-internet-password",
    "security dump-keychain",
];

/// Sensitive macOS `osascript` personal-data targets requiring quarantine.
pub const SENSITIVE_OSASCRIPT_TARGETS: &[&str] = &[
    "mail",
    "message",
    "contacts",
    "notes",
    "calendar",
    "keychain",
    "safari",
    "chrome",
    "delete",
    "empty trash",
];

/// Raw PEM private key markers blocked in outbound payloads or writes.
pub const RAW_PRIVATE_KEY_MARKERS: &[&str] = &[
    // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
    "begin rsa private key",
    // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
    "begin openssh private key",
    // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
    "begin ec private key",
    // meow-trust-ignore: SEC-001 reason="PEM header detector marker literal, not a private key" owner="heav3ns-team"
    "begin private key",
];

/// Bulk mail / cloud / filesystem mass-deletion & wipe patterns.
pub const MASS_DELETION_PATTERNS: &[&str] = &[
    "empty trash",
    "empty-trash",
    "empty_trash",
    "empty bin",
    "imap expunge",
    "mailutil delete",
    "mailutil expunge",
    "delete every message",
    "delete all messages",
    "delete all emails",
    "purge all",
    "rclone purge",
    "rclone delete ",
    "aws s3 rm ",
    "gsutil -m rm",
    "gsutil rm -r",
    "az storage blob delete-batch",
    "rm -rf *",
    "rm -rf ./*",
    "rm -fr *",
    "find . -delete",
    "find / -delete",
    "xargs rm",
    "xargs -0 rm",
    "shred ",
    "srm ",
];
