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
    /// Write the files for `POST /v1/groups`: one stdin per chunk, the
    /// aggregator's stdin, and both ELFs. Proving then happens on Orcyn workers.
    Plan {
        #[arg(long, default_value_t = 3)]
        chunks: u32,
        #[arg(long, default_value_t = 1000)]
        steps: u64,
        #[arg(long, value_enum)]
        attack: Option<Attack>,
        /// Output directory.
        #[arg(long, default_value = "group")]
        out: std::path::PathBuf,
    },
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
    /// Append one result row to this CSV file (header written if new).
    #[arg(long)]
    csv: Option<std::path::PathBuf>,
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

/// The requester's part of the aggregator input: the start state the whole
/// chain must begin from. The worker appends the rest (Orcyn aggregation ABI).
fn aggregator_stdin(start: State) -> SP1Stdin {
    let mut s = SP1Stdin::new();
    s.write(&start);
    s
}

fn genesis() -> State {
    Sha256::digest(b"orcyn genesis").into()
}

fn write_plan(chunks: u32, steps: u64, attack: Option<Attack>, out: &std::path::Path) -> Result<()> {
    let start = genesis();
    let mut cps = plan(start, chunks, steps);
    if let Some(Attack::BadCheckpoint) = attack {
        cps[1][0] ^= 1;
    }
    let mut order: Vec<u32> = (0..chunks).collect();
    if let Some(Attack::Reorder) = attack {
        order.swap(0, 1);
    }
    std::fs::create_dir_all(out)?;
    for (slot, i) in order.iter().enumerate() {
        let stdin = chunk_stdin(cps[*i as usize], steps, prover_id(*i));
        std::fs::write(out.join(format!("chunk-{slot}.bin")), bincode::serialize(&stdin)?)?;
    }
    std::fs::write(out.join("aggregator.bin"), bincode::serialize(&aggregator_stdin(start))?)?;
    std::fs::write(out.join("chunk.elf"), &*CHUNK_ELF)?;
    std::fs::write(out.join("aggregator.elf"), &*AGGREGATOR_ELF)?;
    println!("wrote {chunks} chunk stdins, aggregator.bin, chunk.elf, aggregator.elf to {}", out.display());
    println!("expected end state: {}", hex::encode(cps.last().unwrap()));
    Ok(())
}

fn main() -> Result<()> {
    sp1_sdk::utils::setup_logger();
    let cli = Cli::parse();
    let (opts, proving) = match &cli.cmd {
        Cmd::Execute(o) => (o, false),
        Cmd::Prove(o) => (o, true),
        Cmd::Plan { chunks, steps, attack, out } => return write_plan(*chunks, *steps, *attack, out),
    };

    let start = genesis();
    let mut cps = plan(start, opts.chunks, opts.steps);
    let expected_end = *cps.last().unwrap();
    println!("plan: {} chunks x {} steps, end = {}", opts.chunks, opts.steps, hex::encode(expected_end));

    if let Some(Attack::BadCheckpoint) = opts.attack {
        cps[1][0] ^= 1; // chunk 2 (index 1) starts from a wrong state
        println!("attack: checkpoint 1 flipped by one bit");
    }

    let client = ProverClient::from_env();
    let mut m = Metrics::new(proving, opts);

    let t = Instant::now();
    let chunk_pk = client.setup(CHUNK_ELF).context("setup chunk")?;
    let chunk_vk = chunk_pk.verifying_key().clone();
    m.chunk_setup_s = secs(t);
    println!("setup chunk program: {:.2}s (vk {})", m.chunk_setup_s, chunk_vk.bytes32());

    // Step 2: every chunk independently (in the network: different provers, in parallel).
    let mut outputs: Vec<Vec<u8>> = Vec::new();
    let mut proofs = Vec::new();
    for i in 0..opts.chunks {
        let stdin = chunk_stdin(cps[i as usize], opts.steps, prover_id(i));

        // Execute first (cheap): gives the cycle count, also in prove mode.
        let t = Instant::now();
        let (pv, report) = client.execute(CHUNK_ELF, stdin.clone()).run().context("execute chunk")?;
        m.execute_s += secs(t);
        let cycles = report.total_instruction_count();
        m.chunk_cycles = m.chunk_cycles.max(cycles);
        let mut pv = pv.to_vec();

        if proving {
            let t = Instant::now();
            let proof = client.prove(&chunk_pk, stdin).compressed().run().context("prove chunk")?;
            let dt = secs(t);
            m.chunk_prove_max_s = m.chunk_prove_max_s.max(dt);
            m.chunk_prove_sum_s += dt;
            m.chunk_proof_bytes = bincode::serialize(&proof)?.len();
            pv = proof.public_values.to_vec();
            proofs.push(proof);
            println!("  chunk {i}: {cycles} cycles, proved in {dt:.2}s, {} bytes", m.chunk_proof_bytes);
        } else {
            println!("  chunk {i}: {cycles} cycles");
        }
        let out: ChunkOutput = bincode::deserialize(&pv)?;
        println!("  chunk {i}: {} -> {}", short(&out.start), short(&out.end));
        outputs.push(pv);
    }

    if let Some(Attack::Reorder) = opts.attack {
        outputs.swap(0, 1);
        if proving { proofs.swap(0, 1); }
        println!("attack: chunks 0 and 1 swapped");
    }

    // Step 3: aggregate.
    // Orcyn aggregation ABI: requester's part, then vk, outputs, proofs.
    let mut stdin = aggregator_stdin(start);
    stdin.write(&chunk_vk.hash_u32());
    stdin.write(&outputs);
    for p in &proofs {
        let SP1Proof::Compressed(inner) = &p.proof else { bail!("expected compressed proof") };
        stdin.write_proof((**inner).clone(), chunk_vk.vk.clone());
    }

    // Execute the aggregator first: cycle count + the chain checks, without real proofs.
    let executed = client
        .execute(AGGREGATOR_ELF, stdin.clone())
        .deferred_proof_verification(false)
        .run()
        .map_err(anyhow::Error::from)
        .and_then(|(pv, report)| {
            m.agg_cycles = report.total_instruction_count();
            match report.exit_code {
                // A guest panic is not an Err: it shows up as a non-zero exit code.
                0 => Ok(pv.to_vec()),
                code => Err(anyhow::anyhow!("aggregator panicked (exit code {code})")),
            }
        });

    // Prove only if execution passed (a panicking program cannot be proven anyway).
    let result = match (proving, executed) {
        (true, Ok(_)) => {
            let t = Instant::now();
            let agg_pk = client.setup(AGGREGATOR_ELF).context("setup aggregator")?;
            m.agg_setup_s = secs(t);
            let t = Instant::now();
            client.prove(&agg_pk, stdin).compressed().run().map_err(anyhow::Error::from).and_then(|p| {
                m.agg_prove_s = secs(t);
                m.agg_proof_bytes = bincode::serialize(&p)?.len();
                client.verify(&p, agg_pk.verifying_key(), None).context("aggregate proof must verify")?;
                Ok(p.public_values.to_vec())
            })
        }
        (_, r) => r,
    };

    let outcome = match result {
        Ok(pv) => {
            let agg: AggregateOutput = bincode::deserialize(&pv)?;
            println!("aggregate OK: {} chunks, {} steps, {} cycles, end = {}", agg.chunks, agg.total_steps, m.agg_cycles, hex::encode(agg.end));
            if proving {
                println!("  aggregator setup {:.2}s, prove {:.2}s, {} bytes", m.agg_setup_s, m.agg_prove_s, m.agg_proof_bytes);
            }
            if agg.end != expected_end { bail!("end state does not match the single-run result"); }
            println!("matches single run: yes");
            if opts.attack.is_some() { "attack-not-caught" } else { "ok" }
        }
        Err(e) => {
            println!("aggregate REJECTED: {e}");
            if opts.attack.is_some() { "rejected" } else { "honest-rejected" }
        }
    };
    m.outcome = outcome;
    m.report(opts.csv.as_deref())?;
    match outcome {
        "ok" | "rejected" => Ok(()),
        o => bail!("unexpected outcome: {o}"),
    }
}

fn secs(t: Instant) -> f64 {
    t.elapsed().as_secs_f64()
}

/// One row of results for the paper (`paper/results/*.csv`).
/// Peak memory is measured outside, with `/usr/bin/time -v` (Linux) or `-l` (macOS).
struct Metrics {
    mode: &'static str,
    chunks: u32,
    steps: u64,
    attack: &'static str,
    chunk_setup_s: f64,
    execute_s: f64,
    chunk_cycles: u64,
    chunk_prove_max_s: f64,
    chunk_prove_sum_s: f64,
    chunk_proof_bytes: usize,
    agg_cycles: u64,
    agg_setup_s: f64,
    agg_prove_s: f64,
    agg_proof_bytes: usize,
    outcome: &'static str,
}

impl Metrics {
    const HEADER: &'static str = "mode,chunks,steps_per_chunk,attack,chunk_setup_s,execute_s,chunk_cycles_max,chunk_prove_max_s,chunk_prove_sum_s,chunk_proof_bytes,agg_cycles,agg_setup_s,agg_prove_s,agg_proof_bytes,est_parallel_s,outcome";

    fn new(proving: bool, o: &Opts) -> Self {
        Self {
            mode: if proving { "prove" } else { "execute" },
            chunks: o.chunks,
            steps: o.steps,
            attack: match o.attack { None => "none", Some(Attack::BadCheckpoint) => "bad-checkpoint", Some(Attack::Reorder) => "reorder" },
            chunk_setup_s: 0.0, execute_s: 0.0, chunk_cycles: 0, chunk_prove_max_s: 0.0, chunk_prove_sum_s: 0.0,
            chunk_proof_bytes: 0, agg_cycles: 0, agg_setup_s: 0.0, agg_prove_s: 0.0, agg_proof_bytes: 0, outcome: "",
        }
    }

    fn report(&self, csv: Option<&std::path::Path>) -> Result<()> {
        // Performance model: T_sharded ≈ T_execute + max(T_chunk) + T_aggregate.
        let est = self.execute_s + self.chunk_prove_max_s + self.agg_prove_s;
        let row = format!(
            "{},{},{},{},{:.3},{:.3},{},{:.3},{:.3},{},{},{:.3},{:.3},{},{:.3},{}",
            self.mode, self.chunks, self.steps, self.attack, self.chunk_setup_s, self.execute_s, self.chunk_cycles,
            self.chunk_prove_max_s, self.chunk_prove_sum_s, self.chunk_proof_bytes, self.agg_cycles,
            self.agg_setup_s, self.agg_prove_s, self.agg_proof_bytes, est, self.outcome
        );
        println!("csv: {row}");
        if let Some(path) = csv {
            use std::io::Write;
            let new_file = !path.exists();
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path)?;
            if new_file { writeln!(f, "{}", Self::HEADER)?; }
            writeln!(f, "{row}")?;
            println!("appended to {}", path.display());
        }
        Ok(())
    }
}

fn short(s: &State) -> String {
    hex::encode(&s[..4])
}
