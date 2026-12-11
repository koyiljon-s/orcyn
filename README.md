# Orcyn

[![CI](https://github.com/koyiljon-s/orcyn/actions/workflows/ci.yml/badge.svg)](https://github.com/koyiljon-s/orcyn/actions/workflows/ci.yml)

**A prover network that splits one zero-knowledge proof across many untrusted machines.**

🌐 **[orcyn.xyz](https://orcyn.xyz)** · 📄 **[Whitepaper (PDF)](paper/orcyn-whitepaper.pdf)**

Proving large programs with a zkVM like [SP1](https://github.com/succinctlabs/sp1) is slow and needs a lot of memory on one machine. Orcyn cuts the computation into chunks, proves them **in parallel on separate provers**, and combines them into **one proof** with recursion. No prover, and not the coordinator, has to be trusted: a wrong or forged chunk gives no proof, never a false one.

## Results

Measured on Google Cloud: the same 26.6M-cycle job, CPU provers, SP1 6.10.

| Setup | Time | Peak memory per machine |
|---|---|---|
| 1 prover (128 GB machine) | 1,355 s | 101 GB |
| **4 provers (64 GB machines)** | **813 s (1.67× faster)** | **41 GB** |

- **Bigger jobs on smaller machines:** a job that needs 101 GB on one machine runs on ordinary 64 GB provers.
- **Fault tolerant:** a prover killed mid-job loses its lease; another prover redoes its chunk and the proof still completes.
- **Secure against bad chunks:** a forged checkpoint is rejected during aggregation.
- **Low overhead:** coordination adds about 1 s.

![Time and memory on 1, 2 and 4 provers](docs/images/scaling.png)

## How it works

![Protocol: execute once, prove chunks in parallel, aggregate](docs/images/protocol.png)

1. **Execute once** (fast) and record checkpoints along the way.
2. **Prove each chunk** on a different prover. Each chunk proof commits to the hashes of its start and end state.
3. **Aggregate:** an SP1 program verifies every chunk proof and checks that the chunks link into one unbroken run.
4. The result is **one constant-size proof** of the whole computation.

![Architecture](docs/images/architecture.png)

## Try the CLI against a running network

```bash
curl -fsSL https://orcyn.xyz/install.sh | sh     # macOS and Linux

orcyn login --api http://<api-address>:8080      # paste your API key
orcyn prove-group ./plan --watch                 # chunked proof, live progress
orcyn download <request-id>
```

The test network runs on demand, so ask for an API address and key to try it.

## Run locally

Everything on one machine, with a **mock prover** (instant fake proofs) so no big hardware is needed. Requires Rust, Docker and the [SP1 toolchain](https://docs.succinct.xyz/docs/sp1/getting-started/install) (to build the programs).

```bash
# 1. Postgres
docker compose -f deploy/local/docker-compose.yml up -d

# 2. Coordinator (applies migrations on start)
cp crates/orcyn-api/.env.example crates/orcyn-api/.env
cargo run -p orcyn-api

# 3. In a second terminal: create an API key, then start a worker
cargo run -p orcyn-api --bin orcyn-admin -- create-key --account dev
cp crates/orcyn-worker/.env.example crates/orcyn-worker/.env    # ORCYN_WORKER_PROVER=mock
cargo run -p orcyn-worker

# 4. In a third terminal: plan a 4-chunk job and submit it
(cd programs/hashchain/script && cargo run --release -- plan --chunks 4 --steps 1000 --out /tmp/plan)
cargo run -p orcyn-cli -- login             # paste the key from step 3
cargo run -p orcyn-cli -- prove-group /tmp/plan --watch
```

Set `ORCYN_WORKER_PROVER=cpu` for real proofs (needs a lot of memory: ~24 GB for a 2.7M-cycle chunk). Tests: `DATABASE_URL=postgres://orcyn:orcyn@localhost:5433/orcyn cargo test -p orcyn-api`.

## Repository

| Path | What it is |
|---|---|
| `crates/orcyn-api` | Coordinator: REST API, Postgres job queue, leases and retries |
| `crates/orcyn-worker` | Prover: pulls jobs, proves with SP1, sends heartbeats |
| `crates/orcyn-cli` | `orcyn` command-line client |
| `programs/hashchain` | SP1 programs: the chunk prover and the recursive aggregator |
| `programs/fibonacci` | Small SP1 example program used for quick end-to-end tests |
| `deploy/` | Docker images, Cloud Build, scripts to run on Google Cloud VMs |
| `paper/` | Whitepaper (PDF + LaTeX), figures and all raw measurements |
| `docs/` | Design blueprint and a plain-language guide to the concepts |
| `web/` | Website ([orcyn.xyz](https://orcyn.xyz)) |

**Built with** Rust, SP1, Axum, Postgres, Docker and Google Cloud.

## Status

Research prototype, built for a university project (December 2026). Not yet included: tree aggregation, GPU provers, input privacy (provers see the inputs) and an open, permissionless prover set.

## License

Dual-licensed under [MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option.
