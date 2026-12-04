#!/bin/bash
# Runs as root on every boot of the API VM (Container-Optimized OS).
# Starts Postgres and orcyn-api in Docker. Idempotent: existing containers are kept.
set -euo pipefail
meta() { curl -sf -H 'Metadata-Flavor: Google' "http://metadata.google.internal/computeMetadata/v1/instance/attributes/$1"; }
export HOME=/var/lib/orcyn; mkdir -p $HOME/pg $HOME/artifacts; chown 10001 $HOME/artifacts
docker-credential-gcr configure-docker --registries us-central1-docker.pkg.dev

IMAGE=$(meta orcyn-image); PGPW=$(meta orcyn-pg-password); TOKEN=$(meta orcyn-worker-token)
docker network inspect orcyn >/dev/null 2>&1 || docker network create orcyn

if ! docker inspect pg >/dev/null 2>&1; then
  docker run -d --name pg --restart unless-stopped --network orcyn \
    -e POSTGRES_USER=orcyn -e POSTGRES_PASSWORD="$PGPW" -e POSTGRES_DB=orcyn \
    -v $HOME/pg:/var/lib/postgresql/data postgres:17
fi
until docker exec pg pg_isready -U orcyn >/dev/null 2>&1; do sleep 1; done

if ! docker inspect api >/dev/null 2>&1; then
  docker run -d --name api --restart unless-stopped --network orcyn -p 8080:8080 \
    -e DATABASE_URL="postgres://orcyn:$PGPW@pg:5432/orcyn" \
    -e ORCYN_WORKER_TOKEN="$TOKEN" -e ORCYN_LEASE_SECS=60 -e ORCYN_REAPER_INTERVAL_SECS=5 \
    -v $HOME/artifacts:/data/artifacts "$IMAGE"
fi
echo "orcyn api started"
