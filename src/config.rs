//! aria2 JSON-RPC 连接配置。
//!
//! 行为对齐 Python 端 `aria2rpc.load_aria2_config`：
//! - 支持显式 `--config-file`，否则在若干猜测目录中查找 `aria2rpc.json`；
//! - 默认 host=`http://localhost`、port=`6800`、token 为空；
//! - 命令行传入的 host/port/token 优先级最高。

use serde::Deserialize;
use std::fs;
use std::path::{Path, PathBuf};

pub const DEFAULT_HOST: &str = "http://localhost";
pub const DEFAULT_PORT: u16 = 6800;
pub const DEFAULT_CONFIG_NAME: &str = "aria2rpc.json";

/// 实际使用的连接配置。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Aria2Config {
    pub host: String,
    pub port: u16,
    pub token: String,
    /// 找到的配置文件路径（没有则为 None）。
    pub config_file: Option<PathBuf>,
}

impl Default for Aria2Config {
    fn default() -> Self {
        Self {
            host: DEFAULT_HOST.to_string(),
            port: DEFAULT_PORT,
            token: String::new(),
            config_file: None,
        }
    }
}

impl Aria2Config {
    /// 拼出 JSON-RPC 端点。host 尾部斜杠会被去掉；缺少 scheme 时补 `http://`。
    pub fn url(&self) -> String {
        let host = self.host.trim_end_matches('/');
        let authority = format!("{host}:{}", self.port);
        if host.starts_with("http://") || host.starts_with("https://") {
            format!("{authority}/jsonrpc")
        } else {
            format!("http://{authority}/jsonrpc")
        }
    }

    /// 是否连接到本机（对齐 aria2p 的 `_is_localhost`）。
    ///
    /// 接受 `localhost`、`0.0.0.0` 以及任意 loopback IP；带 scheme/端口/IPv6 均可。
    pub fn is_local_host(&self) -> bool {
        let raw = self.host.trim();
        let without_scheme = raw
            .strip_prefix("http://")
            .or_else(|| raw.strip_prefix("https://"))
            .unwrap_or(raw);
        let authority = without_scheme.split('/').next().unwrap_or("");
        let host = if let Some(rest) = authority.strip_prefix('[') {
            rest.split(']').next().unwrap_or("")
        } else {
            authority.split(':').next().unwrap_or("")
        };
        if host.eq_ignore_ascii_case("localhost") || host == "0.0.0.0" {
            return true;
        }
        host.parse::<std::net::IpAddr>()
            .map(|address| address.is_loopback())
            .unwrap_or(false)
    }

    /// 加载配置并应用命令行覆盖值。
    pub fn load(
        config_file: Option<&str>,
        host: Option<String>,
        port: Option<u16>,
        token: Option<String>,
    ) -> Self {
        let guess_paths = default_guess_paths();
        let found = guess_path(config_file, &guess_paths)
            .or_else(|| guess_path(Some(DEFAULT_CONFIG_NAME), &guess_paths));

        let mut config = Self::default();

        if let Some(path) = &found {
            log::info!("config_file: {}", path.display());
            match fs::read_to_string(path) {
                Ok(content) => match serde_json::from_str::<ConfigFile>(&content) {
                    Ok(file) => {
                        if let Some(host) = file.host {
                            config.host = host;
                        }
                        if let Some(port) = file.port.and_then(|p| p.into_u16()) {
                            config.port = port;
                        }
                        if let Some(token) = file.token {
                            config.token = token;
                        }
                    }
                    Err(error) => {
                        log::warn!("failed to parse config file {}: {error}", path.display());
                    }
                },
                Err(error) => {
                    log::warn!("failed to read config file {}: {error}", path.display());
                }
            }
            config.config_file = Some(path.clone());
        } else {
            // Python 版这里用 error!，但每次启动都刷一行错误太吵，降为 debug。
            log::debug!(
                "--config-file {config_file:?} not found in paths: {:?}",
                guess_paths
                    .iter()
                    .map(|p| p.display().to_string())
                    .collect::<Vec<_>>()
            );
        }

        if let Some(host) = host {
            config.host = host;
        }
        if let Some(port) = port {
            config.port = port;
        }
        if let Some(token) = token {
            config.token = token;
        }

        config
    }
}

/// 配置文件 JSON 结构（`port` 兼容数字和字符串两种写法）。
#[derive(Debug, Deserialize)]
struct ConfigFile {
    host: Option<String>,
    port: Option<PortValue>,
    token: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum PortValue {
    Int(u16),
    Text(String),
}

impl PortValue {
    fn into_u16(self) -> Option<u16> {
        match self {
            PortValue::Int(port) => Some(port),
            PortValue::Text(text) => text.parse().ok(),
        }
    }
}

/// CLI 默认的配置搜索路径：当前目录、~/.aria2、可执行文件所在目录的 .aria2。
///
/// 额外加入 `<cwd>/.aria2`，方便在仓库内直接 `cargo run` 时找到项目配置
/// （Python 版依赖脚本自身所在目录，Rust 二进制在 target/ 下时等价路径不存在）。
pub fn default_guess_paths() -> Vec<PathBuf> {
    let mut paths = Vec::new();

    if let Ok(cwd) = std::env::current_dir() {
        paths.push(cwd.clone());
        paths.push(cwd.join(".aria2"));
    }

    if let Some(home) = home_dir() {
        paths.push(home.join(".aria2"));
    }

    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        paths.push(exe_dir.clone());
        paths.push(exe_dir.join(".aria2"));
    }

    dedup_keep_order(paths)
}

/// 在若干目录中查找文件；`test_file` 为绝对路径时直接检查该路径。
pub fn guess_path(test_file: Option<&str>, guess_paths: &[PathBuf]) -> Option<PathBuf> {
    let test_file = test_file?;
    let expanded = expand_tilde(test_file);

    let mut candidates: Vec<PathBuf> = Vec::new();
    if expanded.is_absolute() {
        candidates.push(expanded.clone());
    } else {
        for base in guess_paths {
            candidates.push(expand_tilde(&base.display().to_string()).join(&expanded));
        }
    }

    dedup_keep_order(candidates)
        .into_iter()
        .find(|candidate| candidate.is_file())
}

/// 猜测文件路径的通用入口（torrent 排除表也使用）。
pub fn guess_path_from_list(test_file: &str, guess_paths: &[PathBuf]) -> Option<PathBuf> {
    guess_path(Some(test_file), guess_paths)
}

pub fn home_dir() -> Option<PathBuf> {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .filter(|p| !p.as_os_str().is_empty())
}

fn expand_tilde(path: &str) -> PathBuf {
    if path == "~" {
        return home_dir().unwrap_or_else(|| PathBuf::from(path));
    }
    if let Some(rest) = path.strip_prefix("~/") {
        if let Some(home) = home_dir() {
            return home.join(rest);
        }
    }
    PathBuf::from(path)
}

fn dedup_keep_order(paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut unique = Vec::new();
    for path in paths {
        if !unique.contains(&path) {
            unique.push(path);
        }
    }
    unique
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_host_detection_matches_aria2p() {
        let mut config = Aria2Config::default();
        assert!(config.is_local_host());
        for host in [
            "http://localhost",
            "https://localhost/",
            "http://127.0.0.1",
            "http://127.1.2.3:6800",
            "http://0.0.0.0",
            "http://[::1]",
        ] {
            config.host = host.to_string();
            assert!(config.is_local_host(), "{host} should be local");
        }
        for host in [
            "http://192.168.1.2",
            "http://example.com",
            "http://10.0.0.1",
        ] {
            config.host = host.to_string();
            assert!(!config.is_local_host(), "{host} should be remote");
        }
    }

    #[test]
    fn defaults_match_python() {
        let config = Aria2Config::default();
        assert_eq!(config.host, "http://localhost");
        assert_eq!(config.port, 6800);
        assert_eq!(config.token, "");
        assert_eq!(config.url(), "http://localhost:6800/jsonrpc");
    }

    #[test]
    fn url_handles_trailing_slash_and_missing_scheme() {
        let config = Aria2Config {
            host: "http://example.com/".to_string(),
            port: 7000,
            ..Default::default()
        };
        assert_eq!(config.url(), "http://example.com:7000/jsonrpc");

        let config = Aria2Config {
            host: "127.0.0.1".to_string(),
            port: 6800,
            ..Default::default()
        };
        assert_eq!(config.url(), "http://127.0.0.1:6800/jsonrpc");
    }

    #[test]
    fn config_file_port_accepts_number_and_string() {
        let dir = test_dir("config_port");
        let numeric = dir.join("numeric.json");
        fs::write(&numeric, r#"{"host":"http://h","port":9000,"token":"t"}"#).unwrap();
        let config = Aria2Config::load(Some(numeric.to_str().unwrap()), None, None, None);
        assert_eq!(config.host, "http://h");
        assert_eq!(config.port, 9000);
        assert_eq!(config.token, "t");
        assert_eq!(config.config_file.as_deref(), Some(numeric.as_path()));

        let text = dir.join("text.json");
        fs::write(&text, r#"{"port":"9001"}"#).unwrap();
        let config = Aria2Config::load(Some(text.to_str().unwrap()), None, None, None);
        assert_eq!(config.port, 9001);

        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn cli_overrides_file() {
        let dir = test_dir("config_override");
        let path = dir.join("aria2rpc.json");
        fs::write(
            &path,
            r#"{"host":"http://file","port":1,"token":"file-token"}"#,
        )
        .unwrap();

        let config = Aria2Config::load(
            Some(path.to_str().unwrap()),
            Some("http://cli".to_string()),
            Some(2),
            Some("cli-token".to_string()),
        );
        assert_eq!(config.host, "http://cli");
        assert_eq!(config.port, 2);
        assert_eq!(config.token, "cli-token");

        let _ = fs::remove_dir_all(dir);
    }

    fn test_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "aria2rpc-scheduler-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }
}
