//! Job groups: one request proven by several provers (design doc §6).

use serde::{Deserialize, Serialize};

use crate::{JobKind, JobStatus, ProofRequest, RequestId};

/// One job inside a group: a chunk or the aggregation job.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GroupJob {
    pub id: RequestId,
    pub kind: JobKind,
    /// Position in the chain (chunks only).
    pub chunk_index: Option<i32>,
    pub status: JobStatus,
    /// Worker holding the job now, or the one that proved it.
    pub worker_id: Option<String>,
    pub attempts: i32,
    pub error: Option<String>,
}

/// GET /v1/groups/{id}: the group and every job in it.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProofGroup {
    /// The group itself. Its proof (when fulfilled) is the aggregation proof.
    pub request: ProofRequest,
    /// In chain order.
    pub chunks: Vec<GroupJob>,
    pub aggregate: GroupJob,
    pub chunks_fulfilled: usize,
}
