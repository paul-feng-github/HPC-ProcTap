use super::HardwareDiscovery;

pub struct NvmlDiscovery;

impl HardwareDiscovery for NvmlDiscovery {
    fn discover_root_pids(&self) -> Result<Vec<u32>, String> {
        // TODO: Use nvml-wrapper to query nvmlDeviceGetComputeRunningProcesses
        // to find root PIDs holding active CUDA contexts.
        Ok(vec![])
    }
}
