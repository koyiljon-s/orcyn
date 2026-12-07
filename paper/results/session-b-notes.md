# Session B: separate VMs through the API (2026-12-06)

- **Setup:** one API VM (`e2-medium`: orcyn-api + Postgres 17) and N worker VMs (`n2-highmem-8` Spot, 8 vCPU, 64 GB), us-central1-a, project `prover-network`. Workers pull jobs over HTTP from the API's internal IP.
  - E7 used one `n2-custom-8-131072-ext` Spot worker (8 vCPU, **128 GB**), so CPU count matches the other runs.
- **Software:** SP1 6.10.0, CPU prover, compressed proofs, images `orcyn-api` / `orcyn-worker` tag `20261204-1943` from Artifact Registry. Each worker container runs with `--shm-size 32g`.
- **Driver:** `deploy/vm/session-b.sh` → `run.sh` per experiment. Times come from the database (`created_at`, `started_at`, `finished_at` per job), not from the laptop.
- **Files:**
  - `session-b.csv`: one row per group experiment;
  - `session-b-jobs.csv`: one row per job (chunk or aggregate);
  - `session-b-single.csv`: E7;
  - `session-b-logs/<id>/`: worker logs, raw job rows, memory peaks.
- **Workload:** the same SHA-256 hash chain as Session A (~666 cycles per step). "big" = 40,000 steps = **26.6M cycles**.

Unlike Session A, chunks really ran **in parallel on separate machines**, and every time below is **measured**.

## Runs

| Run | Job | Workers | Result | End to end | Slowest chunk | Aggregation | Peak memory (one VM) |
|---|---|---|---|---|---|---|---|
| E4 | 2 × 2,000 | 2 | ok | 483 s (incl. 43 s worker start-up) | 200 s | 239 s | 23.5 GB |
| E1 | 4 × 10,000 (26.6M cycles) | 4 | ok | **813 s** | 457 s | 355 s | 40.5 GB |
| E2 | 4 × 10,000 (26.6M cycles) | 2 | ok | **1,176 s** | 424 s (two rounds) | 331 s | 42.1 GB |
| E5 | 4 × 2,500, worker 2 killed at 90 s | 4 → 3 | ok, 1 retry | 762 s | 235 s | 331 s | 29.8 GB |
| E6 | 2 chunks, bad checkpoint (attack) | 2 | **rejected, no proof** | n/a | 156 s | refused | 17.3 GB |
| E7 | 1 × 40,000 (26.6M cycles), single | 1 (128 GB) | ok | **1,355 s** proving | n/a | n/a | **100.8 GB** |

## Findings

1. **Speed-up, measured: 1.67×.** The same 26.6M-cycle job:
   - 1 prover: 1,355 s;
   - 2 provers: 1,176 s (1.15×);
   - 4 provers: 813 s (1.67×).

   Session A extrapolated 1.8× from estimates on one VM. The real number is a bit lower, because separate VMs proved chunks slightly slower (425–457 s against 424 s) and aggregation took 355 s against 330 s.
2. **The single-proof model holds, if fitted on the linear part.**
   - Session A's line through its two largest single proofs (2.67M and 6.66M cycles: 120 s + 45.7 µs per cycle) predicted 1,334 s for 26.6M cycles. E7 measured 1,355 s, **1.6% off**.
   - A least-squares line through all five single-proof points predicts 1,244 s (−8%), because small proofs sit on a ~150–200 s floor and flatten the slope.
   - Report the fit method in the paper.
3. **Capacity is confirmed directly.**
   - One prover needed **101 GB** for 26.6M cycles. That fits neither a 64 GB machine nor Session A's 62 GB VM, where it ran out of memory.
   - With 4 chunks, no VM went above 41 GB.
4. **The queue costs about 1 s.**
   - In E1, the first chunk was claimed 1.1 s after the request.
   - The aggregate was claimed 0.1 s after the last chunk finished.
   - The rest of the 813 s is proving: 457 s for the slowest chunk plus 355 s of aggregation.
   - Network and coordination overhead is negligible next to proving.
5. **Liveness works for chunk jobs (E5).**
   - Worker 2 was killed 90 s into chunk 2.
   - The chunk was requeued and proven by worker 1 as attempt 2, and the group still finished with a valid aggregate proof.
   - Cost of the failure: about 190 s. The last chunk finished at 431 s instead of about 237 s.
   - **Note:** the chunk was picked up when a worker became free (218 s), not when the lease expired (~150 s), because all other workers were busy. With a spare worker, the delay would be about lease time + one chunk.
6. **Untrusted checkpoints through the full system (E6).** Both chunk proofs were valid and fulfilled, but the aggregation job failed and the group ended `failed` with no final proof. This repeats Session A's A4a, now through the API and real workers.
7. **Two provers are not much better than one for 4 chunks (E2).** Each worker proved two chunks one after another (≈ 845 s), then aggregated (331 s). Two larger chunks (13.3M cycles each) would not fit in 64 GB (Session A B3 ran out of memory), so here memory sets the chunk size, not the prover count.
8. **Sharding is still slower for small jobs (E4).** 2 × 2,000 steps took 440 s after start-up. Session A measured 242 s for the same job as a single proof. This matches C8.

## Problems met (and fixed)

- **SIGBUS on the first E1 attempt.**
  - Docker's default `/dev/shm` is 64 MB. SP1's native executor crashed with signal 7 at 6.66M cycles.
  - Fixed with `--shm-size 32g` on the worker container, then the run was repeated. The failed run's logs are kept in `session-b-logs/E1-failed-shm/`.
  - **To do:** an executor crash like this should be marked retryable, not permanent.
- **First E4 timing included worker start-up (43 s).** `run.sh` now waits for every worker to log "worker ready" before submitting.
- **E7 ran as attempt 2.**
  - `scale.sh 0` used `seq 1 0`, which on macOS counts *down* and created an extra 64 GB `orcyn-worker-0`. That worker claimed the single job and was deleted.
  - The lease expired, and the 128 GB worker proved the job (attempt 2). That's why E7 waited 101.7 s before starting.
  - Proving time (1,355 s) is unaffected. `scale.sh` now uses a C-style loop.

## Limitations

- **One run per configuration.** There are no repeats, so there are no error bars. Chunk times on identical VMs varied 425–457 s (≈ 7%).
- Spot VMs, one zone, one machine family, CPU only, compressed proofs only.
- One workload (SHA-256 chain), which splits perfectly.
- Aggregation is flat (one aggregator for all chunks). Tree aggregation is not implemented.
