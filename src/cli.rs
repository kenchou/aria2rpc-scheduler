//! `aria2rpc-cli` 的 Rust 实现。
//!
//! 行为以 Python 版 `aria2rpc-cli.py` 为基准：命令、参数名、输出文案尽量一致，
//! 便于逐项对照验收。

use crate::config::Aria2Config;
use crate::exclude::{build_exclude_list, guess_exclude_path, ExcludePattern};
use crate::format::{convert_bytes, style, Color};
use crate::rpc_client::Aria2RpcClient;
use crate::task_manager::TaskManager;
use crate::torrent::{parse_torrent, TorrentInfo};
use base64::Engine;
use clap::{ArgAction, Args, Parser, Subcommand};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Aria2 RPC Client
#[derive(Parser)]
#[command(
    name = "aria2rpc-cli",
    about = "Aria2 RPC Client",
    // `build.rs` 生成的 `Cargo.toml 版本号+短提交哈希`，例如 0.1.0+e9cda70
    version = env!("ARIA2RPC_CLI_VERSION")
)]
pub struct Cli {
    /// config of Aria2 JSON-RPC server
    #[arg(long = "config-file", value_name = "PATH")]
    pub config_file: Option<String>,
    /// Aria2 JSON-RPC server host
    #[arg(long)]
    pub host: Option<String>,
    /// Aria2 JSON-RPC server port
    #[arg(long)]
    pub port: Option<u16>,
    /// RPC SECRET string
    #[arg(long)]
    pub token: Option<String>,
    /// Increase output verbosity
    #[arg(short = 'v', long = "verbose", action = ArgAction::Count)]
    pub verbose: u8,
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand)]
pub enum Commands {
    /// Add tasks
    Add(AddArgs),
    /// Show status of tasks
    List(ListArgs),
    /// Show detail info of a task
    Info {
        #[arg(required = true, value_name = "GID")]
        gid: Vec<String>,
    },
    /// Remove tasks
    Remove {
        #[arg(value_name = "GID")]
        gids: Vec<String>,
    },
    /// Pause running/waiting tasks
    Pause {
        #[arg(value_name = "GID")]
        gids: Vec<String>,
    },
    /// Pause all tasks
    PauseAll,
    /// Resume paused tasks
    Resume {
        #[arg(value_name = "GID")]
        gids: Vec<String>,
    },
    /// Resume all paused tasks
    ResumeAll,
    /// Purge completed/error/removed downloads to free memory
    Purge,
    /// Change the position of a task (not in Python CLI yet)
    Move {
        gid: String,
        position: i64,
        #[arg(long, default_value = "POS_SET")]
        how: String,
    },
    /// TODO in Python CLI, kept as a no-op
    SetPriority,
    /// Save the current session to file
    SaveSession,
    /// Shut down aria2
    Shutdown,
    /// Top interface
    Top,
    /// Show config
    Config,
}

#[derive(Args)]
pub struct AddArgs {
    /// Restart download from scratch if the corresponding control file doesn't exist
    #[arg(long = "allow-overwrite")]
    pub allow_overwrite: bool,
    /// The directory to store the downloaded file
    #[arg(short = 'd', long = "download-dir", value_name = "DIR")]
    pub download_dir: Option<PathBuf>,
    /// Path to file of exclude list
    #[arg(short = 'x', long = "exclude-file", value_name = "FILE")]
    pub exclude_file: Option<String>,
    /// Pause download after added
    #[arg(long = "pause")]
    pub set_pause: bool,
    /// Test add function. Not submit to aria2-rpc
    #[arg(long = "dry-run")]
    pub dry_run: bool,
    #[arg(value_name = "TORRENT_FILES_OR_URIS", required = true)]
    pub files: Vec<String>,
}

#[derive(Args)]
pub struct ListArgs {
    /// Display all status. Same as -t -w -s
    #[arg(short = 'a', long = "all")]
    pub all: bool,
    /// Display active queue
    #[arg(short = 't', long = "active")]
    pub active: bool,
    /// Display waiting queue
    #[arg(short = 'w', long = "waiting")]
    pub waiting: bool,
    /// Display paused queue
    #[arg(short = 'p', long = "paused")]
    pub paused: bool,
    /// Display complete/stopped tasks
    #[arg(short = 's', long = "stopped")]
    pub stopped: bool,
}

/// 运行入口：解析完参数后执行对应子命令。
pub async fn run(cli: Cli) -> Result<(), String> {
    init_logging(cli.verbose);

    let raw_host = cli.host.clone();
    let raw_port = cli.port;
    let raw_token = cli.token.clone();
    let config = Aria2Config::load(cli.config_file.as_deref(), cli.host, cli.port, cli.token);

    match cli.command {
        Commands::Add(args) => handle_add(&config, args).await,
        Commands::List(args) => handle_list(&config, args).await,
        Commands::Info { gid } => handle_info(&config, &gid).await,
        Commands::Remove { gids } => handle_remove(&config, &gids).await,
        Commands::Pause { gids } => handle_pause_resume(&config, &gids, false).await,
        Commands::PauseAll => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .pause_all()
                .await
                .map_err(|error| error.to_string())?;
            println!("{}", python_bool(result));
            Ok(())
        }
        Commands::Resume { gids } => handle_pause_resume(&config, &gids, true).await,
        Commands::ResumeAll => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .unpause_all()
                .await
                .map_err(|error| error.to_string())?;
            println!("{}", python_bool(result));
            Ok(())
        }
        Commands::Purge => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .purge_download_result()
                .await
                .map_err(|error| error.to_string())?;
            println!("{}", python_bool(result));
            Ok(())
        }
        Commands::Move { gid, position, how } => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .change_position(&gid, position, &how)
                .await
                .map_err(|error| error.to_string())?;
            println!("{result}");
            Ok(())
        }
        Commands::SetPriority => Ok(()),
        Commands::SaveSession => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .save_session()
                .await
                .map_err(|error| error.to_string())?;
            println!("{result}");
            Ok(())
        }
        Commands::Shutdown => {
            let manager = task_manager(&config);
            let result = manager
                .client()
                .shutdown()
                .await
                .map_err(|error| error.to_string())?;
            println!("{result}");
            Ok(())
        }
        Commands::Top => crate::tui::run(&config).await,
        Commands::Config => {
            handle_config(raw_host.as_deref(), raw_port, raw_token.as_deref(), &config);
            Ok(())
        }
    }
}

fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => "warn",
        1 => "info",
        _ => "debug",
    };
    let _ = env_logger::Builder::from_env(env_logger::Env::default().default_filter_or(level))
        .format_timestamp(None)
        .try_init();
}

fn task_manager(config: &Aria2Config) -> TaskManager {
    TaskManager::new(Aria2RpcClient::new(config.url(), config.token.clone()))
}

async fn handle_add(config: &Aria2Config, args: AddArgs) -> Result<(), String> {
    let manager = task_manager(config);

    let exclude_path: Option<PathBuf> = match &args.exclude_file {
        Some(file) => Some(PathBuf::from(file)),
        None => guess_exclude_path(None, args.download_dir.as_deref()),
    };
    match &exclude_path {
        Some(path) => log::info!("exclude_file: {}", path.display()),
        None => log::info!(
            "exclude_file: {} not found in paths: {:?}",
            crate::exclude::DEFAULT_EXCLUDE_FILE,
            crate::exclude::exclude_bases(args.download_dir.as_deref())
                .iter()
                .map(|path| path.display().to_string())
                .collect::<Vec<_>>()
        ),
    }
    let exclude_patterns = build_exclude_list(exclude_path.as_deref())?;
    log::info!("exclude patterns: {}", exclude_patterns.len());

    let mut base_options: HashMap<String, String> = HashMap::new();
    base_options.insert("continue".to_string(), "true".to_string());
    if let Some(dir) = &args.download_dir {
        base_options.insert("dir".to_string(), dir.display().to_string());
    }
    if args.set_pause {
        base_options.insert("pause".to_string(), "true".to_string());
    }
    if args.allow_overwrite {
        base_options.insert("allow-overwrite".to_string(), "true".to_string());
    }

    let mut estimated_file_size: u64 = 0;

    for uri in &args.files {
        let mut options = base_options.clone();

        if is_supported_uri(uri) {
            if is_magnet(uri) {
                let dir =
                    Path::new(options.get("dir").map(String::as_str).unwrap_or("")).join(".tmp");
                options.insert("dir".to_string(), dir.to_string_lossy().into_owned());
            }
            if !args.dry_run {
                let gid = manager
                    .add_uri(std::slice::from_ref(uri), &options)
                    .await
                    .map_err(|error| error.to_string())?;
                println!("Create task {gid}");
            }
        } else if is_torrent_file(uri) {
            println!("{}", style(&format!("add {uri}"), Color::Cyan));

            let dir = Path::new(options.get("dir").map(String::as_str).unwrap_or("")).join(".tmp");
            options.insert("dir".to_string(), dir.to_string_lossy().into_owned());

            let bytes = match std::fs::read(uri) {
                Ok(bytes) => bytes,
                Err(error) => {
                    eprintln!(
                        "{}",
                        style(
                            &format!("skip torrent file: \"{uri}\", reason: {error}"),
                            Color::Yellow
                        )
                    );
                    continue;
                }
            };

            let torrent = match parse_torrent(&bytes) {
                Ok(torrent) => torrent,
                Err(error) => {
                    eprintln!(
                        "{}",
                        style(
                            &format!("skip torrent file: \"{uri}\", reason: {error}"),
                            Color::Yellow
                        )
                    );
                    continue;
                }
            };

            let (selected_indices, selected_size) =
                filter_torrent_files(&torrent, &exclude_patterns);
            if !selected_indices.is_empty() {
                options.insert("select-file".to_string(), selected_indices.join(","));
            }
            estimated_file_size += selected_size;

            if !args.dry_run {
                let encoded = base64::engine::general_purpose::STANDARD.encode(&bytes);
                let gid = manager
                    .add_torrent(&encoded, &options)
                    .await
                    .map_err(|error| error.to_string())?;
                println!("Create task {gid}");
            }
        } else if is_aria2_file(uri) {
            eprintln!(
                "{}",
                style(
                    &format!("Not currently supported file \"{uri}\""),
                    Color::Red
                )
            );
        } else {
            eprintln!("{}", style(&format!("Unknown file \"{uri}\""), Color::Red));
        }
    }

    println!(
        "Estimated file size (torrent): {}",
        convert_bytes(estimated_file_size as f64)
    );
    Ok(())
}

/// 对齐 Python `torrent_filter_file`。
///
/// 注意：单文件 torrent 在 Python 里因为传的是 `torrent["info"]` 而不是根对象，
/// 体积估计恒为 0；这里保留同样的行为。
fn filter_torrent_files(
    torrent: &TorrentInfo,
    exclude_patterns: &[ExcludePattern],
) -> (Vec<String>, u64) {
    if !torrent.is_multi_file() {
        return (Vec::new(), 0);
    }

    let mut selected = Vec::new();
    let mut selected_size: u64 = 0;

    for file in &torrent.files {
        let longest_component = file
            .path
            .split('/')
            .map(|component| component.len())
            .max()
            .unwrap_or(0);

        if longest_component > 255 {
            println!(
                "{} \"{}\" (file_length={})",
                style("⚠️", Color::Red),
                style(&file.path, Color::Yellow),
                file.length
            );
            continue;
        }

        let matched = exclude_patterns
            .iter()
            .find(|pattern| pattern.matches(&file.path));

        if matched.is_none() {
            println!(
                "{}",
                style(
                    &format!("+ \"{}\" (file_length={})", file.path, file.length),
                    Color::Green
                )
            );
            selected.push(file.index.to_string());
            selected_size += file.length;
        } else {
            log::debug!(
                "excluded \"{}\" by pattern {:?}",
                file.path,
                matched
                    .map(|pattern| pattern.pattern.as_str())
                    .unwrap_or("")
            );
            println!(
                "{} \"{}\" (file_length={})",
                style("-", Color::Red),
                style(&file.path, Color::BrightBlack),
                file.length
            );
        }
    }

    (selected, selected_size)
}

async fn handle_list(config: &Aria2Config, args: ListArgs) -> Result<(), String> {
    let manager = task_manager(config);
    let tasks = manager
        .get_downloads()
        .await
        .map_err(|error| error.to_string())?;

    let show_active = args.active || !(args.waiting || args.stopped);
    for task in tasks {
        if args.all
            || (show_active && task.status.is_active())
            || (args.waiting && task.status.is_waiting())
            || (args.paused && task.status.is_paused())
            || (args.stopped && task.status.is_complete())
        {
            println!("{}", task.briefing());
        }
    }
    Ok(())
}

async fn handle_info(config: &Aria2Config, gids: &[String]) -> Result<(), String> {
    let manager = task_manager(config);
    for gid in gids {
        let task = manager
            .get_download(gid)
            .await
            .map_err(|error| error.to_string())?;
        println!("+ name={}", task.name());
        // 保留 Python 的 `{task.error_code=}` 输出形态（会带变量名）。
        println!(
            "  - error_code=task.error_code={}",
            python_repr(task.error_code.as_deref().unwrap_or(""))
        );
        println!("  - error_message={}", task.error_message);
        println!("  - dir={}", task.dir);
        println!(
            "  - root_files_paths={}",
            python_string_list(&task.root_files_paths())
        );
        println!("  - {}", task.briefing());
    }
    Ok(())
}

async fn handle_remove(config: &Aria2Config, gids: &[String]) -> Result<(), String> {
    let manager = task_manager(config);
    let mut downloads = Vec::new();
    for gid in gids {
        downloads.push(
            manager
                .get_download(gid)
                .await
                .map_err(|error| error.to_string())?,
        );
    }

    for task in &downloads {
        match manager.remove_task(task).await {
            Ok(()) => println!("r=True"),
            Err(error) => println!("r={error}"),
        }
    }
    Ok(())
}

async fn handle_pause_resume(
    config: &Aria2Config,
    gids: &[String],
    resume: bool,
) -> Result<(), String> {
    let manager = task_manager(config);
    let mut downloads = Vec::new();
    for gid in gids {
        downloads.push(
            manager
                .get_download(gid)
                .await
                .map_err(|error| error.to_string())?,
        );
    }

    for task in &downloads {
        let result = if resume {
            manager.unpause(&task.gid).await
        } else {
            manager.pause(&task.gid).await
        };
        match result {
            Ok(_) => println!("r=True"),
            Err(error) => println!("r={error}"),
        }
    }

    for task in &downloads {
        let refreshed = manager
            .get_download(&task.gid)
            .await
            .unwrap_or_else(|_| task.clone());
        println!(
            "download.gid={}, download.status={}, download.live.status={}, download.status={}",
            python_repr(&task.gid),
            python_repr(task.status.as_str()),
            python_repr(refreshed.status.as_str()),
            python_repr(refreshed.status.as_str())
        );
    }
    Ok(())
}

fn handle_config(host: Option<&str>, port: Option<u16>, token: Option<&str>, config: &Aria2Config) {
    println!("host: {}", host.unwrap_or("None"));
    println!(
        "port: {}",
        port.map(|port| port.to_string())
            .unwrap_or_else(|| "None".to_string())
    );
    println!("token: {}", token.unwrap_or("None"));
    println!(
        "config: host={:?}, port={}, token={:?}, config_file={:?}",
        config.host, config.port, config.token, config.config_file
    );
    println!("guess_paths: {:?}", crate::config::default_guess_paths());
}

fn is_supported_uri(uri: &str) -> bool {
    [
        "http://", "https://", "ftp://", "ftps://", "sftp://", "magnet:",
    ]
    .iter()
    .any(|prefix| uri.starts_with(prefix))
}

fn is_magnet(uri: &str) -> bool {
    uri.starts_with("magnet:")
}

fn is_torrent_file(filename: &str) -> bool {
    Path::new(filename).extension().and_then(|ext| ext.to_str()) == Some("torrent")
}

fn is_aria2_file(filename: &str) -> bool {
    Path::new(filename).extension().and_then(|ext| ext.to_str()) == Some("aria2")
}

fn python_bool(value: bool) -> &'static str {
    if value {
        "True"
    } else {
        "False"
    }
}

fn python_repr(value: &str) -> String {
    format!("'{}'", value.replace('\\', "\\\\").replace('\'', "\\'"))
}

fn python_string_list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|item| python_repr(item)).collect();
    format!("[{}]", quoted.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uri_detection_matches_python() {
        assert!(is_supported_uri("http://example.com/a"));
        assert!(is_supported_uri("https://example.com/a"));
        assert!(is_supported_uri("ftp://example.com/a"));
        assert!(is_supported_uri("ftps://example.com/a"));
        assert!(is_supported_uri("sftp://example.com/a"));
        assert!(is_supported_uri("magnet:?xt=urn:btih:abc"));
        assert!(!is_supported_uri("example.com/a"));
        assert!(is_torrent_file("/tmp/a.torrent"));
        assert!(!is_torrent_file("/tmp/a.TORRENT"));
        assert!(is_aria2_file("/tmp/a.aria2"));
    }

    #[test]
    fn python_style_formatting() {
        assert_eq!(python_bool(true), "True");
        assert_eq!(python_repr("a'b"), "'a\\'b'");
        assert_eq!(
            python_string_list(&["/a".to_string(), "/b".to_string()]),
            "['/a', '/b']"
        );
    }
}
