use super::HardwareDiscovery;

pub struct NvmlDiscovery;

impl NvmlDiscovery {
    pub fn get_pid_for_gpu(gpu_id: u32) -> Result<u32, String> {
        // Use nvml-wrapper to query nvmlDeviceGetComputeRunningProcesses
        let nvml = nvml_wrapper::Nvml::init().map_err(|e| format!("NVML init failed: {}", e))?;
        let device = nvml.device_by_index(gpu_id).map_err(|e| e.to_string())?;
        let processes = device.running_compute_processes().map_err(|e| e.to_string())?;
        
        if let Some(proc) = processes.first() {
            Ok(proc.pid)
        } else {
            Err(format!("No compute process on GPU {}", gpu_id))
        }
    }
}

impl HardwareDiscovery for NvmlDiscovery {
    fn discover_root_pids(&self) -> Result<Vec<u32>, String> {
        let nvml = nvml_wrapper::Nvml::init().map_err(|e| format!("NVML init failed: {}", e))?;
        let device_count = nvml.device_count().map_err(|e| e.to_string())?;
        
        let mut pids = Vec::new();
        for i in 0..device_count {
            if let Ok(device) = nvml.device_by_index(i) {
                if let Ok(processes) = device.running_compute_processes() {
                    for proc in processes {
                        pids.push(proc.pid);
                    }
                }
            }
        }
        Ok(pids)
    }
}
