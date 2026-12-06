# Shared settings for the Session B scripts. Sourced, not run.
PROJECT=prover-network
REGION=us-central1
ZONE=${ZONE:-us-central1-a}
REPO=us-central1-docker.pkg.dev/$PROJECT/orcyn
TAG=${TAG:-latest}
API_VM=orcyn-api
API_TYPE=e2-medium                 # API + Postgres: light work
WORKER_TYPE=${WORKER_TYPE:-n2-highmem-8}   # 8 vCPU, 64 GB, same as Session A
STATE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/.state   # secrets + plans, never committed
HERE=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
ROOT=$(cd "$HERE/../.." && pwd)

gq() { gcloud --project "$PROJECT" "$@" 2>&1 | grep -v 'environment' ; return "${PIPESTATUS[0]}"; }
worker_names() { gcloud --project "$PROJECT" compute instances list --filter='labels.orcyn-role=worker' --format='value(name)' 2>/dev/null | sort; }
api_ip() { gcloud --project "$PROJECT" compute instances describe "$API_VM" --zone "$ZONE" --format='value(networkInterfaces[0].accessConfigs[0].natIP)' 2>/dev/null; }
api_internal_ip() { gcloud --project "$PROJECT" compute instances describe "$API_VM" --zone "$ZONE" --format='value(networkInterfaces[0].networkIP)' 2>/dev/null; }
on() { local vm=$1; shift; gcloud --project "$PROJECT" compute ssh "$vm" --zone "$ZONE" --quiet --command "$*" 2>/dev/null; }
