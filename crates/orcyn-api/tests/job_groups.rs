//! Job-group rules in the queue (design doc §6), against a real Postgres.
//!
//! `#[sqlx::test]` creates a fresh database for every test, applies all
//! migrations, and drops it afterwards, so the dev database is never touched.
//! Needs Postgres running and DATABASE_URL set:
//!
//!   DATABASE_URL=postgres://orcyn:orcyn@localhost:5433/orcyn cargo test -p orcyn-api --test job_groups

use orcyn_api::repo::queue;
use sqlx::PgPool;
use uuid::Uuid;

const LEASE: f64 = 60.0;
const MAX_ATTEMPTS: i32 = 3;

struct Group {
    id: Uuid,
    chunks: Vec<Uuid>,
    aggregate: Uuid,
}

/// Inserts a group with `n` queued chunks and a waiting aggregation job.
/// (The API endpoint that does this comes next; here we write the rows directly.)
async fn create_group(db: &PgPool, n: i32) -> Group {
    let account: Uuid = sqlx::query_scalar("INSERT INTO accounts (name) VALUES ($1) RETURNING id")
        .bind(format!("test-{}", Uuid::new_v4()))
        .fetch_one(db)
        .await
        .unwrap();

    let insert = |id: Uuid,
                  kind: &'static str,
                  status: &'static str,
                  group: Option<Uuid>,
                  index: Option<i32>| {
        sqlx::query(
            "INSERT INTO proof_requests
                 (id, account_id, mode, status, program_hash, elf_key, stdin_key, kind, group_id, chunk_index)
             VALUES ($1, $2, 'compressed', $3, 'hash', 'elfs/x', 'stdin/x', $4, $5, $6)",
        )
        .bind(id)
        .bind(account)
        .bind(status)
        .bind(kind)
        .bind(group)
        .bind(index)
        .execute(db)
    };

    let id = Uuid::new_v4();
    insert(id, "group", "proving", None, None).await.unwrap();
    let mut chunks = Vec::new();
    for i in 0..n {
        let chunk = Uuid::new_v4();
        insert(chunk, "chunk", "queued", Some(id), Some(i))
            .await
            .unwrap();
        chunks.push(chunk);
    }
    let aggregate = Uuid::new_v4();
    insert(aggregate, "aggregate", "waiting", Some(id), None)
        .await
        .unwrap();
    Group {
        id,
        chunks,
        aggregate,
    }
}

async fn status(db: &PgPool, id: Uuid) -> String {
    sqlx::query_scalar("SELECT status FROM proof_requests WHERE id = $1")
        .bind(id)
        .fetch_one(db)
        .await
        .unwrap()
}

/// Claim → start → submit, as one worker would. Returns the claimed job id.
async fn prove_next(db: &PgPool, worker: &str) -> Uuid {
    let job = queue::claim_next(db, worker, LEASE)
        .await
        .unwrap()
        .expect("a job to claim");
    assert!(queue::start(db, job.id, worker, LEASE).await.unwrap());
    queue::complete(db, job.id, worker, &format!("proofs/{}", job.id))
        .await
        .unwrap()
        .expect("held");
    job.id
}

#[sqlx::test(migrations = "./migrations")]
async fn last_chunk_unlocks_aggregate_which_fulfills_group(db: PgPool) {
    let g = create_group(&db, 2).await;

    // Only chunks can be claimed: never the group, never the waiting aggregate.
    let first = prove_next(&db, "w1").await;
    assert!(g.chunks.contains(&first));
    assert_eq!(status(&db, g.aggregate).await, "waiting", "one chunk left");

    let second = prove_next(&db, "w2").await;
    assert!(g.chunks.contains(&second) && second != first);
    assert_eq!(
        status(&db, g.aggregate).await,
        "queued",
        "all chunks fulfilled"
    );

    // The aggregate is now the only claimable job.
    assert_eq!(prove_next(&db, "w3").await, g.aggregate);
    assert_eq!(status(&db, g.id).await, "fulfilled");

    // The group carries the aggregation proof.
    let key: Option<String> =
        sqlx::query_scalar("SELECT proof_key FROM proof_requests WHERE id = $1")
            .bind(g.id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert_eq!(key, Some(format!("proofs/{}", g.aggregate)));

    // Nothing left to claim.
    assert!(queue::claim_next(&db, "w4", LEASE).await.unwrap().is_none());
}

/// The race the row lock exists for: two last chunks submitted at the same instant.
#[sqlx::test(migrations = "./migrations")]
async fn simultaneous_last_chunks_unlock_aggregate_exactly_once(db: PgPool) {
    for _ in 0..20 {
        let g = create_group(&db, 2).await;
        for (chunk, worker) in g.chunks.iter().zip(["a", "b"]) {
            sqlx::query(
                "UPDATE proof_requests SET status = 'proving', worker_id = $2 WHERE id = $1",
            )
            .bind(chunk)
            .bind(worker)
            .execute(&db)
            .await
            .unwrap();
        }

        let (a, b) = tokio::join!(
            queue::complete(&db, g.chunks[0], "a", "proofs/a"),
            queue::complete(&db, g.chunks[1], "b", "proofs/b"),
        );
        let unlocked = [a.unwrap().unwrap(), b.unwrap().unwrap()]
            .iter()
            .filter(|done| done.aggregate_unlocked.is_some())
            .count();

        assert_eq!(unlocked, 1, "exactly one submit unlocks the aggregate");
        assert_eq!(status(&db, g.aggregate).await, "queued");
        sqlx::query("DELETE FROM proof_requests WHERE id = $1")
            .bind(g.id)
            .execute(&db)
            .await
            .unwrap();
    }
}

#[sqlx::test(migrations = "./migrations")]
async fn permanent_chunk_failure_fails_group_and_cancels_unstarted_jobs(db: PgPool) {
    let g = create_group(&db, 3).await;

    let job = queue::claim_next(&db, "w1", LEASE).await.unwrap().unwrap();
    let status_after = queue::fail(&db, job.id, "w1", "program panicked", false, MAX_ATTEMPTS)
        .await
        .unwrap();
    assert_eq!(status_after.as_deref(), Some("failed"));

    assert_eq!(status(&db, g.id).await, "failed");
    assert_eq!(
        status(&db, g.aggregate).await,
        "failed",
        "waiting aggregate cancelled"
    );
    for chunk in &g.chunks {
        assert_eq!(
            status(&db, *chunk).await,
            "failed",
            "queued siblings cancelled"
        );
    }
    let error: Option<String> =
        sqlx::query_scalar("SELECT error FROM proof_requests WHERE id = $1")
            .bind(g.id)
            .fetch_one(&db)
            .await
            .unwrap();
    assert!(error.unwrap().contains("program panicked"));
    assert!(queue::claim_next(&db, "w2", LEASE).await.unwrap().is_none());
}

#[sqlx::test(migrations = "./migrations")]
async fn retryable_chunk_failure_requeues_without_touching_group(db: PgPool) {
    let g = create_group(&db, 2).await;
    let job = queue::claim_next(&db, "w1", LEASE).await.unwrap().unwrap();
    let status_after = queue::fail(&db, job.id, "w1", "out of memory", true, MAX_ATTEMPTS)
        .await
        .unwrap();
    assert_eq!(status_after.as_deref(), Some("queued"));
    assert_eq!(status(&db, g.id).await, "proving");
    assert_eq!(status(&db, g.aggregate).await, "waiting");
}

#[sqlx::test(migrations = "./migrations")]
async fn dead_worker_out_of_attempts_fails_group(db: PgPool) {
    let g = create_group(&db, 2).await;
    // A chunk on its last attempt whose lease ran out.
    sqlx::query(
        "UPDATE proof_requests
         SET status = 'proving', worker_id = 'dead', attempts = $2,
             lease_expires_at = now() - interval '1 second'
         WHERE id = $1",
    )
    .bind(g.chunks[0])
    .bind(MAX_ATTEMPTS)
    .execute(&db)
    .await
    .unwrap();

    let reaped = queue::reap_expired(&db, MAX_ATTEMPTS).await.unwrap();
    assert_eq!(reaped.len(), 1);
    assert_eq!(reaped[0].status, "failed");
    assert_eq!(status(&db, g.id).await, "failed");
    assert_eq!(status(&db, g.aggregate).await, "failed");
    assert_eq!(status(&db, g.chunks[1]).await, "failed");
}
