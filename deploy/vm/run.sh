#!/bin/bash
# Run one Session B experiment and record it.
#   run.sh <id> <workers> <plan-dir> [kill <worker#> <after-seconds>]
# e.g. run.sh E1 4 deploy/vm/.state/plans/big
#      run.sh E5 4 deploy/vm/.state/plans/kill kill 2 90
# Appends to paper/results/session-b.csv (one row per run) and
# session-b-jobs.csv (one row per chunk/aggregate job); saves worker logs.
set -euo pipefail
source "$(dirname "$0")/config.sh"
source "$HERE/env.sh" >/dev/null
ID=${1:?}; N=${2:?}; PLAN=${3:?}
ORCYN="$ROOT/target/release/orcyn"; [ -x "$ORCYN" ] || ORCYN="$ROOT/target/debug/orcyn"
OUT=$ROOT/paper/results; LOGS=$OUT/session-b-logs/$ID; mkdir -p "$LOGS"

echo "== $ID: $(basename "$PLAN") on $N worker(s)"
"$HERE/workers.sh" active "$N"
# Submit only once every active worker has finished starting (SP1 setup takes ~50 s),
# so the measured time doesn't include worker start-up.
for vm in $(worker_names); do
  [ "${vm##*-}" -le "$N" ] || continue
  until on $vm 'docker logs --since $(docker inspect -f {{.State.StartedAt}} worker) worker 2>&1 | grep -q "worker ready"'; do sleep 5; done
done
echo "workers ready"
G=$("$ORCYN" prove-group "$PLAN" | awk '/submitted group/{print $3}')
echo "group $G"
if [ "${4:-}" = kill ]; then
  ( sleep "$6"; echo; "$HERE/workers.sh" kill "$5" ) &
fi
if [ -t 1 ]; then
  "$ORCYN" status "$G" --watch || true
else
  # In a log file: print the status only when a job changes, every 5 s.
  last=""
  while :; do
    s=$("$ORCYN" status "$G" 2>&1 || true)
    body=$(echo "$s" | sed 1d)
    if [ "$body" != "$last" ]; then echo "--- $(date +%H:%M:%S)"; echo "$s"; last=$body; fi
    case "$(echo "$s" | head -1 | awk '{print $3}')" in fulfilled|failed) break;; esac
    sleep 5
  done
fi
wait

# Per-job timings straight from the database (columns from migration 0005).
on $API_VM "docker exec pg psql -U orcyn -At -F, -c \"
  SELECT r.kind, coalesce(r.chunk_index::text,''), coalesce(r.worker_id,''), r.attempts, r.status,
         extract(epoch from r.created_at), extract(epoch from r.started_at), extract(epoch from r.finished_at)
  FROM proof_requests r WHERE r.id = '$G' OR r.group_id = '$G'\"" > "$LOGS/jobs.raw"

# Peak memory of every active worker container since its restart above.
for vm in $(worker_names); do
  [ "${vm##*-}" -le "$N" ] || continue
  peak=$(on $vm 'id=$(docker inspect -f {{.Id}} worker); cat /sys/fs/cgroup/system.slice/docker-$id.scope/memory.peak 2>/dev/null || cat /sys/fs/cgroup/docker/$id/memory.peak 2>/dev/null || echo 0')
  echo "$vm,$peak" >> "$LOGS/memory.raw"
  on $vm "docker logs worker 2>&1" > "$LOGS/$vm.log" || true
done

python3 - "$ID" "$N" "$PLAN" "$G" "$LOGS" "$OUT" <<'PY'
import csv, os, sys
exp, n, plan, gid, logs, out = sys.argv[1:]
rows = [r for r in csv.reader(open(f"{logs}/jobs.raw")) if r]
f = lambda x: float(x) if x else None
group = next(r for r in rows if r[0] == "group")
chunks = sorted((r for r in rows if r[0] == "chunk"), key=lambda r: int(r[1]))
agg = next(r for r in rows if r[0] == "aggregate")
created = f(group[5])
prove = [f(c[7]) - f(c[6]) for c in chunks if c[6] and c[7]]
last_chunk = max((f(c[7]) for c in chunks if c[7]), default=None)
mem = {}
if os.path.exists(f"{logs}/memory.raw"):
    for line in open(f"{logs}/memory.raw"):
        vm, peak = line.strip().split(",")
        mem[vm] = int(peak or 0) / 2**30
summary = {
    "experiment": exp, "workers": n, "plan": os.path.basename(plan.rstrip("/")), "chunks": len(chunks),
    "group_status": group[4],
    "end_to_end_s": round(f(group[7]) - created, 1) if group[7] else "",
    "first_chunk_wait_s": round(min(f(c[6]) for c in chunks if c[6]) - created, 1) if any(c[6] for c in chunks) else "",
    "chunk_prove_max_s": round(max(prove), 1) if prove else "",
    "chunk_prove_sum_s": round(sum(prove), 1) if prove else "",
    "chunk_retries": sum(int(c[3]) - 1 for c in chunks),
    "agg_wait_s": round(f(agg[6]) - last_chunk, 1) if agg[6] and last_chunk else "",
    "agg_prove_s": round(f(agg[7]) - f(agg[6]), 1) if agg[6] and agg[7] else "",
    "peak_mem_gb_max": round(max(mem.values()), 1) if mem else "",
    "group_id": gid,
}
def append(path, row):
    new = not os.path.exists(path)
    with open(path, "a", newline="") as fh:
        w = csv.DictWriter(fh, fieldnames=list(row)); new and w.writeheader(); w.writerow(row)
append(f"{out}/session-b.csv", summary)
for r in rows:
    if r[0] == "group": continue
    append(f"{out}/session-b-jobs.csv", {
        "experiment": exp, "kind": r[0], "chunk_index": r[1], "worker": r[2], "attempts": r[3], "status": r[4],
        "wait_s": round(f(r[6]) - f(r[5]), 1) if r[6] else "",
        "prove_s": round(f(r[7]) - f(r[6]), 1) if r[6] and r[7] else "",
        "finished_after_s": round(f(r[7]) - created, 1) if r[7] else ""})
print()
for k, v in summary.items(): print(f"  {k:<20} {v}")
PY
