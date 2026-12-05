//! Aria2 RPC 客户端库。
//!
//! 包含 `aria2rpc-cli.py` 对应的 CLI、RPC 客户端、任务模型、torrent/排除表解析、
//! 下载完成钩子，以及 `aria2rpc-overseer.py` 对应的队列调度守护进程。

pub mod cli;
pub mod config;
pub mod exclude;
pub mod format;
pub mod hook;
pub mod rpc_client;
pub mod scheduler;
pub mod task_manager;
pub mod torrent;
pub mod tui;

pub use config::Aria2Config;
pub use task_manager::{DownloadTask, TaskManager};
