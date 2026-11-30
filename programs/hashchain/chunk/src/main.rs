//! GUEST: proves one chunk of the hash chain.
//! Input: start state, number of steps, prover id. Output (public): ChunkOutput.
#![no_main]
sp1_zkvm::entrypoint!(main);

use hashchain_lib::{run, ChunkOutput, State};

pub fn main() {
    let start: State = sp1_zkvm::io::read();
    let steps: u64 = sp1_zkvm::io::read();
    let prover: [u8; 32] = sp1_zkvm::io::read();

    let end = run(start, steps);

    sp1_zkvm::io::commit(&ChunkOutput { start, end, steps, prover });
}
