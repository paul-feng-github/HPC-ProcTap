use crate::ipc::protocol::{Message, SnoopCommand};
use crate::ipc::transport::wrap_socket;
use anyhow::Result;
use futures::{SinkExt, StreamExt};
use std::net::SocketAddr;
use tokio::net::TcpStream;
use bytes::Bytes;

/// Runs the Worker, connecting to the master, listening for commands, and sending data.
pub async fn run_worker(master_addr: SocketAddr, worker_id: String, _gpu_id: u32) -> Result<()> {
    let socket = loop {
        match TcpStream::connect(master_addr).await {
            Ok(s) => break s,
            Err(e) => {
                println!("Failed to connect to master at {}, retrying in 2 seconds: {}", master_addr, e);
                tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;
            }
        }
    };
    println!("Worker {} connected to master at {}", worker_id, master_addr);

    let tree = crate::discovery::tree::AncestryTree::new();
    crate::discovery::tree::AncestryTree::start_refresh_loop(tree.clone());
    println!("Initialized Ancestry Tree background refresh for all GPUs on node");


    let framed = wrap_socket(socket);
    let (mut sink, mut stream) = framed.split();

    // Send Announcement
    let announce = Message::Announcement {
        worker_id: worker_id.clone(),
        gpu_uuids: vec!["gpu-0".to_string()], // Dummy for MVP
    };
    let bytes = bincode::serialize(&announce)?;
    sink.send(Bytes::from(bytes)).await?;

    let mut fork_rx = crate::ebpf::fork::start_fork_tracer();

    loop {
        tokio::select! {
            Some(frame_res) = stream.next() => {
                let bytes: bytes::BytesMut = match frame_res {
                    Ok(b) => b,
                    Err(e) => {
                        println!("Error reading frame: {}", e);
                        break;
                    }
                };

                if let Ok(command) = bincode::deserialize::<Message>(&bytes) {
                    match command {
                        Message::Command(SnoopCommand::CaptureProcessTree) => {
                            println!("Received command to capture process tree");
                            // Process tree capture omitted for MVP as we track 1 GPU specific process
                        }
                        Message::Command(SnoopCommand::CaptureStack { request_id, regex_filter }) => {
                            println!("Received command to capture stack trace (req_id: {})", request_id);
                            
                            let current_pids = tree.read().unwrap().get_all_pids();
                            if current_pids.is_empty() {
                                println!("Ancestry Tree is currently empty, ignoring capture command.");
                            }
                            
                            for pid in current_pids {
                                if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                                    println!("Skipping dead PID {}", pid);
                                    continue;
                                }
                                match crate::trace::capture_all_stacks(pid) {
                                    Ok(mut trace) => {
                                        // Apply regex filter if present
                                        if let Some(ref filter_str) = regex_filter {
                                            if let Ok(re) = regex::Regex::new(filter_str) {
                                                trace.threads.retain(|t| {
                                                    // Keep thread if any frame matches the regex
                                                    t.py_stack.iter().any(|f| re.is_match(&f.description)) ||
                                                    t.native_stack.iter().any(|f| re.is_match(&f.description))
                                                });
                                            }
                                        }

                                        let parent_pid = tree.read().unwrap().get_parent(pid);
                                        let msg = Message::StackTrace {
                                            worker_id: worker_id.clone(),
                                            request_id,
                                            rank: crate::discovery::procfs::get_rank_from_env(pid).unwrap_or(0),
                                            target_pid: pid,
                                            parent_pid,
                                            timestamp: trace.timestamp,
                                            threads: trace.threads,
                                        };
                                        
                                        if let Ok(msg_bytes) = bincode::serialize(&msg) {
                                            if let Err(e) = sink.send(Bytes::from(msg_bytes)).await {
                                                println!("Failed to send stack trace to master for PID {}: {}", pid, e);
                                            } else {
                                                println!("Sent stack trace to master for PID {}", pid);
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        println!("Failed to capture stack trace for PID {}: {}", pid, e);
                                    }
                                }
                            }
                        }
                        _ => {
                            println!("Received other message from master: {:?}", command);
                        }
                    }
                }
            }
            Some(kernel_event) = fork_rx.recv() => {
                match kernel_event {
                    crate::ebpf::fork::KernelEvent::Fork { parent_tgid, child_tgid } => {
                        let mut tree_lock = tree.write().unwrap();
                        if tree_lock.contains(parent_tgid) && !tree_lock.contains(child_tgid) {
                            println!("eBPF Netlink Tracer: Detected ephemeral child {} spawned by parent {}", child_tgid, parent_tgid);
                            tree_lock.add_node(child_tgid, Some(parent_tgid));
                            
                            // Drop lock before blocking capture to avoid deadlocks
                            drop(tree_lock);
                            
                            // Stream Fork Event
                            let fork_msg = Message::ForkDetected {
                                worker_id: worker_id.clone(),
                                timestamp: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64,
                                parent_pid: parent_tgid,
                                child_pid: child_tgid,
                            };
                            if let Ok(fork_bytes) = bincode::serialize(&fork_msg) {
                                let _ = sink.send(Bytes::from(fork_bytes)).await;
                            }
                            
                            println!("Capturing parent stack at fork time for PID {}", parent_tgid);
                            match crate::trace::capture_all_stacks(parent_tgid) {
                                Ok(trace) => {
                                    let msg = Message::StackTrace {
                                        worker_id: worker_id.clone(),
                                        // Use max - child_tgid to distinguish from timestamp-based request IDs
                                        request_id: u64::MAX - (child_tgid as u64),
                                        rank: crate::discovery::procfs::get_rank_from_env(parent_tgid).unwrap_or(0),
                                        target_pid: parent_tgid,
                                        parent_pid: tree.read().unwrap().get_parent(parent_tgid),
                                        timestamp: trace.timestamp,
                                        threads: trace.threads,
                                    };
                                    if let Ok(msg_bytes) = bincode::serialize(&msg) {
                                        if let Err(e) = sink.send(Bytes::from(msg_bytes)).await {
                                            println!("Failed to send fork stack trace to master for PID {}: {}", parent_tgid, e);
                                        } else {
                                            println!("Sent fork stack trace to master for parent PID {}", parent_tgid);
                                        }
                                    }
                                }
                                Err(e) => {
                                    println!("Failed to capture parent stack trace at fork time for PID {}: {}", parent_tgid, e);
                                }
                            }
                        }
                    }
                    crate::ebpf::fork::KernelEvent::Exec { tgid } => {
                        let tree_lock = tree.read().unwrap();
                        if tree_lock.contains(tgid) {
                            println!("eBPF Netlink Tracer: Detected EXEC on tracked PID {}", tgid);
                            let exec_msg = Message::ExecDetected {
                                worker_id: worker_id.clone(),
                                timestamp: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64,
                                pid: tgid,
                            };
                            if let Ok(exec_bytes) = bincode::serialize(&exec_msg) {
                                let _ = sink.send(Bytes::from(exec_bytes)).await;
                            }
                        }
                    }
                    crate::ebpf::fork::KernelEvent::Exit { tgid } => {
                        let tree_lock = tree.read().unwrap();
                        if tree_lock.contains(tgid) {
                            println!("eBPF Netlink Tracer: Detected EXIT on tracked PID {}", tgid);
                            let exit_msg = Message::ExitDetected {
                                worker_id: worker_id.clone(),
                                timestamp: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64,
                                pid: tgid,
                            };
                            if let Ok(exit_bytes) = bincode::serialize(&exit_msg) {
                                let _ = sink.send(Bytes::from(exit_bytes)).await;
                            }
                        }
                    }
                }
            }
        }
    }

    println!("Worker disconnecting");
    Ok(())
}
