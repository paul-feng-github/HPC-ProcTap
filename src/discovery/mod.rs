pub mod procfs;
pub mod nvml;
pub mod tree;

pub trait HardwareDiscovery {
    /// Discovers root PIDs associated with the target hardware (e.g., GPUs or TPUs).
    fn discover_root_pids(&self) -> Result<Vec<u32>, String>;
}
