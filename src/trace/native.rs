use nix::sys::ptrace;
use nix::unistd::Pid;
use nix::sys::wait::waitpid;
use anyhow::Result;
use std::fs::File;
use std::io::{BufRead, BufReader};
use std::collections::HashMap;

struct MemoryMapping {
    start: u64,
    end: u64,
    offset: u64,
    path: String,
}

fn parse_maps(pid: u32) -> Result<Vec<MemoryMapping>> {
    let maps_file = File::open(format!("/proc/{}/maps", pid))?;
    let reader = BufReader::new(maps_file);
    let mut mappings = Vec::new();

    for line in reader.lines() {
        let line = line?;
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() >= 6 {
            let addrs: Vec<&str> = parts[0].split('-').collect();
            if addrs.len() == 2 {
                let start = u64::from_str_radix(addrs[0], 16)?;
                let end = u64::from_str_radix(addrs[1], 16)?;
                let perms = parts[1];
                let offset = u64::from_str_radix(parts[2], 16)?;
                let path = parts[5..].join(" ");

                if perms.contains('x') && !path.is_empty() && !path.starts_with('[') {
                    mappings.push(MemoryMapping { start, end, offset, path });
                }
            }
        }
    }
    Ok(mappings)
}

fn find_mapping<'a>(addr: u64, mappings: &'a [MemoryMapping]) -> Option<&'a MemoryMapping> {
    mappings.iter().find(|m| addr >= m.start && addr < m.end)
}

fn capture_thread_stack(
    pid: u32,
    tid: u32,
    mappings: &[MemoryMapping],
    loaders: &mut HashMap<String, Option<addr2line::Loader>>,
) -> Result<Vec<String>> {
    let target_tid = Pid::from_raw(tid as i32);
    
    // Attach
    ptrace::seize(target_tid, ptrace::Options::empty())?;
    
    let res = (|| -> Result<Vec<u64>> {
        ptrace::interrupt(target_tid)?;
        waitpid(target_tid, None)?;

        let mut addrs = Vec::new();

        #[cfg(target_arch = "aarch64")]
        {
            if let Ok(regs) = ptrace::getregs(target_tid) {
                let mut fp = regs.regs[29]; // x29 is frame pointer
                let pc = regs.pc;
                
                addrs.push(pc);
                
                let mut depth = 0;
                while fp != 0 && depth < 20 {
                    match ptrace::read(target_tid, fp as *mut std::ffi::c_void) {
                        Ok(next_fp) => {
                            match ptrace::read(target_tid, (fp + 8) as *mut std::ffi::c_void) {
                                Ok(ret_addr) => {
                                    addrs.push(ret_addr as u64);
                                    fp = next_fp as u64;
                                    depth += 1;
                                }
                                Err(_) => break,
                            }
                        }
                        Err(_) => break,
                    }
                }
            }
        }
        Ok(addrs)
    })();

    // Detach
    ptrace::detach(target_tid, None)?;

    let addrs = res?;
    let mut stack = Vec::new();

    for addr in addrs {
        let mut sym_name = format!("0x{:016x}", addr);
        
        if let Some(mapping) = find_mapping(addr, mappings) {
            let root_path = format!("/proc/{}/root{}", pid, mapping.path);
            
            let loader_entry = loaders.entry(mapping.path.clone()).or_insert_with(|| {
                addr2line::Loader::new(&root_path).ok()
            });

            let mut found_sym = None;
            if let Some(l) = loader_entry {
                let file_offset = addr - mapping.start + mapping.offset;
                
                if let Some(sym) = l.find_symbol(file_offset) {
                    found_sym = Some(sym);
                } else if let Some(sym) = l.find_symbol(addr) {
                    found_sym = Some(sym);
                }
            }

            if let Some(sym) = found_sym {
                sym_name = format!("0x{:016x} {} ({})", addr, sym, mapping.path);
            } else {
                sym_name = format!("0x{:016x} ({})", addr, mapping.path);
            }
        }
        stack.push(sym_name);
    }

    Ok(stack)
}

/// Captures native stack traces for all threads of a given PID.
pub fn capture_native_stack(pid: u32) -> Result<HashMap<u32, Vec<String>>> {
    let mappings = parse_maps(pid)?;
    let mut loaders = HashMap::new();
    let mut stacks = HashMap::new();

    let task_dir = format!("/proc/{}/task", pid);
    for entry in std::fs::read_dir(task_dir)? {
        let entry = entry?;
        let tid_str = entry.file_name();
        if let Ok(tid) = tid_str.to_string_lossy().parse::<u32>() {
            match capture_thread_stack(pid, tid, &mappings, &mut loaders) {
                Ok(stack) => {
                    stacks.insert(tid, stack);
                }
                Err(e) => {
                    stacks.insert(tid, vec![format!("Failed to capture stack: {}", e)]);
                }
            }
        }
    }

    Ok(stacks)
}
