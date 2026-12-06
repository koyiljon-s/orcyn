#!/bin/bash
# Delete every Session B VM and the firewall rule. Secrets in .state are kept
# unless you pass --forget.
set -euo pipefail
source "$(dirname "$0")/config.sh"
vms=$(gcloud --project $PROJECT compute instances list --filter='labels.orcyn-role:*' --format='value(name)' 2>/dev/null | tr '\n' ' ')
[ -n "$vms" ] && gq compute instances delete $vms --zone $ZONE --quiet
gcloud --project $PROJECT compute firewall-rules describe orcyn-api-laptop >/dev/null 2>&1 && gq compute firewall-rules delete orcyn-api-laptop --quiet
[ "${1:-}" = "--forget" ] && rm -rf "$STATE"
echo "remaining VMs:"; gcloud --project $PROJECT compute instances list --format='value(name)' 2>/dev/null | sed 's/^/  /'; echo "(none listed = all deleted)"
