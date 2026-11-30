//! Shared by the guests and the host: the state machine and the public outputs.
//!
//! The computation is a SHA-256 hash chain: s(i+1) = sha256(s(i)).
//! It is a stand-in for any state machine (rollup blocks, transaction batches):
//! easy to split, and every intermediate state is checkable.
#![no_std]

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

pub type State = [u8; 32];

/// One step of the state machine.
pub fn step(state: &State) -> State {
    Sha256::digest(state).into()
}

/// Applies `steps` steps starting from `start`.
pub fn run(start: State, steps: u64) -> State {
    let mut s = start;
    for _ in 0..steps {
        s = step(&s);
    }
    s
}

/// Public output of one chunk proof.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChunkOutput {
    pub start: State,
    pub end: State,
    pub steps: u64,
    /// Who proved this chunk. Part of the proof, so a copied proof still
    /// names the original prover (prevents claiming another prover's work).
    pub prover: [u8; 32],
}

/// Public output of the aggregation proof: the whole computation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AggregateOutput {
    pub start: State,
    pub end: State,
    pub total_steps: u64,
    pub chunks: u32,
    /// Verifying key digest of the chunk program every chunk proof was checked against.
    pub chunk_vk: [u32; 8],
}
