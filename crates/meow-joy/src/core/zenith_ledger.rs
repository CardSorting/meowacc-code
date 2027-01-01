// [LAYER: CORE]
//! Zenith Convergence Ledger orchestrator.
//! Runs bounded Observe -> Excavate -> Fortify -> Transcend -> Self-Judge sessions against
//! ANY target repository while storing session state strictly outside the target repo via `IZenithStore`.

use crate::core::spider_engine::SpiderEngine;
use crate::domain::interfaces::{IAnalysisCache, IWorkspaceScanner, IZenithStore};
use crate::domain::models::{AuditOptions, Theme, ZenithObservation, ZenithPolicy, ZenithSession};
use crate::domain::zenith_loop::{judge_zenith_pass, start_zenith_session};

pub struct ZenithLedger<'a, S: IWorkspaceScanner, C: IAnalysisCache, Z: IZenithStore> {
    engine: SpiderEngine<'a, S, C>,
    store: &'a Z,
}

impl<'a, S: IWorkspaceScanner, C: IAnalysisCache, Z: IZenithStore> ZenithLedger<'a, S, C, Z> {
    pub fn new(scanner: &'a S, cache: &'a C, store: &'a Z) -> Self {
        Self {
            engine: SpiderEngine::new(scanner, cache),
            store,
        }
    }

    pub fn start(
        &self,
        session_id: &str,
        root_dir: &str,
        policy: ZenithPolicy,
        use_cache: bool,
    ) -> Result<ZenithSession, String> {
        if let Some(existing) = self.store.load_session(session_id)? {
            if existing.status == "active" {
                return Err(format!(
                    "Zenith session `{session_id}` is already active. Run `meow-joy zenith observe {session_id}`, `meow-joy zenith finish {session_id}`, or use a new `--id`."
                ));
            }
        }
        let audit = self.engine.audit_project(
            root_dir,
            &AuditOptions {
                theme: Some(Theme::Zenith),
                use_cache,
                ..AuditOptions::default()
            },
        )?;
        let session = start_zenith_session(session_id, root_dir, &audit, policy);
        self.store.save_session(&session)?;
        Ok(session)
    }

    pub fn observe(
        &self,
        session_id: &str,
        root_dir: Option<&str>,
        tests_passed: Option<bool>,
        summary: String,
        use_cache: bool,
    ) -> Result<(ZenithSession, ZenithObservation), String> {
        let mut session = self.store.load_session(session_id)?.ok_or_else(|| {
            format!("Zenith session `{session_id}` not found. Run `meow-joy zenith start` first.")
        })?;

        if session.status != "active" {
            return Err(format!(
                "Zenith session `{session_id}` is already `{}` (no further passes allowed).",
                session.status
            ));
        }

        let target = root_dir.unwrap_or(&session.root_dir).to_string();
        let audit = self.engine.audit_project(
            &target,
            &AuditOptions {
                theme: Some(Theme::Zenith),
                use_cache,
                ..AuditOptions::default()
            },
        )?;

        let observation = judge_zenith_pass(&mut session, &audit, tests_passed, summary);
        self.store.save_session(&session)?;
        Ok((session, observation))
    }

    pub fn status(&self, session_id: &str) -> Result<ZenithSession, String> {
        self.store
            .load_session(session_id)?
            .ok_or_else(|| format!("Zenith session `{session_id}` not found."))
    }

    pub fn list(&self) -> Result<Vec<ZenithSession>, String> {
        self.store.list_sessions()
    }

    pub fn finish(&self, session_id: &str) -> Result<ZenithSession, String> {
        let mut session = self.status(session_id)?;
        if session.status == "active" {
            session.status = "finished".to_string();
            session.next_directive = None;
            self.store.save_session(&session)?;
        }
        Ok(session)
    }
}
