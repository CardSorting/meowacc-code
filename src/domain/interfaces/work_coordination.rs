// [LAYER: DOMAIN]
//! Pure Dependency-Inversion traits for the GEN-3 Generalized Parallel Work DAG Coordinator
//! (`0` structs, `0%` I/O — `SPI-107` compliant).

use crate::domain::types::work_dispatch_types::{
    WorkItemClaim, WorkRunnerOutcome, WorkIntegrationReceipt,
};
use crate::domain::types::work_batch_types::WorkBatch;
use crate::domain::types::work_item_types::{WorkItemRecord, WorkItemVerification};
use crate::domain::types::runtime::CancellationToken;
use crate::domain::types::worker_pool_types::{WorkerPoolKind, WorkerPoolDescriptor};
use std::future::Future;
use std::pin::Pin;

pub type WorkFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Durable persistence contract for authoritative `WorkBatch` ledgers.
pub trait IWorkLedgerStore: Send + Sync {
    fn save_batch(&self, batch: &WorkBatch) -> Result<(), String>;
    fn load_batch(&self, batch_id: &str) -> Result<Option<WorkBatch>, String>;
    /// Forces a fresh reload from authoritative backing storage (bypassing any in-memory read cache).
    fn load_batch_fresh(&self, batch_id: &str) -> Result<Option<WorkBatch>, String> {
        self.load_batch(batch_id)
    }
    fn list_batch_ids(&self) -> Vec<String>;
    fn delete_batch(&self, batch_id: &str) -> Result<bool, String>;
}

/// Contractual sovereignty marker for `FileWorkLedgerStore`.
pub trait IFileWorkLedgerStore: IWorkLedgerStore {}

/// Contractual sovereignty marker for `InMemoryWorkLedgerStore`.
pub trait IInMemoryWorkLedgerStore: IWorkLedgerStore {}

/// Contractual sovereignty marker for `LocalProcessRunner`.
pub trait ILocalProcessRunner: IWorkRunner {}

/// Contractual sovereignty marker for `DeterministicTransformRunner`.
pub trait IDeterministicTransformRunner: IWorkRunner {}

/// Contractual sovereignty marker for `ExternalHttpRunner`.
pub trait IExternalHttpRunner: IWorkRunner {}

/// General heterogeneous task-runner contract: the leaf task-execution boundary implemented by
/// authorized runners (LLM bot, local process, deterministic transform, external HTTP, or future live browser pool).
pub trait IWorkRunner: Send + Sync {
    fn descriptor(&self) -> WorkerPoolDescriptor;
    fn kind(&self) -> WorkerPoolKind {
        self.descriptor().kind
    }
    fn run_claimed_item<'a>(
        &'a self,
        claim: WorkItemClaim,
        cancel: Option<&'a CancellationToken>,
    ) -> WorkFuture<'a, WorkRunnerOutcome>;

    /// Optional reconciliation probe for `UncertainCompletion` items before retrying external
    /// side effects (Commission §VII). Returns `Some(outcome)` if external state was confirmed.
    fn reconcile_uncertain<'a>(
        &'a self,
        _claim: WorkItemClaim,
    ) -> WorkFuture<'a, Option<WorkRunnerOutcome>> {
        Box::pin(async { None })
    }
}

/// Live worker-pool discovery port reporting verified capabilities and honest unavailability (§3.3).
pub trait IWorkerPoolDiscovery: Send + Sync {
    fn discover_worker_pools(&self) -> Vec<WorkerPoolDescriptor>;
}

/// Contractual sovereignty marker for `LocalWorkerPoolDiscovery`.
pub trait ILocalWorkerPoolDiscovery: IWorkerPoolDiscovery {}

/// Output integration & provenance protection stage decoupled from runner execution (§3.6, §4.6).
pub trait IArtifactIntegrator: Send + Sync {
    fn integrate_item(
        &self,
        batch: &WorkBatch,
        item: &WorkItemRecord,
    ) -> Result<WorkIntegrationReceipt, String>;
}

/// Independent assurance verifier decoupled from runners (§3.7).
pub trait IWorkItemVerifier: Send + Sync {
    fn verify_item(&self, batch: &WorkBatch, item: &WorkItemRecord) -> WorkItemVerification;
}
