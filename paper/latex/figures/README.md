# Figures

Each `fig-*.tex` is a standalone TikZ/pgfplots figure that uses `style.tex`. `./build.sh` rebuilds all the PDFs.

| File | Paper section | Shows | Data |
|---|---|---|---|
| `fig-architecture` | Design | requester, coordinator, untrusted provers | — |
| `fig-protocol` | Design | execute once → chunk proofs → recursive aggregation | — |
| `fig-lifecycle` | Design / Implementation | job states, leases, retries | — |
| `fig-proof-time` | Evaluation: capacity | proof time vs cycles, model fit, 62 GB memory wall, sharded points | Session A + B |
| `fig-scaling` | Evaluation: speed-up | 1 / 2 / 4 provers: time (chunks + aggregation) and peak memory | Session B |
| `fig-failure` | Evaluation: fault tolerance | E5 timeline, worker killed at 90 s | Session B E5 |

The numbers are typed into each file, with a comment naming the CSV they come from.

**In Overleaf:** upload the PDFs to a `figures/` folder, then:

```latex
\begin{figure}[t]
  \centering
  \includegraphics[width=\linewidth]{figures/fig-scaling.pdf}
  \caption{...}
  \label{fig:scaling}
\end{figure}
```
