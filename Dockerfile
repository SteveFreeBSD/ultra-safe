# syntax=docker/dockerfile:1.6

FROM rust:1.79 AS builder
WORKDIR /build

# Pre-fetch dependencies
COPY rust/Cargo.toml rust/Cargo.lock ./
RUN mkdir -p rust
COPY rust/Cargo.toml rust/Cargo.lock rust/
RUN cargo fetch --manifest-path rust/Cargo.toml

# Copy source and build
COPY rust/ rust/
RUN cargo build --release --manifest-path rust/Cargo.toml --bin ultrasafe-rs

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/*
WORKDIR /app

COPY --from=builder /build/rust/target/release/ultrasafe-rs /usr/local/bin/ultrasafe-rs
COPY config ./config

ENV ULTRASAFE_HOST=0.0.0.0 \
    RUST_LOG=info

EXPOSE 8088

CMD ["ultrasafe-rs"]
