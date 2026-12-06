#!/bin/bash
# Session B: create the API VM and N worker VMs.   Usage: deploy/vm/up.sh 4
# Delete everything afterwards with deploy/vm/down.sh.
set -euo pipefail
source "$(dirname "$0")/config.sh"
N=${1:?usage: up.sh <number of workers>}
mkdir -p "$STATE"; chmod 700 "$STATE"
[ -f "$STATE/worker-token" ] || openssl rand -hex 32 > "$STATE/worker-token"
[ -f "$STATE/pg-password" ]  || openssl rand -hex 24 > "$STATE/pg-password"

# Your laptop may reach the API port; nothing else from the internet.
MYIP=$(curl -sf https://checkip.amazonaws.com | tr -d '[:space:]')
if gcloud --project $PROJECT compute firewall-rules describe orcyn-api-laptop >/dev/null 2>&1; then
  gq compute firewall-rules update orcyn-api-laptop --source-ranges "$MYIP/32"
else
  gq compute firewall-rules create orcyn-api-laptop --network default --allow tcp:8080 \
    --source-ranges "$MYIP/32" --target-tags orcyn-api
fi

if ! gcloud --project $PROJECT compute instances describe $API_VM --zone $ZONE >/dev/null 2>&1; then
  echo "creating $API_VM ($API_TYPE)"
  gq compute instances create $API_VM --zone $ZONE --machine-type $API_TYPE \
    --image-family cos-stable --image-project cos-cloud --boot-disk-size 20GB \
    --scopes cloud-platform --tags orcyn-api --labels orcyn-role=api \
    --metadata-from-file startup-script="$HERE/api-startup.sh" \
    --metadata orcyn-image=$REPO/orcyn-api:$TAG,orcyn-pg-password=$(cat "$STATE/pg-password"),orcyn-worker-token=$(cat "$STATE/worker-token")
fi
API_URL=http://$(api_internal_ip):8080

"$HERE/scale.sh" "$N"

echo -n "waiting for the API"; until curl -sf "http://$(api_ip):8080/ready" >/dev/null; do echo -n .; sleep 5; done; echo " ready"
if [ ! -f "$STATE/api-key" ]; then
  on $API_VM "docker exec api orcyn-admin create-key --account session-b" | awk '/API key:/{print $3}' > "$STATE/api-key"
fi
echo
echo "API:     http://$(api_ip):8080"
echo "Use it:  source deploy/vm/env.sh   (sets ORCYN_API_URL and ORCYN_API_KEY)"
