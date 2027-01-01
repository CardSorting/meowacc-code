// [LAYER: PLUMBING]
//! Pure stateless rules enforcing Strict Bot Stream Isolation & Anti-Tribunal Governance (`G161`):
//! - Bots NEVER converse directly, debate, or hold AI-Council / Tribunal votes (prevents infinite
//!   voting deadlocks and context-window poisoning).
//! - Bots ONLY exchange structured, bounded Kanban Briefs referencing IDs (`bot_id`, `job_id`,
//!   Blackboard contract IDs, and `owned_files`).

/// Extracts a PID suffix from a worker ID formatted as `<prefix>:pid=<u32>`.
pub fn extract_worker_pid(worker_id: &str) -> Option<u32> {
    let raw = worker_id.rsplit_once(":pid=")?.1.trim();
    let digits: String = raw.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok().filter(|&p| p > 1)
}

/// Returns `true` iff `worker_id` carries a `:pid=<N>` stamp AND the OS kernel proves PID `<N>`
/// no longer exists (`ESRCH` on Unix). Returns `false` for unstamped worker IDs or live/current PIDs.
pub fn worker_process_is_dead(worker_id: Option<&str>) -> bool {
    let Some(pid) = worker_id.and_then(extract_worker_pid) else {
        return false;
    };
    if pid == std::process::id() {
        return false;
    }
    #[cfg(unix)]
    {
        // SAFETY: `kill(pid, 0)` performs existence check only; delivers no signal.
        let rc = unsafe { libc::kill(pid as libc::pid_t, 0) };
        if rc == 0 {
            return false;
        }
        std::io::Error::last_os_error().raw_os_error() == Some(libc::ESRCH)
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
        false
    }
}

/// Hard maximum character cap on any structured Kanban Brief so one bot can never dump its raw
/// conversation stream into another bot's context window.
pub const MAX_KANBAN_BRIEF_CHARS: usize = 2_400;

/// Detects direct peer-to-peer chat, tribunal debate, or AI-Council voting solicitations that
/// violate indirect Kanban/Blackboard-only orchestration (`G161`) via the negation-aware
/// clause reasoning parser in `src/plumbing/pragmatism_lexicon/`.
pub fn detect_tribunal_or_direct_chat_violation(text: &str) -> Option<&'static str> {
    crate::plumbing::pragmatism_lexicon::parse_tribunal_violation(text)
}

/// Strips raw transcript markers (`User:`, `Assistant:`, `<|im_start|>`, etc.) and enforces the
/// strict `MAX_KANBAN_BRIEF_CHARS` cap so a handoff is ALWAYS a clean, bounded Kanban Brief
/// (never a crossed conversation stream!).
pub fn sanitize_structured_kanban_brief(
    from_bot: &str,
    target_bot: &str,
    title: &str,
    raw_brief: &str,
    owned_files: &[String],
    depends_on: &[String],
) -> String {
    let cleaned_lines: Vec<&str> = raw_brief
        .lines()
        .map(str::trim)
        .filter(|line| {
            let low = line.to_ascii_lowercase();
            !low.starts_with("user:")
                && !low.starts_with("assistant:")
                && !low.starts_with("system:")
                && !low.starts_with("<|im_start|>")
                && !low.starts_with("<|im_end|>")
        })
        .collect();
    let body_raw = cleaned_lines.join("\n");
    let body_cap = MAX_KANBAN_BRIEF_CHARS.saturating_sub(360);
    let body: String = body_raw.chars().take(body_cap).collect();
    let files_str = if owned_files.is_empty() {
        "none".to_string()
    } else {
        owned_files
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let deps_str = if depends_on.is_empty() {
        "none".to_string()
    } else {
        depends_on
            .iter()
            .take(8)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ")
    };
    let full = format!(
        "[KANBAN BRIEF · NO DIRECT CHAT]\n\
         From: {from_bot} -> Target: {target_bot} | Title: {}\n\
         Owned Files: {files_str} | Upstream Deps: {deps_str}\n\
         Protocol: Do NOT message sibling bots directly or hold votes. Read Blackboard/Kanban state, execute scoped work, and record outcomes on Kanban/Blackboard.\n\
         Objective:\n{body}",
        title.trim().chars().take(120).collect::<String>()
    );
    full.chars().take(MAX_KANBAN_BRIEF_CHARS).collect()
}

/// Bounded BFS directed-path detector over recent `(from_bot, to_bot)` handoff edges (`G168`).
/// Returns `true` if `start` can already reach `goal` (proving adding `goal -> start` would form
/// a 2-hop ping-pong or N-hop cyclic handoff ring such as `A -> B -> C -> A`).
pub fn has_directed_handoff_path(
    edges: &[(String, String)],
    start: &str,
    goal: &str,
) -> bool {
    let mut visited: std::collections::BTreeSet<String> = std::collections::BTreeSet::new();
    let mut queue: std::collections::VecDeque<String> = std::collections::VecDeque::new();
    let start_norm = start.trim().to_ascii_lowercase();
    let goal_norm = goal.trim().to_ascii_lowercase();
    if start_norm.is_empty() || goal_norm.is_empty() {
        return false;
    }
    visited.insert(start_norm.clone());
    queue.push_back(start_norm);
    while let Some(curr) = queue.pop_front() {
        if visited.len() > 64 {
            break;
        }
        for (u, v) in edges {
            if u.eq_ignore_ascii_case(&curr) {
                let next = v.trim().to_ascii_lowercase();
                if next == goal_norm {
                    return true;
                }
                if visited.insert(next.clone()) {
                    queue.push_back(next);
                }
            }
        }
    }
    false
}
