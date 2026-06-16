use axum::{
    extract::{Query, State},
    routing::get,
    Router, Json,
    http::{header, StatusCode, Uri},
    response::IntoResponse,
};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tower_http::cors::CorsLayer;
use std::net::SocketAddr;
use rust_embed::RustEmbed;

#[derive(RustEmbed)]
#[folder = "frontend/dist/"]
struct Assets;

pub struct AppState {
    pub db_path: String,
}

#[derive(Serialize)]
pub struct LifecycleEvent {
    pub id: i64,
    pub timestamp: u64,
    pub worker_id: String,
    pub event_type: String,
    pub parent_pid: u32,
    pub target_pid: u32,
    pub rank: u32,
}

#[derive(Serialize)]
pub struct SnapshotMarker {
    pub request_id: u64,
    pub timestamp: u64,
}

pub async fn start_server(db_path: String, port: u16) {
    let state = Arc::new(AppState { db_path });

    let app = Router::new()
        .route("/api/timeline/events", get(get_events))
        .route("/api/timeline/snapshots", get(get_snapshots))
        .route("/api/traces", get(get_trace))
        .route("/api/ranks", get(get_ranks))
        .fallback(static_handler)
        .layer(CorsLayer::permissive())
        .with_state(state);

    let addr = SocketAddr::from(([0, 0, 0, 0], port));
    println!("Web API listening on {}", addr);
    let listener = tokio::net::TcpListener::bind(addr).await.unwrap();
    axum::serve(listener, app).await.unwrap();
}

async fn get_events(State(state): State<Arc<AppState>>) -> Json<Vec<LifecycleEvent>> {
    let conn = Connection::open(&state.db_path).unwrap();
    let mut stmt = conn.prepare("
        SELECT id, timestamp, worker_id, event_type, parent_pid, target_pid, 0 as rank FROM lifecycle_events
        UNION ALL
        SELECT -1 as id, c.timestamp, p.worker_id, 'ALIVE' as event_type, COALESCE(p.parent_pid, 0) as parent_pid, p.pid as target_pid, p.rank 
        FROM processes p 
        JOIN captures c ON p.capture_id = c.id
        ORDER BY timestamp ASC
    ").unwrap();
    let events = stmt.query_map([], |row| {
        Ok(LifecycleEvent {
            id: row.get(0)?,
            timestamp: row.get(1)?,
            worker_id: row.get(2)?,
            event_type: row.get(3)?,
            parent_pid: row.get(4)?,
            target_pid: row.get(5)?,
            rank: row.get(6)?,
        })
    }).unwrap();
    
    let mut result = Vec::new();
    for event in events {
        result.push(event.unwrap());
    }
    Json(result)
}

#[derive(Serialize)]
pub struct RankInfo {
    pub worker_id: String,
    pub rank: u32,
    pub pidCount: u32,
}

async fn get_ranks(State(state): State<Arc<AppState>>) -> Json<Vec<RankInfo>> {
    let conn = Connection::open(&state.db_path).unwrap();
    let mut stmt = conn.prepare("SELECT worker_id, rank, COUNT(DISTINCT pid) FROM processes GROUP BY worker_id, rank ORDER BY rank ASC").unwrap();
    let ranks = stmt.query_map([], |row| {
        Ok(RankInfo {
            worker_id: row.get(0)?,
            rank: row.get(1)?,
            pidCount: row.get(2)?,
        })
    }).unwrap();

    let mut result = Vec::new();
    for rank in ranks {
        result.push(rank.unwrap());
    }
    Json(result)
}

async fn get_snapshots(State(state): State<Arc<AppState>>) -> Json<Vec<SnapshotMarker>> {
    let conn = Connection::open(&state.db_path).unwrap();
    let mut stmt = conn.prepare("SELECT request_id, timestamp FROM captures ORDER BY timestamp ASC").unwrap();
    let snaps = stmt.query_map([], |row| {
        Ok(SnapshotMarker {
            request_id: row.get(0)?,
            timestamp: row.get(1)?,
        })
    }).unwrap().filter_map(Result::ok).collect();
    
    Json(snaps)
}

#[derive(Deserialize)]
pub struct TraceQuery {
    pub req_id: u64,
}

#[derive(Serialize)]
pub struct FrameDump {
    pub is_python: bool,
    pub function_name: String,
}

#[derive(Serialize)]
pub struct ThreadDump {
    pub tid: u32,
    pub name: Option<String>,
    pub state: Option<String>,
    pub frames: Vec<FrameDump>,
}

#[derive(Serialize)]
pub struct ProcessDump {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub rank: u32,
    pub worker_id: String,
    pub threads: Vec<ThreadDump>,
}

#[derive(Serialize)]
pub struct TraceResponse {
    pub request_id: u64,
    pub processes: Vec<ProcessDump>,
}

async fn get_trace(State(state): State<Arc<AppState>>, Query(query): Query<TraceQuery>) -> Json<TraceResponse> {
    let conn = Connection::open(&state.db_path).unwrap();
    let mut procs = Vec::new();
    
    if let Ok(capture_id) = conn.query_row("SELECT id FROM captures WHERE request_id = ?1", [query.req_id], |row| row.get::<_, i64>(0)) {
        let mut stmt = conn.prepare("
            SELECT p.id, p.worker_id, p.rank, p.pid, p.parent_pid,
                   t.id, t.thread_id, t.thread_name, t.state,
                   f.is_python, f.function_name
            FROM processes p
            LEFT JOIN threads t ON p.id = t.process_id
            LEFT JOIN frames f ON t.id = f.thread_id
            WHERE p.capture_id = ?1
            ORDER BY p.id, t.id, f.frame_index ASC
        ").unwrap();
        
        let mut current_proc_id: Option<i64> = None;
        let mut current_thread_id: Option<i64> = None;
        let mut current_proc: Option<ProcessDump> = None;
        let mut current_thread: Option<ThreadDump> = None;
        
        let mut rows = stmt.query([capture_id]).unwrap();
        while let Ok(Some(row)) = rows.next() {
            let p_id: i64 = row.get(0).unwrap();
            let p_worker_id: String = row.get(1).unwrap();
            let p_rank: u32 = row.get(2).unwrap();
            let p_pid: u32 = row.get(3).unwrap();
            let p_parent_pid: Option<u32> = row.get(4).unwrap();
            
            if Some(p_id) != current_proc_id {
                if let Some(mut prev_proc) = current_proc.take() {
                    if let Some(prev_thread) = current_thread.take() {
                        prev_proc.threads.push(prev_thread);
                    }
                    procs.push(prev_proc);
                }
                current_proc_id = Some(p_id);
                current_proc = Some(ProcessDump {
                    pid: p_pid, parent_pid: p_parent_pid, rank: p_rank, worker_id: p_worker_id, threads: Vec::new()
                });
                current_thread_id = None;
            }
            
            let t_id: Option<i64> = row.get(5).unwrap_or(None);
            if let Some(t_id_val) = t_id {
                if Some(t_id_val) != current_thread_id {
                    if let Some(prev_thread) = current_thread.take() {
                        if let Some(curr_p) = current_proc.as_mut() {
                            curr_p.threads.push(prev_thread);
                        }
                    }
                    let t_tid: u32 = row.get(6).unwrap();
                    let t_name: Option<String> = row.get(7).unwrap_or(None);
                    let t_state: Option<String> = row.get(8).unwrap_or(None);
                    current_thread_id = Some(t_id_val);
                    current_thread = Some(ThreadDump {
                        tid: t_tid, name: t_name, state: t_state, frames: Vec::new()
                    });
                }
                
                let is_python: Option<bool> = row.get(9).unwrap_or(None);
                if let Some(is_py) = is_python {
                    let function_name: String = row.get(10).unwrap();
                    if let Some(curr_t) = current_thread.as_mut() {
                        curr_t.frames.push(FrameDump { is_python: is_py, function_name });
                    }
                }
            }
        }
        
        if let Some(mut prev_proc) = current_proc.take() {
            if let Some(prev_thread) = current_thread.take() {
                prev_proc.threads.push(prev_thread);
            }
            procs.push(prev_proc);
        }
    }
    
    Json(TraceResponse {
        request_id: query.req_id,
        processes: procs,
    })
}

async fn static_handler(uri: Uri) -> impl IntoResponse {
    let mut path = uri.path().trim_start_matches('/').to_string();

    if path.is_empty() {
        path = "index.html".to_string();
    }

    match Assets::get(path.as_str()) {
        Some(content) => {
            let mime = mime_guess::from_path(path).first_or_octet_stream();
            ([(header::CONTENT_TYPE, mime.as_ref())], content.data).into_response()
        }
        None => {
            if let Some(index_content) = Assets::get("index.html") {
                ([(header::CONTENT_TYPE, "text/html")], index_content.data).into_response()
            } else {
                (StatusCode::NOT_FOUND, "404 Not Found").into_response()
            }
        }
    }
}
