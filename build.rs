//! 构建脚本：为 `aria2rpc-cli --version` 生成 `版本号+短提交哈希` 形式的版本字符串。
//!
//! 结果通过 `ARIA2RPC_CLI_VERSION` 环境变量注入到编译期，`src/cli.rs` 里用
//! `env!("ARIA2RPC_CLI_VERSION")` 读取。拿不到 git 信息（比如从 tar 包构建）时，
//! 退化为 Cargo.toml 里的纯版本号。

use std::process::Command;

fn main() {
    // 版本号变更或 git 引用变更时都要重新运行本脚本。
    println!("cargo:rerun-if-env-changed=CARGO_PKG_VERSION");
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs");

    let version = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.0.0".to_string());

    let full_version = match git_short_hash() {
        Some(hash) => format!("{version}+{hash}"),
        None => version,
    };

    println!("cargo:rustc-env=ARIA2RPC_CLI_VERSION={full_version}");
}

/// 取当前 HEAD 的短提交哈希，失败时返回 `None`。
fn git_short_hash() -> Option<String> {
    let output = Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let hash = String::from_utf8(output.stdout).ok()?.trim().to_string();
    if hash.is_empty() {
        None
    } else {
        Some(hash)
    }
}
