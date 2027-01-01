// [LAYER: INFRASTRUCTURE]
//! Concrete I/O adapters implementing Domain interface traits (`IWorkspaceScanner`, `IAnalysisCache`, `IZenithStore`).
//! Hard Invariant: Never imports from `ui`.

pub mod arch_store;
pub mod disk_cache;
pub mod docs_scanner;
pub mod fs_scanner;
pub mod hygiene_discovery;
pub mod hygiene_fs;
pub mod hygiene_ops;
pub mod hygiene_storage;
pub mod hygiene_surgical;
pub mod hygiene_sweeper;
pub mod pressure_store;
pub mod project_discovery;
pub mod sharded_cache;
pub mod skill_deployer;
pub mod state_io;
pub mod sweep_store;
pub mod trust_store;
pub mod visual_archive;
pub mod wal_queue;
pub mod workspace_fs;
pub mod workspace_index;
pub mod workspace_search;
pub mod zenith_store;
