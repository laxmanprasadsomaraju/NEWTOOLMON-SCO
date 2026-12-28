FROM rust:1.100-slim-bookworm AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
COPY docs docs
COPY apps/web/src/content apps/web/src/content
RUN --mount=type=cache,target=/usr/local/cargo/registry --mount=type=cache,target=/src/target \
    cargo build --release --locked && cp target/release/keystead-server target/release/keystead /usr/local/bin/

FROM debian:bookworm-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates curl && rm -rf /var/lib/apt/lists/* && useradd -r -u 10001 app && install -d -o app /data /erased
COPY --from=build /usr/local/bin/keystead-server /usr/local/bin/keystead /usr/local/bin/
USER app
ENV BIND=0.0.0.0:8080 DATA_DIR=/data ERASED_LIST=/erased/list
VOLUME /data /erased
EXPOSE 8080
HEALTHCHECK --interval=15s --timeout=3s --start-period=20s CMD curl -fsS http://127.0.0.1:8080/api/v1/health || exit 1
CMD ["keystead-server"]
