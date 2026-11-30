# Orcyn Concepts

A plain-language guide to every technical idea used in this project. Each concept is explained first in general, then **in Orcyn** (where it shows up in our code).

Read the parts in order the first time: each builds on the one before.

1. [Zero-knowledge proofs](#1-zero-knowledge-proofs)
2. [SP1, the zkVM](#2-sp1-the-zkvm)
3. [Proof types and recursion](#3-proof-types-and-recursion)
4. [Cross-prover sharding (our innovation)](#4-cross-prover-sharding-our-innovation)
5. [Security properties](#5-security-properties)
6. [Performance](#6-performance)
7. [The prover network (backend)](#7-the-prover-network-backend)
8. [Rust concepts](#8-rust-concepts)
9. [Cloud and infrastructure](#9-cloud-and-infrastructure)
10. [Glossary](#10-glossary)

---

## 1. Zero-knowledge proofs

### Proof (validity proof)
A **proof** is a small piece of data that convinces anyone that a computation was done correctly, **without them redoing it**.

Analogy: a teacher can check a student's answer to a hard maths problem in seconds using a certificate, instead of solving the problem again.

- **Prover:** the party that runs the computation and produces the proof. This is slow and expensive.
- **Verifier:** the party that checks the proof. This is fast and cheap, even on a blockchain.

### Zero-knowledge (ZK)
"Zero-knowledge" means the proof can hide some inputs. In this project we mostly use proofs for **correctness and compression**, not secrecy. Our inputs are visible to the provers (see Limitations in the Blueprint).

### Why this matters
Ethereum can't afford to rerun big computations (for example a whole rollup block). It can afford to check a small proof. Someone must still **produce** the proof, and that takes heavy computers. **A prover network is a marketplace or service that does that heavy work.** That's what Orcyn is.

---

## 2. SP1, the zkVM

### zkVM (zero-knowledge virtual machine)
Normally, to prove something you would design a special maths circuit for it, which is hard. A **zkVM** lets you write a normal program (in Rust) and proves that the program ran correctly. **SP1**, made by Succinct, is the zkVM we use (version 6.10.0).

### RISC-V and ELF
- SP1 runs programs compiled for **RISC-V**, a simple, open processor instruction set.
- The compiled program file is an **ELF** (Executable and Linkable Format) file.
- `cargo prove build` compiles our Rust program to a RISC-V ELF.

### Guest and host
Every SP1 project has two sides:

| | Guest program | Host program (script) |
|---|---|---|
| Runs | **inside** the zkVM | on your Mac or a server, normally |
| Purpose | the computation being proven | prepares inputs, asks SP1 to execute/prove, checks results |
| In Orcyn | `programs/hashchain/chunk`, `programs/hashchain/aggregator` | `programs/hashchain/script` (the `hashchain` tool), `orcyn-worker` |

### Stdin, read, commit, public values
- **Stdin:** the input the host gives the guest. In code: `SP1Stdin::new()` then `stdin.write(&x)`.
- **`sp1_zkvm::io::read()`:** the guest reads an input. These inputs are private to the prover, and not part of the proof.
- **`sp1_zkvm::io::commit(&x)`:** the guest publishes an output. Committed values are the **public values**: the statement the proof is about. Anyone verifying sees them.

**In Orcyn:** the chunk program reads `(start, steps, prover)` and commits `ChunkOutput { start, end, steps, prover }`. The proof then says: *"running the chunk program from `start` for `steps` steps really gives `end`."*

### Cycles
A **cycle** is roughly one RISC-V instruction executed. Proving cost grows with the number of cycles, so **cycles are the main cost unit**. Example: our 1,000-step chunk is 680,895 cycles.

### Execute vs prove
- **Execute:** just run the program inside SP1 and record its outputs and cycle count. **Milliseconds**, little memory. Used for testing and for planning.
- **Prove:** run it *and* produce a proof. **Seconds to hours**, lots of memory.

`hashchain execute` and `hashchain prove` are these two modes.

### Proving key and verifying key (setup)
- `client.setup(ELF)` prepares a program for proving and produces two keys:
  - **Proving key (pk):** used by the prover.
  - **Verifying key (vk):** a short **fingerprint of the program**. A proof is only valid together with the vk of the program that produced it.
- **In Orcyn:** the aggregator is given the chunk program's vk digest (`vk.hash_u32()`). It accepts only proofs from *that exact* chunk program, so nobody can swap in a proof from some other program that outputs the right-looking numbers.

### Mock / CPU / CUDA provers
SP1 has several backends (`EnvProver::{Mock, Cpu, Cuda}`):
- **Mock:** fake proofs, instant. For testing the pipeline only.
- **CPU:** real proofs on the processor. Slower, but runs anywhere. This is what we use (no GPU budget).
- **CUDA:** real proofs on an NVIDIA GPU, much faster. On hold because GCP refused the GPU quota.

---

## 3. Proof types and recursion

SP1 can output proofs at different "levels". Each level wraps the previous one:

| Type | Size | What it's for |
|---|---|---|
| **Core** | large, grows with cycles (MBs) | first step; one proof per internal shard |
| **Compressed** | small, **constant** size | combining proofs; the input to recursion |
| **Groth16 / Plonk** | tiny (~hundreds of bytes) | cheap to verify **on Ethereum** |

- **Groth16** needs a *trusted setup* specific to its circuit (SP1 already did it).
- **Plonk** uses a *universal* setup (one setup reusable for many circuits).
- Both are slightly more expensive to produce than compressed proofs. `native-gnark` is the SP1 feature that makes them in-process (needs Go).

### Recursion
**Recursion** means *a proof that verifies other proofs*. You write a guest program that checks a proof; proving that program gives one proof that stands for all of them.

### Deferred proofs
How SP1 does recursion:

1. The host attaches existing (compressed) proofs to the stdin: `stdin.write_proof(proof, vk)`.
2. The guest calls `sp1_zkvm::lib::verify::verify_sp1_proof(vk_digest, public_values_digest)`. This says: *"a valid proof exists for this program with exactly these public values."*
3. The actual cryptographic check is **deferred**: it happens when SP1 proves the guest, not when it executes it.

Because the check is deferred, **execute mode can skip it**: `.deferred_proof_verification(false)`. That's how we test the aggregator's logic on an 8 GB Mac with no real proofs.

The guest needs the `verify` feature of `sp1-zkvm` to call `verify_sp1_proof`.

### SP1's internal sharding (not ours)
SP1 already splits a big program into internal "shards" and combines them, **but only inside one machine or one operator's cluster**. Our idea (next section) splits across *different, untrusted* provers. Don't confuse the two words.

---

## 4. Cross-prover sharding (our innovation)

### The problem
A large proof on one prover takes a long time. Open prover networks today give **one request to one prover**, so a big job is limited by one machine.

### The idea
Split one job into pieces that **different provers prove in parallel**, then combine the pieces into **one** proof. Nobody has to trust any prover, or the coordinator.

### State machine (step function)
This works for programs shaped like a **state machine**: a step function `f` applied over and over.

```
s₀ → f → s₁ → f → s₂ → f → ... → sₙ
```

Real examples: rollup blocks (each block changes the chain state), transaction batches.

**In Orcyn:** our demo state machine is a **SHA-256 hash chain**: `sᵢ₊₁ = sha256(sᵢ)`. It is simple, deterministic, and splits perfectly. Code: `step()` and `run()` in `programs/hashchain/lib/src/lib.rs`.

### Chunk
A **chunk** is a slice of the steps: "start at state `s`, do `m` steps". Each chunk becomes its own proving job for one prover.

### Checkpoint
A **checkpoint** is the state at a chunk boundary (`s₀, sₘ, s₂ₘ, ...`). To hand out chunks, the coordinator must know where each one starts.

### The three phases
```
1. execute once (cheap)   s₀ ─────────────────────▶ s₃ₘ    record checkpoints s₀, sₘ, s₂ₘ
2. prove in parallel      prover A: s₀  → sₘ
                          prover B: sₘ  → s₂ₘ
                          prover C: s₂ₘ → s₃ₘ
3. aggregate              one proof: "s₀ → s₃ₘ in 3m steps"
```
1. **Execute once.** Execution is thousands of times cheaper than proving, so running the whole thing once to learn the checkpoints costs almost nothing. (In `hashchain`, this is `plan()`.)
2. **Prove chunks in parallel.** Each prover proves its chunk independently.
3. **Aggregate** (below).

### Aggregation and the aggregator
**Aggregation** combines the chunk proofs into one. The **aggregator** is a guest program (`programs/hashchain/aggregator`) that, for each chunk in order:

1. **Verifies the chunk proof** with `verify_sp1_proof`, against the chunk program's vk.
2. **Checks the link:** this chunk's `start` equals the previous chunk's `end`; the first chunk's start equals the requested `s₀`.

If anything is wrong, it **panics**, and a panicking program cannot be proven. Otherwise it commits `AggregateOutput { start, end, total_steps, chunks, chunk_vk }`. Proving the aggregator produces the **final proof**.

### Tree aggregation
With many chunks, one aggregator verifying all of them becomes a bottleneck. Instead, aggregate **in pairs**, then pairs of pairs:

```
            final
          /       \
     agg 1+2     agg 3+4
     /    \      /    \
   c1     c2   c3     c4
```
Every node is a job **any prover can take**, so aggregation work is spread out too. Depth grows only with log₂(chunks).

---

## 5. Security properties

These are the claims the paper must argue. Each one exists in the code.

| Property | Meaning | How Orcyn gets it |
|---|---|---|
| **Soundness** | A false result can never be proven. | Chunk proofs can't be faked (SP1's guarantee); the aggregator rejects gaps, overlaps, and proofs from another program (vk check). |
| **Untrusted checkpoints** | The coordinator can't cheat, even by giving wrong checkpoints. | A wrong checkpoint breaks the chain link, so the outcome is **no proof, never a false proof**. Tested with `--attack bad-checkpoint`. |
| **Ordering** | Chunks can't be reordered. | The link check fails. Tested with `--attack reorder`. |
| **Liveness** | A silent or crashed prover can't stall the job forever. | Leases + heartbeats; a lost lease puts the chunk back in the queue (§7). |
| **No proof theft** | A prover can't copy someone else's proof and claim the reward. | The prover's id is in each chunk's public values, so the copied proof still names the original prover. |

**Why "no proof, never a false proof" matters.** In the bad-checkpoint attack, chunk 2's own proof is *valid*: the prover honestly hashed from the wrong start. It simply doesn't connect to chunk 1. Honest-but-wrong inputs cause a failure, not a lie.

### Threat model
A description of *who might attack and what they can do*. Ours: provers and the coordinator may be malicious; SP1's cryptography is assumed secure.

---

## 6. Performance

### Performance model
```
T_sharded ≈ T_execute + max(T_chunk) + T_aggregate
T_single  ≈ T_prove(whole computation)
```
- Sharding wins when the whole computation is big enough that `max(T_chunk) + T_aggregate` is well below `T_single`.
- More chunks make each chunk smaller but add aggregation work, so there's a **best chunk count** for each job size. Measuring it is experiment A3 in the Blueprint.

### Speed-up
`speed-up = T_single / T_sharded`. A speed-up of 2.5× with 4 provers would be a strong result; the ideal is 4×, and aggregation is what keeps it below that.

### Precompile ("accelerator")
Some operations, such as SHA-256, Keccak and elliptic-curve maths, cost thousands of cycles each when written as normal instructions. SP1 has **precompiles**: dedicated circuits that prove those operations directly, far more cheaply.

You don't call them by hand. SP1 publishes **patched versions** of popular crates (e.g. `sha2`) that use the precompile inside the zkVM and behave normally elsewhere.

**In Orcyn:** `programs/hashchain/Cargo.toml` has

```toml
[patch.crates-io]
sha2 = { git = "https://github.com/sp1-patches/RustCrypto-hashes", tag = "patch-sha2-0.10.9-sp1-6.10.0" }
```

Result: **~4,226 → ~681 cycles per hash step (6.2× fewer)**, with an identical final hash.

**Fewer cycles doesn't mean exactly 6× faster proving**, because the precompile has its own cost. The cloud test measures the real number.

### Peak memory (RSS)
**RSS** (resident set size) is how much RAM a process actually uses. Proving is memory-hungry. Measuring peak RSS tells us which machine size we need. Measure it with `/usr/bin/time -l` on macOS or `/usr/bin/time -v` on Linux.

---

## 7. The prover network (backend)

### Roles
- **Requester:** someone who wants a proof. Uses the CLI or API with an API key.
- **Coordinator** (`orcyn-api`): accepts requests, stores them, hands out jobs, collects proofs.
- **Prover / worker** (`orcyn-worker`): a machine that claims jobs, proves them and submits the proofs.
- **Phase 1 (private network):** Orcyn runs all the provers itself. An open network comes later.

### Job lifecycle
```
queued → assigned → proving → fulfilled
                         ↘ failed → (retry if retryable and attempts < 3) → queued
lease expired → queued
```

### Job queue in Postgres: `FOR UPDATE SKIP LOCKED`
Many workers ask for jobs at the same moment, and two must never get the same one. The claim query locks one queued row with `FOR UPDATE`. `SKIP LOCKED` makes other workers **skip rows already locked** instead of waiting, so each gets a different job, instantly. This turns a normal database table into a safe job queue.

### Lease and heartbeat
- A **lease** is a time-limited claim on a job ("yours for 60 s").
- The worker sends a **heartbeat** every 10 s to extend it.
- If the worker dies, heartbeats stop, the lease expires, and the job goes back to the queue.

### Lease reaper
A background task in `orcyn-api` (started with `tokio::spawn`) that regularly finds expired leases and requeues their jobs.

### 409 Conflict
If a worker's lease was lost (for example it was slow and the job went to someone else), any further call returns HTTP **409**. The worker must drop the job.

### Retryable vs permanent errors
- **Retryable:** e.g. out of memory or a network glitch. Try again, at most 3 attempts.
- **Permanent:** e.g. bad input or the program panicked. Retrying can't help, so the job fails immediately.

### Job groups (to build)
The API addition for sharding:
- a **parent request** is split into **chunk jobs** plus an **aggregation job**;
- the aggregation job becomes claimable only after all chunks are fulfilled.

### Authentication
- **API keys (opaque):** random secret strings. The server stores only a **SHA-256 hash** of each key, so a leaked database doesn't leak keys.
- **Worker token:** a shared secret that workers send to prove they're ours.
- **Constant-time compare:** compare secrets in a way that always takes the same time. A normal compare stops at the first wrong character, and an attacker could time that to guess secrets byte by byte.
- **JWT:** a signed token with claims inside. Planned for later (GitHub login via OAuth device flow), not used yet.

---

## 8. Rust concepts

| Concept | Meaning | In Orcyn |
|---|---|---|
| **Crate** | A Rust package (library or program). | `orcyn-api`, `orcyn-worker`, `hashchain-chunk`… |
| **Workspace** | Several crates built together, sharing one `Cargo.lock` and `target/`. | Root `Cargo.toml`; `programs/hashchain` is its **own** workspace (guests compile to RISC-V, so they're kept apart: `exclude = ["programs"]`). |
| **Cargo.lock** | Records the exact versions of all dependencies, so builds are reproducible. | We had to run `cargo update -p tempfile` once because a pinned version was too old. |
| **Feature flags** | Optional parts of a crate, turned on in `Cargo.toml`. | `sp1-sdk` with `blocking` and `native-gnark`; `sp1-zkvm` with `verify`. |
| **`[patch.crates-io]`** | Replace a dependency everywhere with another source. | SP1's `sha2` precompile patch. |
| **`build.rs`** | A script Cargo runs before compiling a crate. | `script/build.rs` compiles both guest programs to ELFs first. |
| **`include_elf!`** | Embeds a compiled guest ELF in the host binary. | `include_elf!("hashchain-chunk")` |
| **`#![no_std]`** | Code that doesn't use the full standard library (the zkVM has no OS). | `hashchain-lib` |
| **`#![no_main]` + `entrypoint!`** | The guest has no normal `main`; SP1 provides the entry point. | chunk and aggregator |
| **serde / bincode** | Turning structs into bytes and back (serialization). | Public values, `SP1Stdin`, proofs. |
| **`Result` / `?` / `anyhow`** | Errors are values; `?` returns early on an error; `anyhow` makes error handling easy in programs. | Everywhere. |
| **`panic!` / `assert!`** | Crashes the program. In a guest, a panic means *no proof can exist*, so we use it on purpose for security checks. | The aggregator's link check. |
| **async / tokio** | Run many tasks concurrently without one thread each; `tokio` is the async runtime. | API server (axum), heartbeat loop, lease reaper. |
| **axum** | A web framework for HTTP APIs. | `orcyn-api` routes. |
| **sqlx** | Talks to Postgres. Queries must be `&'static str`, so we build them with `concat!` + `macro_rules!`. | `orcyn-api` database code. |
| **Macros** (`macro_rules!`, `concat!`) | Code that writes code at compile time. | the `columns!()` macro for SQL |

**A gotcha from this project:** when a guest panics, `client.execute(...).run()` does **not** return `Err`. It returns `Ok` with a non-zero `report.exit_code`. Always check the exit code.

---

## 9. Cloud and infrastructure

### Google Cloud basics
- **Project:** a container for resources and billing. Ours is `prover-network`.
- **Billing account:** the payment method linked to projects.
- **Budget alert:** sends emails at chosen spend levels. **It does not stop spending**; deleting resources does.
- **Region / zone:** where machines run (region `us-central1`, zone `us-central1-a`). Prices differ by region.
- **Quota:** a limit on how many resources you may use (e.g. 32 CPUs across all regions). The GPU quota was refused.
- **API enablement:** each service (Compute Engine, Kubernetes Engine…) must be switched on per project.

### VMs
- **VM (Compute Engine instance):** a rented computer by the second. `n2-highmem-8` = 8 vCPUs, 64 GB RAM.
- **Spot VM:** spare capacity at a big discount, but Google can take it back at any time. Fine for experiments that can be restarted.
- **`--max-run-duration`:** an automatic deletion timer, a safety net against forgetting a VM.

### Containers and Docker
A **container image** packages a program with everything it needs (OS libraries, binaries) so it runs the same anywhere. **Docker** builds and runs images. We'll build images for `orcyn-api` and `orcyn-worker`.

### Kubernetes (K8s) and GKE
**Kubernetes** runs containers across many machines and keeps them running.

| Term | Meaning |
|---|---|
| **Cluster** | The whole Kubernetes system: a control plane + machines. |
| **Node** | One machine (VM) in the cluster. |
| **Pod** | One running instance of a container (e.g. one worker). |
| **Deployment** | "Keep N copies of this pod running"; restarts them if they crash. |
| **Service** | A stable network address for a set of pods (e.g. the API). |
| **Node pool** | A group of nodes of one machine type (e.g. Spot CPU provers). |
| **GKE** | Google Kubernetes Engine: Google runs the control plane for you. |
| **CloudNativePG** | A Kubernetes operator that runs Postgres inside the cluster (deferred). |

For the demo, the cluster exists only for a few hours, then is deleted.

### Terraform
**Infrastructure as code:** you describe the cloud setup (cluster, node pools, buckets) in files; `terraform apply` creates it, `terraform destroy` deletes it. This makes the temporary demo cluster repeatable.

### GCS
Google Cloud Storage: file storage for programs, inputs and proofs (planned slice 5 of the API).

### Landing page hosting
- **Static export:** Next.js builds the site to plain HTML/CSS/JS files (`output: "export"`).
- **Cloudflare Worker:** serves those files from Cloudflare's edge network. We attached it with **routes** (`orcyn.xyz/*`), so DNS records (and email) stay untouched.

---

## 10. Glossary

| Term | One-line meaning |
|---|---|
| **Aggregator** | Guest program that verifies chunk proofs and checks they link; its proof is the final proof. |
| **Checkpoint** | The state at a chunk boundary. |
| **Chunk** | A slice of the steps, proven by one prover. |
| **Commit** | Publish a value from the guest as part of the public values. |
| **Compressed proof** | A constant-size SP1 proof; input to recursion. |
| **Coordinator** | `orcyn-api`: hands out jobs, collects proofs. |
| **Core proof** | The first, large SP1 proof level. |
| **Cycle** | One zkVM instruction; the unit of proving cost. |
| **Deferred proof** | A proof given to a guest via stdin and checked when the guest is proven. |
| **ELF** | The compiled guest program file. |
| **Execute** | Run without proving: fast, for testing and planning. |
| **Groth16 / Plonk** | Tiny proofs for cheap Ethereum verification. |
| **Guest / host** | Code inside the zkVM / code outside that drives it. |
| **Heartbeat** | Periodic "still working" signal that extends a lease. |
| **Lease** | Time-limited claim on a job. |
| **Liveness** | The system keeps making progress despite failed provers. |
| **Precompile** | Built-in circuit for a costly operation like SHA-256 (our "accelerator"). |
| **Prover** | Machine that produces proofs. |
| **Public values** | The outputs a proof attests to. |
| **Recursion** | A proof that verifies other proofs. |
| **RSS** | Memory a process actually uses. |
| **Sharding (cross-prover)** | Splitting one job across independent provers and combining the results. |
| **Soundness** | A false statement can never be proven. |
| **Spot VM** | Cheap, interruptible cloud machine. |
| **State machine** | A program made of repeated steps `sᵢ₊₁ = f(sᵢ)`. |
| **Tree aggregation** | Combining proofs pairwise in layers. |
| **Verifying key (vk)** | Fingerprint of a program; a proof is checked against it. |
| **Worker** | `orcyn-worker`: the prover software loop (claim → prove → submit). |
| **zkVM** | A virtual machine whose execution can be proven (SP1). |
