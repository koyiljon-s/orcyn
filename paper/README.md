# Whitepaper

**[orcyn-whitepaper.pdf](orcyn-whitepaper.pdf)**: *Orcyn: Parallel Zero-Knowledge Proving Across Untrusted Provers* (10 pages): design, security analysis, evaluation on Google Cloud, and a proposed token model.

## Folder

| Path | Contents |
|---|---|
| `orcyn-whitepaper.pdf` | The compiled paper |
| `latex/` | LaTeX source (`main.tex` includes one file per section) |
| `latex/figures/` | TikZ/pgfplots figures; `./build.sh` rebuilds them |
| `results/session-a.csv`, `session-a-notes.md`, `session-a-logs.tgz` | Session A (2026-12-02): single-VM measurements and logs |
| `results/session-b*.csv`, `session-b-notes.md`, `session-b-logs/` | Session B (2026-12-06): separate VMs through the API, per experiment |

Build the PDF: `cd latex && tectonic main.tex` (or any LaTeX distribution).

## Claims and evidence

Each claim in the paper and the evidence behind it. **Status:** ✅ measured · 🟡 estimated or extrapolated · ⬜ not yet shown.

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

## Limitations and threats to validity (be upfront)

- **One run per configuration** in Session B; no error bars. Chunk times on identical VMs varied ≈ 7%.
- **In E5 the chunk waited for a free worker**, not the lease expiry, because all workers were busy.
- **One workload:** a SHA-256 hash chain, which splits perfectly. Real programs (rollups) need state passed between chunks.
- **One machine type, CPU only, compressed proofs only.** No GPU, no Groth16/Plonk wrapping measured.
- **Tree aggregation** is designed but not implemented.
- **Inputs are visible to provers** (no privacy).
- The aggregator's base cost (~1.26M cycles for one chunk) is unexplained yet.
