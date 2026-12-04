# Session A: one-VM recursion test (2026-12-02)

- **Machine:** GCP `n2-highmem-8` Spot (8 vCPU, 62 GB usable RAM), us-central1-a, project `prover-network`.
- **Software:** SP1 6.10.0, CPU prover, compressed proofs, SHA-256 precompile on (~666 cycles per step).
- **Files:** raw rows in `session-a.csv`; full logs in `session-a-logs.tgz`.
- **Cost:** VM deleted after ~2 h, < $1.

Chunks were proven **one after another** on one VM. `est_parallel_s = execute + slowest chunk + aggregation` is the performance-model estimate for parallel provers, **not** a measured parallel time.

## Runs

| Run | Job | Result | Slowest chunk | Aggregation | Est. parallel | Peak RSS |
|---|---|---|---|---|---|---|
| A1 | 2 × 50 | ok | 153 s | 236 s | 389 s | 25.0 GB |
| A2 | 1 × 4,000 (single) | ok | 242 s | (206 s, not needed) | **242 s** | 24.4 GB |
| A3a | 2 × 2,000 | ok | 197 s | 236 s | 434 s | 24.9 GB |
| A3b | 4 × 1,000 | ok | 173 s | 328 s | 501 s | 29.2 GB |
| A4a | 2 × 50, bad checkpoint | **rejected, no proof** | 153 s | n/a | n/a | 17.2 GB |
| A4b | 2 × 50, reorder | **rejected, no proof** | 153 s | n/a | n/a | 17.2 GB |
| B1 | 1 × 40,000 (single, 26.6M cycles) | **out of memory** (killed at 62 GB after 5.7 min) | n/a | n/a | n/a | 61.8 GB |
| B2 | 4 × 10,000 (6.66M cycles each) | ok, end state matches | 424 s | 330 s | **755 s** | 45.3 GB |
| B3 | 1 × 20,000 (single, 13.3M cycles) | **out of memory** (killed at 62 GB after 5.4 min) | n/a | n/a | n/a | 62.0 GB |

B1 and B3 have no CSV row because the process was killed before writing it.

## Findings

1. **Recursion works on CPU.** Verified chunk proofs combine into one compressed proof whose end state equals the single run.
2. **Untrusted checkpoints hold.** Both attacks produce no proof, even though each individual chunk proof is valid.
3. **Capacity:** on a 62 GB machine, a single prover could not prove 13.3M or 26.6M cycles. 4 provers proved 26.6M cycles (6.66M each). **Sharding makes jobs feasible that do not fit on one machine.**
4. **Fixed costs:**
   - Each compressed proof costs ≈ 120–150 s regardless of size.
   - Aggregation costs 206 / 236 / 328 s for 1 / 2 / 4 chunks.
   - Splitting is therefore **slower for small jobs**: at 4,000 steps, 2 chunks take 0.56× and 4 chunks 0.48× of the single-prover speed.
5. **Single-proof time is roughly linear in cycles.** Measured single proofs: 50k cycles → 153 s, 2.67M → 242 s, 6.66M → 424 s (B2's chunks are single proofs of 10,000 steps). Fit ≈ 120 s + 45.6 µs per cycle.
   - **Extrapolated** single-prover time for 40,000 steps (26.6M cycles, on a machine with enough RAM): ≈ 1,335 s.
   - Against B2's estimated 755 s, that is ≈ **1.8× (extrapolated, not measured)**.

## Open

- Measure B1 for real on a machine with ≥ 128 GB (e.g. `n2-highmem-16`) to replace the extrapolation.
- Measure the true parallel time on separate machines (Session B, separate VMs).
- The aggregator has a high base cost (~1.26M cycles even for 1 chunk). Investigate.
