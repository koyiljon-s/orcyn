# Orcyn Blueprint

Orcyn is a zero-knowledge prover network for SP1 programs, inspired by the Succinct Prover Network.
Users submit an SP1 program (ELF) plus input, and the network returns a verifiable proof.

**Current goals**
- **Professor review, ~2026-12-14:** a working demo and a Bitcoin-style whitepaper (LaTeX) presenting something new: **cross-prover sharding** ([§6](#6-cross-prover-sharding-core-innovation)).
  - Whitepaper title: **Orcyn: Parallel Zero-Knowledge Proving Across Untrusted Provers**
  - One-line summary: *One proof request, executed once, proven in parallel by independent provers, and combined into a single proof that requires trusting none of them.*
- **Y Combinator application:** landing page live at [orcyn.xyz](https://orcyn.xyz).
- **Learning:** first large project in Rust and Kubernetes.

---

## 1. Strategy

| Phase | Scope | Goal |
|---|---|---|
| **Phase 1: Private network (demo)** | Orcyn operates all provers (CPU workers) itself; one job can be split across several provers ([§6](#6-cross-prover-sharding-core-innovation)). No "prover" user type. | Show the core value: *submit program → get verified ZK proof* |
| **Phase 2: Production service** | Billing, quotas, OAuth login, observability, multi-region | Real users |
| **Phase 3: Open network** | External provers, staking, bidding/assignment, slashing, on-chain settlement, explorer | Decentralized marketplace |

**Key rule for Phase 1:** workers talk to the API only through a clean HTTP protocol
(`claim` / `heartbeat` / `submit`) and never touch the database directly. A worker can therefore
run anywhere with HTTPS access to the API: on GKE, on RunPod, or (Phase 3) on someone else's
hardware. An external prover is just a worker run by someone else, plus staking and verification,
so no rewrite is needed.

---

## 2. Decisions

- **Language:** Rust (Cargo workspace)
- **Proving stack:** SP1 **6.10.0** (`sp1-sdk`), mock / CPU / CUDA provers. Details in [§5](#5-proving-with-sp1).
- **Budget: a few dollars, paid by the hour** (research needs real machines; no GCP credits)
  - No GPUs, no RunPod, no always-on cloud services
  - Develop on the MacBook (8 GB RAM: execute + mock proofs); **real proofs on Spot CPU machines** created per session and deleted after
  - Safety rails: budget alert, VMs with an automatic delete time, everything labelled `orcyn`, check nothing is left running after each session
  - Landing page on Cloudflare's free plan
- **Orchestration:** demo on plain GCP VMs with Docker (`deploy/vm/` scripts, created and deleted per session). GKE (Kubernetes) after the review, with plain manifests or Helm
- **Infrastructure as code:** shell scripts + `gcloud` for now; Terraform only if the setup grows (the unused `infra/terraform` was removed 2026-12-06)
- **Database:** PostgreSQL, also the job queue (`FOR UPDATE SKIP LOCKED`). Demo cluster: a simple Postgres container (data is throwaway). CloudNativePG with backups later. Local dev: `deploy/local/docker-compose.yml`
- **Artifacts:** local disk in development and in the demo cluster (a volume); GCS later
- **Redis:** not used in Phase 1; add only if needed
- **Interface:** CLI-first (`orcyn`), backed by a Rust SDK. Web dashboard is deferred.
- **Auth:** opaque API keys for users (Phase 1: created by an admin command; Phase 2: issued after GitHub device-flow login). Workers use a shared token. See [§9](#9-authentication).
- **Frontend:** not required for auth. GitHub hosts the device-flow approval page. A dashboard is optional.
- **Domain:** `orcyn.xyz`

### Subdomains

| Subdomain | Purpose |
|---|---|
| `orcyn.xyz`, `www.orcyn.xyz` | Landing page (`web/`), **live** on Cloudflare; later `install.sh` |
| `api.orcyn.xyz` | Prove API (used by CLI/SDK and external workers), not deployed yet |
| `app.orcyn.xyz` | Optional dashboard (later, only if users ask) |
| `docs.orcyn.xyz` | Documentation (later) |
| `rpc.orcyn.xyz` | External prover endpoint (Phase 3) |
| `explorer.orcyn.xyz` | Public proof request explorer (Phase 3) |

---

## 3. Repository Structure

```
orcyn/
├── Cargo.toml                  # Rust workspace root (excludes programs/)
├── crates/
│   ├── orcyn-types/            # Shared types: ProofRequest, JobStatus, JobKind, ProofGroup, worker protocol
│   ├── orcyn-api/              # Axum server + orcyn-admin binary
│   │   ├── .env.example
│   │   ├── migrations/         # SQL migrations (sqlx), run on startup (0005: job timing)
│   │   ├── tests/              # job_groups.rs: queue rules against real Postgres
│   │   └── src/
│   │       ├── main.rs, lib.rs, config.rs, state.rs, error.rs, db.rs, storage.rs
│   │       ├── auth/           # AuthedAccount (API key), AuthedWorker (worker token)
│   │       ├── routes/         # /health, /ready, /v1/me, /v1/requests, /v1/groups, /v1/workers/*
│   │       ├── services/       # keys, requests, groups, queue (business rules)
│   │       ├── repo/           # Postgres queries
│   │       ├── tasks/          # lease_reaper (background task)
│   │       └── bin/admin.rs    # orcyn-admin create-key
│   ├── orcyn-worker/           # Claims jobs, proves with SP1 (mock|cpu|cuda), aggregates groups, submits
│   │   ├── .env.example
│   │   └── src/                # main, config, api (client), prover (sp1), runner (one job)
│   └── orcyn-cli/              # `orcyn`: login, prove, prove-group, status --watch, download, list
├── programs/                   # SP1 programs, each its own workspace
│   ├── fibonacci/              # SP1 template: lib/, program/ (guest), script/ (host + stdin tool)
│   └── hashchain/              # sharding workload: lib, chunk, aggregator, script (execute|prove|plan)
├── deploy/
│   ├── docker/                 # api.Dockerfile, worker.Dockerfile (multi-stage, non-root)
│   ├── cloudbuild.yaml         # builds both images on Cloud Build → Artifact Registry
│   ├── vm/                     # Session B / live demo on plain GCP VMs (up, run, scale, down)
│   └── local/
│       └── docker-compose.yml  # Postgres for local dev (host port 5433)
├── .github/workflows/
│   └── release-cli.yml         # tag vX.Y.Z → orcyn binaries for macOS/Linux → GitHub Release
├── docs/                       # BluePrint.md (this), Concepts.md (concept guide)
├── web/                        # Landing page (Next.js static export → Cloudflare); public/install.sh
└── paper/                      # whitepaper notes (README.md) and results/ (CSV, logs)
```

Later: `crates/orcyn-sdk/` (Rust client library), Kubernetes manifests under `deploy/` (GKE). The old `infra/terraform/` (RunPod GPU pod, never applied) was deleted on 2026-12-06.

---

## 4. Deployment

### Landing page (live)

- `web/` is a Next.js **static export** (`output: "export"`) served by a Cloudflare Worker with static assets (`web/wrangler.jsonc`, name `orcyn-web`).
- Attached with **routes** `orcyn.xyz/*` and `www.orcyn.xyz/*` on the existing proxied DNS records: **no DNS changes**. Email (MX/SPF at Dynadot) must never be touched.
- "Always Use HTTPS" is on. Security headers in `web/public/_headers`.
- Waitlist: Formspree (`NEXT_PUBLIC_WAITLIST_ENDPOINT`, baked in at build time from `web/.env.local`).
- Deploy: `cd web && npm run build && npx wrangler@4.168.0 deploy`

### Demo setup (decided 2026-12-04): plain VMs, Kubernetes after the review

For the professor demo and Session B, the containers run on **plain GCP VMs**, not GKE:

```
  orcyn CLI (laptop) ──▶ VM "orcyn-api" (e2-standard-2): orcyn-api + Postgres (Docker)
                              ▲  claim / heartbeat / submit (HTTP, worker token)
           ┌──────────────────┼──────────────────┬──────────────────┐
     Spot n2-highmem-8   Spot n2-highmem-8   Spot n2-highmem-8   Spot n2-highmem-8
     orcyn-worker (cpu)  orcyn-worker (cpu)  orcyn-worker (cpu)  orcyn-worker (cpu)
```

- Images from Artifact Registry (`us-central1-docker.pkg.dev/prover-network/orcyn/{orcyn-api,orcyn-worker}`), built by Cloud Build (`deploy/cloudbuild.yaml`).
- Why not GKE yet: the demo and the paper need *separate machines proving in parallel*, not orchestration. VMs take ~3–4 h instead of 6–8 h, cost less, and avoid learning Kubernetes under deadline. The same images move to GKE later unchanged.
- Created for the session, **deleted right after**.

### Later: GKE cluster (after the professor review)

```
                     ┌──────────────── GKE cluster (Spot CPU nodes) ─────────────────┐
  orcyn CLI / curl ──┼─▶ orcyn-api ── Postgres (container, throwaway data)            │
  (from the laptop)  │      ▲                                                          │
                     │      │ claim / heartbeat / submit                               │
                     │  ┌───┴──────────┬──────────────┬──────────────┐               │
                     │  │ worker (cpu) │ worker (cpu) │ worker (cpu) │ … aggregator  │
                     │  └──────────────┴──────────────┴──────────────┘               │
                     └─────────────────────────────────────────────────────────────────┘
```

- High-memory CPU machines (SP1 compressed/recursive proofs need far more than 8 GB). Exact size decided by the recursion check (session 1).
- **Spot nodes** are cheap and the design tolerates them: a reclaimed node sends SIGTERM (worker requeues its job) or vanishes (lease expires, reaper requeues).
- Created per session and deleted afterwards (manifests or scripts under `deploy/`). The free tier covers the management fee of one small zonal cluster.
- No GPUs: the professor demo runs entirely on CPUs.

### Later (when there is funding)

- GPU workers: RunPod (no quota wait, 48 GB GPUs) or a GKE GPU node pool once quota is granted. Workers connect to `api.orcyn.xyz` over HTTPS, so they can run anywhere.
- GCP GPU quota was denied on 2026-11-17 (new billing account).

## 5. Proving with SP1

Verified against the `sp1-sdk` / `sp1-cuda` **6.10.0** source (the public docs are partly outdated).

| Topic | Fact |
|---|---|
| Version | `sp1-sdk = "6.10.0"`, needs Rust ≥ 1.91.1. Toolchain installed with `sp1up` |
| Provers | `EnvProver::{Mock, Cpu, Cuda}` built directly from the worker's `--prover` flag |
| CUDA | Spawns a **native** `~/.sp1/bin/sp1-gpu-server` child process (Unix socket `/tmp/sp1-cuda-N.sock`). **No Docker.** Auto-downloaded from SP1's GitHub releases; **Linux x86_64 only**. Bake it into the GPU image |
| Groth16 / Plonk | `native-gnark` feature: gnark runs in-process. Needs **Go at build time**. No Docker |
| Mock | `MockProver`: executes the program, returns a fake proof instantly. Used for local development |
| stdin format | bincode-serialized `SP1Stdin` (`programs/fibonacci/script/src/bin/stdin.rs` writes one) |
| Proof format | bincode-serialized `SP1ProofWithPublicValues` (same as `proof.save(path)`) |

### Worker pipeline (per job)

```
download ELF + stdin → start → execute (catch panics, count cycles)
  → setup (proving key, cached per program_hash) → prove (core|compressed|groth16|plonk)
  → verify own proof → submit
heartbeat every 10s runs alongside as a separate task
```

- **Permanent failures** (bad stdin, invalid ELF, program panics) skip retries.
- **Retryable failures** (proving errors after a successful execution: memory, GPU) go back to the queue until max attempts.

### Measured

| Where | Program | Mode | Result |
|---|---|---|---|
| MacBook (CPU) | fibonacci n=20, 9,596 cycles | core | execute 9 ms, setup 1.9 s, **prove 21 s**, proof 2.7 MB, ~2 GB peak RAM |
| AWS VM (strong CPU) | fibonacci | — | worked (user test, before this blueprint) |
| GPU | — | — | not tested (out of budget for now) |

### Open risk: memory for compressed proofs

Sharded proving needs **compressed** proofs (recursion) and the final Groth16 wrap. Both need far more memory than the MacBook's 8 GB, so they run only in the cloud. SP1's hardware page lists 24 GB+ GPU memory for core/compressed and 40 GB+ for shrink/wrap; CPU proving instead needs large RAM. The first cloud session measures this.

### Gotcha

The SP1 project template's `Cargo.lock` pinned `tempfile 3.19.1`, but `sp1-prover 6.10.0` calls `TempDir::keep()` (newer tempfile). Fix: `cargo update -p tempfile`.

---

## 6. Cross-Prover Sharding (core innovation)

**Claim:** one proof request can be proven by **several independent, untrusted provers in parallel**, and combined into a single proof, without trusting any of them, the coordinator included.

Existing systems (SP1, RISC Zero) shard proofs only *inside one operator's cluster*. Open prover markets (Succinct Network, Boundless, Gevulot) appear to give each request to *one* prover. **Before calling this new, the related work must be checked properly** (Succinct whitepaper, Boundless and Gevulot primary docs, academic work on distributed proving).

### Model

Programs written as a **state machine**: a step function `f` applied repeatedly, `sᵢ₊₁ = f(sᵢ)`. Examples: rollup blocks, hash chains, transaction batches.

```
1. execute once (cheap)   s₀ ──────────────────────────────▶ s₃ₘ   record checkpoints s₀, sₘ, s₂ₘ, s₃ₘ
2. prove in parallel      prover A:  s₀  → sₘ     ┐
                          prover B:  sₘ  → s₂ₘ    ├ each publishes (hash(start), hash(end), steps, prover id)
                          prover C:  s₂ₘ → s₃ₘ    ┘
3. aggregate              aggregator verifies A, B, C inside SP1 (recursion) and checks:
                            • each proof is valid and from the expected chunk program (verifying key)
                            • end(i) = start(i+1)          (the chain links)
                            • start(first) = requested s₀
                          → one proof: "s₀ → s₃ₘ in 3m steps"  → Groth16 → Ethereum
```

### Security argument (to formalize in the paper)

- **Soundness:** a chunk proof can't be faked; the chain check rejects gaps or overlaps.
- **Untrusted checkpoints:** a wrong checkpoint makes two neighbouring chunks fail to link, so the result is *no proof*, never a *false proof*. The coordinator needs no trust.
- **Liveness:** a silent prover loses its lease; the chunk is reassigned (already implemented).
- **Proof theft:** the prover's id is part of each chunk's public output, so copying someone else's chunk proof earns nothing.

### Performance model

`T_sharded ≈ T_execute + max(T_chunk) + T_aggregate` versus `T_single ≈ T_prove(whole)`. More chunks mean more parallelism but more aggregation work, so there is an optimal chunk count. Many chunks can be aggregated as a **tree** (pairs, then pairs of pairs), spreading aggregation across provers too.

### Limitations

- Works for programs written as chained steps, not arbitrary programs.
- Inputs are visible to the provers who prove them (see Later: private inputs).

### Implementation plan

- `programs/hashchain/`: a **chunk program** (SHA-256 hash chain: start state + N steps → end state) and an **aggregator program** (verifies chunk proofs via SP1 recursion, checks the links).
- API: **job groups**: a parent request split into chunk jobs; the aggregation job is claimable only after all chunks are fulfilled.
- Worker: unchanged loop; proofs passed to the aggregator as SP1 deferred proofs.

**Status (2026-11-30):** `programs/hashchain` is built and tested in execute mode on the Mac (`hashchain execute --chunks 3 --steps 1000`). The honest run matches the single-run end state; `--attack bad-checkpoint` and `--attack reorder` are both rejected by the aggregator. The SHA-256 precompile is on (SP1 sha2 patch): **~681 cycles per step** (was ~4,226). **Session A done (2026-12-02):** real recursion works on CPU; both attacks give no proof; a single prover ran out of memory (62 GB) at 13.3M and 26.6M cycles, while 4 chunks proved 26.6M cycles (est. parallel 755 s, ≈1.8× vs an extrapolated single run). Small jobs are slower when split (≈150 s fixed cost per proof, aggregation 206–330 s). Details: `paper/results/session-a-notes.md`.

**Job groups (2026-12-04):** implemented end to end: `POST /v1/groups`, `GET /v1/groups/{id}`, chunk/aggregate jobs in the same queue (aggregate unlocks transactionally when the last chunk is fulfilled; a permanent child failure fails the group), worker aggregation via the Orcyn aggregation ABI (requester stdin → chunk vk digest → chunk public values → deferred proofs). Tested with 3 mock workers: honest group fulfilled; bad-checkpoint group rejected on the first aggregation attempt.

### Experiments (paper §Evaluation)

Questions the measurements must answer:

1. **Does it work?** Real chunk proofs + recursive aggregation produce one valid proof whose end state equals the single run.
2. **What does it cost?** Time and peak memory for a chunk proof and for the aggregation.
3. **Does splitting pay off?** `T_single` vs `T_sharded` for 1, 2, 4 and 8 chunks of the same total work, and the chunk count where aggregation cost outweighs the gain.
4. **Is it secure in practice?** The two attacks fail at proving time too, not just in execute mode.

**Session A: one Spot VM (~1 h, < $1)**: `n2-highmem-8` (8 vCPU, 64 GB), `--max-run-duration 3h`, deleted afterwards. Every run wrapped in `/usr/bin/time -v` (peak RSS = "Maximum resident set size").

| # | Run | Records |
|---|---|---|
| A1 | `prove --chunks 2 --steps 50` | it works at all; chunk + aggregate time; peak RAM. **If this fails or exceeds 64 GB, stop and rethink.** |
| A2 | `prove --chunks 1 --steps 4000` | baseline `T_single` for 4,000 steps |
| A3 | `prove --chunks 2 --steps 2000`, then `4 × 1000`, `8 × 500` | per-chunk time and aggregation time for each split |
| A4 | `prove --chunks 2 --steps 50 --attack bad-checkpoint` and `--attack reorder` | proving fails, no proof is produced |
| A5 | `execute` at the same sizes | `T_execute` (expected: milliseconds) |

On one VM the chunks are proven one after another, so the parallel time is **estimated** as `T_execute + max(T_chunk) + T_aggregate`. Session B measures it for real.

**Session B: plain VMs, during the demo week (3–4 h), runbook `deploy/vm/README.md`**: 1 vs 2 vs 4 worker VMs (one worker container each), through the API (job groups). Measures the real wall-clock `T_sharded`, including network and queue overhead, against A2.

Record for every run: date, machine type, SP1 version, chunks × steps, total cycles, per-chunk prove time, aggregate time, peak RSS, proof size, pass/fail. Raw numbers go into `paper/results/` as CSV.

**Tool ready (2026-11-30):** every run prints cycles, per-phase times (chunk setup, execute, chunk prove max/sum, aggregator setup, aggregator prove) and proof sizes, and `--csv <file>` appends one row per run (header written on first use), including `est_parallel_s` from the performance model. Example: `/usr/bin/time -v hashchain prove --chunks 2 --steps 50 --csv paper/results/session-a.csv`.

**Open question:** the aggregator executes **~1.45M cycles for 3 chunks** (~480k per chunk), far more than its few hash and compare operations suggest. Find out where they go (input decoding? the `verify_sp1_proof` syscall?) before scaling to 8+ chunks.

## 7. Proof Request Lifecycle

```
1. orcyn prove --elf fib --stdin stdin.bin   →  API stores ELF (elfs/<sha256>) + stdin
2. API inserts job (status=queued)            →  Postgres
3. worker POST /v1/workers/claim              →  job assigned (FOR UPDATE SKIP LOCKED), lease 60s
4. worker downloads ELF/stdin, POST start, proves, heartbeats every 10s
5. worker POST submit (proof bytes)           →  status=fulfilled
6. CLI polls status → orcyn download → verify (local or Sepolia)
```

Job states:

```
queued → assigned → proving → fulfilled
   ▲         │          │
   │         └──────────┴──→ failed (permanent, or out of attempts)
   └──── retry / lease expired ──┘
```

If a worker's heartbeat stops (lease expires), the lease reaper puts the job back to `queued`
(or `failed` after max attempts, default 3).

Proof modes: `core`, `compressed`, `groth16`, `plonk`.

---

## 8. CLI

```
orcyn login                       # Phase 1: paste API key; Phase 2: GitHub device flow
orcyn keys create|list|revoke
orcyn prove --elf ./program --stdin input.bin [--mode groth16|plonk|compressed]
orcyn status <request-id>
orcyn download <request-id> -o proof.bin
orcyn verify <proof-file>
orcyn usage
```

### Installation

```
curl -fsSL https://orcyn.xyz/install.sh | sh                 # primary
cargo install --git https://github.com/koyiljon-s/orcyn orcyn-cli   # from source
```

- **Release:** pushing a tag `vX.Y.Z` (must equal `version` in the root `Cargo.toml`) runs `.github/workflows/release-cli.yml`. It builds `orcyn` for `aarch64-apple-darwin`, `x86_64-apple-darwin` (cross-compiled on Apple Silicon), `x86_64-unknown-linux-gnu` (Ubuntu 22.04, older glibc) and `aarch64-unknown-linux-gnu`, then publishes `orcyn-<target>.tar.gz` + `.sha256` as a GitHub Release.
- **Installer:** `web/public/install.sh`, served at `orcyn.xyz/install.sh` by the landing-page Worker. Detects OS/CPU, downloads from the latest release (or `ORCYN_VERSION`), **verifies the SHA-256**, installs to `~/.orcyn/bin` (or `ORCYN_INSTALL_DIR`), and adds that folder to PATH in the shell startup file (`~/.zshrc`, `~/.bash_profile`/`~/.bashrc`, fish config or `~/.profile`) once; `ORCYN_NO_MODIFY_PATH=1` skips it.
- Chosen over cargo-dist (2026-12-06): two short files we fully understand, no extra tool.
- **Login:** `orcyn login --api <url>` saves the API address and key to `~/.config/orcyn/credentials` (600). Flags/env (`--api`, `ORCYN_API_URL`, `ORCYN_API_KEY`) override it.
- Not yet: code signing/notarization (curl downloads aren't quarantined on macOS, so unsigned binaries run), Homebrew tap, Windows.

---

## 9. Authentication

There are two separate concerns:
1. **Identity:** how a person signs up and logs in (GitHub, later Google or wallet).
2. **API authentication:** how the CLI, SDK and CI authenticate each request. Always an Orcyn API key, never the OAuth token.

### Users: opaque API keys

- Format: `orcyn_sk_<64 hex chars>`, sent as `Authorization: Bearer orcyn_sk_...`
- Stored **hashed** (SHA-256) in Postgres, with a visible prefix for identification
- Instant revocation (delete or disable the row)
- Each key belongs to an `account_id`; one account can have many keys
- Why not long-lived JWTs as API keys: they can't be revoked without a blocklist (which brings back the database lookup), a leaked token stays valid until it expires, and the API needs the database for quotas, usage and job ownership anyway

### Phase 1 (demo)

- No OAuth. Keys are created with an admin command: `cargo run -p orcyn-api --bin orcyn-admin -- create-key --account <name>`
- `orcyn login` asks for the key and saves it to `~/.orcyn/config.toml`

### Phase 2: GitHub OAuth device flow (no frontend required)

```
$ orcyn login
! Copy your one-time code: 8F3A-21CD
  Open https://github.com/login/device and enter the code
  Waiting for authorization... ✓
  Logged in as @username. API key saved to ~/.orcyn/config.toml
```

```
orcyn CLI ──(1) request device code──▶ GitHub
          ◀─ user_code + verification URL
user opens github.com/login/device, enters code, approves
orcyn CLI ──(2) polls──▶ GitHub  →  GitHub access token
orcyn CLI ──(3) POST /v1/auth/github {token}──▶ orcyn-api
              orcyn-api calls GitHub /user to confirm who it is,
              creates or finds the account, returns an Orcyn API key
orcyn CLI stores the API key; the GitHub token is thrown away
```

Requirements:
- A GitHub OAuth App with **Device Flow enabled**
- The **client ID** built into the CLI (device flow needs no client secret, so nothing secret ships in the binary)
- One endpoint on `orcyn-api`: `POST /v1/auth/github`
- Previous GitHub OAuth code can be recovered from git commit `a83129e^` (`prover-api/`)

Account model, ready for more login methods:

```
accounts(id, created_at, ...)
identities(account_id, provider, provider_user_id)   -- provider: github | google | wallet
api_keys(id, account_id, prefix, hash, created_at, revoked_at)
```

### Workers

- **Phase 1:** one shared worker token (`ORCYN_WORKER_TOKEN`), compared in constant time, plus an `X-Orcyn-Worker-Id` header. Stored as a Kubernetes Secret on GKE (and, later, as a secret on any external GPU host).
- **Later, GKE workers:** Kubernetes **projected service account tokens**, short-lived JWTs that Kubernetes rotates automatically, checked against the cluster's OIDC keys.
- **Later, external workers (RunPod, Phase 3):** these can't get Kubernetes tokens, so they need their own credentials: per-worker tokens (revocable individually) or, in Phase 3, keys tied to a prover identity.

### Where JWT is used

| Use | Phase |
|---|---|
| Worker authentication (Kubernetes service account tokens, GKE workers only) | 2 |
| Web dashboard sessions (JWT or session cookie) | 2, only if a dashboard is built |
| Optional: exchange API key for short-lived (15 min) JWT | Only at high request volume |
| Signed assignment tickets for external provers | 3 |

### Later identity options

- **Google OAuth:** for company accounts
- **Sign-In with Ethereum / signed requests:** Phase 3. Succinct's network identifies requesters by Ethereum key pairs and signs each request (`NETWORK_PRIVATE_KEY`); this is needed for on-chain payments and prover staking.
- **Managed auth** (Clerk, WorkOS, Auth0, Firebase/Identity Platform): an option if auth code becomes a burden

---

## 10. Plan

### Done (2026-11-13 → 2026-11-25)
- [x] Cargo workspace, `orcyn-types`, Postgres schema + migrations
- [x] `orcyn-api`: API keys, proof requests, artifacts, worker protocol, lease reaper
- [x] `orcyn-worker`: claim, execute, prove, verify, heartbeat, submit, retry/permanent failures
- [x] `programs/fibonacci` + stdin tool; end to end locally (mock + real CPU core proof)
- [x] Landing page live at orcyn.xyz (Cloudflare), waitlist on Formspree

### Professor demo + whitepaper (2026-11-30 → ~2026-12-14)

| Days | Demo | Whitepaper |
|---|---|---|
| 1–2 | Chunk + aggregator programs, executed locally; **session 1**: recursion check on one cloud VM (~1 h) | Related-work reading, outline |
| 3–7 | Job groups in the API; sharding end to end locally (execute/mock) | Draft protocol, security analysis |
| 6–8 | Docker images (Cloud Build → Artifact Registry) ✅ 2026-12-04 | |
| 9–10 | **Session B on plain VMs**: 1/2/4 workers, worker-kill, attack; **record backup video**; delete VMs | Measured results, figures |
| 11–14 | Rehearse | Revise, final PDF (LaTeX, start only when the user says so) |

**Status 2026-12-04:** steps 1–4 done (recursion on a VM, job groups, worker aggregation, `orcyn` CLI with live status). Step 5 (images) done: `orcyn-api` 37 MB, `orcyn-worker` 64 MB, tag `20261204-1927`. **Kubernetes skipped for the demo** (decided 2026-12-04).

| Date | Work |
|---|---|
| 5–7 Dec | **Session B on VMs** (~4 h in one sitting, ~$2–4): runbook and scripts in `deploy/vm/` |
| 8 Dec | Full rehearsal of the **live** demo (no video: decided 2026-12-04) |
| 9–14 Dec | Paper |

**Presentation day:** live, on the same VMs (~2 h). Start the real sharded job first (it takes 6–10 min), show the attack and the worker kill while it proves. Local mock workers are the fallback.

**Deferred to after the review (decided 2026-12-04):** GitHub login (API keys are enough for the demo), Kubernetes. **CLI installer built 2026-12-06** (during Session B).

### Demo script (~5 min)
1. Landing page and the idea in one diagram
2. Submit one long hash-chain job; the coordinator executes it once and splits it into chunks
3. Several workers prove chunks in parallel; live status per chunk
4. Kill one worker mid-proof: its lease expires, another worker takes the chunk
5. Tamper with one checkpoint: aggregation refuses to produce a proof
6. Aggregator produces one proof; verify it; show single-prover vs sharded timing
7. (Say) in production the workers run on Kubernetes and scale with one command (future work)

### After the professor review
- **Kubernetes on GKE**: manifests for Postgres, API (with a persistent disk), workers, Secrets; Spot high-memory node pool (moved here from the demo plan on 2026-12-04)
- `orcyn-sdk` (CLI and its installer are done)
- Deploy the API permanently to `api.orcyn.xyz`
- YC demo video

## 11. Later (out of scope for the demo)

- GitHub OAuth device-flow login (see §9)
- **Private inputs** (keep user inputs hidden from provers: TEEs or MPC/collaborative proving), the strongest research follow-up to §6
- GPU workers (RunPod or GKE GPU pool) and a RunPod autoscaler in GKE
- GPU node pool on GKE once quota is granted (Spot GPUs for cost)
- Per-worker tokens / Kubernetes service account tokens for workers
- Optional web dashboard (only if users ask): usage graphs, proof history, key management
- Billing (Stripe), quotas, usage metering
- Observability: Prometheus, Grafana, tracing
- Redis, if Postgres queueing becomes a bottleneck
- Phase 3: prover registration, staking, auctions/assignment, slashing, on-chain settlement, explorer
