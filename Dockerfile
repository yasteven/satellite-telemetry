# syntax=docker/dockerfile:1
FROM node:24-alpine3.23 AS frontend
WORKDIR /src/frontend
ARG VITE_FULL_STACK=0
ENV VITE_FULL_STACK=$VITE_FULL_STACK
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
COPY README.md VALIDATION.md ../
COPY docs ../docs
RUN npm test && npm run build

FROM rust:1.100.1-alpine3.23 AS build
RUN apk add --no-cache build-base
WORKDIR /src
# Build concurrency is separate from the backend's runtime CPU/thread allowance.
ARG CARGO_BUILD_JOBS=2
ARG TARGETARCH
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tests ./tests
COPY assets ./assets
# Failed/interrupted builds keep downloaded crates and completed compilation.
# Export binaries outside the target cache: cache mounts are not image layers.
RUN --mount=type=cache,id=sat-tel-cargo-registry,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,id=sat-tel-cargo-git,target=/usr/local/cargo/git,sharing=locked \
    --mount=type=cache,id=sat-tel-cargo-target-${TARGETARCH},target=/src/target,sharing=locked \
    cargo test --locked --jobs "$CARGO_BUILD_JOBS" -- --test-threads=2 \
    && cargo build --locked --release --bins --jobs "$CARGO_BUILD_JOBS" \
    && mkdir -p /out \
    && cp /src/target/release/satellite-telemetry /src/target/release/sat-tel-recorder /out/

FROM alpine:3.23 AS recorder
RUN apk add --no-cache ca-certificates ffmpeg \
    && addgroup -g 10001 app && adduser -D -H -u 10001 -G app app \
    && mkdir /data && chown app:app /data
COPY --from=build /out/sat-tel-recorder /usr/local/bin/sat-tel-recorder
USER 10001:10001
ENV RECORDING_BIND_ADDR=0.0.0.0:8090 RECORDING_DIR=/data RUST_LOG=info
EXPOSE 8090
HEALTHCHECK --interval=30s --timeout=3s CMD wget -q -O /dev/null http://127.0.0.1:8090/health || exit 1
ENTRYPOINT ["/usr/local/bin/sat-tel-recorder"]

FROM alpine:3.23 AS telemetry
RUN apk add --no-cache ca-certificates \
    && addgroup -g 10001 app \
    && adduser -D -H -u 10001 -G app app
COPY --from=build /out/satellite-telemetry /usr/local/bin/satellite-telemetry
COPY --from=frontend /src/frontend/dist /app/frontend
USER 10001:10001
ENV BIND_ADDR=0.0.0.0:8080 SATELLITE_FEED=demo FRONTEND_DIR=/app/frontend RUST_LOG=info
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
    CMD wget -q -O /dev/null http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["/usr/local/bin/satellite-telemetry"]

