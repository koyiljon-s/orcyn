//! HOST: drives the sharded hash-chain demo.
//!
//!   hashchain execute --chunks 3 --steps 1000            # happy path, no proofs
//!   hashchain execute ... --attack bad-checkpoint         # a lying chunk start
//!   hashchain execute ... --attack reorder                # chunks out of order
//!   hashchain prove   --chunks 2 --steps 100              # real recursion (cloud VM)
//!
//! `execute` runs the zkVM without proving: it checks all the logic in seconds.
//! The aggregator's `verify_sp1_proof` calls are skipped there
//! (`deferred_proof_verification(false)`); `prove` checks them for real.

use std::time::Instant;

use anyhow::{bail, Context, Result};
use clap::{Parser, Subcommand, ValueEnum};
use hashchain_lib::{run, AggregateOutput, ChunkOutput, State};
use sha2::{Digest, Sha256};
use sp1_sdk::{
    blocking::{ProveRequest, Prover, ProverClient},
    include_elf, Elf, HashableKey, ProvingKey, SP1Proof, SP1Stdin,
};

const CHUNK_ELF: Elf = include_elf!("hashchain-chunk");
const AGGREGATOR_ELF: Elf = include_elf!("hashchain-aggregator");

#[derive(Parser)]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Execute chunks + aggregator without proving.
    Execute(Opts),
    /// Prove chunks (compressed) and aggregate them with recursion.
    Prove(Opts),
}

#[derive(clap::Args)]
struct Opts {
    #[arg(long, default_value_t = 3)]
    chunks: u32,
    /// Steps per chunk.
    #[arg(long, default_value_t = 1000)]
    steps: u64,
    #[arg(long, value_enum)]
    attack: Option<Attack>,
}

#[derive(Clone, Copy, ValueEnum)]
enum Attack {
    /// The coordinator hands chunk 2 a wrong start state.
    BadCheckpoint,
    /// The chunk outputs reach the aggregator out of order.
    Reorder,
}

/// Step 1 of the protocol: execute once, cheaply, and record the checkpoints.
/// For a hash chain, plain native execution gives the same states as the zkVM.
fn plan(start: State, chunks: u32, steps: u64) -> Vec<State> {
    let mut cps = vec![start];
    for _ in 0..chunks {
        cps.push(run(*cps.last().unwrap(), steps));
    }
    cps
}

fn prover_id(i: u32) -> [u8; 32] {
    Sha256::digest(format!("prover-{i}")).into()
}

fn chunk_stdin(start: State, steps: u64, prover: [u8; 32]) -> SP1Stdin {
    let mut s = SP1Stdin::new();
    s.write(&start);
    s.write(&steps);
    s.write(&prover);
    s
}

fn main() -> Result<()> {
    sp1_sdk::utils::setup_logger();
    let cli = Cli::parse();
    let (opts, proving) = match &cli.cmd {
        Cmd::Execute(o) => (o, false),
        Cmd::Prove(o) => (o, true),
    };

    let start: State = Sha256::digest(b"orcyn genesis").into();
    let mut cps = plan(start, opts.chunks, opts.steps);
    let expected_end = *cps.last().unwrap();
    println!("plan: {} chunks x {} steps, end = {}", opts.chunks, opts.steps, hex::encode(expected_end));

    if let Some(Attack::BadCheckpoint) = opts.attack {
        cps[1][0] ^= 1; // chunk 2 (index 1) starts from a wrong state
        println!("attack: checkpoint 1 flipped by one bit");
    }

    let client = ProverClient::from_env();
    let t = Instant::now();
    let chunk_pk = client.setup(CHUNK_ELF).context("setup chunk")?;
    let chunk_vk = chunk_pk.verifying_key().clone();
    println!("setup chunk program: {:.1?} (vk {})", t.elapsed(), chunk_vk.bytes32());

    // Step 2: every chunk independently (in the network: different provers, in parallel).
    let mut outputs: Vec<Vec<u8>> = Vec::new();
    let mut proofs = Vec::new();
    for i in 0..opts.chunks {
        let stdin = chunk_stdin(cps[i as usize], opts.steps, prover_id(i));
        let t = Instant::now();
        let pv = if proving {
            let proof = client.prove(&chunk_pk, stdin).compressed().run().context("prove chunk")?;
            let pv = proof.public_values.to_vec();
            proofs.push(proof);
            pv
        } else {
            let (pv, report) = client.execute(CHUNK_ELF, stdin).run().context("execute chunk")?;
            println!("  chunk {i}: {} cycles", report.total_instruction_count());
            pv.to_vec()
        };
        let out: ChunkOutput = bincode::deserialize(&pv)?;
        println!("  chunk {i}: {} -> {} in {:.1?}", short(&out.start), short(&out.end), t.elapsed());
        outputs.push(pv);
    }

    if let Some(Attack::Reorder) = opts.attack {
        outputs.swap(0, 1);
        if proving { proofs.swap(0, 1); }
        println!("attack: chunks 0 and 1 swapped");
    }

    // Step 3: aggregate.
    let mut stdin = SP1Stdin::new();
    stdin.write(&chunk_vk.hash_u32());
    stdin.write(&start);
    stdin.write(&outputs);
    for p in &proofs {
        let SP1Proof::Compressed(inner) = &p.proof else { bail!("expected compressed proof") };
        stdin.write_proof((**inner).clone(), chunk_vk.vk.clone());
    }

    let t = Instant::now();
    let result = if proving {
        let agg_pk = client.setup(AGGREGATOR_ELF).context("setup aggregator")?;
        client.prove(&agg_pk, stdin).compressed().run().map(|p| {
            client.verify(&p, agg_pk.verifying_key(), None).expect("aggregate proof must verify");
            p.public_values.to_vec()
        }).map_err(anyhow::Error::from)
    } else {
        client
            .execute(AGGREGATOR_ELF, stdin)
            .deferred_proof_verification(false)
            .run()
            .map_err(anyhow::Error::from)
            .and_then(|(pv, report)| match report.exit_code {
                // A guest panic is not an Err: it shows up as a non-zero exit code.
                0 => Ok(pv.to_vec()),
                code => Err(anyhow::anyhow!("aggregator panicked (exit code {code})")),
            })
    };

    match result {
        Ok(pv) => {
            let agg: AggregateOutput = bincode::deserialize(&pv)?;
            println!("aggregate OK in {:.1?}: {} chunks, {} steps, end = {}", t.elapsed(), agg.chunks, agg.total_steps, hex::encode(agg.end));
            if agg.end != expected_end { bail!("end state does not match the single-run result"); }
            println!("matches single run: yes");
            if opts.attack.is_some() { bail!("attack was NOT caught"); }
        }
        Err(e) => {
            println!("aggregate REJECTED: {e}");
            if opts.attack.is_none() { bail!("honest run was rejected"); }
            println!("attack caught: no proof produced");
        }
    }
    Ok(())
}

fn short(s: &State) -> String {
    hex::encode(&s[..4])
}
