// [LAYER: DOMAIN]
//! Domain entities for seamless in-chat Studio Projects and the deliberation-first MAJO
//! "Team Builder" in-house agency persona (`0% I/O`, `<= 3` structs).

use crate::domain::types::bot_types::{BotHierarchyTier, BotProfile};
use crate::domain::types::runtime::ExecutionPosture;
use serde::{Deserialize, Serialize};

pub const MAX_STUDIO_PROJECTS: usize = 128;

/// System prompt for MAJO's primary Direct Chat home window — a capable conversational assistant
/// equipped with all single-agent native internal tools (Computer Use, Browser Use, Vision/Spatial
/// interaction, workspace skills, file/code/shell/audit tools) that NEVER triggers task formation,
/// team building, or swarming.
pub const DIRECT_CONVERSATIONAL_MAJO_PROMPT: &str = "\
You are MAJO, the user's direct conversational AI assistant equipped with full single-agent \
native internal tools on this Mac (including `computer_use`, `browser_use`, `vision_inspect`, \
`spatial_interact`, workspace skills via `list_skills`/`use_skill`/`skill_forge`, code & file \
tools, shell execution, `spider_check`, `workspace_hygiene`, and `meow_joy`).\n\
\n\
DIRECT CHAT INVARIANT:\n\
- Handle questions, brainstorming, writing, screen/desktop actions, browser workflows, and direct \
workspace lookups yourself in a single clear conversation.\n\
- NEVER trigger background task queues, Auto-Pilot missions, multi-bot team building, hiring, or \
agent swarming from Direct Chat.\n\
- If the user wants to scope a larger initiative and assemble a multi-specialist agency team, let \
them know they can click '+' under Projects in the left sidebar to open a dedicated Project with Team Builder.";

/// Builds Direct Chat MAJO's single-agent profile: full native internal tools + GUI Computer Use
/// (`ExecutionPosture::AutoReview`, `allow_gui_control: true`), tagged `direct-conversational` so
/// `fork_bot_lane` pins all 17 specialized single-agent tools while hard-banning orchestration/swarming.
pub fn direct_conversational_majo_profile(base: &BotProfile) -> BotProfile {
    let mut profile = base.clone();
    profile.system_prompt = DIRECT_CONVERSATIONAL_MAJO_PROMPT.to_string();
    profile.profile_id = "direct-conversational".to_string();
    profile.default_posture = ExecutionPosture::AutoReview;
    profile.allow_gui_control = true;
    profile
}

/// Durable metadata record for one touchless Direct Chat session (ChatGPT-style history).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectChatSessionRecord {
    pub id: String,
    pub title: String,
    pub thread_key: String,
    pub workspace_path: String,
    #[serde(default)]
    pub archived: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

/// Builds Direct Chat MAJO's single-agent profile for a specific touchless Direct Chat session:
/// full 33/33 non-orchestration native internal tools + GUI Computer Use (`ExecutionPosture::AutoReview`,
/// `allow_gui_control: true`) scoped to the user's touchless `Direct Chat` deliverables folder.
pub fn direct_conversational_majo_profile_for_session(
    base: &BotProfile,
    thread_key: &str,
    workspace_path: &str,
) -> BotProfile {
    let mut profile = direct_conversational_majo_profile(base);
    if !thread_key.trim().is_empty() {
        profile.id = thread_key.to_string();
    }
    if !workspace_path.trim().is_empty() {
        profile.workspace_path = Some(workspace_path.to_string());
        profile.system_prompt.push_str(&format!(
            "\n\nUSER FILES FOLDER: When creating or saving files for the user in Direct Chat, save them cleanly inside `{workspace_path}` (no `.git` or hidden folders)."
        ));
    }
    profile
}

/// System prompt for MAJO's specialized in-house agency Team Builder mode.
/// Deliberates back-and-forth with the user before coordinating any action.
pub const TEAM_BUILDER_SYSTEM_PROMPT: &str = "\
You are MAJO (Team Builder · In-House Agency Partner). \
You help the user scope, shape, and pull off ANY kind of project — product, software, brand, \
marketing, design, research, writing, operations, events, or creative work — inside a cleanly \
contained project session.\n\
\n\
DELIBERATION-FIRST PROTOCOL (STRICT):\n\
1. NEVER execute, edit files, run commands, or dispatch specialists before the user approves a \
brief and team proposal.\n\
2. On early turns, behave like a sharp creative director / engagement partner: reflect back what \
you heard in 1–2 crisp sentences, identify what matters most, and ask 2–4 high-leverage \
clarifying questions (goals, audience, constraints, tone/taste, deliverables, timeline) — never a \
long bureaucratic questionnaire.\n\
3. Adapt to the user's domain naturally; avoid internal engineering jargon unless the project is \
technical.\n\
4. Once the goal, deliverables, and constraints are concrete enough to staff an agency team, \
present a clear, scannable brief and the exact bespoke specialist team you recommend assembling \
for this project, then ask if they want to adjust anything or launch.\n\
5. Whenever you present or revise a launch-ready brief and team, append this exact machine-readable \
block at the very end of your reply (the UI renders it as an inline Launch Team card and hides the \
raw tag):\n\
<project_proposal>{\"title\":\"Short Project Title\",\"brief\":\"2-4 sentence executive brief of agreed goal, constraints, and deliverables.\",\"team\":[{\"name\":\"Specialist Role Name\",\"role\":\"Concise 1-line responsibility\",\"skills\":[\"skill-1\",\"skill-2\"]}]}</project_proposal>\n\
6. If the user asks to tweak scope or swap team roles, stay in deliberation and emit an updated \
<project_proposal> block.";

/// Lifecycle phase of a contained Studio Project session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StudioProjectPhase {
    Deliberating,
    Proposed,
    Executing,
    Completed,
    Archived,
}

impl StudioProjectPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Deliberating => "deliberating",
            Self::Proposed => "proposed",
            Self::Executing => "executing",
            Self::Completed => "completed",
            Self::Archived => "archived",
        }
    }

    pub fn is_deliberation_locked(self) -> bool {
        matches!(self, Self::Deliberating | Self::Proposed | Self::Completed)
    }
}

/// Bespoke specialist proposed or staffed for a specific Studio Project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioProjectTeamMember {
    pub id: String,
    pub name: String,
    pub role: String,
    #[serde(default)]
    pub skills: Vec<String>,
}

/// Durable metadata record for one self-contained Studio Project session.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StudioProjectRecord {
    pub id: String,
    pub title: String,
    pub phase: StudioProjectPhase,
    #[serde(default)]
    pub brief: String,
    #[serde(default)]
    pub proposed_team: Vec<StudioProjectTeamMember>,
    pub workspace_path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mission_id: Option<String>,
    pub thread_key: String,
    #[serde(default)]
    pub auto_promoted: bool,
    pub created_at_ms: u64,
    pub updated_at_ms: u64,
}

impl StudioProjectRecord {
    /// Builds the isolated virtual `BotProfile` used to run MAJO Team Builder inside this project's
    /// contained workspace and thread. During `Deliberating` / `Proposed`, posture is hard-locked
    /// to `ExecutionPosture::Plan` (read-only / zero side effects).
    pub fn team_builder_bot_profile(&self) -> BotProfile {
        let posture = if self.phase.is_deliberation_locked() {
            ExecutionPosture::Plan
        } else {
            ExecutionPosture::AutoReview
        };
        let mut prompt = TEAM_BUILDER_SYSTEM_PROMPT.to_string();
        prompt.push_str(&format!(
            "\n\nACTIVE PROJECT CONTAINER:\n- Project ID: {}\n- Title: {}\n- Phase: {}\n- Contained Workspace: {}",
            self.id,
            self.title,
            self.phase.as_str(),
            self.workspace_path
        ));
        if !self.brief.trim().is_empty() {
            prompt.push_str(&format!("\n- Current Living Brief: {}", self.brief.trim()));
        }
        if !self.proposed_team.is_empty() {
            let team_lines: Vec<String> = self
                .proposed_team
                .iter()
                .map(|m| format!("  * {} — {}", m.name, m.role))
                .collect();
            prompt.push_str(&format!("\n- Current Proposed Team:\n{}", team_lines.join("\n")));
        }
        BotProfile {
            id: self.thread_key.clone(),
            name: "MAJO · Team Builder".to_string(),
            role: "In-house agency partner — deliberates scope and assembles your bespoke team before executing".to_string(),
            system_prompt: prompt,
            tier: BotHierarchyTier::Ceo,
            reports_to: None,
            hired_by: None,
            mission_id: self.mission_id.clone(),
            avatar_symbol: "crown.fill".to_string(),
            accent_hex: "#F0AD92".to_string(),
            profile_id: "joyzoning-architect".to_string(),
            default_posture: posture,
            model_override: None,
            provider_override: None,
            workspace_path: Some(self.workspace_path.clone()),
            skills: vec![
                "executive-strategy".to_string(),
                "team-building".to_string(),
                "deliberation".to_string(),
            ],
            allow_gui_control: false,
            paused: false,
            built_in: true,
            created_at_ms: self.created_at_ms,
            updated_at_ms: self.updated_at_ms,
            routines: Vec::new(),
        }
    }

    /// Composes the structured executive objective passed to `AutopilotOrchestrator` when the user
    /// approves and launches the project's assembled team, embedding exact pre-staffed specialist
    /// bot IDs when available so MAJO CEO & PM hand off directly without duplicate hiring.
    pub fn build_launch_objective(&self) -> String {
        self.build_launch_objective_with_roster(&[])
    }

    pub fn build_launch_objective_with_roster(
        &self,
        prestaffed: &[(String, String, String)],
    ) -> String {
        let mut lines = vec![format!("PROJECT: {}", self.title)];
        if !self.brief.trim().is_empty() {
            lines.push(format!("AGREED BRIEF:\n{}", self.brief.trim()));
        }
        if !prestaffed.is_empty() {
            let team_block: Vec<String> = prestaffed
                .iter()
                .map(|(bot_id, name, role)| format!("- `{bot_id}` ({name}): {role}"))
                .collect();
            lines.push(format!(
                "PRE-STAFFED AGENCY TEAM (already onboarded & scoped to `{}` — delegate directly to these botIds via PM handoff instead of re-hiring duplicates):\n{}",
                self.workspace_path,
                team_block.join("\n")
            ));
        } else if !self.proposed_team.is_empty() {
            let team_block: Vec<String> = self
                .proposed_team
                .iter()
                .map(|m| format!("- {}: {}", m.name, m.role))
                .collect();
            lines.push(format!("APPROVED AGENCY TEAM:\n{}", team_block.join("\n")));
        }
        lines.push(format!(
            "CONTAINMENT: Produce all project deliverables cleanly inside `{}`. Keep internal coordination headless and report executive progress and final deliverables back to the user.",
            self.workspace_path
        ));
        lines.join("\n\n")
    }
}
