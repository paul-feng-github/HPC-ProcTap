# HPC-StackTap (ProcTap)

HPC-StackTap (ProcTap) is a cluster-wide diagnostics and profiling tool designed to run alongside high-performance distributed ML workloads (such as PyTorch, JAX, and NeMo training) to diagnose distributed deadlocks (e.g., NCCL hangs) and performance bottlenecks. 

In large-scale distributed training, diagnosing why a cluster has stalled is challenging due to non-deterministic thread behavior, multiple ranks running per physical node, and the lack of unified telemetry. HPC-StackTap solves this by providing a lightweight, user-space diagnostic daemon capable of collecting, normalizing, and aggregating both Python-level and native (C/C++) stack traces across all nodes and ranks concurrently.

## Features
- **Unified Stack Tracing:** Captures both Python (`py-spy`) and Native (`libunwind`) stack traces and interleaves them based on OS thread IDs.
- **Master/Worker Architecture:** A lightweight master coordinator communicates via async TCP with worker daemons deployed on each compute node.
- **Live Process Discovery:** Uses NVML to locate GPU-bound processes, procfs environment scanning (for `LOCAL_RANK`), and Linux Netlink Proc Connector (`PROC_EVENT_FORK`) to track newly spawned child processes instantly without polling overhead.
- **Singleton Ancestry Tree:** Maintains a fully synced, global process hierarchy graph to handle deeply nested distributed training workers (such as Torch Inductor compile workers).
- **Non-blocking Extraction:** All data gathering is performed asynchronously off the critical path, ensuring the cluster's primary ML workloads are minimally impacted.

## Comprehensive Design
For a deep dive into the system architecture, triggering mechanics, and process discovery workflows, please read the [Comprehensive Design Document](hpc_proctap_comprehensive_design.md).

## Codebase Structure
The project is organized into modular components optimized for a distributed deployment:
- `src/main.rs`: The binary entry point. Dispatches execution based on the `worker` or `master` CLI arguments.
- `src/master.rs`: Implements the Master logic. Responsible for coordinating workers, broadcasting capture commands, and aggregating the distributed telemetry data into a unified timeline.
- `src/worker.rs`: Implements the Worker daemon logic. Runs on each physical node, listens for master commands, and manages the local node's telemetry retrieval.
- `src/ipc/`: Handles all serialization/deserialization logic for Master-Worker communication using the `bincode` binary format over Async TCP.
- `src/trace/`: Contains the stack trace capture engines. Interfaces with `libunwind` for C/C++ traces and `py-spy` for Python frame extraction.
- `src/discovery/`: Implements the process discovery pipeline, falling back sequentially from NVML hardware querying to `procfs` scanning and environment variable analysis. Includes the `AncestryTree` singleton to manage recursive process hierarchies.
- `src/ebpf/`: Contains the Netlink Proc Connector listener which subscribes to kernel-level fork/exec/exit events to dynamically update the `AncestryTree`.

## Prerequisites
- **Rust Toolchain:** Stable Rust (1.75+)
- **System Libraries:** `libunwind-dev`, `pkg-config`, and standard GCC toolchains.
- **Container/Cluster Tooling:** Docker/Buildx, Kubernetes, and Helm (if deploying to a cluster).

---

## Usage & Build Instructions

### 1. Local Build and Execution
If you wish to test the binary locally on your host OS architecture, you can build it via standard cargo commands. Ensure that `libunwind-dev` and `pkg-config` are installed.

```bash
# Compile the binary
cargo build --release

# Run the Master node on localhost (e.g. listening on 0.0.0.0:8080)
# Optional args: [continuous_interval_secs] [filter_idle_threads]
./target/release/hpc-stacktap master 0.0.0.0:8080 60 true

# In a separate terminal, run a Worker node (Requires Root/Sudo)
# Usage: worker <master_addr> <worker_id> <gpu_id>
sudo ./target/release/hpc-stacktap worker 127.0.0.1:8080 worker-node-1 0
```

### 2. Container Build (Cross-Compilation)
When targeting heterogeneous cluster environments (such as building for AArch64 GPU nodes from an x86 developer machine), standard Docker QEMU emulation is prohibitively slow for compiling Rust code and will often timeout.

To solve this, we provide a `build_fast.sh` script. This script:
1. Spawns an x86 container.
2. Installs the `aarch64-linux-gnu-gcc` cross-compiler and target libraries.
3. Automatically sets `PKG_CONFIG_ALLOW_CROSS=1` and cross-compiles the Rust binary natively.
4. Packages the resulting pre-compiled AArch64 binary into a clean `debian:bookworm-slim` image using `Dockerfile.cross`.

**To build and push the container:**
```bash
# Make the script executable
chmod +x build_fast.sh

# Run the cross-compilation pipeline
./build_fast.sh
```

### 3. Kubernetes Cluster Deployment
HPC-StackTap is meant to be deployed as a DaemonSet to ensure one worker daemon runs alongside every GPU workload. 

**Deployment Requirements:**
- **HostPID:** The pods must be deployed with `hostPID: true` so the daemon can see the workloads running outside of its container boundary.
- **Privileged Mode & Capabilities:** The containers require elevated security contexts (e.g., `SYS_PTRACE`) to attach debuggers to workload processes.
- **Host Mounts:** The host's `/proc` directory must be mounted into the container.

**Example Helm Deployment:**
Assuming you have a Helm chart defined in your deployment repository, you can update the workload dynamically:

```bash
# Navigate to your Helm chart directory
cd /path/to/your/helm/chart

# Uninstall the old deployment to bypass immutable JobSet fields
helm uninstall hpc-stacktap-deployment

# Reinstall pointing to your newly built image tag
helm install hpc-stacktap-deployment . --set workload.gpus=8 --set image.tag=v29
```

Once running, the master will automatically begin tracking the registered workers. You can inspect the aggregated stack traces by viewing the master's logs:
```bash
kubectl logs -l app=hpc-stacktap-master -f
```
