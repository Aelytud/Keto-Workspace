# syntax=docker/dockerfile:1.7

FROM rust:1.100-bookworm AS builder
WORKDIR /src

# Cache dependency compilation separately from workspace sources
COPY Cargo.toml Cargo.lock ./
COPY crates/keto-crds/Cargo.toml crates/keto-crds/Cargo.toml
COPY crates/keto-auth/Cargo.toml crates/keto-auth/Cargo.toml
COPY crates/keto-operator/Cargo.toml crates/keto-operator/Cargo.toml
COPY crates/keto-server/Cargo.toml crates/keto-server/Cargo.toml
COPY crates/keto-proxy/Cargo.toml crates/keto-proxy/Cargo.toml
COPY crates/keto-cli/Cargo.toml crates/keto-cli/Cargo.toml

COPY crates crates
RUN cargo build --release --locked --bin keto

FROM gcr.io/distroless/cc-debian12:nonroot
WORKDIR /app
COPY --from=builder /src/target/release/keto /usr/local/bin/keto
USER 65532:65532
ENTRYPOINT ["/usr/local/bin/keto"]
