use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio::time::sleep;

#[derive(Default, Clone)]
pub struct AncestryTree {
    pub target_pids: Vec<u32>,
}

impl AncestryTree {
    pub fn new() -> Arc<RwLock<Self>> {
        Arc::new(RwLock::new(Self::default()))
    }

    /// Spawns a background task that periodically refreshes the tree by scanning procfs/NVML
    pub fn start_refresh_loop(tree: Arc<RwLock<Self>>, gpu_id: u32) {
        tokio::spawn(async move {
            loop {
                let mut new_pids = Vec::new();

                // 1. Check NVML
                if let Ok(pid) = crate::discovery::nvml::NvmlDiscovery::get_pid_for_gpu(gpu_id) {
                    new_pids.push(pid);
                } else {
                    // 2. Check procfs for specific rank
                    let mut found = false;
                    let pids = crate::discovery::procfs::find_all_target_pids("python", "nemo");
                    for pid in pids {
                        if let Some(local_rank) = crate::discovery::procfs::get_local_rank_from_env(pid) {
                            if local_rank == gpu_id {
                                new_pids.push(pid);
                                found = true;
                                break;
                            }
                        }
                    }

                    if !found {
                        let pids_fallback = crate::discovery::procfs::find_all_target_pids("python", "");
                        for pid in pids_fallback {
                            if let Some(local_rank) = crate::discovery::procfs::get_local_rank_from_env(pid) {
                                if local_rank == gpu_id {
                                    new_pids.push(pid);
                                    break;
                                }
                            }
                        }
                    }
                }

                // Update the tree
                {
                    let mut lock = tree.write().unwrap();
                    for pid in new_pids {
                        if !lock.target_pids.contains(&pid) {
                            println!("AncestryTree Background Refresh: Found new root PID {}", pid);
                            lock.target_pids.push(pid);
                        }
                    }
                    
                    // Prune dead PIDs
                    lock.target_pids.retain(|&pid| {
                        std::path::Path::new(&format!("/proc/{}", pid)).exists()
                    });
                }

                sleep(Duration::from_secs(30)).await;
            }
        });
    }
}
