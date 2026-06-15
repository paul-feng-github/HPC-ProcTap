// Force rebuild for arm64
use std::env;
use std::net::SocketAddr;

pub mod ipc;
pub mod discovery;
pub mod master;
pub mod worker;
pub mod trace;
pub mod ebpf;
pub mod storage;
pub mod server;

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().collect();

    if args.len() < 2 {
        println!("Usage:");
        println!("  {} master <listen_addr> [continuous_interval_secs] [filter_idle_threads]", args[0]);
        println!("  {} worker <master_addr> <worker_id> <gpu_id>", args[0]);
        return Ok(());
    }

    let mode = &args[1];

    match mode.as_str() {
        "master" => {
            if args.len() < 3 {
                println!("Usage: {} master <listen_addr> [continuous_interval_secs] [filter_idle_threads]", args[0]);
                return Ok(());
            }
            let addr: SocketAddr = args[2].parse()?;
            let continuous_interval = if args.len() >= 4 {
                let val = args[3].parse::<u64>()?;
                if val == 0 { None } else { Some(val) }
            } else {
                None
            };
            let filter_idle = if args.len() >= 5 {
                args[4].parse::<bool>()?
            } else {
                false
            };
            master::run_master(addr, continuous_interval, filter_idle).await?;
        }
        "worker" => {
            if args.len() < 5 {
                println!("Usage: {} worker <master_addr> <worker_id> <gpu_id>", args[0]);
                return Ok(());
            }
            let master_addr: SocketAddr = args[2].parse()?;
            let worker_id = args[3].clone();
            let gpu_id: u32 = args[4].parse()?;
            worker::run_worker(master_addr, worker_id, gpu_id).await?;
        }
        _ => {
            println!("Unknown mode: {}", mode);
        }
    }

    Ok(())
}
