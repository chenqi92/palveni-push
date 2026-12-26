# syntax=docker/dockerfile:1

FROM rust:1.100-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock rust-toolchain.toml rustfmt.toml clippy.toml ./
COPY src/ src/
COPY web/ web/
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release --locked \
 && cp target/release/palveni-push /usr/local/bin/palveni-push

FROM debian:bookworm-slim AS runtime
RUN set -eux; \
    apt-get update; \
    apt-get install -y --no-install-recommends ca-certificates tini; \
    rm -rf /var/lib/apt/lists/*; \
    mkdir -p /data /etc/palveni-push; \
    chown 1000:1000 /data /etc/palveni-push

COPY --from=build /usr/local/bin/palveni-push /usr/local/bin/palveni-push
RUN ln -s palveni-push /usr/local/bin/palp

USER 1000:1000
VOLUME /data
ENV PALVENI_PUSH_DATA_DIR=/data
ENV PALVENI_PUSH_LISTEN=0.0.0.0:7280
EXPOSE 7280/tcp

ENTRYPOINT ["/usr/bin/tini", "--", "/usr/local/bin/palveni-push"]
CMD ["serve"]
