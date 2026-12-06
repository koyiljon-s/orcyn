# source deploy/vm/env.sh  (bash or zsh): point the orcyn CLI at the Session B API.
if [ -n "${ZSH_VERSION:-}" ]; then eval '_orcyn_vm_dir=${(%):-%x}'; else _orcyn_vm_dir=${BASH_SOURCE[0]}; fi
_orcyn_vm_dir=$(cd "$(dirname "$_orcyn_vm_dir")" && pwd)
export ORCYN_API_URL=http://$(gcloud --project prover-network compute instances describe orcyn-api --zone us-central1-a --format='value(networkInterfaces[0].accessConfigs[0].natIP)' 2>/dev/null):8080
export ORCYN_API_KEY=$(cat "$_orcyn_vm_dir/.state/api-key")
echo "ORCYN_API_URL=$ORCYN_API_URL"
