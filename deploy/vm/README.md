# Session B: Orcyn on plain GCP VMs

Real parallel proving on separate machines, through the API, for the paper
(§Evaluation) and as the live-demo setup. Kubernetes comes after the review.

```
  orcyn CLI (laptop) ──▶ orcyn-api VM (e2-medium): orcyn-api + Postgres in Docker
                              ▲ claim / heartbeat / submit (internal network)
        orcyn-worker-1 … orcyn-worker-N  (Spot n2-highmem-8, 8 vCPU, 64 GB, one worker container each)
```

- Images: `us-central1-docker.pkg.dev/prover-network/orcyn/{orcyn-api,orcyn-worker}:latest` (Cloud Build).
- VMs run Container-Optimized OS; the startup scripts (`api-startup.sh`, `worker-startup.sh`) start the containers.
- The API port (8080) is open **only to your laptop's IP**. Workers reach it over the internal network.
- Secrets (worker token, Postgres password, API key) and job inputs live in `deploy/vm/.state/`, which git ignores.

## Before the session

- [ ] **CPU quota:** `CPUS_ALL_REGIONS` is 32. Four 8-vCPU workers + the API VM need 34.
      Request **48** in the console: IAM & Admin → Quotas → filter "CPUs (all regions)" → Edit.
      Without it, run with 3 workers.
- [ ] Docker images built with migration 0005 (`started_at` / `finished_at`).
- [ ] Inputs generated: `deploy/vm/.state/plans/{big,small,kill,attack,single-big}`.
- [ ] ~4 hours at the computer; Mac kept awake (`caffeinate -d`).

## Run

```bash
deploy/vm/up.sh 4                  # API VM + 4 workers, firewall, API key (~3 min)
source deploy/vm/env.sh            # orcyn CLI now talks to the VM

P=deploy/vm/.state/plans
deploy/vm/run.sh E1 4 $P/big       # 4 × 10,000 steps (26.6M cycles) on 4 workers   ~13 min
deploy/vm/run.sh E2 2 $P/big       # same job on 2 workers                          ~22 min
deploy/vm/run.sh E3 1 $P/big       # same job on 1 worker (sequential baseline)     ~36 min
deploy/vm/run.sh E4 2 $P/small     # 2 × 2,000 (A3a) on 2 workers: small-job cost   ~7 min
deploy/vm/run.sh E5 4 $P/kill kill 2 90   # 4 × 2,500; worker 2 killed at 90 s       ~10 min
deploy/vm/run.sh E6 2 $P/attack    # bad checkpoint: must fail, no proof            ~5 min
```

E7 (optional, replaces the 1.8× extrapolation): the 40,000-step job as **one** proof
on an 8-vCPU machine with 128 GB, the single-prover baseline B1 couldn't run on 62 GB.

```bash
deploy/vm/scale.sh 0
WORKER_TYPE=n2-custom-8-131072-ext deploy/vm/scale.sh 1
orcyn prove --elf $P/single-big/chunk.elf --stdin $P/single-big/chunk-0.bin --mode compressed --watch
deploy/vm/workers.sh logs 1        # cycles, prove time
```

**Always finish with:**

```bash
deploy/vm/down.sh                  # deletes all VMs + the firewall rule
```

## What gets recorded

| File | Contents |
|---|---|
| `paper/results/session-b.csv` | one row per run: end-to-end time, first-chunk wait, slowest/summed chunk proving, aggregate wait and proving, retries, peak memory |
| `paper/results/session-b-jobs.csv` | one row per chunk/aggregate job: worker, attempts, wait, proving time |
| `paper/results/session-b-logs/<run>/` | raw DB rows, memory peaks, full worker logs |

Comparisons for the paper: E1 vs Session A's **estimate** for B2 (755 s); E1/E2/E3 = scaling with
1/2/4 provers; E4 vs A2 (242 s single); E5 = liveness (time lost to a dead worker ≈ lease 60 s);
E6 = soundness through the API; E7 vs E1 = measured speed-up.

## Useful

```bash
deploy/vm/workers.sh logs 1        # follow a worker
deploy/vm/workers.sh active 2      # only workers 1–2 take jobs
gcloud compute ssh orcyn-api --zone us-central1-a --project prover-network -- docker logs -f api
```

**Cost:** 4 Spot `n2-highmem-8` ≈ $0.10–0.15/h each + API VM ≈ $0.03/h. The full session ≈ **$2–4**.
