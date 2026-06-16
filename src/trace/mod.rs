pub mod python;
pub mod native;

use anyhow::Result;

use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug)]
pub struct StackTrace {
    pub timestamp: u64,
    pub threads: Vec<crate::ipc::protocol::ThreadTrace>,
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

    Ok(StackTrace { 
        timestamp,
        threads,
    })
}
