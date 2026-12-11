//! HTTP client for the user API (see orcyn-api `routes/requests.rs`, `routes/groups.rs`).

use std::time::Duration;

use anyhow::{Context, Result, bail};
use orcyn_types::{ProofGroup, ProofMode, ProofRequest};
use reqwest::multipart::{Form, Part};
use reqwest::{RequestBuilder, Response};
use uuid::Uuid;

pub struct Client {
    http: reqwest::Client,
    base: String,
    key: String,
}

impl Client {
    pub fn new(base: &str, key: &str) -> Result<Self> {
        Ok(Client {
            http: reqwest::Client::builder()
                .connect_timeout(Duration::from_secs(10))
                .build()?,
            base: base.trim_end_matches('/').to_string(),
            key: key.to_string(),
        })
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.http
            .get(format!("{}{path}", self.base))
            .bearer_auth(&self.key)
    }

    fn post(&self, path: &str) -> RequestBuilder {
        self.http
            .post(format!("{}{path}", self.base))
            .bearer_auth(&self.key)
    }

    pub async fn create_request(
        &self,
        mode: ProofMode,
        program: Vec<u8>,
        stdin: Vec<u8>,
    ) -> Result<ProofRequest> {
        let form = Form::new()
            .text("mode", mode.as_str())
            .part("program", file(program, "program.elf"))
            .part("stdin", file(stdin, "stdin.bin"));
        json(self.post("/v1/requests").multipart(form).send().await).await
    }

    pub async fn create_group(
        &self,
        mode: ProofMode,
        chunk_program: Vec<u8>,
        aggregator_program: Vec<u8>,
        aggregator_stdin: Vec<u8>,
        chunk_stdins: Vec<Vec<u8>>,
    ) -> Result<ProofGroup> {
        let mut form = Form::new()
            .text("mode", mode.as_str())
            .part("chunk_program", file(chunk_program, "chunk.elf"))
            .part(
                "aggregator_program",
                file(aggregator_program, "aggregator.elf"),
            )
            .part("aggregator_stdin", file(aggregator_stdin, "aggregator.bin"));
        // Multipart keeps field order: the API reads repeated chunk_stdin in chain order.
        for (i, stdin) in chunk_stdins.into_iter().enumerate() {
            form = form.part("chunk_stdin", file(stdin, &format!("chunk-{i}.bin")));
        }
        json(self.post("/v1/groups").multipart(form).send().await).await
    }

    pub async fn request(&self, id: Uuid) -> Result<ProofRequest> {
        json(self.get(&format!("/v1/requests/{id}")).send().await).await
    }

    pub async fn group(&self, id: Uuid) -> Result<ProofGroup> {
        json(self.get(&format!("/v1/groups/{id}")).send().await).await
    }

    pub async fn list(&self, limit: u32) -> Result<Vec<ProofRequest>> {
        json(
            self.get(&format!("/v1/requests?limit={limit}"))
                .send()
                .await,
        )
        .await
    }

    pub async fn proof(&self, id: Uuid) -> Result<Vec<u8>> {
        let response = check(self.get(&format!("/v1/requests/{id}/proof")).send().await).await?;
        Ok(response.bytes().await?.to_vec())
    }
}

fn file(bytes: Vec<u8>, name: &str) -> Part {
    Part::bytes(bytes).file_name(name.to_string())
}

/// Turns errors into readable messages. The API's error body is
/// `{"error":{"code":..,"message":..}}`.
async fn check(sent: reqwest::Result<Response>) -> Result<Response> {
    let response =
        sent.context("could not reach the Orcyn API (is it running? check --api / ORCYN_API_URL)")?;
    let status = response.status();
    if status.is_success() {
        return Ok(response);
    }
    let body = response.text().await.unwrap_or_default();
    let message = serde_json::from_str::<serde_json::Value>(&body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or(body);
    match status.as_u16() {
        401 => bail!("not authorized: {message} (run `orcyn login` or set ORCYN_API_KEY)"),
        _ => bail!("{status}: {message}"),
    }
}

async fn json<T: serde::de::DeserializeOwned>(sent: reqwest::Result<Response>) -> Result<T> {
    Ok(check(sent).await?.json().await?)
}
