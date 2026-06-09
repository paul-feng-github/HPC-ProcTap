use crate::ipc::protocol::{Message, SnoopCommand};
use crate::ipc::transport::wrap_socket;
use anyhow::Result;
use chrono::{DateTime, Utc};
use futures::{SinkExt, StreamExt};
use std::net::SocketAddr;
use tokio::net::{TcpListener, TcpStream};
use bytes::Bytes;
use std::sync::Arc;
use tokio::sync::Mutex;
use std::collections::HashMap;
use tokio::sync::mpsc;
use tokio::signal::unix::{signal, SignalKind};
#[derive(Debug)]
pub struct TraceResult {
    pub worker_id: String,
    pub request_id: u64,
    pub rank: u32,
    pub target_pid: u32,
    pub threads: Vec<crate::ipc::protocol::ThreadTrace>,
}

/// Runs the Master server, listening for worker connections and logging received data.
pub async fn run_master(listen_addr: SocketAddr, continuous_interval: Option<u64>, filter_idle: bool) -> Result<()> {
    let listener = TcpListener::bind(listen_addr).await?;
    println!("Master listening on {}", listen_addr);

    let workers: Arc<Mutex<HashMap<String, mpsc::Sender<Message>>>> = Arc::new(Mutex::new(HashMap::new()));
    
    let (trace_tx, mut trace_rx) = mpsc::channel::<TraceResult>(100);
    
    // Spawn signal handler for SIGUSR1
    let workers_clone = workers.clone();
    tokio::spawn(async move {
        let mut sigusr1 = signal(SignalKind::user_defined1()).unwrap();
        loop {
            sigusr1.recv().await;
            let req_id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
            println!("Received SIGUSR1, triggering stack trace capture on all workers (req_id: {})...", req_id);
            let mut workers_guard = workers_clone.lock().await;
            for (worker_id, tx) in workers_guard.iter_mut() {
                println!("Sending command to {}", worker_id);
                if let Err(e) = tx.send(Message::Command(SnoopCommand::CaptureStack { request_id: req_id, regex_filter: None })).await {
                    println!("Failed to send to worker {}: {}", worker_id, e);
                }
            }
        }
    });

    // Spawn continuous trigger task if enabled
    if let Some(interval) = continuous_interval {
        println!("Continuous mode enabled with interval {} seconds", interval);
        let workers_clone = workers.clone();
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(tokio::time::Duration::from_secs(interval));
            // The first tick completes immediately, so we skip it to wait for the interval first.
            timer.tick().await; 
            loop {
                timer.tick().await;
                let req_id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
                println!("Continuous mode: triggering stack trace capture on all workers (req_id: {})...", req_id);
                let mut workers_guard = workers_clone.lock().await;
                for (worker_id, tx) in workers_guard.iter_mut() {
                    if let Err(e) = tx.send(Message::Command(SnoopCommand::CaptureStack { request_id: req_id, regex_filter: None })).await {
                        println!("Failed to send to worker {}: {}", worker_id, e);
                    }
                }
            }
        });
    }

    // Spawn aggregator task
    tokio::spawn(async move {
        let mut collected_traces: Vec<TraceResult> = Vec::new();
        let mut last_received = std::time::SystemTime::now();
        
        loop {
            tokio::select! {
                Some(trace) = trace_rx.recv() => {
                    collected_traces.push(trace);
                    last_received = std::time::SystemTime::now();
                }
                _ = tokio::time::sleep(tokio::time::Duration::from_secs(2)) => {
                    if !collected_traces.is_empty() && last_received.elapsed().unwrap().as_secs() >= 2 {
                        println!("\n=== Aggregated Stack Trace Summary ===");
                        println!("Collected traces from {} workers", collected_traces.len());
                        
                        let mut stack_groups: std::collections::HashMap<Vec<String>, Vec<u32>> = std::collections::HashMap::new();
                        let mut filtered_count = 0;
                        
                        for trace in &collected_traces {
                            let target_thread = trace.threads.iter().find(|t| t.tid == trace.target_pid)
                                .or_else(|| trace.threads.first());
                            
                            if let Some(thread) = target_thread {
                                let mut full_stack = Vec::new();
                                let mut is_idle = false;
                                // Reverse Python stack to get caller first (assuming py-spy gives callee first)
                                for frame in thread.py_stack.iter().rev() {
                                    let desc = frame.description.trim();
                                    if desc.starts_with("Thread ") {
                                        let parts: Vec<&str> = desc.split_whitespace().collect();
                                        if parts.len() >= 2 && parts[1].trim_end_matches(':').chars().all(|c| c.is_digit(10)) {
                                            let rest = if parts.len() > 2 {
                                                format!(" {}", parts[2..].join(" "))
                                            } else {
                                                "".to_string()
                                            };
                                            let normalized = format!("Thread{}", rest);
                                            if normalized.contains("(idle)") {
                                                is_idle = true;
                                            }
                                            full_stack.push(format!("[Py] {}", normalized));
                                        } else {
                                            full_stack.push(format!("[Py] {}", desc));
                                        }
                                    } else {
                                        full_stack.push(format!("[Py] {}", desc));
                                    }
                                }
                                // Reverse Native stack to get caller first (assuming backtrace gives callee first)
                                for frame in thread.native_stack.iter().rev() {
                                    let desc = frame.description.trim();
                                    let desc = if desc.starts_with("0x") {
                                        let parts: Vec<&str> = desc.split_whitespace().collect();
                                        if parts.len() > 1 {
                                            parts[1..].join(" ")
                                        } else {
                                            "[Unknown Address]".to_string()
                                        }
                                    } else {
                                        desc.to_string()
                                    };
                                    full_stack.push(format!("[Native] {}", desc));
                                }
                                
                                if filter_idle && is_idle {
                                    filtered_count += 1;
                                    continue;
                                }
                                
                                stack_groups.entry(full_stack).or_default().push(trace.rank);
                            }
                        }
                        if filtered_count > 0 {
                            println!("Filtered {} idle traces", filtered_count);
                        }
                        
                        for (stack, ranks) in &stack_groups {
                            println!("\n{} workers (Ranks {:?}) at stack:", ranks.len(), ranks);
                            for frame in stack {
                                println!("  {}", frame);
                            }
                        }
                        
                        println!("\n=== Flame Graph Data (Collapsed) ===");
                        for (stack, ranks) in stack_groups {
                            let stack_str = stack.join(";");
                            println!("{} {}", stack_str, ranks.len());
                        }
                        println!("=== End Flame Graph Data ===");
                        
                        collected_traces.clear();
                    }
                }
            }
        }
    });
    loop {
        let (socket, addr) = match listener.accept().await {
            Ok(res) => res,
            Err(e) => {
                println!("Failed to accept connection: {}", e);
                continue;
            }
        };
        println!("Worker connected from {}", addr);

        let workers_clone = workers.clone();
        tokio::spawn(handle_worker(socket, workers_clone, trace_tx.clone()));
    }
}

async fn handle_worker(socket: TcpStream, workers: Arc<Mutex<HashMap<String, mpsc::Sender<Message>>>>, trace_tx: mpsc::Sender<TraceResult>) {
    let framed = wrap_socket(socket);
    let (mut sink, mut stream) = framed.split();

    // Channel for sending messages to this worker
    let (tx, mut rx) = mpsc::channel::<Message>(10);
    
    // Spawn a task to send messages from channel to TCP sink
    let worker_send_task = tokio::spawn(async move {
        while let Some(msg) = rx.recv().await {
            if let Ok(bytes) = bincode::serialize(&msg) {
                if let Err(e) = sink.send(Bytes::from(bytes)).await {
                    println!("Failed to send message to worker: {}", e);
                    break;
                }
            }
        }
    });

    let mut worker_id_stored: Option<String> = None;

    while let Some(frame_res) = stream.next().await {
        let bytes = match frame_res {
            Ok(b) => b,
            Err(e) => {
                println!("Error reading frame from worker: {}", e);
                break;
            }
        };

        if let Ok(msg) = bincode::deserialize::<Message>(&bytes) {
            match msg {
                Message::Announcement { worker_id, gpu_uuids } => {
                    println!("Worker {} announced with GPUs: {:?}", worker_id, gpu_uuids);
                    let mut guard = workers.lock().await;
                    guard.insert(worker_id.clone(), tx.clone());
                    worker_id_stored = Some(worker_id);
                }
                Message::ProcessTree { worker_id, timestamp, tree } => {
                    println!("\n--- Process Tree from Worker {} (Timestamp: {}) ---", worker_id, timestamp);
                    crate::discovery::procfs::log_tree(&tree, 1);
                }
                Message::StackTrace { worker_id, request_id, rank, target_pid, timestamp, threads } => {
                    let _ = trace_tx.send(TraceResult {
                        worker_id: worker_id.clone(),
                        request_id,
                        rank,
                        target_pid,
                        threads: threads.clone(),
                    }).await;

                    let dt = DateTime::<Utc>::from_timestamp(timestamp as i64, 0)
                        .map(|dt| dt.to_rfc3339())
                        .unwrap_or_else(|| "Invalid time".to_string());
                    
                    println!("\n--- Stack Trace from Worker {} (Rank {}) [ReqID: {}] ---", worker_id, rank, request_id);
                    println!("Target PID: {}, Captured at: {}", target_pid, dt);
                    
                    for thread in threads {
                        println!("  Thread {} (Name: {:?}):", thread.tid, thread.name);
                        if !thread.py_stack.is_empty() {
                            println!("    Python Stack:");
                            for frame in thread.py_stack {
                                println!("      {}", frame.description);
                            }
                        }
                        if !thread.native_stack.is_empty() {
                            println!("    Native Stack:");
                            for frame in thread.native_stack {
                                println!("      {}", frame.description);
                            }
                        }
                    }
                }
                _ => {
                    println!("Received other message: {:?}", msg);
                }
            }
        }
    }

    println!("Worker disconnected");
    // Remove from map if it was added
    if let Some(id) = worker_id_stored {
        let mut guard = workers.lock().await;
        guard.remove(&id);
    }
    
    // Abort the send task
    worker_send_task.abort();
}
