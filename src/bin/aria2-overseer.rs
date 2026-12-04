//! `aria2-overseer` 入口：systemd 调用的调度守护进程。
//!
//! 调度逻辑尚未移植；当前仅保留独立二进制入口，避免与 `aria2rpc-cli` 混淆。

fn main() {
    eprintln!(
        "aria2-overseer: scheduler daemon is not implemented yet; \
         use aria2rpc-cli for CLI commands"
    );
    std::process::exit(1);
}
