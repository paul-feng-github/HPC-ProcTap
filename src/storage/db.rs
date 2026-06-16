use rusqlite::{params, Connection, Result};
use crate::master::TraceResult;
use std::path::Path;

pub struct TraceDb {
    conn: Connection,
}

impl TraceDb {
    pub fn new<P: AsRef<Path>>(path: P) -> Result<Self> {
        let conn = Connection::open(path)?;
        Self::init_schema(&conn)?;
        Ok(Self { conn })
    }

    fn init_schema(conn: &Connection) -> Result<()> {
        conn.execute_batch("
            CREATE TABLE IF NOT EXISTS lifecycle_events (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp INTEGER NOT NULL,
                worker_id TEXT NOT NULL,
                event_type TEXT NOT NULL,
                parent_pid INTEGER NOT NULL,
                target_pid INTEGER NOT NULL
            );
            
            CREATE TABLE IF NOT EXISTS captures (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                timestamp INTEGER NOT NULL,
                request_id INTEGER NOT NULL UNIQUE,
                trigger_type TEXT NOT NULL
            );
            
            CREATE TABLE IF NOT EXISTS processes (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                capture_id INTEGER NOT NULL,
                worker_id TEXT NOT NULL,
                rank INTEGER NOT NULL,
                pid INTEGER NOT NULL,
                parent_pid INTEGER,
                FOREIGN KEY(capture_id) REFERENCES captures(id)
            );
            
            CREATE TABLE IF NOT EXISTS threads (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                process_id INTEGER NOT NULL,
                thread_id INTEGER NOT NULL,
                thread_name TEXT,
                state TEXT,
                FOREIGN KEY(process_id) REFERENCES processes(id)
            );
            
            CREATE TABLE IF NOT EXISTS frames (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                thread_id INTEGER NOT NULL,
                frame_index INTEGER NOT NULL,
                is_python BOOLEAN NOT NULL,
                function_name TEXT NOT NULL,
                FOREIGN KEY(thread_id) REFERENCES threads(id)
            );
            
            CREATE INDEX IF NOT EXISTS idx_processes_capture_id ON processes(capture_id);
            CREATE INDEX IF NOT EXISTS idx_threads_process_id ON threads(process_id);
            CREATE INDEX IF NOT EXISTS idx_frames_thread_id ON frames(thread_id);
        ")?;
        
        let _ = conn.execute("ALTER TABLE threads ADD COLUMN state TEXT", []);
        Ok(())
    }

    pub fn log_lifecycle_event(&mut self, timestamp: u64, worker_id: &str, event_type: &str, parent_pid: u32, target_pid: u32) -> Result<()> {
        self.conn.execute(
            "INSERT INTO lifecycle_events (timestamp, worker_id, event_type, parent_pid, target_pid) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![timestamp, worker_id, event_type, parent_pid, target_pid],
        )?;
        Ok(())
    }

    pub fn insert_trace(&mut self, trace: &TraceResult) -> Result<()> {
        let tx = self.conn.transaction()?;

        // Ensure capture exists
        tx.execute(
            "INSERT OR IGNORE INTO captures (timestamp, request_id, trigger_type) VALUES (?1, ?2, 'periodic')",
            params![std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64, trace.request_id],
        )?;

        let capture_id: i64 = tx.query_row(
            "SELECT id FROM captures WHERE request_id = ?1",
            params![trace.request_id],
            |row| row.get(0),
        )?;

        tx.execute(
            "INSERT INTO processes (capture_id, worker_id, rank, pid, parent_pid) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![capture_id, trace.worker_id, trace.rank, trace.target_pid, trace.parent_pid],
        )?;
        let process_id = tx.last_insert_rowid();

        for thread in &trace.threads {
            tx.execute(
                "INSERT INTO threads (process_id, thread_id, thread_name, state) VALUES (?1, ?2, ?3, ?4)",
                params![process_id, thread.tid, thread.name, thread.state],
            )?;
            let db_thread_id = tx.last_insert_rowid();

            let mut frame_idx = 0;
            // Native stack first (outer)
            for frame in thread.native_stack.iter().rev() {
                tx.execute(
                    "INSERT INTO frames (thread_id, frame_index, is_python, function_name) VALUES (?1, ?2, 0, ?3)",
                    params![db_thread_id, frame_idx, frame.description],
                )?;
                frame_idx += 1;
            }
            // Py stack inner
            for frame in thread.py_stack.iter().rev() {
                tx.execute(
                    "INSERT INTO frames (thread_id, frame_index, is_python, function_name) VALUES (?1, ?2, 1, ?3)",
                    params![db_thread_id, frame_idx, frame.description],
                )?;
                frame_idx += 1;
            }
        }

        tx.commit()?;
        Ok(())
    }
}
