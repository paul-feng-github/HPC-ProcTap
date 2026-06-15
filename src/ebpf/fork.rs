use std::thread;
use tokio::sync::mpsc;
use tracing::{info, warn, error};

const CN_IDX_PROC: u32 = 0x1;
const CN_VAL_PROC: u32 = 0x1;
const PROC_CN_MCAST_LISTEN: u32 = 1;
const PROC_EVENT_FORK: u32 = 0x00000001;
const PROC_EVENT_EXEC: u32 = 0x00000002;
const PROC_EVENT_EXIT: u32 = 0x80000000;

#[derive(Debug, Clone, Copy)]
pub enum KernelEvent {
    Fork { parent_tgid: u32, child_tgid: u32 },
    Exec { tgid: u32 },
    Exit { tgid: u32 },
}

#[repr(C)]
struct sockaddr_nl {
    nl_family: libc::sa_family_t,
    nl_pad: libc::c_ushort,
    nl_pid: u32,
    nl_groups: u32,
}

#[repr(C)]
struct nlmsghdr {
    nlmsg_len: u32,
    nlmsg_type: u16,
    nlmsg_flags: u16,
    nlmsg_seq: u32,
    nlmsg_pid: u32,
}

#[repr(C)]
struct cb_id {
    idx: u32,
    val: u32,
}

#[repr(C)]
struct cn_msg {
    id: cb_id,
    seq: u32,
    ack: u32,
    len: u16,
    flags: u16,
}

#[repr(C)]
struct proc_event_header {
    what: u32,
    cpu: u32,
    timestamp_ns: u64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct fork_event {
    parent_pid: i32,
    parent_tgid: i32,
    child_pid: i32,
    child_tgid: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct exec_event {
    process_pid: i32,
    process_tgid: i32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct exit_event {
    process_pid: i32,
    process_tgid: i32,
    exit_code: u32,
    exit_signal: u32,
}

#[repr(C)]
struct ListenMsg {
    header: nlmsghdr,
    msg: cn_msg,
    listen: u32,
}

/// Spawns a background thread listening for Linux process lifecycle natively using
/// the Netlink Proc Connector. This avoids polling overhead and catches extremely
/// short-lived processes.
/// Returns an mpsc::Receiver streaming KernelEvents.
pub fn start_fork_tracer() -> mpsc::Receiver<KernelEvent> {
    let (tx, rx) = mpsc::channel(10000);
    
    thread::spawn(move || {
        info!("Starting Netlink Proc Connector background thread...");
        unsafe {
            let sock = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM, libc::NETLINK_CONNECTOR);
            if sock < 0 {
                error!("Failed to create netlink socket for fork tracing");
                return;
            }

            let mut sa: sockaddr_nl = std::mem::zeroed();
            sa.nl_family = libc::AF_NETLINK as libc::sa_family_t;
            sa.nl_groups = CN_IDX_PROC;
            sa.nl_pid = std::process::id();

            if libc::bind(sock, &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<sockaddr_nl>() as u32) < 0 {
                error!("Failed to bind netlink socket. Requires CAP_NET_ADMIN.");
                libc::close(sock);
                return;
            }

            let mut msg: ListenMsg = std::mem::zeroed();
            msg.header.nlmsg_len = std::mem::size_of::<ListenMsg>() as u32;
            msg.header.nlmsg_type = libc::NLMSG_DONE as u16;
            msg.header.nlmsg_pid = std::process::id();
            msg.msg.id.idx = CN_IDX_PROC;
            msg.msg.id.val = CN_VAL_PROC;
            msg.msg.len = 4;
            msg.listen = PROC_CN_MCAST_LISTEN;

            if libc::send(sock, &msg as *const _ as *const libc::c_void, msg.header.nlmsg_len as usize, 0) < 0 {
                error!("Failed to send PROC_CN_MCAST_LISTEN to netlink socket");
                libc::close(sock);
                return;
            }

            info!("Netlink Proc Connector successfully bound and listening for forks.");

            let mut buf = [0u8; 8192];
            loop {
                let len = libc::recv(sock, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0);
                if len < 0 {
                    warn!("Netlink recv failed, terminating tracer.");
                    break;
                }
                
                let mut offset = 0;
                while offset + std::mem::size_of::<nlmsghdr>() <= len as usize {
                    let nlh = &*(buf.as_ptr().add(offset) as *const nlmsghdr);
                    if nlh.nlmsg_len == 0 {
                        break;
                    }
                    if nlh.nlmsg_type == libc::NLMSG_DONE as u16 {
                        let aligned_hdr_len = (std::mem::size_of::<nlmsghdr>() + 3) & !3;
                        let cn_offset = offset + aligned_hdr_len;
                        
                        if cn_offset + std::mem::size_of::<cn_msg>() <= len as usize {
                            let cn = &*(buf.as_ptr().add(cn_offset) as *const cn_msg);
                            if cn.id.idx == CN_IDX_PROC && cn.id.val == CN_VAL_PROC {
                                let ev_offset = cn_offset + std::mem::size_of::<cn_msg>();
                                if ev_offset + std::mem::size_of::<proc_event_header>() <= len as usize {
                                    let evh = &*(buf.as_ptr().add(ev_offset) as *const proc_event_header);
                                    if evh.what == PROC_EVENT_FORK {
                                        let fork_offset = ev_offset + std::mem::size_of::<proc_event_header>();
                                        if fork_offset + std::mem::size_of::<fork_event>() <= len as usize {
                                            let fork = &*(buf.as_ptr().add(fork_offset) as *const fork_event);
                                            let p = fork.parent_tgid as u32;
                                            let c = fork.child_tgid as u32;
                                            if let Err(_) = tx.blocking_send(KernelEvent::Fork { parent_tgid: p, child_tgid: c }) {
                                                warn!("Fork tracer channel closed, shutting down netlink listener");
                                                libc::close(sock);
                                                return;
                                            }
                                        }
                                    } else if evh.what == PROC_EVENT_EXEC {
                                        let exec_offset = ev_offset + std::mem::size_of::<proc_event_header>();
                                        if exec_offset + std::mem::size_of::<exec_event>() <= len as usize {
                                            let exec = &*(buf.as_ptr().add(exec_offset) as *const exec_event);
                                            let t = exec.process_tgid as u32;
                                            if let Err(_) = tx.blocking_send(KernelEvent::Exec { tgid: t }) {
                                                warn!("Fork tracer channel closed, shutting down netlink listener");
                                                libc::close(sock);
                                                return;
                                            }
                                        }
                                    } else if evh.what == PROC_EVENT_EXIT {
                                        let exit_offset = ev_offset + std::mem::size_of::<proc_event_header>();
                                        if exit_offset + std::mem::size_of::<exit_event>() <= len as usize {
                                            let exit = &*(buf.as_ptr().add(exit_offset) as *const exit_event);
                                            let t = exit.process_tgid as u32;
                                            if let Err(_) = tx.blocking_send(KernelEvent::Exit { tgid: t }) {
                                                warn!("Fork tracer channel closed, shutting down netlink listener");
                                                libc::close(sock);
                                                return;
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    let align = (nlh.nlmsg_len + 3) & !3;
                    offset += align as usize;
                }
            }
        }
    });
    
    rx
}
