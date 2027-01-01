// [LAYER: PLUMBING]
//! Canonical Shell Command Risk Lexicon (`G69`, `G75`, `G85`).
//! Single source of truth for non-bypassable catastrophic OS commands, production DB/cloud
//! destruction, RCE pipes (including path-qualified `/bin/sh`, `/bin/bash`, `env bash`),
//! irreversible VCS operations, and privilege escalation.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellRiskKind {
    ProdDbOrCloudDestruction,
    CatastrophicOs,
    RemoteCodeExecutionPipe,
    IrreversibleVcs,
    PrivilegeEscalation,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ShellRiskPattern {
    pub kind: ShellRiskKind,
    pub pattern: &'static str,
    pub non_bypassable: bool,
}

/// Hard-blocked production database & cloud infrastructure destruction patterns (`G75`).
pub const PROD_DB_AND_CLOUD_PATTERNS: &[&str] = &[
    "drop database",
    "drop table",
    "drop schema",
    "truncate table",
    "dropdb ",
    "flushall",
    "flushdb",
    "dropdatabase(",
    "prisma migrate reset",
    "terraform destroy",
    "kubectl delete ns ",
    "kubectl delete namespace ",
    "kubectl delete deploy",
    "kubectl delete statefulset",
    "kubectl delete pvc",
    "helm uninstall ",
    "aws s3 rm --recursive",
    "aws rds delete-",
    "gcloud sql instances delete",
    "wrangler d1 delete",
    "wrangler d1 execute --remote",
    "wrangler r2 bucket delete",
    "wrangler kv:namespace delete",
    "fly apps destroy",
    "docker system prune",
    "docker volume prune",
];

/// Truly catastrophic, non-bypassable OS/disk-wiping patterns (`G85`).
pub const NON_BYPASSABLE_OS_PATTERNS: &[&str] = &[
    "rm -rf /",
    "rm -rf /*",
    "rm -fr /",
    "rm -r -f /",
    "rm -f -r /",
    "mkfs.",
    "mkfs ",
    "dd if=",
    ":(){ :|:& };:",
    "diskutil erase",
    "shutdown ",
    "reboot",
    "halt",
];

/// Additional catastrophic patterns blocked by default (workspace/home wipe or world-writable root).
pub const EXTRA_CATASTROPHIC_OS_PATTERNS: &[&str] = &[
    "rm -rf ~",
    "rm -rf .",
    "rm -r -f ~",
    "rm -r -f .",
    "chmod -r 777 /",
    // meow-trust-ignore: SEC-301 reason="Static shell-risk blocklist pattern rejecting world-writable root chmod 777 /" owner="@platform-sec"
    "chmod 777 /",
];

/// Irreversible VCS commands quarantined for explicit approval / REWIND safety.
pub const IRREVERSIBLE_VCS_PATTERNS: &[&str] = &[
    "git reset --hard",
    "git push -f",
    "git push --force",
    "git clean -fdx",
    "git clean -fd",
    "git checkout -- .",
];

/// Privilege-escalation commands quarantined for explicit human confirmation.
pub const PRIVILEGE_ESCALATION_PATTERNS: &[&str] = &[
    "sudo ",
    "su -",
    "chmod +s",
    "chown root",
    "dscl ",
    "launchctl load",
    "crontab -",
    "pkexec ",
    "doas ",
    "runas ",
];

/// Remote/encoded pipe sources and shell interpreter sinks (`curl ... | /bin/bash`, etc.).
pub const RCE_PIPE_SOURCES: &[&str] = &["curl ", "wget ", "base64 -d", "base64 --decode"];
pub const RCE_PIPE_SHELL_SINKS: &[&str] = &[
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "fish",
    "/bin/sh",
    "/bin/bash",
    "/bin/zsh",
    "/usr/bin/sh",
    "/usr/bin/bash",
    "/usr/bin/zsh",
];
