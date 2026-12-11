//! Wraps sp1-sdk: turns (ELF, stdin, mode) into proof bytes.

use std::collections::HashMap;
use std::time::Instant;

use anyhow::Context;
use orcyn_types::ProofMode;
use sp1_sdk::env::{EnvProver, EnvProvingKey};
use sp1_sdk::{
    CpuProver, Elf, HashableKey, MockProver, ProveRequest, Prover as _, ProvingKey as _, SP1Proof,
    SP1ProofWithPublicValues, SP1Stdin,
};

use crate::config::ProverKind;

/// Why a proof attempt failed, and whether trying again could help.
#[derive(Debug, thiserror::Error)]
#[error("{message}")]
pub struct ProveError {
    pub message: String,
    /// false = the input is bad (invalid ELF/stdin, program panics):
    /// every retry would fail the same way.
    pub retryable: bool,
}

impl ProveError {
    fn permanent(err: impl std::fmt::Display) -> Self {
        ProveError {
            message: err.to_string(),
            retryable: false,
        }
    }
    fn temporary(err: impl std::fmt::Display) -> Self {
        ProveError {
            message: err.to_string(),
            retryable: true,
        }
    }
}

pub struct Prover {
    sp1: EnvProver,
    /// Mock proofs contain no real recursion proof, so an aggregator can't
    /// check them: in mock mode the in-program proof checks are skipped.
    mock: bool,
    /// Proving keys by program hash. `setup` is expensive and the same
    /// program is often proved many times, so each key is computed once.
    keys: HashMap<String, EnvProvingKey>,
}

impl Prover {
    pub async fn new(kind: ProverKind) -> anyhow::Result<Self> {
        // EnvProver is SP1's "one of several provers" enum. We pick the
        // variant from our own config instead of the SP1_PROVER env var.
        let sp1 = match kind {
            ProverKind::Mock => EnvProver::Mock(MockProver::new().await),
            ProverKind::Cpu => EnvProver::Cpu(CpuProver::new().await),
            ProverKind::Cuda => cuda_prover().await?,
        };
        Ok(Prover {
            sp1,
            mock: matches!(kind, ProverKind::Mock),
            keys: HashMap::new(),
        })
    }

    /// Executes, proves, verifies. Returns the bincode-serialized
    /// `SP1ProofWithPublicValues`, the same format as `proof.save(path)`.
    pub async fn prove(
        &mut self,
        program_hash: &str,
        elf: Vec<u8>,
        stdin: &[u8],
        mode: ProofMode,
    ) -> Result<Vec<u8>, ProveError> {
        let stdin = parse_stdin(stdin)?;
        self.prove_stdin(program_hash, Elf::from(elf), stdin, mode)
            .await
    }

    /// Proves a group's aggregation job. Builds the aggregator input in the
    /// Orcyn aggregation ABI order, then proves it like any other job:
    ///
    /// 1. the requester's part (`requester_stdin`, may be empty)
    /// 2. the chunk program's verifying key digest (`[u32; 8]`)
    /// 3. the chunk public values, in chain order (`Vec<Vec<u8>>`)
    /// + every chunk proof attached as a deferred proof, checked by SP1
    ///   when the aggregator calls `verify_sp1_proof`.
    pub async fn aggregate(
        &mut self,
        program_hash: &str,
        elf: Vec<u8>,
        requester_stdin: &[u8],
        chunk_program_hash: &str,
        chunk_elf: Vec<u8>,
        chunk_proofs: Vec<Vec<u8>>,
        mode: ProofMode,
    ) -> Result<Vec<u8>, ProveError> {
        let mut stdin = if requester_stdin.is_empty() {
            SP1Stdin::new()
        } else {
            parse_stdin(requester_stdin)?
        };

        let chunk_vk = self
            .proving_key(chunk_program_hash, Elf::from(chunk_elf))
            .await?
            .verifying_key()
            .clone();
        stdin.write(&chunk_vk.hash_u32());

        let mut outputs = Vec::with_capacity(chunk_proofs.len());
        let mut proofs = Vec::with_capacity(chunk_proofs.len());
        for (index, bytes) in chunk_proofs.iter().enumerate() {
            let proof: SP1ProofWithPublicValues = bincode::deserialize(bytes).map_err(|e| {
                ProveError::permanent(format!("chunk {index}: not an SP1 proof: {e}"))
            })?;
            outputs.push(proof.public_values.to_vec());
            match proof.proof {
                SP1Proof::Compressed(inner) => proofs.push(*inner),
                _ => {
                    return Err(ProveError::permanent(format!(
                        "chunk {index}: not a compressed proof"
                    )));
                }
            }
        }
        stdin.write(&outputs);
        for proof in proofs {
            stdin.write_proof(proof, chunk_vk.vk.clone());
        }
        tracing::info!(chunks = outputs.len(), "aggregator input built");

        self.prove_stdin(program_hash, Elf::from(elf), stdin, mode)
            .await
    }

    /// Setup is expensive and the same program is often proved many times,
    /// so each proving key is computed once per program hash.
    async fn proving_key(
        &mut self,
        program_hash: &str,
        elf: Elf,
    ) -> Result<&EnvProvingKey, ProveError> {
        if !self.keys.contains_key(program_hash) {
            let started = Instant::now();
            let pk = self
                .sp1
                .setup(elf)
                .await
                .map_err(|e| ProveError::permanent(format!("setup failed: {e}")))?;
            tracing::info!(
                took_ms = started.elapsed().as_millis() as u64,
                "proving key ready"
            );
            self.keys.insert(program_hash.to_string(), pk);
        }
        Ok(&self.keys[program_hash])
    }

    async fn prove_stdin(
        &mut self,
        program_hash: &str,
        elf: Elf,
        stdin: SP1Stdin,
        mode: ProofMode,
    ) -> Result<Vec<u8>, ProveError> {
        let check_deferred = !self.mock;

        // 1. Execute first: cheap compared to proving, and catches programs
        //    that panic before we spend minutes (or GPU money) on them.
        let started = Instant::now();
        // SP1 publishes the last 2 KiB of the program's stderr here, which
        // includes the panic message if the program panics.
        let (stderr_tx, stderr_rx) = tokio::sync::watch::channel(String::new());
        let (_, report) = self
            .sp1
            .execute(elf.clone(), stdin.clone())
            .deferred_proof_verification(check_deferred)
            .stderr(stderr_tx)
            .await
            .map_err(|e| ProveError::permanent(format!("program execution failed: {e}")))?;
        tracing::info!(
            cycles = report.total_instruction_count(),
            exit_code = report.exit_code,
            took_ms = started.elapsed().as_millis() as u64,
            "program executed"
        );
        // A panic inside the program is not an Err from SP1: it shows up as a
        // non-zero exit code. Such a program can never be proven, so retrying
        // is pointless. (This is how a rejected aggregation ends, e.g. a chunk
        // that doesn't link to the previous one.)
        if report.exit_code != 0 {
            let reason = panic_message(&stderr_rx.borrow());
            return Err(ProveError::permanent(format!("program panicked: {reason}")));
        }

        // 2. Proving key (cached per program).
        self.proving_key(program_hash, elf).await?;
        let pk = &self.keys[program_hash];

        // 3. Prove. This is the slow part.
        let started = Instant::now();
        let request = self
            .sp1
            .prove(pk, stdin)
            .deferred_proof_verification(check_deferred);
        let proof = match mode {
            ProofMode::Core => request.core().await,
            ProofMode::Compressed => request.compressed().await,
            ProofMode::Groth16 => request.groth16().await,
            ProofMode::Plonk => request.plonk().await,
        }
        // Execution already succeeded, so a proving failure is most likely
        // resources (memory, GPU): worth retrying on another worker.
        .map_err(|e| ProveError::temporary(format!("proving failed: {e}")))?;
        tracing::info!(
            took_ms = started.elapsed().as_millis() as u64,
            "proof generated"
        );

        // 4. Never hand out a proof we haven't checked ourselves.
        self.sp1
            .verify(&proof, pk.verifying_key(), None)
            .map_err(|e| {
                ProveError::temporary(format!("generated proof failed verification: {e}"))
            })?;

        bincode::serialize(&proof)
            .context("serializing proof")
            .map_err(ProveError::temporary)
    }
}

/// The panic message from a Rust program's stderr: the line after
/// "panicked at <file>:<line>:", without assert boilerplate.
fn panic_message(stderr: &str) -> String {
    let mut lines = stderr.lines();
    let message = lines
        .by_ref()
        .find(|l| l.contains("panicked at"))
        .and_then(|_| lines.next())
        .or_else(|| stderr.lines().rev().find(|l| !l.trim().is_empty()))
        .unwrap_or("no message (see the worker log)");
    message
        .trim()
        .trim_start_matches("assertion `left == right` failed: ")
        .trim_start_matches("assertion failed: ")
        .to_string()
}

fn parse_stdin(bytes: &[u8]) -> Result<SP1Stdin, ProveError> {
    bincode::deserialize(bytes)
        .map_err(|e| ProveError::permanent(format!("stdin is not a serialized SP1Stdin: {e}")))
}

#[cfg(feature = "cuda")]
async fn cuda_prover() -> anyhow::Result<EnvProver> {
    // Starts SP1's GPU server (~/.sp1/bin/sp1-gpu-server) as a child process.
    Ok(EnvProver::Cuda(
        sp1_sdk::ProverClient::builder().cuda().build().await,
    ))
}

#[cfg(not(feature = "cuda"))]
async fn cuda_prover() -> anyhow::Result<EnvProver> {
    anyhow::bail!("this binary was built without the `cuda` feature (Linux + NVIDIA only)")
}

#[cfg(test)]
mod tests {
    use super::panic_message;

    #[test]
    fn extracts_the_panic_reason() {
        let stderr = "thread '<unnamed>' (1) panicked at aggregator/src/main.rs:34:9:\n\
                      assertion `left == right` failed: chunk 1 does not start where the chain is\n  \
                      left: [95, 156]\n right: [94, 156]\nnote: run with `RUST_BACKTRACE=1`\n";
        assert_eq!(
            panic_message(stderr),
            "chunk 1 does not start where the chain is"
        );
    }

    #[test]
    fn falls_back_to_the_last_line() {
        assert_eq!(panic_message("something odd\n"), "something odd");
        assert_eq!(panic_message(""), "no message (see the worker log)");
    }
}
