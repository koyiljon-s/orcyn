# Paper Notes

Working notes for the whitepaper **"Orcyn: Parallel Zero-Knowledge Proving Across Untrusted Provers"**, due for the professor review ~2026-12-14.

- The paper itself is written in **Overleaf**. These notes are not the paper; the LaTeX is written only when the user says so.
- Background concepts: `docs/Concepts.md`. Design: `docs/BluePrint.md` §6.

## Folder

| Path | Contents |
|---|---|
| `results/session-a.csv` | Raw measurements, one row per run (Session A, 2026-12-02) |
| `results/session-a-notes.md` | Session A table, findings, open questions |
| `results/session-a-logs.tgz` | Full logs of every run |
| `results/session-b.csv`, `session-b-jobs.csv`, `session-b-single.csv` | Session B (2026-12-06): per experiment, per job, and the single 128 GB run |
| `results/session-b-notes.md` | Session B table, findings, problems met |
| `results/session-b-logs/` | Worker logs, raw job rows and memory peaks per experiment |

## Claims and evidence

Every claim in the paper must point to evidence. **Status:** ✅ measured · 🟡 estimated or extrapolated · ⬜ not yet shown.

| # | Claim | Evidence | Status |
|---|---|---|---|
| C1 | One job can be proven by several independent provers and combined into one proof. | A1, A2–A3b, B2: aggregation OK, end state = single run | ✅ |
| C2 | Soundness: the aggregator rejects gaps, overlaps and reordering. | A4b (reorder) rejected; E6 through the API; gaps/overlaps by the soundness argument (security.tex) | ✅ reorder + forged checkpoint tested · gaps/overlaps argued, no test exists |
| C3 | Untrusted checkpoints: a wrong checkpoint gives no proof, never a false proof. | A4a, and E6 through the full system: both chunk proofs valid, group failed, no proof | ✅ |
| C4 | No proof theft: the prover id is bound into each chunk's public values. | Design (`ChunkOutput.prover`). **Not enforced:** the id is set by the planner (`prover_id(i)` in `write_plan`), not by the claiming worker, and the API doesn't check it | ⬜ designed, not implemented |
| C5 | Liveness: a silent prover loses its lease and the chunk is reassigned. | E5: worker killed mid-chunk, chunk requeued and proven by another worker (attempt 2), group fulfilled; cost ≈ 190 s | ✅ |
| C6 | **Capacity:** sharding proves jobs that do not fit in one machine's memory. | B1/B3 OOM at 62 GB; E7: single proof of 26.6M cycles needs **101 GB**; E1: 4 chunks, ≤ 41 GB per prover | ✅ **strongest result** |
| C7 | Speed-up for large jobs. | 26.6M cycles: 1 prover 1,355 s (E7), 2 provers 1,176 s (E2), 4 provers 813 s (E1) → **1.67×** | ✅ measured (one run each) |
| C10 | Coordination overhead is negligible. | E1: first claim 1.1 s after request, aggregate claimed 0.1 s after last chunk | ✅ |
| C8 | Splitting is slower for small jobs; there is a break-even size. | A2 vs A3a/A3b: 0.56× and 0.48× | ✅ |
| C9 | Execution (planning checkpoints) is negligible next to proving. | `execute_s` 0.03–1.06 s vs proofs of 150–420 s | ✅ |

## Numbers to cite

All from Session A (`n2-highmem-8`, 8 vCPU, 62 GB, SP1 6.10.0, CPU prover, compressed proofs).

- **SHA-256 step cost:** ~666 cycles with the SP1 precompile, vs ~4,226 without (6.3× fewer).
- **Single compressed proof time:** ≈ 120 s + 45.6 µs per cycle.
  - Measured points: 50k cycles → 153 s; 2.67M → 242 s; 6.66M → 424 s.
- **Aggregation proof:** 206 s (1 chunk), 236 s (2), 328 s (4).
  - Aggregator execution: 1.26M / 1.36M / 1.55M cycles.
- **Proof size:** 1.27 MB for every compressed proof, chunk or aggregate (constant size).
- **Peak memory:**
  - single proof: 24.4 GB at 2.67M cycles; out of memory at 13.3M cycles (62 GB limit);
  - one 6.66M-cycle chunk: ~30 GB; whole B2 run: 45.3 GB.
- **Execution:** 0.03 s (100 steps) to 1.06 s (40,000 steps).
- **Cost of the entire session:** < $1 (Spot VM, ~2 h).

## Numbers to cite: Session B

Separate VMs through the API (`n2-highmem-8` workers, 64 GB; E7 on 8 vCPU / 128 GB). Details: `results/session-b-notes.md`.

- **26.6M cycles end to end:** 1 prover 1,355 s · 2 provers 1,176 s · 4 provers **813 s (1.67×)**.
- **E1 breakdown:** slowest chunk 457 s + aggregation 355 s; queue waits 1.1 s + 0.1 s.
- **Single-proof model check:** two-point fit on the largest Session A proofs predicted 1,334 s, measured 1,355 s (1.6% off). A least-squares fit on all five points predicts 1,244 s (−8%). State the fit method.
- **Peak memory:** single 26.6M-cycle proof 100.8 GB; per prover with 4 chunks ≤ 40.5 GB.
- **Failure recovery (E5):** killed worker's chunk redone as attempt 2; ≈ 190 s added.
- **Attack (E6):** chunk proofs valid, aggregation refused, group `failed`.

## Performance model, fitted

```
T_single(c)      ≈ a + b·c                      a ≈ 120 s, b ≈ 45.7 µs/cycle (through 2.67M and 6.66M)
T_sharded(c, k)  ≈ T_exec + T_single(c/k) + T_agg(k)
T_agg(k)         ≈ 175 s + ~38 s·k               (fit to k = 1, 2, 4; rough)
```

- The fixed cost `a` appears on both sides and cancels. Splitting pays off when `b·c·(1 − 1/k) > T_agg(k) + T_exec`, i.e. the proving work saved exceeds the aggregation cost.
  - With the fit, the break-even is ≈ **11M cycles for k = 2** and ≈ **9.6M for k = 4**.
- **Caveat:** 3–4 points per fit, one machine type. Present it as an estimate.
- **Check:** E7 (26.6M cycles) matched `T_single` within 1.6%. The fit is a line through the two largest proofs (2.67M, 6.66M); least squares on all points gives −8%. The sharded estimate for E1 was 755 s against 813 s measured (+8%): chunks and aggregation ran a bit slower on separate VMs.

## Figures to make

1. **Protocol overview:** execute → parallel chunks → aggregate (the old TikZ draft is gone; redo simply).
2. **Proof time vs cycles:** single proofs (measured points + fit line), with the 62 GB out-of-memory wall marked.
3. **Single vs sharded:** bars for 4,000 steps (A2, A3a, A3b) and 40,000 steps (B1 out-of-memory, B2), showing small = slower, large = only feasible / faster.
4. **Attack outcome:** chunk proofs valid, aggregation refuses (could be a small table instead).
5. **Tree aggregation:** diagram only (not implemented yet; mark as design).

## Tables to make

- Session A runs (copy from `results/session-a-notes.md`).
- Threat model: attacker, capability, defence, evidence.
- Comparison with related systems (after the related-work check).

## Limitations and threats to validity (be upfront)

- **One run per configuration** in Session B; no error bars. Chunk times on identical VMs varied ≈ 7%.
- **In E5 the chunk waited for a free worker**, not the lease expiry, because all workers were busy.
- **One workload:** a SHA-256 hash chain, which splits perfectly. Real programs (rollups) need state passed between chunks.
- **One machine type, CPU only, compressed proofs only.** No GPU, no Groth16/Plonk wrapping measured.
- **Tree aggregation** is designed but not implemented.
- **Inputs are visible to provers** (no privacy).
- The aggregator's base cost (~1.26M cycles for one chunk) is unexplained yet.

## Related work to check before claiming novelty

- [ ] Succinct Prover Network whitepaper: does it split one request across provers?
- [ ] Boundless (RISC Zero): proof market and its aggregation.
- [ ] Gevulot / Zircuit-style decentralized provers.
- [ ] SP1 and RISC Zero internal sharding/continuations (single operator).
- [ ] Academic: distributed proof generation (e.g. "Pianist", DIZK), proof-carrying data / IVC.

## Still to measure

- [x] B1 for real on a 128 GB VM: E7, 1,355 s (replaces the 1.8× extrapolation; real speed-up 1.67×).
- [x] Session B (separate VMs, 6 Dec): parallel time for 1 / 2 / 4 provers via the API.
- [x] Liveness with chunk jobs: E5.
- [ ] Optional: repeat E1/E7 for error bars; GPU provers (future work).
- [ ] Where the aggregator's cycles go.

## Before writing

- [ ] Re-read the abstract in Overleaf: it was drafted before these results.
  - The speed-up is now measured: 1.67× (not the earlier 1.8× estimate).
  - Consider leading with the **capacity** result (C6).
