use anyhow::Result;
use std::process::Command;
use std::collections::HashMap;

/// Captures a Python stack trace using py-spy and returns a map of TID to stack lines.
pub fn capture_python_stack(pid: u32) -> Result<HashMap<u32, Vec<String>>> {
    println!("Capturing Python stack for PID {} via py-spy", pid);
    
    let output = Command::new("py-spy")
        .arg("dump")
        .arg("--pid")
        .arg(pid.to_string())
        .output()?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(anyhow::anyhow!("py-spy failed: {}", error));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut stacks = HashMap::new();
    let mut current_tid = None;
    let mut current_stack = Vec::new();

    for line in stdout.lines() {
        if line.trim().starts_with("Thread ") {
            if let Some(tid) = current_tid {
                stacks.insert(tid, current_stack);
                current_stack = Vec::new();
            }
            let parts: Vec<&str> = line.split_whitespace().collect();
            if parts.len() >= 2 {
                let tid_str = parts[1].trim_end_matches(':');
                if let Ok(tid) = tid_str.parse::<u32>() {
                    current_tid = Some(tid);
                }
            }
        }
        if current_tid.is_some() {
            current_stack.push(line.to_string());
        }
    }
    if let Some(tid) = current_tid {
        stacks.insert(tid, current_stack);
    }

    Ok(stacks)
}
