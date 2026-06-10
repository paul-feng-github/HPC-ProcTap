#!/bin/bash
set -e

echo "Starting native cross-compilation..."
docker run --rm -v $(pwd):/app -w /app rust:latest bash -c "
  dpkg --add-architecture arm64 && \
  apt-get update && \
  apt-get install -y gcc-aarch64-linux-gnu libc6-dev-arm64-cross libunwind-dev:arm64 pkg-config && \
  rustup target add aarch64-unknown-linux-gnu && \
  export CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc && \
  export PKG_CONFIG_ALLOW_CROSS=1 && \
  export PKG_CONFIG_PATH=/usr/lib/aarch64-linux-gnu/pkgconfig && \
  cargo build --release --target aarch64-unknown-linux-gnu
"

echo "Building and pushing docker image..."
docker buildx build --platform linux/arm64 -f Dockerfile.cross -t us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:v20 --push .
echo "Done!"
