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

## Claims and evidence

Every claim in the paper must point to evidence. **Status:** ✅ measured · 🟡 estimated or extrapolated · ⬜ not yet shown.

| # | Claim | Evidence | Status |
|---|---|---|---|
| C1 | One job can be proven by several independent provers and combined into one proof. | A1, A2–A3b, B2: aggregation OK, end state = single run | ✅ |
| C2 | Soundness: the aggregator rejects gaps, overlaps and reordering. | A4b (reorder) rejected; execute-mode tests | ✅ (gaps/overlaps tested in execute mode only) |
| C3 | Untrusted checkpoints: a wrong checkpoint gives no proof, never a false proof. | A4a: both chunk proofs valid, aggregation refused | ✅ |
| C4 | No proof theft: the prover id is bound into each chunk's public values. | Design (`ChunkOutput.prover`) | ⬜ argued, not demonstrated |
| C5 | Liveness: a silent prover loses its lease and the chunk is reassigned. | Implemented in `orcyn-api` for single jobs; tested end to end | ✅ for jobs · ⬜ for chunk jobs (needs job groups) |
| C6 | **Capacity:** sharding proves jobs that do not fit in one machine's memory. | B1 (26.6M cycles) and B3 (13.3M) OOM at 62 GB as single proofs; B2 proved 26.6M cycles as 4 chunks | ✅ **strongest result** |
| C7 | Speed-up for large jobs. | B2 est. parallel 755 s vs extrapolated single 1,335 s ≈ 1.8× | 🟡 both sides estimated |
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

## Performance model, fitted

```
T_single(c)      ≈ a + b·c                      a ≈ 120 s, b ≈ 45.6 µs/cycle
T_sharded(c, k)  ≈ T_exec + T_single(c/k) + T_agg(k)
T_agg(k)         ≈ 175 s + ~38 s·k               (fit to k = 1, 2, 4; rough)
```

- The fixed cost `a` appears on both sides and cancels. Splitting pays off when `b·c·(1 − 1/k) > T_agg(k) + T_exec`, i.e. the proving work saved exceeds the aggregation cost.
  - With the fit, the break-even is ≈ **11M cycles for k = 2** and ≈ **9.6M for k = 4**.
- **Caveat:** 3–4 points per fit, one machine type. Present it as an estimate.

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

- **Parallel time is estimated, not measured.** Chunks ran one after another on one VM. Session B (separate VMs) must measure it.
- **Speed-up is extrapolated.** No single prover with ≥128 GB was run.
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

- [ ] B1 for real on a ≥128 GB VM (`n2-highmem-16`): replaces the 1.8× extrapolation.
- [ ] Session B (plain VMs, 5–6 Dec): true parallel time for 1 / 2 / 4 provers via the API, including queue and network overhead.
- [ ] Liveness with chunk jobs: kill a worker mid-chunk, show reassignment.
- [ ] Where the aggregator's cycles go.

## Before writing

- [ ] Re-read the abstract in Overleaf: it was drafted before these results.
  - Make sure it doesn't claim a measured speed-up.
  - Consider leading with the **capacity** result (C6).
