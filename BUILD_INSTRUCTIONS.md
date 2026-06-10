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
# 1. Update the version tag in build_fast.sh
# e.g., edit the line: docker buildx build ... -t us-central1-docker.pkg.dev/supercomputer-testing/paulfeng/hpc-stacktap:v22 ...

# 2. Execute the native cross-compilation and docker push
./build_fast.sh
```

## 3. Dependency Quirks (py-spy and unwind)
When cross-compiling, you must ensure `Cargo.toml` handles the `py-spy` and `unwind` dependencies correctly:
- `py-spy`: Must be pinned to `"0.4"` with `default-features = false` to avoid diamond dependency issues with the `indicatif` and `console` terminal UI crates that fail to cross-compile.
- `unwind`: Must explicitly enable the `ptrace` feature for remote stack capturing (`features = ["ptrace"]`).
- `build_fast.sh` automatically exports `PKG_CONFIG_ALLOW_CROSS=1` and `PKG_CONFIG_PATH=/usr/lib/aarch64-linux-gnu/pkgconfig` so that `libunwind8-dev` is successfully discovered for the ARM architecture.

## 4. Package and Push the Pre-compiled Binary
`build_fast.sh` automatically packages the binary into the final container using `Dockerfile.cross` after the cross-compilation is complete. It then pushes the image directly to the artifact registry.

`Dockerfile.cross` skips `cargo build` and directly copies the pre-compiled binary into a `debian:bookworm-slim` image, installing the required `libunwind8` runtime dependency.

## 5. Sync Changes Back to CitC
Because you edited code and built inside `/usr/local/google/home/paulfeng/hpc-proctap-mvp/`, **do not forget** to copy any changes to `src/` or `Cargo.toml` back to your Google3 workspace.

```bash
# Copy back to CitC
cp -r src/ Cargo.toml Dockerfile.cross build_fast.sh /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/procTap/hpc-proctap-mvp/
```

## 6. Testing the Image on the Cluster
To test the newly built image on the cluster, you must reinstall the Helm release. JobSets in Kubernetes have immutable fields, so you cannot use `helm upgrade` on an existing JobSet directly without running into errors.

```bash
# CD into the helm chart directory
cd /google/src/cloud/paulfeng/ProcTap/google3/experimental/users/paulfeng/platform-readiness/A4xMax/nemotron15b-a4xmax/

# Uninstall the existing workload
helm uninstall paulfeng-proctap-test

# Reinstall the workload with the new image tag
helm install paulfeng-proctap-test . --set workload.gpus=8 --set image.tag=v21

# Monitor the deployment
kubectl get pods | grep proctap
kubectl logs paulfeng-proctap-test-0-2jv68 -c stacktap -f
```
