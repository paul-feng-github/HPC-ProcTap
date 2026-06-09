use std::collections::HashMap;
use std::fs;
use crate::ipc::protocol::ProcessNode;

/// Discovers the process tree starting from a root PID using /proc.
pub fn discover_ancestry_tree(root_pid: u32) -> Option<ProcessNode> {
    let mut parent_to_children: HashMap<u32, Vec<u32>> = HashMap::new();
    
    // 1. Build a map of PPID -> [Children PIDs]
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.chars().all(|c| c.is_ascii_digit()) {
                if let Ok(stat) = fs::read_to_string(entry.path().join("stat")) {
                    let parts: Vec<&str> = stat.split_whitespace().collect();
                    if parts.len() > 3 {
                        let ppid: u32 = parts[3].parse().unwrap_or(0);
                        let pid: u32 = parts[0].parse().unwrap_or(0);
                        parent_to_children.entry(ppid).or_default().push(pid);
                    }
                }
            }
        }
    }

    build_node(root_pid, &parent_to_children)
}

fn build_node(pid: u32, map: &HashMap<u32, Vec<u32>>) -> Option<ProcessNode> {
    let comm = fs::read_to_string(format!("/proc/{}/comm", pid))
        .unwrap_or_else(|_| "unknown".to_string()).trim().to_string();
    
    let mut tids = Vec::new();
    if let Ok(entries) = fs::read_dir(format!("/proc/{}/task", pid)) {
        for entry in entries.flatten() {
            if let Ok(tid) = entry.file_name().to_string_lossy().parse::<u32>() {
                tids.push(tid);
            }
        }
    }

    let children = map.get(&pid)
        .map(|cids| cids.iter().filter_map(|&cid| build_node(cid, map)).collect())
        .unwrap_or_default();

    Some(ProcessNode { pid, comm, tids, children })
}

/// Recursively logs the process tree.
pub fn log_tree(node: &ProcessNode, indent: usize) {
    let space = "  ".repeat(indent);
    println!("{}PID {} ({})", space, node.pid, node.comm);
    
    for tid in &node.tids {
        if *tid != node.pid {
            println!("{}  [thread] TID {}", space, tid);
        }
    }
    
    for child in &node.children {
        log_tree(child, indent + 1);
    }
}

/// Finds a target PID by process name and a string in its cmdline.
pub fn find_target_pid(process_name: &str, arg_filter: &str) -> Option<u32> {
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.chars().all(|c| c.is_ascii_digit()) {
                let path = entry.path();
                if let Ok(comm) = fs::read_to_string(path.join("comm")) {
                    if comm.trim().contains(process_name) {
                        if let Ok(cmdline) = fs::read_to_string(path.join("cmdline")) {
                            // cmdline contains arguments separated by null bytes,
                            // but contains() will work for substring matching.
                            if cmdline.contains(arg_filter) {
                                if let Ok(pid) = name.parse::<u32>() {
                                    return Some(pid);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    None
}

/// Finds all target PIDs by process name and a string in its cmdline.
pub fn find_all_target_pids(process_name: &str, arg_filter: &str) -> Vec<u32> {
    let mut pids = Vec::new();
    if let Ok(entries) = fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.chars().all(|c| c.is_ascii_digit()) {
                let path = entry.path();
                if let Ok(comm) = fs::read_to_string(path.join("comm")) {
                    if comm.trim().contains(process_name) {
                        if let Ok(cmdline) = fs::read_to_string(path.join("cmdline")) {
                            if cmdline.contains(arg_filter) {
                                if let Ok(pid) = name.parse::<u32>() {
                                    pids.push(pid);
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    pids
}

/// Gets the rank of a process from its environment variables.
pub fn get_rank_from_env(pid: u32) -> Option<u32> {
    if let Ok(environ) = fs::read_to_string(format!("/proc/{}/environ", pid)) {
        for env_var in environ.split('\0') {
            if env_var.starts_with("RANK=") {
                if let Some(val_str) = env_var.split('=').nth(1) {
                    if let Ok(val) = val_str.parse::<u32>() {
                        return Some(val);
                    }
                }
            }
            if env_var.starts_with("OMPI_COMM_WORLD_RANK=") {
                if let Some(val_str) = env_var.split('=').nth(1) {
                    if let Ok(val) = val_str.parse::<u32>() {
                        return Some(val);
                    }
                }
            }
        }
    }
    None
}

/// Gets the local rank of a process from its environment variables.
pub fn get_local_rank_from_env(pid: u32) -> Option<u32> {
    if let Ok(environ) = fs::read_to_string(format!("/proc/{}/environ", pid)) {
        for env_var in environ.split('\0') {
            if env_var.starts_with("LOCAL_RANK=") {
                if let Some(val_str) = env_var.split('=').nth(1) {
                    if let Ok(val) = val_str.parse::<u32>() {
                        return Some(val);
                    }
                }
            }
            if env_var.starts_with("OMPI_COMM_WORLD_LOCAL_RANK=") {
                if let Some(val_str) = env_var.split('=').nth(1) {
                    if let Ok(val) = val_str.parse::<u32>() {
                        return Some(val);
                    }
                }
            }
        }
    }
    None
}
