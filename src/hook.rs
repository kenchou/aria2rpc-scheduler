//! 下载完成钩子逻辑，对应 Python 的 `on-download-complete.py`。
//!
//! 流程：
//! 1. 通过 RPC 取任务并打印任务信息；
//! 2. magnet metadata 任务直接 purge；
//! 3. 下载目录名为 `.tmp` 时，把根级文件/目录移动到父目录；
//! 4. 无冲突用 rename（跨文件系统回退为复制+删除），有冲突用 `rsync -hav --partial` 合并；
//! 5. 移动成功后删除 aria2 控制文件，不 purge BT 任务。

use crate::config::Aria2Config;
use crate::rpc_client::RpcError;
use crate::task_manager::{DownloadTask, TaskError, TaskManager};
use log::{debug, error, info, warn};
use std::error::Error as StdError;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

/// 钩子错误。
#[derive(Debug)]
pub struct HookError {
    message: String,
}

impl HookError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl fmt::Display for HookError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl StdError for HookError {}

impl From<TaskError> for HookError {
    fn from(error: TaskError) -> Self {
        Self::new(error.to_string())
    }
}

impl From<RpcError> for HookError {
    fn from(error: RpcError) -> Self {
        Self::new(error.to_string())
    }
}

/// 处理一个 aria2 `on-download-complete` 事件。
pub async fn run(manager: &TaskManager, config: &Aria2Config, gid: &str) -> Result<(), HookError> {
    let task = manager.get_download(gid).await?;
    print_task_info(&task);

    if task.is_metadata() {
        info!(
            "[{gid}] Purge Complete metadata {}: \"{}\".",
            task.gid,
            task.name()
        );
        manager.client().remove_download_result(&task.gid).await?;
        return Ok(());
    }

    let dir = Path::new(&task.dir);
    if dir.file_name().map(|name| name == ".tmp").unwrap_or(false) {
        let _ = Command::new("chmod").arg("-R").arg("g+w").arg(dir).status();
        let destination = dir
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        info!(
            "[{gid}] Task Completed: move \"{}\" from {} to {}",
            task.name(),
            dir.display(),
            destination.display()
        );

        if move_or_merge(&task, destination, config.is_local_host()) {
            if let Some(control_file) = task.control_file_path() {
                if control_file.exists() {
                    info!("[{gid}] Remove control file: {}", control_file.display());
                    if let Err(error) = fs::remove_file(&control_file) {
                        error!(
                            "[{gid}] Failed to remove control file {}: {error}",
                            control_file.display()
                        );
                    }
                }
            }
            // 与 Python 一致：BT 任务不 purge。
        }
    }

    Ok(())
}

/// 打印任务信息，格式对齐 Python `print_task_info`。
pub fn print_task_info(task: &DownloadTask) {
    println!("+ {}", task.name());
    match &task.error_code {
        Some(code) => println!("  - error_code='{code}', {}", task.error_message),
        None => println!("  - error_code=None, {}", task.error_message),
    }
    println!("  - {}", task.dir);
    println!("  - {}", task.briefing());
}

/// 对齐 Python `move_or_merge`：先检查目标根级路径冲突，有冲突则 rsync 合并。
pub fn move_or_merge(task: &DownloadTask, destination: &Path, local: bool) -> bool {
    let task_id = &task.gid;
    let paths = task.root_files_paths();
    debug!("[{task_id}] Checking conflicts for {} paths", paths.len());
    debug!("[{task_id}] task.dir = {}", task.dir);
    debug!("[{task_id}] destination = {}", destination.display());

    let mut has_conflicts = false;
    for path in &paths {
        let path = Path::new(path);
        let root_name = root_name(task, path);
        let target_path = destination.join(&root_name);
        debug!(
            "[{task_id}] Checking if target_path exists: {}",
            target_path.display()
        );

        if target_path.exists() {
            info!(
                "[{task_id}] Conflict detected: {} already exists (is_file={}, is_dir={})",
                target_path.display(),
                target_path.is_file(),
                target_path.is_dir()
            );
            has_conflicts = true;
            break;
        }
        debug!(
            "[{task_id}] No conflict: {} does not exist",
            target_path.display()
        );
    }

    if !has_conflicts {
        info!(
            "[{task_id}] No conflicts detected, using move_files to {}",
            destination.display()
        );
        return move_files(task, destination, local);
    }

    info!("[{task_id}] Conflicts detected, using rsync for merge");
    rsync_merge(task, destination)
}

/// 取路径相对下载目录的第一段；失败时回退为文件名。
fn root_name(task: &DownloadTask, path: &Path) -> PathBuf {
    if let Ok(relative) = path.strip_prefix(Path::new(&task.dir)) {
        if let Some(first) = relative.components().next() {
            return PathBuf::from(first.as_os_str());
        }
    }
    path.file_name()
        .map(PathBuf::from)
        .unwrap_or_else(|| path.to_path_buf())
}

/// 对齐 aria2p `API.move_files`：仅本机可做磁盘操作，目标目录存在则失败。
fn move_files(task: &DownloadTask, destination: &Path, local: bool) -> bool {
    if !local {
        warn!(
            "[{}] Disk operations are not supported for remote systems.",
            task.gid
        );
        return false;
    }
    if !task.status.is_complete() {
        return false;
    }
    if let Err(error) = fs::create_dir_all(destination) {
        error!(
            "[{}] Failed to create destination {}: {error}",
            task.gid,
            destination.display()
        );
        return false;
    }

    for path in task.root_files_paths() {
        let source = Path::new(&path);
        let Some(name) = source.file_name() else {
            error!("[{}] Invalid source path: {}", task.gid, source.display());
            return false;
        };
        let target = destination.join(name);
        if target.exists() {
            error!(
                "[{}] Refusing to overwrite existing target: {}",
                task.gid,
                target.display()
            );
            return false;
        }
        if let Err(error) = move_path(source, &target) {
            error!(
                "[{}] Failed to move {} to {}: {error}",
                task.gid,
                source.display(),
                target.display()
            );
            return false;
        }
        info!(
            "[{}] --> mv {} {}",
            task.gid,
            source.display(),
            target.display()
        );
    }

    true
}

/// 优先 rename；跨文件系统时退化为复制后删除，等价 `shutil.move`。
fn move_path(source: &Path, target: &Path) -> io::Result<()> {
    match fs::rename(source, target) {
        Ok(()) => Ok(()),
        Err(_) => {
            if source.is_dir() {
                copy_dir_all(source, target)?;
                fs::remove_dir_all(source)
            } else {
                fs::copy(source, target)?;
                fs::remove_file(source)
            }
        }
    }
}

fn copy_dir_all(source: &Path, target: &Path) -> io::Result<()> {
    fs::create_dir_all(target)?;
    for entry in fs::read_dir(source)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        let to = target.join(entry.file_name());
        if file_type.is_dir() {
            copy_dir_all(&entry.path(), &to)?;
        } else {
            fs::copy(entry.path(), to)?;
        }
    }
    Ok(())
}

/// 有冲突时的 rsync 合并；只有 rsync 成功才删除源文件。
fn rsync_merge(task: &DownloadTask, destination: &Path) -> bool {
    let mut all_success = true;

    for path in task.root_files_paths() {
        debug!(
            "[{}] --> rsync -hav --partial {} {}",
            task.gid,
            path,
            destination.display()
        );

        let output = Command::new("/usr/bin/rsync")
            .arg("-hav")
            .arg("--partial")
            .arg(&path)
            .arg(destination)
            .output();

        let output = match output {
            Ok(output) => output,
            Err(error) => {
                error!("[{}] Failed to run rsync: {error}", task.gid);
                all_success = false;
                continue;
            }
        };

        for line in String::from_utf8_lossy(&output.stdout).lines() {
            debug!("[{}] {line}", task.gid);
        }
        for line in String::from_utf8_lossy(&output.stderr).lines() {
            debug!("[{}] {line}", task.gid);
        }
        debug!(
            "[{}] exit_code={}",
            task.gid,
            output.status.code().unwrap_or(-1)
        );

        let stderr = String::from_utf8_lossy(&output.stderr);
        let rsync_failed = !output.status.success() || stderr.contains("rsync error");
        if !rsync_failed {
            if let Err(error) = remove_source(Path::new(&path), &task.gid) {
                error!("[{}] Failed to remove source {}: {error}", task.gid, path);
                all_success = false;
            }
        } else {
            error!(
                "[{}] --> rsync failed (exit_code={}). Source preserved at {}",
                task.gid,
                output.status.code().unwrap_or(-1),
                path
            );
            for line in stderr.lines().filter(|line| line.contains("rsync error")) {
                error!("[{}] {line}", task.gid);
            }
            all_success = false;
        }
    }

    all_success
}

fn remove_source(path: &Path, task_id: &str) -> io::Result<()> {
    if path.is_dir() {
        info!("[{task_id}] --> rm -rf {}", path.display());
        fs::remove_dir_all(path)
    } else {
        info!("[{task_id}] --> rm {}", path.display());
        match fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            result => result,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("aria2-hook-{tag}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn task_for(dir: &Path, file: &Path) -> DownloadTask {
        serde_json::from_value(json!({
            "gid": "gid-test",
            "status": "complete",
            "totalLength": "5",
            "completedLength": "5",
            "downloadSpeed": "0",
            "uploadSpeed": "0",
            "dir": dir.to_string_lossy(),
            "files": [{
                "index": "1",
                "path": file.to_string_lossy(),
                "length": "5",
                "selected": "true"
            }]
        }))
        .unwrap()
    }

    #[test]
    fn root_name_uses_first_relative_component() {
        let dir = Path::new("/downloads/.tmp");
        let task = task_for(dir, Path::new("/downloads/.tmp/show/sub/file.mkv"));
        assert_eq!(
            root_name(&task, Path::new("/downloads/.tmp/show/sub/file.mkv")),
            PathBuf::from("show")
        );
    }

    #[test]
    fn move_files_moves_root_directory_from_tmp() {
        let root = temp_dir("move");
        let tmp = root.join(".tmp");
        let source = tmp.join("show").join("episode.mkv");
        fs::create_dir_all(source.parent().unwrap()).unwrap();
        fs::write(&source, b"hello").unwrap();

        let task = task_for(&tmp, &source);
        assert!(move_files(&task, &root, true));
        assert!(root.join("show/episode.mkv").is_file());
        assert!(!tmp.join("show").exists());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn remote_move_is_rejected() {
        let root = temp_dir("remote");
        let tmp = root.join(".tmp");
        fs::create_dir_all(&tmp).unwrap();
        fs::write(tmp.join("file.bin"), b"x").unwrap();
        let task = task_for(&tmp, &tmp.join("file.bin"));
        assert!(!move_files(&task, &root, false));
        assert!(tmp.join("file.bin").exists());

        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn metadata_detection_requires_all_files() {
        let task: DownloadTask = serde_json::from_value(json!({
            "gid": "meta",
            "status": "complete",
            "dir": "/downloads/.tmp",
            "files": [{"index": "1", "path": "[METADATA]abc", "length": "0", "selected": "true"}]
        }))
        .unwrap();
        assert!(task.is_metadata());

        let mixed: DownloadTask = serde_json::from_value(json!({
            "gid": "mixed",
            "status": "complete",
            "dir": "/downloads/.tmp",
            "files": [
                {"index": "1", "path": "[METADATA]abc", "length": "0"},
                {"index": "2", "path": "/downloads/.tmp/real.bin", "length": "5"}
            ]
        }))
        .unwrap();
        assert!(!mixed.is_metadata());
    }
}
