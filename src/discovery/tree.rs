use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::time::sleep;

use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct ProcessNode {
    pub pid: u32,
    pub parent_pid: Option<u32>,
    pub children: Vec<u32>,
}

#[derive(Default, Clone)]
pub struct AncestryTree {
    pub nodes: HashMap<u32, ProcessNode>,
}

impl AncestryTree {
    pub fn new() -> Arc<RwLock<Self>> {
        Arc::new(RwLock::new(Self::default()))
    }

    pub fn get_all_pids(&self) -> Vec<u32> {
        self.nodes.keys().copied().collect()
    }

    pub fn get_parent(&self, pid: u32) -> Option<u32> {
        self.nodes.get(&pid).and_then(|n| n.parent_pid)
    }

    pub fn contains(&self, pid: u32) -> bool {
        self.nodes.contains_key(&pid)
    }

    pub fn add_node(&mut self, pid: u32, parent_pid: Option<u32>) {
        if self.nodes.contains_key(&pid) {
            return;
        }
        self.nodes.insert(pid, ProcessNode {
            pid,
            parent_pid,
            children: Vec::new(),
        });
        if let Some(parent) = parent_pid {
            if let Some(parent_node) = self.nodes.get_mut(&parent) {
                parent_node.children.push(pid);
            }
        }
    }

    pub fn remove_node(&mut self, pid: u32) {
        if let Some(node) = self.nodes.remove(&pid) {
            if let Some(parent_pid) = node.parent_pid {
                if let Some(parent_node) = self.nodes.get_mut(&parent_pid) {
                    parent_node.children.retain(|&c| c != pid);
                }
            }
        }
    }

    /// Spawns a background task that periodically refreshes the tree by scanning procfs/NVML
    pub fn start_refresh_loop(tree: Arc<RwLock<Self>>) {
        tokio::spawn(async move {
            loop {
                let mut new_pids = Vec::new();

                // 1. Check NVML for all GPUs
                use crate::discovery::HardwareDiscovery;
                let hardware = crate::discovery::nvml::NvmlDiscovery;
                if let Ok(pids) = hardware.discover_root_pids() {
                    if !pids.is_empty() {
                        new_pids.extend(pids);
                    }
                }
                
                if new_pids.is_empty() {
                    // 2. Check procfs for all workers
                    let mut found = false;
                    let pids = crate::discovery::procfs::find_all_target_pids("python", "nemo");
                    for pid in pids {
                        if crate::discovery::procfs::get_local_rank_from_env(pid).is_some() {
                            new_pids.push(pid);
                            found = true;
                        }
                    }

                    if !found {
                        let pids_fallback = crate::discovery::procfs::find_all_target_pids("python", "");
                        for pid in pids_fallback {
                            if crate::discovery::procfs::get_local_rank_from_env(pid).is_some() {
                                new_pids.push(pid);
                            }
                        }
                    }
                }

                // Update the tree
                {
                    let mut lock = tree.write().unwrap();
                    for pid in new_pids {
                        if let Some(root_node) = crate::discovery::procfs::discover_ancestry_tree(pid) {
                            fn add_recursive(tree: &mut AncestryTree, node: &crate::ipc::protocol::ProcessNode, parent_pid: Option<u32>) {
                                if !tree.contains(node.pid) {
                                    println!("AncestryTree Background Refresh: Adding PID {}", node.pid);
                                    tree.add_node(node.pid, parent_pid);
                                }
                                for child in &node.children {
                                    add_recursive(tree, child, Some(node.pid));
                                }
                            }
                            add_recursive(&mut lock, &root_node, None);
                        } else if !lock.contains(pid) {
                            println!("AncestryTree Background Refresh: Found new root PID {}", pid);
                            lock.add_node(pid, None);
                        }
                    }
                    
                    // Prune dead PIDs
                    let all_pids = lock.get_all_pids();
                    for pid in all_pids {
                        if !std::path::Path::new(&format!("/proc/{}", pid)).exists() {
                            lock.remove_node(pid);
                        }
                    }
                }

                sleep(Duration::from_secs(30)).await;
            }
        });
    }
}
