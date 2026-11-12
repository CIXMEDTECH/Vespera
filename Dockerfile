# syntax=docker/dockerfile:1
#
# Multi-arch build without emulation: every build stage runs on the host
# platform and cross-compiles a static musl binary with cargo-zigbuild.
#
#   docker buildx build --platform linux/amd64,linux/arm64 \
#     --build-arg VERSION=0.1.0-beta.1 --build-arg GIT_SHA=$(git rev-parse --short HEAD) -t vespera .

# ---- web UI ----------------------------------------------------------------
FROM --platform=$BUILDPLATFORM node:22-alpine AS web
WORKDIR /src/web
COPY web/package.json web/package-lock.json ./
RUN npm ci --no-audit --no-fund
COPY web/ ./
RUN npm run build

# ---- Rust toolchain --------------------------------------------------------
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS toolchain
RUN apt-get update \
 && apt-get install -y --no-install-recommends python3-pip llvm \
 && rm -rf /var/lib/apt/lists/* \
 && pip3 install --break-system-packages --no-cache-dir ziglang==0.13.0 \
 && cargo install --locked cargo-zigbuild cargo-chef \
 && rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl
WORKDIR /src

FROM toolchain AS planner
COPY . .
RUN cargo chef prepare --recipe-path recipe.json

# ---- server binary ---------------------------------------------------------
FROM toolchain AS build
ARG TARGETARCH
ARG GIT_SHA=unknown
ARG BUILD_TIME=
RUN case "$TARGETARCH" in \
      amd64) echo x86_64-unknown-linux-musl ;; \
      arm64) echo aarch64-unknown-linux-musl ;; \
      *) echo "unsupported TARGETARCH=$TARGETARCH" >&2; exit 1 ;; \
    esac > /rust-target
# CPU profiles (admin > Performance) walk frame pointers and need function names. Set
# before the dependencies are built, so both builds agree and the cache holds. zig's
# linker strips all or nothing, hence no stripping here and llvm-objcopy below.
ENV RUSTFLAGS="-C force-frame-pointers=yes" \
    CFLAGS="-fno-omit-frame-pointer" \
    CARGO_PROFILE_RELEASE_STRIP=none
COPY --from=planner /src/recipe.json recipe.json
# Dependencies only: cached until Cargo.lock changes.
RUN cargo chef cook --release --zigbuild --target "$(cat /rust-target)" --recipe-path recipe.json
COPY . .
COPY --from=web /src/web/dist web/dist
RUN VESPERA_GIT_SHA="$GIT_SHA" VESPERA_BUILD_TIME="$BUILD_TIME" \
    cargo zigbuild --release --target "$(cat /rust-target)" -p vespera-server \
 && llvm-objcopy --strip-debug "target/$(cat /rust-target)/release/vespera" /vespera

# ---- runtime ---------------------------------------------------------------
FROM gcr.io/distroless/static-debian12
ARG VERSION=dev
ARG GIT_SHA=unknown
LABEL org.opencontainers.image.title="Vespera" \
      org.opencontainers.image.description="Lightweight server monitoring panel" \
      org.opencontainers.image.source="https://github.com/CIXMEDTECH/Vespera" \
      org.opencontainers.image.version="$VERSION" \
      org.opencontainers.image.revision="$GIT_SHA"
ENV VESPERA_LISTEN=0.0.0.0:25880 \
    VESPERA_DATA_DIR=/data
COPY --from=build /vespera /usr/local/bin/vespera
VOLUME ["/data"]
EXPOSE 25880
HEALTHCHECK --interval=30s --timeout=5s --start-period=15s --retries=3 CMD ["/usr/local/bin/vespera", "healthcheck"]
ENTRYPOINT ["/usr/local/bin/vespera"]
CMD ["serve"]
