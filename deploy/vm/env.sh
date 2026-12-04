# source deploy/vm/env.sh — point the orcyn CLI at the Session B API.
_d=$(cd "$(dirname "${BASH_SOURCE[0]:-$0}")" && pwd)
source "$_d/config.sh"
export ORCYN_API_URL=http://$(api_ip):8080
export ORCYN_API_KEY=$(cat "$_d/.state/api-key")
echo "ORCYN_API_URL=$ORCYN_API_URL"
