// [LAYER: INFRASTRUCTURE]
//! Bounded, symlink-safe workspace documentation reader implementing `IDocsGrounder` (`G22`, `G45`).
//! Feeds `docs.config.json`, `ROADMAP.md`, `docs/CODE_TO_DOC_MAP.md`, `docs/wiki/README.md`,
//! `docs/kb/README.md`, and `docs/CONSTITUTION.md` into `synthesize_sovereign_docs_brief`.

use crate::domain::interfaces::{IDocsGrounder, IWorkspaceDocsGrounder};
use crate::plumbing::docs_grounder::{
    synthesize_sovereign_docs_brief, GroundedDocsBrief, SovereignDocsSources,
};
use std::fs;
use std::path::{Path, PathBuf};

const MAX_DOC_READ_BYTES: u64 = 256 * 1024;

/// Concrete workspace adapter grounding CEO/PM handoffs in the sovereign `/docs` tree.
pub struct WorkspaceDocsGrounder {
    workspace_root: PathBuf,
}

impl WorkspaceDocsGrounder {
    pub fn new(workspace_root: &Path) -> Self {
        Self {
            workspace_root: workspace_root.to_path_buf(),
        }
    }

    fn read_bounded(&self, rel: &str) -> Option<String> {
        let path = self.workspace_root.join(rel);
        let meta = fs::symlink_metadata(&path).ok()?;
        if meta.file_type().is_symlink() || !meta.is_file() || meta.len() > MAX_DOC_READ_BYTES {
            return None;
        }
        fs::read_to_string(&path).ok()
    }
}

impl IDocsGrounder for WorkspaceDocsGrounder {
    fn build_brief(
        &self,
        role: &str,
        skills: &[String],
        owned_files: &[String],
    ) -> GroundedDocsBrief {
        let docs_cfg = self.read_bounded("docs.config.json");
        let roadmap = self.read_bounded("ROADMAP.md");
        let code_map = self.read_bounded("docs/CODE_TO_DOC_MAP.md");
        let wiki_readme = self.read_bounded("docs/wiki/README.md");
        let kb_readme = self.read_bounded("docs/kb/README.md");
        let constitution = self.read_bounded("docs/CONSTITUTION.md");
        let postmortems_readme = self.read_bounded("docs/postmortems/README.md");
        let arbiter_md = self.read_bounded("arbiter.md");
        let pkg_json = self.read_bounded("package.json");
        let has_cargo = self.workspace_root.join("Cargo.toml").is_file();
        let has_package_json = pkg_json.is_some();
        let has_npm_verify = pkg_json.as_deref().is_some_and(|s| s.contains("\"verify\""));
        let has_swift_at_root = self.workspace_root.join("Package.swift").is_file();
        let has_swift_package = has_swift_at_root || self.workspace_root.join("native/Package.swift").is_file();
        let has_pyproject = self.workspace_root.join("pyproject.toml").is_file();
        let existing_docs: Vec<String> = [
            "AGENTS.md",
            "SOUL.md",
            "docs/CONSTITUTION.md",
            "docs/PROJECT_MAP.md",
            "docs/CODE_TO_DOC_MAP.md",
            "docs/architecture/current.md",
            "docs/wiki/mental-models.md",
        ]
        .into_iter()
        .filter(|rel| self.workspace_root.join(rel).is_file())
        .map(str::to_string)
        .collect();
        synthesize_sovereign_docs_brief(
            role,
            skills,
            owned_files,
            &SovereignDocsSources {
                docs_config_json: docs_cfg.as_deref(),
                roadmap_md: roadmap.as_deref(),
                code_to_doc_map_md: code_map.as_deref(),
                wiki_readme_md: wiki_readme.as_deref(),
                kb_readme_md: kb_readme.as_deref(),
                constitution_md: constitution.as_deref(),
                postmortems_readme_md: postmortems_readme.as_deref(),
                arbiter_md: arbiter_md.as_deref(),
                ecosystem_detected: true,
                has_cargo,
                has_package_json,
                has_npm_verify,
                has_swift_package,
                has_swift_at_root,
                has_pyproject,
                existing_docs: Some(&existing_docs),
            },
        )
    }
}

impl IWorkspaceDocsGrounder for WorkspaceDocsGrounder {}
