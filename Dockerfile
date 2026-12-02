FROM rust:1-bookworm AS builder

WORKDIR /app

COPY Cargo.toml ./
COPY src ./src

RUN cargo build --release

FROM debian:bookworm-slim AS runtime

RUN apt-get update \
    && apt-get install --yes --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 --create-home app

WORKDIR /app

COPY --from=builder /app/target/release/quicknotes-api /usr/local/bin/quicknotes-api

ENV BIND_ADDRESS=0.0.0.0
ENV PORT=8080

EXPOSE 8080

USER 10001:10001

ENTRYPOINT ["/usr/local/bin/quicknotes-api"]
