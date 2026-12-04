use anyhow::Context;
use chrono::{DateTime, Utc};
use orcyn_types::{GroupJob, ProofMode, ProofRequest, RequestId};
use sqlx::PgPool;
use uuid::Uuid;

/// Columns of `proof_requests` that clients may see, plus `account_id`.
/// Storage keys and coordinator fields stay private to the API.
#[derive(Debug, sqlx::FromRow)]
pub struct ProofRequestRow {
    pub id: Uuid,
    pub kind: String,
    pub mode: String,
    pub status: String,
    pub program_hash: String,
    pub worker_id: Option<String>,
    pub error: Option<String>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

/// Columns selected for `ProofRequestRow`. Kept in one place so every query
/// returns the same shape.
///
/// A macro, not a `const`: sqlx 0.9 only accepts SQL known at compile time
/// (`&'static str`) to rule out SQL injection, and `concat!` can only join
/// literals, which a macro expands to.
macro_rules! columns {
    () => {
        "id, kind, mode, status, program_hash, worker_id, error, created_at, updated_at"
    };
}

/// Row → public type. Fails only if the DB holds a value the code doesn't
/// know, which the CHECK constraints prevent.
impl TryFrom<ProofRequestRow> for ProofRequest {
    type Error = anyhow::Error;

    fn try_from(row: ProofRequestRow) -> anyhow::Result<Self> {
        Ok(ProofRequest {
            id: RequestId(row.id),
            kind: row.kind.parse().context("invalid kind in database")?,
            mode: row.mode.parse().context("invalid mode in database")?,
            status: row.status.parse().context("invalid status in database")?,
            program_hash: row.program_hash,
            worker_id: row.worker_id,
            error: row.error,
            created_at: row.created_at,
            updated_at: row.updated_at,
        })
    }
}

pub struct NewProofRequest<'a> {
    pub id: RequestId,
    pub account_id: Uuid,
    pub mode: ProofMode,
    pub program_hash: &'a str,
    pub elf_key: &'a str,
    pub stdin_key: &'a str,
}

pub async fn insert(db: &PgPool, new: NewProofRequest<'_>) -> sqlx::Result<ProofRequestRow> {
    sqlx::query_as(concat!(
        "INSERT INTO proof_requests (id, account_id, mode, program_hash, elf_key, stdin_key)
         VALUES ($1, $2, $3, $4, $5, $6)
         RETURNING ",
        columns!()
    ))
    .bind(new.id.0)
    .bind(new.account_id)
    .bind(new.mode.as_str())
    .bind(new.program_hash)
    .bind(new.elf_key)
    .bind(new.stdin_key)
    .fetch_one(db)
    .await
}

/// Only returns the request if it belongs to `account_id`.
pub async fn find_for_account(
    db: &PgPool,
    id: Uuid,
    account_id: Uuid,
) -> sqlx::Result<Option<ProofRequestRow>> {
    sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM proof_requests WHERE id = $1 AND account_id = $2"
    ))
    .bind(id)
    .bind(account_id)
    .fetch_optional(db)
    .await
}

/// Status and proof storage key of a request owned by `account_id`.
pub async fn proof_key_for_account(
    db: &PgPool,
    id: Uuid,
    account_id: Uuid,
) -> sqlx::Result<Option<(String, Option<String>)>> {
    sqlx::query_as("SELECT status, proof_key FROM proof_requests WHERE id = $1 AND account_id = $2")
        .bind(id)
        .bind(account_id)
        .fetch_optional(db)
        .await
}

/// Newest first.
pub async fn list_for_account(
    db: &PgPool,
    account_id: Uuid,
    limit: i64,
) -> sqlx::Result<Vec<ProofRequestRow>> {
    sqlx::query_as(concat!(
        "SELECT ",
        columns!(),
        " FROM proof_requests
         WHERE account_id = $1
           AND kind IN ('single', 'group') -- chunk/aggregate jobs are shown inside their group
         ORDER BY created_at DESC
         LIMIT $2"
    ))
    .bind(account_id)
    .bind(limit)
    .fetch_all(db)
    .await
}

/// One job of a new group: where its program and input are stored.
pub struct NewGroupJob<'a> {
    pub id: RequestId,
    pub stdin_key: &'a str,
}

pub struct NewGroup<'a> {
    pub id: RequestId,
    pub account_id: Uuid,
    /// Mode of the final (aggregation) proof. Chunks are always `compressed`:
    /// only compressed proofs can be verified inside another SP1 program.
    pub mode: ProofMode,
    pub chunk_program_hash: &'a str,
    pub chunk_elf_key: &'a str,
    pub aggregator_program_hash: &'a str,
    pub aggregator_elf_key: &'a str,
    pub aggregator_stdin_key: &'a str,
    /// In chain order.
    pub chunks: Vec<NewGroupJob<'a>>,
    pub aggregate_id: RequestId,
}

/// Inserts the group row, its chunk jobs (queued) and its aggregation job
/// (waiting) in one transaction: either the whole group exists or none of it.
pub async fn insert_group(db: &PgPool, new: NewGroup<'_>) -> sqlx::Result<ProofRequestRow> {
    let mut tx = db.begin().await?;

    // The group reuses the aggregator's program and input: the aggregation
    // proof is the group's proof. 'proving' = children are being worked on.
    let group: ProofRequestRow = sqlx::query_as(concat!(
        "INSERT INTO proof_requests
             (id, account_id, kind, mode, status, program_hash, elf_key, stdin_key)
         VALUES ($1, $2, 'group', $3, 'proving', $4, $5, $6)
         RETURNING ",
        columns!()
    ))
    .bind(new.id.0)
    .bind(new.account_id)
    .bind(new.mode.as_str())
    .bind(new.aggregator_program_hash)
    .bind(new.aggregator_elf_key)
    .bind(new.aggregator_stdin_key)
    .fetch_one(&mut *tx)
    .await?;

    for (index, chunk) in new.chunks.iter().enumerate() {
        sqlx::query(
            "INSERT INTO proof_requests
                 (id, account_id, kind, mode, status, program_hash, elf_key, stdin_key,
                  group_id, chunk_index)
             VALUES ($1, $2, 'chunk', 'compressed', 'queued', $3, $4, $5, $6, $7)",
        )
        .bind(chunk.id.0)
        .bind(new.account_id)
        .bind(new.chunk_program_hash)
        .bind(new.chunk_elf_key)
        .bind(chunk.stdin_key)
        .bind(new.id.0)
        .bind(index as i32)
        .execute(&mut *tx)
        .await?;
    }

    sqlx::query(
        "INSERT INTO proof_requests
             (id, account_id, kind, mode, status, program_hash, elf_key, stdin_key, group_id)
         VALUES ($1, $2, 'aggregate', $3, 'waiting', $4, $5, $6, $7)",
    )
    .bind(new.aggregate_id.0)
    .bind(new.account_id)
    .bind(new.mode.as_str())
    .bind(new.aggregator_program_hash)
    .bind(new.aggregator_elf_key)
    .bind(new.aggregator_stdin_key)
    .bind(new.id.0)
    .execute(&mut *tx)
    .await?;

    tx.commit().await?;
    Ok(group)
}

#[derive(Debug, sqlx::FromRow)]
pub struct GroupJobRow {
    pub id: Uuid,
    pub kind: String,
    pub chunk_index: Option<i32>,
    pub status: String,
    pub worker_id: Option<String>,
    pub attempts: i32,
    pub error: Option<String>,
}

impl TryFrom<GroupJobRow> for GroupJob {
    type Error = anyhow::Error;

    fn try_from(row: GroupJobRow) -> anyhow::Result<Self> {
        Ok(GroupJob {
            id: RequestId(row.id),
            kind: row.kind.parse().context("invalid kind in database")?,
            chunk_index: row.chunk_index,
            status: row.status.parse().context("invalid status in database")?,
            worker_id: row.worker_id,
            attempts: row.attempts,
            error: row.error,
        })
    }
}

/// Chunks (in chain order) then the aggregation job of a group owned by
/// `account_id`. Empty if the group doesn't exist or isn't theirs.
pub async fn group_jobs_for_account(
    db: &PgPool,
    group_id: Uuid,
    account_id: Uuid,
) -> sqlx::Result<Vec<GroupJobRow>> {
    sqlx::query_as(
        "SELECT id, kind, chunk_index, status, worker_id, attempts, error
         FROM proof_requests
         WHERE group_id = $1 AND account_id = $2
         ORDER BY kind = 'aggregate', chunk_index",
    )
    .bind(group_id)
    .bind(account_id)
    .fetch_all(db)
    .await
}
