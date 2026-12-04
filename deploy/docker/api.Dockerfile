# orcyn-api + orcyn-admin. Build from the repo root:
#   docker build -f deploy/docker/api.Dockerfile -t orcyn-api .
#
# Two stages: a big image with the Rust compiler builds the binaries, then
# only the binaries are copied into a small runtime image. The compiler and
# source code never ship.

FROM rust:1.99.1-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# Migrations are embedded in the binary at compile time (sqlx::migrate!).
RUN cargo build --release --locked -p orcyn-api --bins

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/*
# Never run as root inside the container.
RUN useradd --system --uid 10001 --home-dir /data orcyn \
 && mkdir -p /data/artifacts && chown -R orcyn /data
COPY --from=build /src/target/release/orcyn-api /src/target/release/orcyn-admin /usr/local/bin/
USER orcyn
# Programs, inputs and proofs. Mount a persistent volume here in Kubernetes.
ENV ORCYN_STORAGE_DIR=/data/artifacts \
    ORCYN_API_PORT=8080 \
    RUST_LOG=orcyn_api=info,tower_http=info
EXPOSE 8080
ENTRYPOINT ["orcyn-api"]
