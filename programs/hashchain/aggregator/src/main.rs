//! GUEST: verifies chunk proofs and checks that they form one unbroken chain.
//!
//! Input, in the Orcyn aggregation ABI order:
//!   1. the requester's part: the requested start state
//!   2. the chunk program's verifying key digest   (added by the worker)
//!   3. each chunk's public output bytes, in order  (added by the worker)
//!   + the chunk proofs, attached as deferred proofs (added by the worker)
//! Output: AggregateOutput for the whole computation.
//!
//! If anything is wrong, the program panics: then no proof can be produced.
#![no_main]
sp1_zkvm::entrypoint!(main);

use hashchain_lib::{AggregateOutput, ChunkOutput, State};
use sha2::{Digest, Sha256};

pub fn main() {
    let requested_start: State = sp1_zkvm::io::read();
    let chunk_vk: [u32; 8] = sp1_zkvm::io::read();
    let chunk_outputs: Vec<Vec<u8>> = sp1_zkvm::io::read();
    assert!(!chunk_outputs.is_empty(), "no chunks");

    let mut cursor = requested_start;
    let mut total_steps = 0u64;

    for (i, bytes) in chunk_outputs.iter().enumerate() {
        // Check 1: a valid proof exists for the chunk program with exactly these
        // public outputs. The proof itself is supplied by the host as a
        // "deferred proof" and checked when this program is proven.
        let digest: [u8; 32] = Sha256::digest(bytes).into();
        sp1_zkvm::lib::verify::verify_sp1_proof(&chunk_vk, &digest);

        let chunk: ChunkOutput = bincode::deserialize(bytes).expect("invalid chunk output");

        // Check 2 + 3: the first chunk starts at the requested state, and each
        // chunk starts exactly where the previous one ended.
        assert_eq!(chunk.start, cursor, "chunk {i} does not start where the chain is");
        cursor = chunk.end;
        total_steps += chunk.steps;
    }

    sp1_zkvm::io::commit(&AggregateOutput {
        start: requested_start,
        end: cursor,
        total_steps,
        chunks: chunk_outputs.len() as u32,
        chunk_vk,
    });
}
