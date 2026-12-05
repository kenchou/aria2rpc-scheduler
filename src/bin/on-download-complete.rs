//! `on-download-complete` 入口：aria2 下载完成事件钩子。
//!
//! 对应 Python 的 `on-download-complete.py`。

use aria2rpc_scheduler::config::Aria2Config;
use aria2rpc_scheduler::hook;
use aria2rpc_scheduler::rpc_client::Aria2RpcClient;
use aria2rpc_scheduler::task_manager::TaskManager;
use clap::Parser;
use env_logger::Target;
use std::fs::OpenOptions;
use std::io::{self, Write};
use std::sync::Mutex;

#[derive(Parser)]
#[command(
    name = "on-download-complete",
    about = "aria2 download-complete hook (Rust port of on-download-complete.py)"
)]
struct Cli {
    /// aria2 传入的任务 GID。
    gid: String,
    /// aria2 传入的文件数量（Python 版未使用）。
    file_count: String,
    /// aria2 传入的下载路径（Python 版未使用，统一用 task.dir.parent）。
    destination: String,
    /// aria2 JSON-RPC 配置文件。
    #[arg(long, default_value = "aria2rpc.json")]
    config_file: String,
    #[arg(long)]
    host: Option<String>,
    #[arg(long)]
    port: Option<u16>,
    #[arg(long)]
    token: Option<String>,
}

/// 把日志同时写到 stderr 和 `/tmp/aria2-event.log`。
struct Tee {
    file: Mutex<std::fs::File>,
}

impl Write for Tee {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        let _ = io::stderr().write_all(buf);
        let mut file = self
            .file
            .lock()
            .map_err(|_| io::Error::other("log file lock poisoned"))?;
        file.write_all(buf)?;
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        let _ = io::stderr().flush();
        self.file
            .lock()
            .map_err(|_| io::Error::other("log file lock poisoned"))?
            .flush()
    }
}

fn init_logging() {
    let mut builder =
        env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("debug"));
    builder.format(|buf, record| {
        writeln!(
            buf,
            "{} [{}] {}",
            buf.timestamp_seconds(),
            record.level(),
            record.args()
        )
    });

    match OpenOptions::new()
        .create(true)
        .append(true)
        .open("/tmp/aria2-event.log")
    {
        Ok(file) => {
            builder.target(Target::Pipe(Box::new(Tee {
                file: Mutex::new(file),
            })));
        }
        Err(error) => {
            eprintln!("on-download-complete: cannot open /tmp/aria2-event.log: {error}");
        }
    }

    let _ = builder.try_init();
}

#[tokio::main]
async fn main() {
    let cli = Cli::parse();
    init_logging();

    log::info!(
        "[{}] Arguments: gid={:?} file_count={:?} destination={:?}",
        cli.gid,
        cli.gid,
        cli.file_count,
        cli.destination
    );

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
    let manager = TaskManager::new(client);

    if let Err(error) = hook::run(&manager, &config, &cli.gid).await {
        eprintln!("Error: {error}");
        std::process::exit(1);
    }
}
