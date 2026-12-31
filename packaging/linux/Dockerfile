# syntax=docker/dockerfile:1
# Builds Klatch and packs it as a .deb, an .rpm and an Arch package. scripts/linux-packages.sh
# runs it, with the repository root as the build context (Dockerfile.dockerignore says how
# little of it is sent).

# Debian 13 has Qt 6.8 and Kirigami 6.13, the oldest that a distribution still in use carries
# together with KDE's other Qt 6 libraries. A program built against it runs with that and every
# later Qt 6.
FROM debian:13 AS build
ARG RUST_TOOLCHAIN
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        ca-certificates curl g++ libgl-dev libkf6colorscheme-dev libkf6iconthemes-dev \
        qt6-base-dev qt6-declarative-dev qt6-declarative-dev-tools \
    && rm -rf /var/lib/apt/lists/*
RUN curl --proto '=https' --tlsv1.2 -fsSL https://sh.rustup.rs \
    | sh -s -- -y --profile minimal --default-toolchain "$RUST_TOOLCHAIN"
ENV PATH=/root/.cargo/bin:$PATH
WORKDIR /src
COPY . .
# Only the downloaded crates are kept between builds. A kept target directory would hand back
# a program linked on whatever image built it last.
RUN --mount=type=cache,target=/root/.cargo/registry,sharing=locked \
    cargo build --release --locked -p klatch && cp target/release/klatch /klatch
# Also the demo server, for scripts/linux-packages-check.sh to have something to sign in to.
RUN --mount=type=cache,target=/root/.cargo/registry,sharing=locked \
    cargo build --release --locked -p klatch-fake-server --example demo \
    && cp target/release/examples/demo /demo

FROM debian:trixie-slim AS pack
ARG TARGETARCH
RUN apt-get update \
    && apt-get install -y --no-install-recommends appstream binutils ca-certificates curl desktop-file-utils \
    && rm -rf /var/lib/apt/lists/*

# A pinned release, checked against its SHA-256.
ARG NFPM_VERSION=2.49.2
ARG NFPM_SHA256_AMD64=494554fc9105c0bcea5c5e8e6cb9b4ac155ff5b22f27501c9e9e8d8803ca1c15
ARG NFPM_SHA256_ARM64=c8fbda66464c76d0dff238ac6edbca5d818c14b333a10611f7dd9a492b7cefde
RUN set -eu; \
    case "$TARGETARCH" in \
      amd64) nfpm_arch=x86_64 nfpm_sha=$NFPM_SHA256_AMD64 ;; \
      arm64) nfpm_arch=arm64 nfpm_sha=$NFPM_SHA256_ARM64 ;; \
      *) echo "No packages are built for $TARGETARCH" >&2; exit 1 ;; \
    esac; \
    cd /opt; \
    curl -fsSL -o nfpm.tar.gz "https://github.com/goreleaser/nfpm/releases/download/v${NFPM_VERSION}/nfpm_${NFPM_VERSION}_Linux_${nfpm_arch}.tar.gz"; \
    printf '%s  %s\n' "$nfpm_sha" nfpm.tar.gz | sha256sum --check --strict; \
    tar -xzf nfpm.tar.gz -C /usr/local/bin nfpm; \
    rm nfpm.tar.gz

WORKDIR /repo
COPY LICENSE ./
COPY data data
COPY packaging/linux packaging/linux
COPY --from=build /klatch /klatch
ARG VERSION
RUN packaging/linux/pack.sh /klatch "$VERSION" /out

# What `docker build --output` copies out: the packages, and the demo server for the check.
FROM scratch
COPY --from=pack /out/ /
COPY --from=build /demo /demo
