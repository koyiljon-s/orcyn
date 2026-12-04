# orcyn-worker (CPU or mock prover). Build from the repo root:
#   docker build -f deploy/docker/worker.Dockerfile -t orcyn-worker .
#
# Always a release build: SP1 in a debug build is far too slow to prove.

FROM rust:1.99.1-bookworm AS build
# sp1-sdk's `native-gnark` (Groth16/Plonk in-process) compiles Go code.
COPY --from=golang:1.23-bookworm /usr/local/go /usr/local/go
ENV PATH=/usr/local/go/bin:$PATH
RUN apt-get update \
 && apt-get install -y --no-install-recommends clang cmake protobuf-compiler libprotobuf-dev pkg-config libssl-dev \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
RUN cargo build --release --locked -p orcyn-worker

FROM debian:bookworm-slim
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libssl3 \
 && rm -rf /var/lib/apt/lists/*
RUN useradd --system --uid 10001 --create-home orcyn
COPY --from=build /src/target/release/orcyn-worker /usr/local/bin/
USER orcyn
ENV ORCYN_WORKER_PROVER=cpu \
    RUST_LOG=orcyn_worker=info,sp1_sdk=info
ENTRYPOINT ["orcyn-worker"]
