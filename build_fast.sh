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

echo "Fetching latest image tag from Artifact Registry..."
LATEST_NUM=$(gcloud artifacts docker images list us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap --include-tags --format="value(tags)" | grep -o 'v[0-9]*' | sed 's/v//' | sort -n | tail -1)

if [ -z "$LATEST_NUM" ]; then
    LATEST_NUM=0
fi

NEXT_NUM=$((LATEST_NUM + 1))
NEXT_TAG="v${NEXT_NUM}"
FULL_IMAGE="us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:${NEXT_TAG}"

echo "Building and pushing docker image: ${FULL_IMAGE}..."
docker buildx build --platform linux/arm64 -f Dockerfile.cross -t "${FULL_IMAGE}" --push .

echo "Updating Helm template to use ${NEXT_TAG}..."
HELM_TEMPLATE="/google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/A4xMax/nemotron15b-a4xmax/templates/nemo-example.yaml"
if [ -f "$HELM_TEMPLATE" ]; then
    sed -i "s|us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:v[0-9]*|us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:${NEXT_TAG}|g" "$HELM_TEMPLATE"
    echo "Successfully updated Helm template."
else
    echo "Warning: Helm template not found at $HELM_TEMPLATE"
fi

echo "Done!"
