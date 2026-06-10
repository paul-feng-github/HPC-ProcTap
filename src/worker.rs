use crate::ipc::protocol::{Message, SnoopCommand};
use crate::ipc::transport::wrap_socket;
use anyhow::Result;
use futures::{SinkExt, StreamExt};
use std::net::SocketAddr;
use tokio::net::TcpStream;
use bytes::Bytes;

/// Runs the Worker, connecting to the master, listening for commands, and sending data.
pub async fn run_worker(master_addr: SocketAddr, worker_id: String, gpu_id: u32) -> Result<()> {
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

    let mut target_pids = Vec::new();
    println!("GPU ID is {}, attempting auto-discovery of target rank...", gpu_id);
    loop {
        let mut found = false;
        
        // Use NVML first
        if let Ok(pid) = crate::discovery::nvml::NvmlDiscovery::get_pid_for_gpu(gpu_id) {
            println!("Auto-discovered target PID {} via NVML for GPU {}", pid, gpu_id);
            target_pids.push(pid);
            found = true;
            break;
        }

        let pids = crate::discovery::procfs::find_all_target_pids("python", "nemo");
        for pid in pids {
            if let Some(local_rank) = crate::discovery::procfs::get_local_rank_from_env(pid) {
                if local_rank == gpu_id {
                    println!("Auto-discovered target PID {} for GPU {} via procfs", pid, gpu_id);
                    target_pids.push(pid);
                    found = true;
                    break;
                }
            }
        }
        if found {
            break;
        }

        let pids_fallback = crate::discovery::procfs::find_all_target_pids("python", "");
        for pid in pids_fallback {
            if let Some(local_rank) = crate::discovery::procfs::get_local_rank_from_env(pid) {
                if local_rank == gpu_id {
                    println!("Auto-discovered target PID {} for GPU {} (fallback)", pid, gpu_id);
                    target_pids.push(pid);
                    found = true;
                    break;
                }
            }
        }
        if found {
            break;
        }

        println!("Failed to auto-discover target PID for GPU {}, retrying in 5 seconds...", gpu_id);
        tokio::time::sleep(tokio::time::Duration::from_secs(5)).await;
    }


    let framed = wrap_socket(socket);
    let (mut sink, mut stream) = framed.split();

    // Send Announcement
    let announce = Message::Announcement {
        worker_id: worker_id.clone(),
        gpu_uuids: vec!["gpu-0".to_string()], // Dummy for MVP
    };
    let bytes = bincode::serialize(&announce)?;
    sink.send(Bytes::from(bytes)).await?;

    while let Some(frame_res) = stream.next().await {
        let bytes = match frame_res {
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
                    
                    let mut all_dead = true;
                    for pid in &target_pids {
                        if std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                            all_dead = false;
                            break;
                        }
                    }
                    
                    if all_dead {
                        println!("All target PIDs are dead, ignoring capture command.");
                        target_pids.clear();
                    }
                    
                    for pid in &target_pids {
                        if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                            println!("Skipping dead PID {}", pid);
                            continue;
                        }
                        println!("Capturing stack for PID {}", pid);
                        match crate::trace::capture_all_stacks(*pid) {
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

                                let msg = Message::StackTrace {
                                    worker_id: worker_id.clone(),
                                    request_id,
                                    rank: crate::discovery::procfs::get_rank_from_env(*pid).unwrap_or(0),
                                    target_pid: *pid,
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

    println!("Worker disconnecting");
    Ok(())
}
