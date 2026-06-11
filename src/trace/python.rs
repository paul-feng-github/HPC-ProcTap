use anyhow::Result;
use std::collections::HashMap;

/// Captures a Python stack trace using py-spy and returns a map of TID to stack lines.
pub fn capture_python_stack(pid: u32) -> Result<HashMap<u32, Vec<String>>> {
    println!("Capturing Python stack for PID {} via py-spy library", pid);
    
    let mut stacks = HashMap::new();
    
    // Direct library dependence on py-spy to avoid subprocess overhead
    // Note: This relies on the py-spy crate being available
    let config = py_spy::Config::default();
    let mut process = py_spy::PythonSpy::new(pid as i32, &config).map_err(|e| anyhow::anyhow!("Failed to attach py-spy: {}", e))?;
    
    let traces = process.get_stack_traces().map_err(|e| anyhow::anyhow!("Failed to get stack traces: {}", e))?;
    
    for trace in traces {
        let tid = trace.os_thread_id.unwrap_or(trace.thread_id) as u32;
        let mut current_stack = Vec::new();
        
        for frame in trace.frames {
            current_stack.push(format!("{} ({}:{})", frame.name, frame.filename, frame.line));
        }
        
        stacks.insert(tid, current_stack);
    }
    
    Ok(stacks)
}
