# ProcTap AArch64 Build Instructions

This document outlines the strict process required to successfully build and push the `hpc-stacktap` sidecar image for the AArch64 architecture. Due to several environmental and emulation constraints, standard Docker builds will fail.

## 1. Do Not Build in CitC
The Docker daemon cannot bind-mount files that reside in a FUSE filesystem like Google3 CitC.
**Action:** Always sync the codebase to a local host directory before building.
```bash
# Sync from CitC to local home directory
rsync -av --exclude=target/ /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/ /usr/local/google/home/paulfeng/hpc-proctap-mvp/

# CD into the local directory
cd /usr/local/google/home/paulfeng/hpc-proctap-mvp/
```

## 2. Avoid QEMU Emulation for Rust Compilation
Running `docker buildx` with `RUN cargo build` for ARM64 on an x86 host utilizes QEMU emulation. The emulation of `rustc` is prohibitively slow and will result in build timeouts.
**Action:** You must perform a native cross-compilation step *before* packaging the Docker image. We use the `build_fast.sh` script to achieve this.

The `build_fast.sh` script launches a fast x86 Debian container, installs the `aarch64-linux-gnu-gcc` cross-compiler, and natively cross-compiles the Rust codebase to the `aarch64-unknown-linux-gnu` target.

```bash
# Execute the native cross-compilation
./build_fast.sh
```

## 3. Dependency Quirks (py-spy and unwind)
When cross-compiling, you must ensure `Cargo.toml` handles the `py-spy` and `unwind` dependencies correctly:
- `py-spy`: Must be pinned to `"0.4"` with `default-features = false` to avoid diamond dependency issues with the `indicatif` and `console` terminal UI crates that fail to cross-compile.
- `unwind`: Must explicitly enable the `ptrace` feature for remote stack capturing (`features = ["ptrace"]`).
- `build_fast.sh` automatically exports `PKG_CONFIG_ALLOW_CROSS=1` and `PKG_CONFIG_PATH=/usr/lib/aarch64-linux-gnu/pkgconfig` so that `libunwind8-dev` is successfully discovered for the ARM architecture.

## 4. Package and Push the Pre-compiled Binary
Once `build_fast.sh` has successfully deposited the binary in `target/aarch64-unknown-linux-gnu/release/hpc-stacktap`, use `Dockerfile.cross` to package it into the final container.

`Dockerfile.cross` skips `cargo build` and directly copies the binary into a `debian:bookworm-slim` image, installing the required `libunwind8` runtime dependency.

```bash
# Build and push the ARM64 image using the cross-compiled binary
VERSION="v21" # Update this accordingly
docker buildx build \
  --platform linux/arm64 \
  -f Dockerfile.cross \
  -t us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:${VERSION} \
  --push .
```

## 5. Sync Changes Back to CitC
Because you edited code and built inside `/usr/local/google/home/paulfeng/hpc-proctap-mvp/`, **do not forget** to copy any changes to `src/` or `Cargo.toml` back to your Google3 workspace.

```bash
# Copy back to CitC
cp -r src/ Cargo.toml Dockerfile.cross build_fast.sh /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/
```
