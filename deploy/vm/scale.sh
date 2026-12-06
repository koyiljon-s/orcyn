#!/bin/bash
# Make the number of worker VMs exactly N (creates or deletes).   Usage: scale.sh 2
set -euo pipefail
source "$(dirname "$0")/config.sh"
N=${1:?usage: scale.sh <workers>}
API_URL=http://$(api_internal_ip):8080
existing=($(worker_names))
for ((i = 1; i <= N; i++)); do   # not `seq 1 N`: on macOS `seq 1 0` counts down
  name=orcyn-worker-$i
  if [[ " ${existing[*]-} " != *" $name "* ]]; then
    echo "creating $name ($WORKER_TYPE, Spot)"
    gq compute instances create $name --zone $ZONE --machine-type $WORKER_TYPE \
      --provisioning-model SPOT --instance-termination-action DELETE \
      --image-family cos-stable --image-project cos-cloud --boot-disk-size 20GB \
      --scopes cloud-platform --labels orcyn-role=worker \
      --metadata-from-file startup-script="$HERE/worker-startup.sh" \
      --metadata orcyn-image=$REPO/orcyn-worker:$TAG,orcyn-api-url=$API_URL,orcyn-worker-token=$(cat "$STATE/worker-token") &
  fi
done
wait
for name in "${existing[@]-}"; do
  [ -z "$name" ] && continue
  i=${name##*-}
  if [ "$i" -gt "$N" ]; then echo "deleting $name"; gq compute instances delete $name --zone $ZONE --quiet & fi
done
wait
echo "workers: $(worker_names | tr '\n' ' ')"
