use axum::Json;
use axum::extract::{Multipart, Path, State};
use axum::http::StatusCode;
use orcyn_types::{ProofGroup, ProofMode};
use uuid::Uuid;

use crate::auth::AuthedAccount;
use crate::error::ApiError;
use crate::services::groups::{self, GroupUpload};
use crate::state::AppState;

/// POST /v1/groups (multipart/form-data): one request proven by several provers.
///
/// Fields:
/// - `mode`:               final proof mode: compressed | groth16 | plonk
/// - `chunk_program`:      ELF proven once per chunk
/// - `aggregator_program`: ELF that verifies the chunk proofs and links them
/// - `aggregator_stdin`:   the requester's part of the aggregator input (optional)
/// - `chunk_stdin`:        one per chunk, repeated, in chain order
///
/// ```text
/// curl -H "Authorization: Bearer $ORCYN_KEY" -F mode=compressed \
///      -F chunk_program=@chunk.elf -F aggregator_program=@aggregator.elf \
///      -F aggregator_stdin=@agg.bin -F chunk_stdin=@c0.bin -F chunk_stdin=@c1.bin \
///      localhost:8080/v1/groups
/// ```
pub async fn create(
    State(state): State<AppState>,
    account: AuthedAccount,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<ProofGroup>), ApiError> {
    let mut mode: Option<ProofMode> = None;
    let mut chunk_program = None;
    let mut aggregator_program = None;
    let mut aggregator_stdin = Vec::new();
    let mut chunk_stdins = Vec::new();

    while let Some(field) = multipart.next_field().await? {
        let name = field.name().unwrap_or_default().to_string();
        match name.as_str() {
            "mode" => {
                let text = field.text().await?;
                mode = Some(
                    text.parse()
                        .map_err(|e| ApiError::BadRequest(format!("{e}")))?,
                );
            }
            "chunk_program" => chunk_program = Some(field.bytes().await?.to_vec()),
            "aggregator_program" => aggregator_program = Some(field.bytes().await?.to_vec()),
            "aggregator_stdin" => aggregator_stdin = field.bytes().await?.to_vec(),
            // Multipart keeps field order, so repeated fields arrive in chain order.
            "chunk_stdin" => chunk_stdins.push(field.bytes().await?.to_vec()),
            other => return Err(ApiError::BadRequest(format!("unexpected field '{other}'"))),
        }
    }

    let missing = |f: &str| ApiError::BadRequest(format!("missing field '{f}'"));
    let upload = GroupUpload {
        mode: mode.ok_or_else(|| missing("mode"))?,
        chunk_program: chunk_program.ok_or_else(|| missing("chunk_program"))?,
        aggregator_program: aggregator_program.ok_or_else(|| missing("aggregator_program"))?,
        aggregator_stdin,
        chunk_stdins,
    };

    let group = groups::create(&state, account.account_id, upload).await?;
    Ok((StatusCode::CREATED, Json(group)))
}

/// GET /v1/groups/{id}: the group, each chunk's status, and the aggregation job.
pub async fn get(
    State(state): State<AppState>,
    account: AuthedAccount,
    Path(id): Path<Uuid>,
) -> Result<Json<ProofGroup>, ApiError> {
    Ok(Json(groups::get(&state, account.account_id, id).await?))
}
