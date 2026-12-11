//! Job queue queries on `proof_requests`: the coordinator's SQL.
//!
//! Every worker update includes `WHERE worker_id = $2 AND status ...`, so a
//! worker can only change a job it currently holds. If its lease expired and
//! the job moved on, the update matches no row and the worker is told so.

use chrono::{DateTime, Utc};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

#[derive(Debug, sqlx::FromRow)]
pub struct ClaimedRow {
    pub id: Uuid,
    pub kind: String,
    pub mode: String,
    pub program_hash: String,
    pub attempts: i32,
    pub lease_expires_at: DateTime<Utc>,
}

/// Atomically takes the oldest queued job and assigns it to `worker_id`.
///
/// `FOR UPDATE SKIP LOCKED`: the inner SELECT locks the row it picks, and
/// any other worker claiming at the same moment *skips* locked rows instead
/// of waiting. Two workers never get the same job, and nobody blocks.
pub async fn claim_next(
    db: &PgPool,
    worker_id: &str,
    lease_secs: f64,
) -> sqlx::Result<Option<ClaimedRow>> {
    sqlx::query_as(
        "UPDATE proof_requests
         SET status = 'assigned',
             worker_id = $1,
             attempts = attempts + 1,
             lease_expires_at = now() + make_interval(secs => $2),
             updated_at = now()
         WHERE id = (
             SELECT id FROM proof_requests
             WHERE status = 'queued' AND kind <> 'group' -- groups are never proven directly
             ORDER BY created_at
             LIMIT 1
             FOR UPDATE SKIP LOCKED
         )
         RETURNING id, kind, mode, program_hash, attempts, lease_expires_at",
    )
    .bind(worker_id)
    .bind(lease_secs)
    .fetch_optional(db)
    .await
}

#[derive(Debug, sqlx::FromRow)]
pub struct JobArtifactKeys {
    pub elf_key: String,
    pub stdin_key: String,
}

/// Storage keys of a job this worker currently holds.
pub async fn artifact_keys_for_worker(
    db: &PgPool,
    id: Uuid,
    worker_id: &str,
) -> sqlx::Result<Option<JobArtifactKeys>> {
    sqlx::query_as(
        "SELECT elf_key, stdin_key FROM proof_requests
         WHERE id = $1 AND worker_id = $2 AND status IN ('assigned', 'proving')",
    )
    .bind(id)
    .bind(worker_id)
    .fetch_optional(db)
    .await
}

/// One chunk of the group whose aggregation job this worker holds.
#[derive(Debug, sqlx::FromRow)]
pub struct AggregateInputRow {
    pub chunk_index: i32,
    pub program_hash: String,
    pub elf_key: String,
    pub proof_key: Option<String>,
}

/// The chunks (in chain order) of the group whose aggregation job `id` this
/// worker holds. Empty if `id` isn't an aggregation job held by this worker.
pub async fn aggregate_inputs_for_worker(
    db: &PgPool,
    id: Uuid,
    worker_id: &str,
) -> sqlx::Result<Vec<AggregateInputRow>> {
    sqlx::query_as(
        "SELECT c.chunk_index, c.program_hash, c.elf_key, c.proof_key
         FROM proof_requests a
         JOIN proof_requests c ON c.group_id = a.group_id AND c.kind = 'chunk'
         WHERE a.id = $1 AND a.worker_id = $2 AND a.kind = 'aggregate'
           AND a.status IN ('assigned', 'proving')
         ORDER BY c.chunk_index",
    )
    .bind(id)
    .bind(worker_id)
    .fetch_all(db)
    .await
}

/// assigned → proving. Also renews the lease. Returns false if not held.
pub async fn start(db: &PgPool, id: Uuid, worker_id: &str, lease_secs: f64) -> sqlx::Result<bool> {
    let result = sqlx::query(
        "UPDATE proof_requests
         SET status = 'proving',
             lease_expires_at = now() + make_interval(secs => $3),
             started_at = now(),
             updated_at = now()
         WHERE id = $1 AND worker_id = $2 AND status = 'assigned'",
    )
    .bind(id)
    .bind(worker_id)
    .bind(lease_secs)
    .execute(db)
    .await?;
    Ok(result.rows_affected() == 1)
}

/// Pushes the lease forward. Returns the new expiry, or None if not held.
pub async fn heartbeat(
    db: &PgPool,
    id: Uuid,
    worker_id: &str,
    lease_secs: f64,
) -> sqlx::Result<Option<DateTime<Utc>>> {
    sqlx::query_scalar(
        "UPDATE proof_requests
         SET lease_expires_at = now() + make_interval(secs => $3),
             updated_at = now()
         WHERE id = $1 AND worker_id = $2 AND status IN ('assigned', 'proving')
         RETURNING lease_expires_at",
    )
    .bind(id)
    .bind(worker_id)
    .bind(lease_secs)
    .fetch_optional(db)
    .await
}

/// What else changed when a job was completed.
#[derive(Debug, Default)]
pub struct Completed {
    /// A chunk was the last one of its group: this aggregation job is now queued.
    pub aggregate_unlocked: Option<Uuid>,
    /// The aggregation job finished: this group is now fulfilled.
    pub group_fulfilled: Option<Uuid>,
}

/// proving → fulfilled, plus the job-group rules. Keeps `worker_id` so users
/// can see who proved it. Returns None if this worker doesn't hold the job.
///
/// Runs in one transaction. For a chunk, it locks the group's aggregation row
/// before checking "are all chunks fulfilled?". Without that lock, two chunks
/// finishing at the same moment could each still see the other as unfinished
/// (neither has committed yet), and the aggregation job would never start.
/// With it, the second transaction waits for the first to commit, then sees
/// both chunks fulfilled.
pub async fn complete(
    db: &PgPool,
    id: Uuid,
    worker_id: &str,
    proof_key: &str,
) -> sqlx::Result<Option<Completed>> {
    let mut tx = db.begin().await?;

    let row: Option<(String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE proof_requests
         SET status = 'fulfilled',
             proof_key = $3,
             lease_expires_at = NULL,
             error = NULL,
             finished_at = now(),
             updated_at = now()
         WHERE id = $1 AND worker_id = $2 AND status = 'proving'
         RETURNING kind, group_id",
    )
    .bind(id)
    .bind(worker_id)
    .bind(proof_key)
    .fetch_optional(&mut *tx)
    .await?;

    // Not held: returning drops `tx`, which rolls it back (nothing changed anyway).
    let Some((kind, group_id)) = row else {
        return Ok(None);
    };

    let mut done = Completed::default();
    match (kind.as_str(), group_id) {
        ("chunk", Some(group)) => {
            lock_aggregate(&mut tx, group).await?;
            done.aggregate_unlocked = sqlx::query_scalar(
                "UPDATE proof_requests
                 SET status = 'queued', updated_at = now()
                 WHERE group_id = $1 AND kind = 'aggregate' AND status = 'waiting'
                   AND NOT EXISTS (
                       SELECT 1 FROM proof_requests
                       WHERE group_id = $1 AND kind = 'chunk' AND status <> 'fulfilled'
                   )
                 RETURNING id",
            )
            .bind(group)
            .fetch_optional(&mut *tx)
            .await?;
        }
        ("aggregate", Some(group)) => {
            // The aggregation proof *is* the group's proof.
            done.group_fulfilled = sqlx::query_scalar(
                "UPDATE proof_requests
                 SET status = 'fulfilled', proof_key = $2, error = NULL,
                     finished_at = now(), updated_at = now()
                 WHERE id = $1 AND kind = 'group' AND status = 'proving'
                 RETURNING id",
            )
            .bind(group)
            .bind(proof_key)
            .fetch_optional(&mut *tx)
            .await?;
        }
        _ => {} // a single job: nothing else to do
    }

    tx.commit().await?;
    Ok(Some(done))
}

/// Locks a group's aggregation row until the transaction ends. Every change to
/// a group's state takes this lock first, so those changes happen one at a time.
async fn lock_aggregate(conn: &mut PgConnection, group: Uuid) -> sqlx::Result<()> {
    sqlx::query(
        "SELECT id FROM proof_requests WHERE group_id = $1 AND kind = 'aggregate' FOR UPDATE",
    )
    .bind(group)
    .fetch_optional(conn)
    .await?;
    Ok(())
}

/// A child failed for good: fail the group, and cancel siblings no worker has
/// started (queued or waiting). Siblings already being proven are left alone;
/// their results are simply never used. Returns the ids it marked failed.
async fn fail_group(conn: &mut PgConnection, group: Uuid, reason: &str) -> sqlx::Result<Vec<Uuid>> {
    lock_aggregate(&mut *conn, group).await?;
    sqlx::query_scalar(
        "UPDATE proof_requests
         SET status = 'failed', error = $2, worker_id = NULL, lease_expires_at = NULL,
             updated_at = now()
         WHERE (id = $1 AND kind = 'group' AND status <> 'fulfilled')
            OR (group_id = $1 AND status IN ('waiting', 'queued'))
         RETURNING id",
    )
    .bind(group)
    .bind(reason)
    .fetch_all(conn)
    .await
}

/// Worker gave up. Requeues if retryable and attempts remain, else fails.
/// A child that fails for good fails its whole group (see `fail_group`).
/// Returns the new status ("queued" / "failed"), or None if not held.
pub async fn fail(
    db: &PgPool,
    id: Uuid,
    worker_id: &str,
    error: &str,
    retryable: bool,
    max_attempts: i32,
) -> sqlx::Result<Option<String>> {
    let mut tx = db.begin().await?;
    let row: Option<(String, String, Option<Uuid>)> = sqlx::query_as(
        "UPDATE proof_requests
         SET status = CASE WHEN $4 AND attempts < $5 THEN 'queued' ELSE 'failed' END,
             error = $3,
             worker_id = NULL,
             lease_expires_at = NULL,
             updated_at = now()
         WHERE id = $1 AND worker_id = $2 AND status IN ('assigned', 'proving')
         RETURNING status, kind, group_id",
    )
    .bind(id)
    .bind(worker_id)
    .bind(error)
    .bind(retryable)
    .bind(max_attempts)
    .fetch_optional(&mut *tx)
    .await?;

    let Some((status, kind, group_id)) = row else {
        return Ok(None);
    };
    if let (Some(group), "failed") = (group_id, status.as_str()) {
        fail_group(&mut tx, group, &format!("{kind} job {id} failed: {error}")).await?;
    }
    tx.commit().await?;
    Ok(Some(status))
}

/// One job the reaper touched.
#[derive(Debug, sqlx::FromRow)]
pub struct Reaped {
    pub id: Uuid,
    pub status: String,
    pub kind: String,
    pub group_id: Option<Uuid>,
}

/// Requeues (or fails) every job whose worker stopped heartbeating.
/// A child that ran out of attempts fails its whole group.
pub async fn reap_expired(db: &PgPool, max_attempts: i32) -> sqlx::Result<Vec<Reaped>> {
    let mut tx = db.begin().await?;
    let reaped: Vec<Reaped> = sqlx::query_as(
        "UPDATE proof_requests
         SET status = CASE WHEN attempts < $1 THEN 'queued' ELSE 'failed' END,
             error = 'worker stopped responding (lease expired)',
             worker_id = NULL,
             lease_expires_at = NULL,
             updated_at = now()
         WHERE status IN ('assigned', 'proving') AND lease_expires_at < now()
         RETURNING id, status, kind, group_id",
    )
    .bind(max_attempts)
    .fetch_all(&mut *tx)
    .await?;

    for job in &reaped {
        if let (Some(group), "failed") = (job.group_id, job.status.as_str()) {
            let reason = format!(
                "{} job {} failed: worker stopped responding",
                job.kind, job.id
            );
            fail_group(&mut tx, group, &reason).await?;
        }
    }
    tx.commit().await?;
    Ok(reaped)
}
