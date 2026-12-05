FROM node:24-alpine3.23 AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
RUN npm ci
COPY frontend ./
COPY README.md VALIDATION.md ../
COPY docs ../docs
RUN npm test && npm run build

FROM rust:1.100.1-alpine3.23 AS build
RUN apk add --no-cache build-base
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
COPY tests ./tests
COPY assets ./assets
RUN cargo test --locked && cargo build --locked --release

FROM alpine:3.23
RUN apk add --no-cache ca-certificates \
    && addgroup -g 10001 app \
    && adduser -D -H -u 10001 -G app app
COPY --from=build /src/target/release/satellite-telemetry /usr/local/bin/satellite-telemetry
COPY --from=frontend /src/frontend/dist /app/frontend
USER 10001:10001
ENV BIND_ADDR=0.0.0.0:8080 SATELLITE_FEED=demo FRONTEND_DIR=/app/frontend RUST_LOG=info
EXPOSE 8080
HEALTHCHECK --interval=30s --timeout=3s --start-period=5s \
    CMD wget -q -O /dev/null http://127.0.0.1:8080/health || exit 1
ENTRYPOINT ["/usr/local/bin/satellite-telemetry"]

