pub mod python;
pub mod native;

use anyhow::Result;

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct StackTrace {
    pub timestamp: u64,
    pub threads: Vec<crate::ipc::protocol::ThreadTrace>,
}

fn get_thread_state(pid: u32, tid: u32) -> Option<String> {
    use std::fs;
    let stat_str = fs::read_to_string(format!("/proc/{}/task/{}/stat", pid, tid)).ok()?;
    let parts: Vec<&str> = stat_str.split_whitespace().collect();
    if parts.len() > 2 {
        let state_char = parts[2];
        if state_char == "R" {
            Some("RUNNING".to_string())
        } else {
            Some("IDLE".to_string())
        }
    } else {
        None
    }
}

/// Captures both native and Python stacks for a given PID.
pub fn capture_all_stacks(pid: u32) -> Result<StackTrace> {
    let timestamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_millis() as u64;
    let native_stacks = native::capture_native_stack(pid)?;
    let python_stacks = python::capture_python_stack(pid)?;
    
    let mut threads = Vec::new();
    
    for (tid, py_stack) in python_stacks.iter() {
        let mut thread_trace = crate::ipc::protocol::ThreadTrace {
            tid: *tid,
            name: None,
            py_stack: Vec::new(),
            native_stack: Vec::new(),
            state: get_thread_state(pid, *tid),
        };
        
        for line in py_stack {
            thread_trace.py_stack.push(crate::ipc::protocol::StackFrame {
                description: line.clone(),
                file: None,
                line: None,
            });
        }
        
        if let Some(native_stack) = native_stacks.get(tid) {
            for frame in native_stack {
                thread_trace.native_stack.push(crate::ipc::protocol::StackFrame {
                    description: frame.clone(),
                    file: None,
                    line: None,
                });
            }
        }
        threads.push(thread_trace);
    }
    
    for (tid, native_stack) in native_stacks.iter() {
        if !python_stacks.contains_key(tid) {
            let mut thread_trace = crate::ipc::protocol::ThreadTrace {
                tid: *tid,
                name: None,
                py_stack: Vec::new(),
                native_stack: Vec::new(),
                state: get_thread_state(pid, *tid),
            };
            for frame in native_stack {
                thread_trace.native_stack.push(crate::ipc::protocol::StackFrame {
                    description: frame.clone(),
                    file: None,
                    line: None,
                });
            }
            threads.push(thread_trace);
        }
    }

    // Deterministic sort: Main thread (tid == pid) first, then by tid ascending
    threads.sort_by(|a, b| {
        if a.tid == pid && b.tid != pid {
            std::cmp::Ordering::Less
        } else if b.tid == pid && a.tid != pid {
            std::cmp::Ordering::Greater
        } else {
            a.tid.cmp(&b.tid)
        }
    });

    Ok(StackTrace { 
        timestamp,
        threads,
    })
}
