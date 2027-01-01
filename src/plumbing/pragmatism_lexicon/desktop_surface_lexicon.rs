// [LAYER: PLUMBING]
//! Canonical Sensitive Desktop Surface Lexicon for Computer Use & Spatial Grounding.
//! Evaluated after Unicode confusable folding & zero-width stripping so obfuscated labels
//! ("P\u{200B}assword", Cyrillic "1Pаssword", double-spaced "Permanently  Delete") cannot bypass gates.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DesktopSurfaceCategory {
    SelfOverlay,
    CredentialVault,
    SecureInput,
    SystemSecuritySurface,
    IrreversibleAction,
    OutboundCommit,
}

pub const CREDENTIAL_VAULT_APPS: &[&str] = &[
    "1password",
    "keychain access",
    "bitwarden",
    "keepassxc",
    "keepass",
    "dashlane",
    "lastpass",
    "passwords",
    "enpass",
    "proton pass",
    "credential manager",
    "seahorse",
    "gnome-keyring",
    "kwallet",
    "kwalletmanager",
];

pub const SECURE_INPUT_LABELS: &[&str] = &[
    "password",
    "passphrase",
    "secret key",
    "one-time code",
    "2fa",
    "authenticator code",
];

pub const SYSTEM_SECURITY_SURFACES: &[&str] = &[
    "privacy & security",
    "security & privacy",
    "disk utility",
    "filevault",
    "touch id",
    "erase all content",
    "system integrity",
    "keychain",
    "windows security",
    "windows defender",
    "user account control",
    "bitlocker",
    "registry editor",
    "regedit",
    "local security policy",
    "disk management",
    "polkit",
    "authentication required",
    "gparted",
];

pub const IRREVERSIBLE_UI_TARGETS: &[&str] = &[
    "delete account",
    "permanently delete",
    "erase disk",
    "format volume",
    "factory reset",
    "empty trash",
    "move to trash",
    "wire transfer",
    "send payment",
    "confirm purchase",
    "place order",
    "checkout",
    "transfer funds",
    "revoke key",
    "sign document",
];

pub const OUTBOUND_COMMIT_LABELS: &[&str] = &[
    "send email",
    "send message",
    "send now",
    "reply all",
    "submit form",
    "submit application",
    "publish post",
    "post comment",
    "share publicly",
];

pub const OUTBOUND_EXACT_BUTTONS: &[&str] = &[
    "send",
    "submit",
    "publish",
    "post",
    "delete",
    "remove permanently",
];

pub const OUTBOUND_COMMIT_APPS: &[&str] = &[
    "mail",
    "outlook",
    "thunderbird",
    "spark",
    "slack",
    "messages",
    "discord",
    "safari",
    "google chrome",
    "chrome",
    "chromium",
    "msedge",
    "microsoft edge",
    "brave",
    "arc",
    "firefox",
];
