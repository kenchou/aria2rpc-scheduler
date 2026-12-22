//! `aria2rpc-scheduler` 入口：systemd 调用的下载队列调度守护进程。
//!
//! 对应 Python `aria2rpc-overseer.py`：周期性拉取 active/waiting 任务，
//! 把本周期没有进度的 active 任务暂停、移到底部再恢复。

use aria2rpc_scheduler::config::Aria2Config;
use aria2rpc_scheduler::format::{style, Color};
use aria2rpc_scheduler::rpc_client::Aria2RpcClient;
use aria2rpc_scheduler::scheduler::QueueManager;
use aria2rpc_scheduler::task_manager::TaskManager;
use clap::{ArgAction, Parser};
use std::io::Write;
use std::time::Duration;
use tokio::sync::watch;

#[derive(Parser)]
#[command(
    name = "aria2rpc-scheduler",
    about = "Aria2 RPC download queue scheduler",
    // 只取 Cargo.toml 的 version，不带 cli 那套 git 短哈希
    version
)]
struct Cli {
    /// aria2 JSON-RPC 配置文件。
    #[arg(long, default_value = "aria2rpc.json")]
    config_file: String,

    /// aria2 JSON-RPC 服务器地址。
    #[arg(long)]
    host: Option<String>,

    /// aria2 JSON-RPC 服务器端口。
    #[arg(long)]
    port: Option<u16>,

    /// RPC secret token。
    #[arg(long)]
    token: Option<String>,

    /// 检查间隔（秒）。
    #[arg(short = 't', long, default_value_t = 300)]
    interval: u64,

    /// 提高日志级别：-v info，-vv debug。
    #[arg(short = 'v', long = "verbose", action = ArgAction::Count)]
    verbose: u8,
}

fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => log::LevelFilter::Warn,
        1 => log::LevelFilter::Info,
        _ => log::LevelFilter::Debug,
    };

    let mut builder = env_logger::Builder::new();
    builder.filter_level(level);
    builder.format_timestamp_secs();
    builder.format(|buf, record| {
        writeln!(
            buf,
            "{} - aria2rpc_scheduler - [{}] {}",
            buf.timestamp(),
            record.level(),
            record.args()
        )
    });
    let _ = builder.try_init();
}

#[cfg(unix)]
fn install_signal_handler(tx: watch::Sender<bool>) {
    use tokio::signal::unix::{signal, SignalKind};

    tokio::spawn(async move {
        let mut terminate = signal(SignalKind::terminate()).expect("register SIGTERM");
        let mut hangup = signal(SignalKind::hangup()).expect("register SIGHUP");
        let mut interrupt = signal(SignalKind::interrupt()).expect("register SIGINT");

        let name = tokio::select! {
            _ = terminate.recv() => "SIGTERM",
            _ = hangup.recv() => "SIGHUP",
            _ = interrupt.recv() => "SIGINT",
        };

        log::info!("Interrupt by signal {name}. Waiting for graceful exit.");
        let _ = tx.send(true);
    });
}

#[cfg(not(unix))]
fn install_signal_handler(tx: watch::Sender<bool>) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            log::info!("Interrupt by signal SIGINT. Waiting for graceful exit.");
            let _ = tx.send(true);
        }
    });
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    init_logging(cli.verbose);

    let config = Aria2Config::load(Some(&cli.config_file), cli.host, cli.port, cli.token);
    log::debug!(
        "config: host={}, port={}, token={}",
        config.host,
        config.port,
        if config.token.is_empty() {
            "<empty>"
        } else {
            "<set>"
        }
    );

    let client = Aria2RpcClient::new(config.url(), &config.token);
    let mut queue_manager = QueueManager::new(TaskManager::new(client));

    let (shutdown_tx, mut shutdown_rx) = watch::channel(false);
    install_signal_handler(shutdown_tx);

    log::debug!("Main loop.");
    while !*shutdown_rx.borrow() {
        if let Err(error) = queue_manager.run(&mut shutdown_rx).await {
            log::warn!("{error}");
        }

        if *shutdown_rx.borrow() {
            break;
        }

        log::info!("sleep {}s.", cli.interval);
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(cli.interval)) => {}
            changed = shutdown_rx.changed() => {
                if changed.is_err() {
                    break;
                }
            }
        }
    }

    println!("{}", style("Program exit.", Color::Green));
}
