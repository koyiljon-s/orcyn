#!/bin/bash
# Control worker containers without creating or deleting VMs (fast).
#   workers.sh active 2      run workers 1..2, stop the rest (fresh containers, fresh memory peak)
#   workers.sh kill 3        stop worker 3's container now (liveness test)
#   workers.sh logs 1        follow worker 1's log
set -euo pipefail
source "$(dirname "$0")/config.sh"
case "${1:-}" in
  active)
    N=${2:?}
    for vm in $(worker_names); do
      i=${vm##*-}
      if [ "$i" -le "$N" ]; then on $vm "docker restart worker >/dev/null && echo $vm running" &
      else on $vm "docker stop worker >/dev/null && echo $vm stopped" & fi
    done; wait ;;
  kill) on orcyn-worker-${2:?} "docker kill worker >/dev/null && echo orcyn-worker-$2 killed" ;;
  logs) gcloud --project $PROJECT compute ssh orcyn-worker-${2:?} --zone $ZONE -- docker logs -f --tail 50 worker ;;
  *) sed -n 2,6p "$0"; exit 1 ;;
esac
