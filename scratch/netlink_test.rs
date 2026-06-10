use std::thread;

const CN_IDX_PROC: u32 = 0x1;
const CN_VAL_PROC: u32 = 0x1;
const PROC_CN_MCAST_LISTEN: u32 = 1;
const PROC_EVENT_FORK: u32 = 0x00000001;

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
struct ListenMsg {
    header: nlmsghdr,
    msg: cn_msg,
    listen: u32,
}

fn main() {
    println!("Listening for forks...");
    unsafe {
        let sock = libc::socket(libc::AF_NETLINK, libc::SOCK_DGRAM, libc::NETLINK_CONNECTOR);
        if sock < 0 {
            eprintln!("Failed to create netlink socket");
            return;
        }

        let mut sa: sockaddr_nl = std::mem::zeroed();
        sa.nl_family = libc::AF_NETLINK as libc::sa_family_t;
        sa.nl_groups = CN_IDX_PROC;
        sa.nl_pid = std::process::id();

        if libc::bind(sock, &sa as *const _ as *const libc::sockaddr, std::mem::size_of::<sockaddr_nl>() as u32) < 0 {
            eprintln!("Failed to bind netlink socket");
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
            eprintln!("Failed to send PROC_CN_MCAST_LISTEN");
            libc::close(sock);
            return;
        }

        let mut buf = [0u8; 4096];
        loop {
            let len = libc::recv(sock, buf.as_mut_ptr() as *mut libc::c_void, buf.len(), 0);
            if len < 0 {
                break;
            }
            
            let mut offset = 0;
            while offset + std::mem::size_of::<nlmsghdr>() <= len as usize {
                let nlh = &*(buf.as_ptr().add(offset) as *const nlmsghdr);
                if nlh.nlmsg_len == 0 {
                    break;
                }
                if nlh.nlmsg_type == libc::NLMSG_DONE as u16 {
                    let cn_offset = offset + std::mem::size_of::<nlmsghdr>();
                    // Check NLMSG_ALIGN padding? Actually `cn_msg` starts directly after `nlmsghdr`.
                    // nlmsg_len includes the length of the header itself.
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
                                        println!("Fork! Parent: {} -> Child: {}", fork.parent_tgid, fork.child_tgid);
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
}
