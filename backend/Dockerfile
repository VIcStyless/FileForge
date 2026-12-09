# FileForge Cloud API — multi-stage build (Rust → slim Debian runtime).
FROM rust:1-slim AS build
WORKDIR /src
# Cache dependencies separately from the sources.
COPY Cargo.toml Cargo.lock ./
RUN mkdir src && echo 'fn main() {}' > src/main.rs && cargo build --release && rm -rf src target/release/deps/fileforge_server*
COPY src ./src
COPY migrations ./migrations
# COPY keeps old mtimes: touch so cargo rebuilds the real main instead of the cached stub.
RUN touch src/main.rs && cargo build --release

FROM debian:stable-slim
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/fileforge-server /usr/local/bin/fileforge-server
USER nobody
ENV PORT=8080 RUST_LOG=info
EXPOSE 8080
CMD ["fileforge-server"]
