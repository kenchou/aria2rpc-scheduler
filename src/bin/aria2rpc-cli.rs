//! `aria2rpc-cli` 入口：aria2 JSON-RPC 客户端。

use aria2rpc_scheduler::cli::{run, Cli};
use clap::Parser;

#[tokio::main]
async fn main() {
    let cli = Cli::parse();

    if let Err(message) = run(cli).await {
        // `top` 子命令会自己打印错误并返回空消息，避免重复输出。
        if !message.is_empty() {
            eprintln!("Error: {message}");
        }
        std::process::exit(1);
    }
}
