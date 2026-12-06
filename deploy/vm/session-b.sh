#!/bin/bash
# The remaining Session B runs, unattended, in order. Log: deploy/vm/.state/session-b.log
set -uo pipefail
source "$(dirname "$0")/config.sh"
P=$STATE/plans
step() { echo; echo "######## $(date +%H:%M:%S) $*"; }

step E1; "$HERE/run.sh" E1 4 $P/big
step E2; "$HERE/run.sh" E2 2 $P/big
step E5; "$HERE/run.sh" E5 4 $P/kill kill 2 90
step E6; "$HERE/run.sh" E6 2 $P/attack

# E7: the whole 40,000-step job as ONE proof, on 8 vCPU with 128 GB.
step "E7: replacing workers with one n2-custom-8-131072-ext"
"$HERE/scale.sh" 0
WORKER_TYPE=n2-custom-8-131072-ext "$HERE/scale.sh" 1
echo -n "waiting for the worker"; until on orcyn-worker-1 "docker logs worker 2>&1 | grep -q 'worker ready'"; do echo -n .; sleep 10; done; echo
source "$HERE/env.sh" >/dev/null
ORCYN="$ROOT/target/release/orcyn"
ID=$("$ORCYN" prove --elf $P/single-big/chunk.elf --stdin $P/single-big/chunk-0.bin --mode compressed | awk '/submitted/{print $2}')
echo "single request $ID"
while :; do s=$("$ORCYN" status "$ID" 2>&1); case "$(echo "$s" | awk 'NR==1{print $3}')" in fulfilled|failed) echo "$s"; break;; esac; sleep 15; done
LOGS=$ROOT/paper/results/session-b-logs/E7; mkdir -p "$LOGS"
on $API_VM "docker exec pg psql -U orcyn -At -F, -c \"SELECT status, attempts, coalesce(worker_id,''), extract(epoch from started_at - created_at), extract(epoch from finished_at - started_at), coalesce(error,'') FROM proof_requests WHERE id = '$ID'\"" | tee "$LOGS/job.raw"
on orcyn-worker-1 'id=$(docker inspect -f {{.Id}} worker); cat /sys/fs/cgroup/system.slice/docker-$id.scope/memory.peak 2>/dev/null || cat /sys/fs/cgroup/docker/$id/memory.peak' | tee "$LOGS/memory.raw"
on orcyn-worker-1 "docker logs worker 2>&1" > "$LOGS/orcyn-worker-1.log"
python3 - "$LOGS" "$ROOT/paper/results/session-b-single.csv" "$ID" <<'PY'
import csv, os, sys
logs, out, rid = sys.argv[1:]
st, att, worker, wait, prove, err = open(f"{logs}/job.raw").read().strip().split(",", 5)
peak = open(f"{logs}/memory.raw").read().strip() or "0"
row = {"experiment": "E7", "machine": "n2-custom-8-131072-ext", "steps": 40000, "status": st, "attempts": att,
       "wait_s": round(float(wait), 1) if wait else "", "prove_s": round(float(prove), 1) if prove else "",
       "peak_mem_gb": round(int(peak) / 2**30, 1), "error": err, "request_id": rid}
new = not os.path.exists(out)
with open(out, "a", newline="") as fh:
    w = csv.DictWriter(fh, fieldnames=list(row)); new and w.writeheader(); w.writerow(row)
print(row)
PY

step "deleting all VMs"
"$HERE/down.sh"
step "Session B finished"
