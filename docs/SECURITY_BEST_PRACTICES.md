<!-- [LAYER: UI] -->
# Security Best Practices & Policies

<p align="center">
  <a href="README.md">Docs Hub</a> ·
  <a href="OPERATIONS.md">Operations</a> ·
  <a href="CONSTITUTION.md">Constitution</a> ·
  <a href="../SECURITY.md">Security Policy</a>
</p>

Security guarantees, threat model, sandboxing boundaries, transport defenses, and credential protections in **HEAV3NS-MICRO**.

---

## 1. Threat Model & Defense-in-Depth

When autonomous agents execute tools on a developer machine or CI runner, core attack vectors include:
1. **Prompt Injection**: Untrusted instructions embedded in scanned repositories attempting to exfiltrate files or run destructive commands.
2. **Credential Leakage**: Accidental inclusion of API keys, SSH keys, or environment secrets in progress events, logs, or child process environments.
3. **Arbitrary File Destruction or Symlink Escape**: Malformed tool arguments or symlink races writing outside the workspace boundary.
4. **SSRF, Redirect Hijacking & Cloud Metadata Access**: Outbound requests redirected or DNS-rebound to loopback, private RFC1918 networks, or cloud IMDS endpoints.
5. **Denial of Service**: Infinite loops, slowloris connections, or unbounded allocations exhausting system memory.

---

## 2. Security Pillars in HEAV3NS-MICRO

```mermaid
flowchart TD
  ATTACK["Potential Attack Surface"] --> GATES{"Physical Defense Rings"}
  GATES -->|"Credentials & Tokens"| REDACT["1. Deterministic Secret Redactor & OS Keychain Vault"]
  GATES -->|"Filesystem & Symlinks"| VFS["2. Kernel-Confined FS, SHA-256 CAS & Two-Phase SessionVfs"]
  GATES -->|"Execution Authority & Posture"| AUTH["3. 5-Stop Execution Posture & Fail-Closed Constitution"]
  GATES -->|"Subprocess Sandbox"| SEATBELT["4. macOS Seatbelt SBPL / Linux Bubblewrap & Env Scrubbing"]
  GATES -->|"Network & Egress"| NET["5. Connect-Time SSRF/IMDS Pinning, Policy::none & --local-only"]
  GATES -->|"Memory & Loops"| ARENA["6. Bounded Lazy Arena, Rate Limits & Slowloris Timeouts"]
```

### 1. Deterministic Secret Redactor & Dual-Scope Denylist (`src/plumbing/secret_redactor.rs`)
All text routed to progress events, session persistence, or tool outputs passes through [`DeterministicSecretRedactor`](../src/plumbing/secret_redactor.rs):
- Automatically redacts high-entropy API keys, tokens, PEM blocks, and authorization headers before emission.
- Enforces `CredentialDenyScope`: blocks `.env*`, `.ssh/*`, `.aws/credentials`, `.kube/config`, `.gnupg`, `.netrc`, and `.git-credentials` from model context while permitting safe templates such as `.env.example` and `.env.template` ([ADR-0008](adr/0008-secret-redaction-and-security-policy.md)).
- Supports OS Keychain integration (`src/infrastructure/secret_vault.rs`) so credentials can be resolved without storing plaintext keys in config files.

### 2. Kernel-Enforced Filesystem Confinement, SHA-256 CAS & Two-Phase VFS
- **Kernel Confinement**: Private state, OAuth stores, DR catalogs, and write-ahead logs traverse directories via non-following descriptors (`O_DIRECTORY | O_NOFOLLOW` in `src/infrastructure/confined_fs_core.rs` and `confined_fs_openat.rs`), verify regular files, enforce owner-only `0o600` atomic writes, and sync parent directories on rename.
- **Staged VFS & Atomic Undo**: File mutations stage in memory via [`SessionVfs`](../src/infrastructure/vfs_store.rs) with baseline hash verification (`VfsDiskBaseline`) before disk commit, backed by [`TransactionJournal`](../src/infrastructure/transaction_journal.rs) and pure-Rust SHA-256 [`WorkspaceSnapshotCas`](../src/infrastructure/workspace_cas.rs) (`WouldBlock`-protected `/undo`).

### 3. 5-Stop Execution Posture & Fail-Closed Constitution
Agent sessions operate under [`ExecutionPosture`](../src/domain/types/posture_types.rs):
- **`Ask`**: Every mutating tool call requires explicit approval.
- **`AcceptEdits`**: Allows bounded file edits while prompting on shell commands.
- **`Plan`**: Strict read-only enforcement without mutating wire tool schemas.
- **`AutoReview`**: Executes edits and validates them against automated checks.
- **`FullAccess`**: Autonomous execution within workspace and OS sandbox boundaries.
- **Fail-Closed Governance**: Optional `.heav3ns/constitution.json` rules parse strictly; malformed or tampered policies fail closed to `AuthorizationVerdict::AskUser`.

### 4. Subprocess Sandboxing, Env Scrubbing & Process-Group Termination
- Child processes scrub sensitive credential environment variables (`*_API_KEY`, `*_SECRET*`, `*_TOKEN`, `*_PASSWORD`, `AWS_*`, `SSH_AUTH_SOCK`, `KUBECONFIG`, etc.) before spawn.
- Shell commands run inside parameterized macOS Seatbelt SBPL profiles (`/usr/bin/sandbox-exec`) or Linux Bubblewrap containment, blocking writes to `.git/hooks`, `.git/config`, `~/.ssh`, `~/.aws`, `~/.gnupg`, and system directories, with Unix process-group (`-pgid`) timeout termination and concurrent pipe draining ([ADR-0013](adr/0013-shell-command-defenses-and-pipeline-sanitization.md)).

### 5. Connect-Time SSRF, Zero-Redirect HTTP & Air-Gap `--local-only` Seal
- **Connect-Time DNS & IMDS Pinning (`src/infrastructure/ssrf_http.rs`, `src/plumbing/vision_and_dom.rs`)**: Outbound HTTP clients enforce connect-time IP validation rejecting private/loopback/link-local/cloud-IMDS endpoints according to policy mode (`Strict`, `AllowLoopback`, or `BlockCloudImdsOnly`), lock `.redirect(Policy::none())` + `.no_proxy()`, and stream responses with strict byte ceilings (`read_bounded_http_body`).
- **Cleartext API-Key Guard & Air-Gap Mode**: Non-loopback cleartext `http://` credential transmission is refused fail-closed, and `--local-only` (`src/plumbing/egress_guard.rs`) restricts all outbound traffic strictly to loopback endpoints.
- **OAuth Loopback Hardening**: Local OAuth callback listeners enforce `GET`-only requests, loopback `Host:` verification, constant-time CSRF state checks, and strict security headers.

### 6. Bounded Memory, Slowloris Socket Containment & Human Override
- **Profile-Bounded Lazy Arena**: [`ArenaAllocator`](../src/domain/arena.rs) commits `0 B` until first write and enforces strict `ResourceBudgetProfile` ceilings (`16 MiB` Desktop / `1 MiB` Constrained / `256 KiB` MicroEdge).
- **Socket Hygiene & Non-Root Micro Container**: Control sockets enforce read/write timeouts, `TCP_NODELAY`, `0o600` Unix permissions, and symlink refusal. `packaging/docker/Dockerfile.micro` runs non-root (`USER 65532:65532`).
- **Human-Lease Fencing**: Embodied desktop actions honor instant Human Override, yielding control immediately when the operator touches the mouse or keyboard.

---

## 3. Reporting a Vulnerability

If you discover a security vulnerability in HEAV3NS-MICRO, please report it privately to **security@heav3ns.org** rather than opening a public issue. See [`SECURITY.md`](../SECURITY.md) for our coordinated disclosure policy.
