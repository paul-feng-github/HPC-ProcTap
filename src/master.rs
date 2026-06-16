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
    pub parent_pid: Option<u32>,
    pub threads: Vec<crate::ipc::protocol::ThreadTrace>,
}

#[derive(Debug)]
pub enum DbMessage {
    Trace(TraceResult),
    ForkEvent {
        worker_id: String,
        timestamp: u64,
        parent_pid: u32,
        child_pid: u32,
    },
    ExecEvent {
        worker_id: String,
        timestamp: u64,
        pid: u32,
    },
    ExitEvent {
        worker_id: String,
        timestamp: u64,
        pid: u32,
    }
}


/// Runs the Master server, listening for worker connections and logging received data.
pub async fn run_master(listen_addr: SocketAddr, continuous_interval: Option<u64>, filter_idle: bool) -> Result<()> {
    let listener = TcpListener::bind(listen_addr).await?;
    println!("Master listening on {}", listen_addr);

    let workers: Arc<Mutex<HashMap<String, mpsc::Sender<Message>>>> = Arc::new(Mutex::new(HashMap::new()));
    
    let (db_tx, mut db_rx) = mpsc::channel::<DbMessage>(1000);
    
    // Spawn Web API Server
    let db_path = "master_traces.sqlite".to_string();
    tokio::spawn(async move {
        crate::server::api::start_server(db_path, 3000).await;
    });

    
    // Spawn signal handler for SIGUSR1
    let workers_clone = workers.clone();
    tokio::spawn(async move {
        let mut sigusr1 = signal(SignalKind::user_defined1()).unwrap();
        loop {
            sigusr1.recv().await;
            let req_id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
            let regex_filter = if filter_idle { Some(r"(?i)idle".to_string()) } else { None };
            println!("Received SIGUSR1, triggering stack trace capture on all workers (req_id: {})...", req_id);
            let mut workers_guard = workers_clone.lock().await;
            for (worker_id, tx) in workers_guard.iter_mut() {
                println!("Sending command to {}", worker_id);
                if let Err(e) = tx.send(Message::Command(SnoopCommand::CaptureStack { request_id: req_id, regex_filter: regex_filter.clone() })).await {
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
                let req_id = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
                let regex_filter = if filter_idle { Some(r"(?i)idle".to_string()) } else { None };
                println!("Continuous mode: triggering stack trace capture on all workers (req_id: {})...", req_id);
                let mut workers_guard = workers_clone.lock().await;
                for (worker_id, tx) in workers_guard.iter_mut() {
                    if let Err(e) = tx.send(Message::Command(SnoopCommand::CaptureStack { request_id: req_id, regex_filter: regex_filter.clone() })).await {
                        println!("Failed to send to worker {}: {}", worker_id, e);
                    }
                }
            }
        });
    }

    // Spawn aggregator task
    tokio::spawn(async move {
        let mut db = crate::storage::db::TraceDb::new("master_traces.sqlite").expect("Failed to initialize SQLite DB");
        println!("Database initialized at master_traces.sqlite");

        while let Some(msg) = db_rx.recv().await {
            match msg {
                DbMessage::Trace(trace) => {
                    if let Err(e) = db.insert_trace(&trace) {
                        println!("Failed to insert trace into DB: {}", e);
                    }
                }
                DbMessage::ForkEvent { worker_id, timestamp, parent_pid, child_pid } => {
                    if let Err(e) = db.log_lifecycle_event(timestamp, &worker_id, "FORK", parent_pid, child_pid) {
                        println!("Failed to log fork event into DB: {}", e);
                    }
                }
                DbMessage::ExecEvent { worker_id, timestamp, pid } => {
                    if let Err(e) = db.log_lifecycle_event(timestamp, &worker_id, "EXEC", 0, pid) {
                        println!("Failed to log exec event into DB: {}", e);
                    }
                }
                DbMessage::ExitEvent { worker_id, timestamp, pid } => {
                    if let Err(e) = db.log_lifecycle_event(timestamp, &worker_id, "EXIT", 0, pid) {
                        println!("Failed to log exit event into DB: {}", e);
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
        tokio::spawn(handle_worker(socket, workers_clone, db_tx.clone()));
    }
}

async fn handle_worker(socket: TcpStream, workers: Arc<Mutex<HashMap<String, mpsc::Sender<Message>>>>, db_tx: mpsc::Sender<DbMessage>) {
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
                Message::StackTrace { worker_id, request_id, rank, target_pid, parent_pid, timestamp, threads } => {
                    let _ = db_tx.send(DbMessage::Trace(TraceResult {
                        worker_id: worker_id.clone(),
                        request_id,
                        rank,
                        target_pid,
                        parent_pid,
                        threads: threads.clone(),
                    })).await;

                    let dt = DateTime::<Utc>::from_timestamp(timestamp as i64, 0)
                        .map(|dt| dt.to_rfc3339())
                        .unwrap_or_else(|| "Invalid time".to_string());
                    
                    println!("\n--- Stack Trace from Worker {} (Rank {}) [ReqID: {}] ---", worker_id, rank, request_id);
                    println!("Target PID: {}, Captured at: {}", target_pid, dt);
                    
                    for thread in threads {
                        println!("  Process {} -> Thread {} (Name: {:?}) State: [{:?}]:", target_pid, thread.tid, thread.name, thread.state.as_deref().unwrap_or("UNKNOWN"));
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
                Message::ForkDetected { worker_id, timestamp, parent_pid, child_pid } => {
                    println!("[eBPF Event] Worker {} detected fork at {}: Parent {} spawned {}", worker_id, timestamp, parent_pid, child_pid);
                    let _ = db_tx.send(DbMessage::ForkEvent {
                        worker_id,
                        timestamp,
                        parent_pid,
                        child_pid,
                    }).await;
                }
                Message::ExecDetected { worker_id, timestamp, pid } => {
                    println!("[eBPF Event] Worker {} detected exec at {}: PID {}", worker_id, timestamp, pid);
                    let _ = db_tx.send(DbMessage::ExecEvent {
                        worker_id,
                        timestamp,
                        pid,
                    }).await;
                }
                Message::ExitDetected { worker_id, timestamp, pid } => {
                    println!("[eBPF Event] Worker {} detected exit at {}: PID {}", worker_id, timestamp, pid);
                    let _ = db_tx.send(DbMessage::ExitEvent {
                        worker_id,
                        timestamp,
                        pid,
                    }).await;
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
