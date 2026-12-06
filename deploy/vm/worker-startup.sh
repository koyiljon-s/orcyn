#!/bin/bash
# Runs as root on every boot of a worker VM (Container-Optimized OS).
# One orcyn-worker container per VM, named after the VM.
# --shm-size: SP1's native executor uses shared memory; Docker's default 64 MB
# crashes it with SIGBUS on large programs (seen at 6.66M cycles).
set -euo pipefail
meta() { curl -sf -H 'Metadata-Flavor: Google' "http://metadata.google.internal/computeMetadata/v1/instance/attributes/$1"; }
export HOME=/var/lib/orcyn; mkdir -p $HOME
docker-credential-gcr configure-docker --registries us-central1-docker.pkg.dev

if ! docker inspect worker >/dev/null 2>&1; then
  docker run -d --name worker --restart unless-stopped \
    --shm-size 32g \
    -e ORCYN_WORKER_API_URL="$(meta orcyn-api-url)" \
    -e ORCYN_WORKER_TOKEN="$(meta orcyn-worker-token)" \
    -e ORCYN_WORKER_ID="$(hostname)" \
    -e ORCYN_WORKER_PROVER=cpu \
    -e RUST_LOG=orcyn_worker=info,sp1_sdk=warn,sp1_core_machine=warn,sp1_prover=warn \
    "$(meta orcyn-image)"
fi
echo "orcyn worker started"
