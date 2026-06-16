use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ProcessNode {
    pub pid: u32,
    pub comm: String,
    pub tids: Vec<u32>,
    pub children: Vec<ProcessNode>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct StackFrame {
    pub description: String,
    pub file: Option<String>,
    pub line: Option<u32>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct ThreadTrace {
    pub tid: u32,
    pub name: Option<String>,
    pub py_stack: Vec<StackFrame>,
    pub native_stack: Vec<StackFrame>,
    pub state: Option<String>,
}

#[derive(Serialize, Deserialize, Debug)]
pub enum SnoopCommand {
    CaptureStack { request_id: u64, regex_filter: Option<String> },
    CaptureProcessTree,
}

// Extensible Message Enum
#[derive(Serialize, Deserialize, Debug)]
pub enum Message {
    // Control Plane
    Announcement {
        worker_id: String,
        gpu_uuids: Vec<String>,
    },
    Heartbeat {
        worker_id: String,
        active_pids: Vec<u32>,
    },
    Command(SnoopCommand),
    // Data Plane
    StackTrace {
        worker_id: String,
        request_id: u64,
        rank: u32,
        target_pid: u32,
        parent_pid: Option<u32>,
        timestamp: u64,
        threads: Vec<ThreadTrace>,
    },
    // MVP specific
    ProcessTree {
        worker_id: String,
        timestamp: u64,
        tree: ProcessNode,
    },
    // Future expansion
    // IOActivity { ... },
    ForkDetected {
        worker_id: String,
        timestamp: u64,
        parent_pid: u32,
        child_pid: u32,
    },
    ExecDetected {
        worker_id: String,
        timestamp: u64,
        pid: u32,
    },
    ExitDetected {
        worker_id: String,
        timestamp: u64,
        pid: u32,
    },
}
