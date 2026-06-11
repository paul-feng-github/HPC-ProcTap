# HPC-ProcTap: Comprehensive Design

## 1. Introduction & Executive Summary
HPC-procTap is a proposed cluster-wide diagnostics and profiling tool designed to run alongside high-performance distributed ML workloads (such as PyTorch, Jax, and NeMo training) to diagnose distributed deadlocks (e.g., NCCL hangs) and performance bottlenecks.

In large-scale distributed training, diagnosing why a cluster has stalled is challenging due to non-deterministic thread behavior, multiple ranks running per physical node, and the lack of unified telemetry. HPC-procTap aims to solve this by providing a lightweight, user-space diagnostic daemon capable of collecting, normalizing, and aggregating both Python-level and native (C/C++) stack traces across all nodes and ranks concurrently.

This document outlines the proposed system architecture, core mechanics (including generic process discovery and trace aggregation), planned triggering modes, and a phased project roadmap.

## 2. Proposed System Architecture
HPC-procTap is designed to operate in a Master/Worker topology, optimized to run seamlessly across diverse orchestration substrates, including containerized Kubernetes environments and traditional HPC Slurm clusters.

```mermaid
graph TD
    subgraph "Head Node / Pod 0"
        Master["Master Controller<br/>(Coordinator & Aggregator)"]
    end

    subgraph "Physical Compute Node 1"
        Worker1["Worker Daemon<br/>(Single Process per Node)"]
        Socket1["Singleton Netlink Socket<br/>(eBPF Fork Tracking)"]
        Worker1 <--> Socket1
        Worker1 -. "Auto-Discovers" .-> GPU1_0["GPU 0 (Rank 0)"]
        Worker1 -. "Auto-Discovers" .-> GPU1_1["GPU 1 (Rank 1)"]
        Worker1 -. "Auto-Discovers" .-> GPU1_2["GPU 2 (Rank 2)"]
        Worker1 -. "Auto-Discovers" .-> GPU1_3["GPU 3 (Rank 3)"]
    end

    subgraph "Physical Compute Node N"
        Worker2["Worker Daemon<br/>(Single Process per Node)"]
        Socket2["Singleton Netlink Socket<br/>(eBPF Fork Tracking)"]
        Worker2 <--> Socket2
        Worker2 -. "Auto-Discovers" .-> GPU2_0["GPU 0 (Rank X)"]
        Worker2 -. "Auto-Discovers" .-> GPU2_1["GPU 1 (Rank Y)"]
        Worker2 -. "Auto-Discovers" .-> GPU2_2["GPU 2 (Rank Z)"]
        Worker2 -. "Auto-Discovers" .-> GPU2_3["GPU 3 (Rank W)"]
    end

    Master <== "Async TCP / bincode" ==> Worker1
    Master <== "Async TCP / bincode" ==> Worker2
```


### 2.1. Core Architecture Components
*   **Master Controller**: Runs as a single coordinator process (on the head node or Pod 0). It:
    *   Orchestrates the trigger state (Timer-based or Signal-based) by broadcasting requests with unique Request IDs.
    *   Collects incoming async stack traces from all workers.
    *   Aggregates identical traces across nodes, mapping them to specific ranks using echoed Request IDs.
    *   Outputs both a human-readable text summary and Flame Graph compatible collapsed data.
    *   Automatically renders Flame Graph SVGs and saves them to configured shared directories.
*   **Worker Daemons**: Run as lightweight processes, scoped to **one worker per physical node**. *(Note: The original design proposed one worker per GPU to simplify logic, but this has been formally deprecated. The eBPF Fork Tracking module relies on the kernel's Singleton Netlink Proc Connector socket, which only cleanly supports a single listener per namespace. Launching multiple parallel workers on the same host causes socket conflicts. Therefore, a single worker daemon is used to simultaneously discover and track all GPUs on the node).* It will:
    *   Autonomously discover all active target training processes running for its assigned GPUs.
    *   Concurrently capture stacks for all targeted processes upon a Master command.
    *   Extract rank information from each process environment and stream structured trace packages (including metadata like host and rank) back to the Master.

## 3. Proposed Core Mechanics & PoC Modules
To ensure a rapid, focused Proof-of-Concept (PoC) validation, the implementation is decomposed into five highly decoupled core modules.

### 3.1. Master-Worker IPC Module
*   **Purpose**: Coordinates all active network communication and message exchanges between the Master and Workers across compute nodes.
*   **Code Mapping**: `src/ipc/mod.rs`, `src/ipc/protocol.rs`, `src/ipc/transport.rs`
*   **Mechanics**:
    *   Coordinates cross-node messages between Master and Workers via async TCP connections.
    *   Establishes event and command queue interfaces (`tokio::sync::mpsc` channels) to buffer, put, and get messages. There are no direct function calls between the IPC module and the loop modules, ensuring strict decoupling.
    *   Performs zero-overhead packet serialization and deserialization using `serde` and `bincode`.
*   **Dependencies**: Strongly relies on `tokio` for asynchronous I/O, connection management, and in-memory queues.

### 3.2. Master-Worker Loops Module
*   **Purpose**: Implements the core execution flows and infinite reaction loops for both the Master and Worker processes.
*   **Code Mapping**: `src/master.rs` (Master loops), `src/worker.rs` (Worker loops)
*   **Mechanics**:
    *   **Master Infinite Loop**: Reacts continuously to timer ticks (Continuous Mode), OS signals like `SIGUSR1` (Trigger Mode), and incoming cross-node trace packets via internal channels.
    *   **Worker Infinite Loop**: Reacts to network capture commands from the Master, local discovery updates, and kernel-level triggers (such as eBPF fork signals).
*   **Dependencies**: Tokio async runtime.

### 3.3. Stack Trace Capture Module
*   **Purpose**: Handles non-invasive, low-level inspection and trace extraction from target processes.
*   **Code Mapping**: `src/trace/mod.rs`, `src/trace/python.rs`, `src/trace/native.rs`
*   **Mechanics**:
    *   **Python Stack Capture**: Accesses process memory to read interpreter states (mapping active frames to source files, function names, and exact line numbers) without executing code in the target process.
    *   **Native Stack Capture**: Inspects the target thread registers and memory to unwind native C/C++ stacks, extracting the active shared library (`.so`) name, virtual address, and resolved function symbol.
*   **Dependencies**: Takes a direct library dependence on `py-spy` (written in Rust) for Python stack unwinding, and `libunwind` / `nix::sys::ptrace` for native frame resolution.

### 3.4. Process Discovery Module
*   **Purpose**: Auto-discovers and dynamically tracks target processes, children, and threads on each physical node.
*   **Code Mapping**: `src/discovery/mod.rs`, `src/discovery/procfs.rs`, `src/discovery/nvml.rs`
*   **Mechanics**:
    *   **GPU Association**: Auto-discovers the primary target Python/native PID driving each active GPU context using system NVML interfaces.
    *   **Tree Management**: The process tree is maintained as a thread-safe singleton (e.g., `Arc<RwLock<Tree>>`) that is refreshed periodically (e.g., every 30s) by a background thread. This low-overhead approach prevents thread collisions and avoids blocking the main worker loop.
    *   **Robust Crawling**: Recursively crawls `/proc/[PID]/task` and `/proc/[PID]/task/[TID]/children`. Parsing logic is designed to be robust against minor formatting variations across different Linux kernel versions.
*   **Dependencies**: NVML APIs (via safe Rust bindings) and robust Linux `/proc` filesystem parsing.

### 3.5. eBPF/Perf Instrumentation Module
*   **Purpose**: Hooks into the Linux kernel to enable powerful system call tracing and specific lifecycle notifications.
*   **Code Mapping**: `src/ebpf/mod.rs`, `src/ebpf/fork.rs`, `src/ebpf/ebpf.o`
*   **Mechanics**:
    *   Hooks directly into the kernel system call table (e.g., `handle_sched_fork`).
    *   **MVP Scope**: Captures a stack trace of the parent process at the exact moment it spawns a child. This directly answers the diagnostic question: "How/where did this AI workload end up with XYZ number of threads?"
    *   **Future Scope**: Opens the door for broader eBPF features, such as tracing time spent blocked on I/O system calls or network sockets.
*   **Dependencies**: Kernel kprobes / eBPF runtime environment.

## 4. Core Aggregation Mechanics
In addition to the PoC modules, the Master implements the following key processing mechanics to clean and aggregate raw collected traces:

### 4.1. Smart Filtering & Request-Based Aggregation
*   **The Requirement**: Aggregating thousands of threads across ranks can yield overwhelming, repetitive data, especially for idle or background threads. However, stripping Thread IDs (TIDs) removes valuable debugging context.
*   **The Design**: Instead of forced TID normalization, the Master will issue trace requests containing a unique Request ID and optional Regex Filters. Workers echo this Request ID along with critical metadata (e.g., Host, Rank) in their responses. The Master utilizes the Request ID to cleanly aggregate async responses and applies the regex filters to hide uninteresting threads, ensuring full debugging context is preserved for the relevant traces without clutter.

### 4.2. Dual Triggering Modes
*   **Continuous Mode (Periodic Capture)**: The Master runs an internal timer loop that broadcasts capture commands (with incrementing Request IDs) to all workers at a configurable interval (e.g., every 30 seconds). The Master always outputs full, verbose logs during continuous mode to guarantee complete visibility.
*   **Trigger Mode (On-Demand)**: The Master registers a handler for the `SIGUSR1` operating system signal. Receiving this signal bypasses the timer and forces an immediate cluster-wide trace capture, enabling instant triage during live hangs.

## 5. Expected Deployment & Target Substrates
The tool's architecture must be highly compatible with two primary cluster orchestrators:

### 5.1. GKE / Kubernetes Substrate
*   Deployed as a sidecar container (`procTap`) alongside the main workload container (`nemo`) inside Pod templates.
*   Fully integrated with GKE scheduling and lifecycle.

### 5.2. Slurm Substrate
*   Launched via Slurm `Prolog` and `Epilog` mechanisms. This ensures the daemon's lifetime is strictly confined to the workload, guaranteeing it inherits the exact job environment necessary to determine worker ranks and easily split out telemetry captured for different workloads.
*   Configuration parameters (such as Master IP address and discovery filters) are passed dynamically via Slurm environment variables.

### 5.3. Compilation & Packaging Strategy
To guarantee absolute runtime portability without requiring shared library dependencies on GKE nodes or Slurm compute hosts:
*   The binaries must be statically compiled (e.g., utilizing musl or static linking options like `--linkopt='-static'`).
*   Binaries must be cross-compiled for the target architecture (e.g., utilizing `aarch64` platforms for G8 pools).
*   Packaged as a single lightweight executable or minimal container.

## 6. Phased Project Roadmap

### Phase 1: Core MVP & GKE Verification (Target: Month 1)
1.  **Generic Process Auto-Discovery**: Design process filters to match configurable criteria (not locked to NeMo) and map ranks via standard environment variables.
2.  **Request-Based Aggregation & Smart Filtering**: Implement Request IDs for trace correlation across workers, preserving TIDs while utilizing regex-based filtering to manage thread clutter.
3.  **Static Compilation Pipeline**: Set up the static cross-compilation toolchain for GKE ARM64 hosts.
4.  **Baseline GKE Verification**: Deploy the MVP core as sidecars/containers on GKE compute nodes to verify correct PID attachment, rank mapping, and continuous verbose logging.

### Phase 2: Telemetry & Substrate Expansion
1.  **Monarch/Prometheus Exporters**: Export diagnostics telemetry (e.g., number of unique stack groups) to the central monitoring systems.
2.  **Slurm Substrate Porting**: Adapt deployment models to utilize Slurm `Prolog`/`Epilog` mechanisms, ensuring native HPC integration.
3.  **Automated Hang Detection**: Implement detection heuristics to alert operations when multiple ranks remain stuck in communication states for consecutive ticks.
4.  **Automatic SVG Engine**: Implement automatic Flame Graph SVG generation, writing rendered diagrams directly to configured GCS buckets or shared storage volumes on every tick.

### Phase 3: Chronological Visualizer
1.  **Perfetto Trace Visualizer**: Implement exporters for the Perfetto JSON trace format (`.pftrace`). This allows developers to interactively visualize chronological stack traces over time using `ui.perfetto.dev`, making it significantly easier to trace the exact progression of state leading up to a deadlock or performance dip.
