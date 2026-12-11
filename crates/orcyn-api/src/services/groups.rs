//! Job groups: one request split into chunk jobs plus an aggregation job
//! (design doc §6). The requester plans the chunks (one stdin each); the
//! checkpoints in them are untrusted, since a wrong one only makes the
//! aggregation fail.

use orcyn_types::{JobKind, ProofGroup, ProofMode, RequestId};
use sha2::{Digest, Sha256};
use uuid::Uuid;

use crate::error::ApiError;
use crate::repo::proof_requests::{self, NewGroup, NewGroupJob};
use crate::services::requests::ELF_MAGIC;
use crate::state::AppState;

/// More chunks means more aggregation work; this keeps one request bounded.
pub const MAX_CHUNKS: usize = 64;

pub struct GroupUpload {
    pub mode: ProofMode,
    pub chunk_program: Vec<u8>,
    pub aggregator_program: Vec<u8>,
    pub aggregator_stdin: Vec<u8>,
    /// In chain order.
    pub chunk_stdins: Vec<Vec<u8>>,
}

fn check_elf(bytes: &[u8], field: &str) -> Result<(), ApiError> {
    if bytes.starts_with(ELF_MAGIC) {
        Ok(())
    } else {
        Err(ApiError::BadRequest(format!(
            "{field} is not an ELF file (build it with `cargo prove build`)"
        )))
    }
}

/// Stores a program content-addressed (elfs/<sha256>) and returns (hash, key).
async fn store_program(state: &AppState, elf: &[u8]) -> Result<(String, String), ApiError> {
    let hash = hex::encode(Sha256::digest(elf));
    let key = format!("elfs/{hash}");
    state.storage.put(&key, elf).await?;
    Ok((hash, key))
}

pub async fn create(
    state: &AppState,
    account_id: Uuid,
    upload: GroupUpload,
) -> Result<ProofGroup, ApiError> {
    check_elf(&upload.chunk_program, "chunk_program")?;
    check_elf(&upload.aggregator_program, "aggregator_program")?;
    if upload.chunk_stdins.is_empty() {
        return Err(ApiError::BadRequest(
            "at least one chunk_stdin is required".into(),
        ));
    }
    if upload.chunk_stdins.len() > MAX_CHUNKS {
        return Err(ApiError::BadRequest(format!(
            "at most {MAX_CHUNKS} chunks per group"
        )));
    }
    if upload.mode == ProofMode::Core {
        return Err(ApiError::BadRequest(
            "mode must be compressed, groth16 or plonk for a group".into(),
        ));
    }

    let id = RequestId::new();
    let aggregate_id = RequestId::new();

    // Files first, then the rows (same order and reason as single requests).
    let (chunk_program_hash, chunk_elf_key) = store_program(state, &upload.chunk_program).await?;
    let (aggregator_program_hash, aggregator_elf_key) =
        store_program(state, &upload.aggregator_program).await?;
    let aggregator_stdin_key = format!("stdin/{id}");
    state
        .storage
        .put(&aggregator_stdin_key, &upload.aggregator_stdin)
        .await?;

    let mut chunk_keys = Vec::with_capacity(upload.chunk_stdins.len());
    for stdin in &upload.chunk_stdins {
        let chunk_id = RequestId::new();
        let key = format!("stdin/{chunk_id}");
        state.storage.put(&key, stdin).await?;
        chunk_keys.push((chunk_id, key));
    }

    proof_requests::insert_group(
        &state.db,
        NewGroup {
            id,
            account_id,
            mode: upload.mode,
            chunk_program_hash: &chunk_program_hash,
            chunk_elf_key: &chunk_elf_key,
            aggregator_program_hash: &aggregator_program_hash,
            aggregator_elf_key: &aggregator_elf_key,
            aggregator_stdin_key: &aggregator_stdin_key,
            chunks: chunk_keys
                .iter()
                .map(|(chunk_id, key)| NewGroupJob {
                    id: *chunk_id,
                    stdin_key: key,
                })
                .collect(),
            aggregate_id,
        },
    )
    .await?;

    tracing::info!(
        request_id = %id,
        %account_id,
        chunks = upload.chunk_stdins.len(),
        mode = upload.mode.as_str(),
        "proof group created"
    );
    get(state, account_id, id.0).await
}

pub async fn get(state: &AppState, account_id: Uuid, id: Uuid) -> Result<ProofGroup, ApiError> {
    let request = crate::services::requests::get(state, account_id, id).await?;
    if request.kind != JobKind::Group {
        return Err(ApiError::NotFound);
    }

    let mut chunks = Vec::new();
    let mut aggregate = None;
    for row in proof_requests::group_jobs_for_account(&state.db, id, account_id).await? {
        let job: orcyn_types::GroupJob = row.try_into()?;
        match job.kind {
            JobKind::Aggregate => aggregate = Some(job),
            _ => chunks.push(job),
        }
    }
    let aggregate =
        aggregate.ok_or_else(|| anyhow::anyhow!("group {id} has no aggregation job"))?;
    let chunks_fulfilled = chunks
        .iter()
        .filter(|c| c.status == orcyn_types::JobStatus::Fulfilled)
        .count();

    Ok(ProofGroup {
        request,
        chunks,
        aggregate,
        chunks_fulfilled,
    })
}
