//! 任务模型与任务管理。
//!
//! `DownloadTask` 直接对应 aria2 `tellStatus` / `tellActive` 等返回的对象，
//! 显示逻辑（name / root_files_paths / task_briefing）对齐 Python `aria2p`。

use crate::format;
use crate::rpc_client::{Aria2RpcClient, RpcError};
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};

/// 任务层错误：RPC 失败或响应解析失败。
#[derive(Debug)]
pub enum TaskError {
    Rpc(RpcError),
    Json(serde_json::Error),
}

impl fmt::Display for TaskError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TaskError::Rpc(error) => write!(f, "{error}"),
            TaskError::Json(error) => write!(f, "invalid aria2 response: {error}"),
        }
    }
}

impl std::error::Error for TaskError {}

impl From<RpcError> for TaskError {
    fn from(error: RpcError) -> Self {
        TaskError::Rpc(error)
    }
}

impl From<serde_json::Error> for TaskError {
    fn from(error: serde_json::Error) -> Self {
        TaskError::Json(error)
    }
}

/// aria2 任务状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum DownloadStatus {
    Active,
    Waiting,
    Paused,
    Error,
    Complete,
    Removed,
    #[default]
    Unknown,
}

impl<'de> Deserialize<'de> for DownloadStatus {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Ok(match value.as_str() {
            "active" => DownloadStatus::Active,
            "waiting" => DownloadStatus::Waiting,
            "paused" => DownloadStatus::Paused,
            "error" => DownloadStatus::Error,
            "complete" => DownloadStatus::Complete,
            "removed" => DownloadStatus::Removed,
            _ => DownloadStatus::Unknown,
        })
    }
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            DownloadStatus::Active => "active",
            DownloadStatus::Waiting => "waiting",
            DownloadStatus::Paused => "paused",
            DownloadStatus::Error => "error",
            DownloadStatus::Complete => "complete",
            DownloadStatus::Removed => "removed",
            DownloadStatus::Unknown => "unknown",
        }
    }

    pub fn is_active(self) -> bool {
        self == DownloadStatus::Active
    }

    pub fn is_waiting(self) -> bool {
        self == DownloadStatus::Waiting
    }

    pub fn is_paused(self) -> bool {
        self == DownloadStatus::Paused
    }

    pub fn is_complete(self) -> bool {
        self == DownloadStatus::Complete
    }
}

/// aria2 返回的 URI 信息。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct UriInfo {
    #[serde(default)]
    pub uri: String,
    #[serde(default)]
    pub status: Option<String>,
}

/// aria2 返回的单文件信息。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DownloadFile {
    #[serde(default)]
    pub index: String,
    #[serde(default)]
    pub path: String,
    #[serde(default, deserialize_with = "de_u64")]
    pub length: u64,
    #[serde(default, deserialize_with = "de_u64")]
    pub completed_length: u64,
    #[serde(default)]
    pub selected: Option<String>,
    #[serde(default)]
    pub uris: Vec<UriInfo>,
}

impl DownloadFile {
    /// aria2 用 `[METADATA]` 前缀表示 magnet 的元数据临时文件。
    pub fn is_metadata(&self) -> bool {
        self.path.starts_with("[METADATA]")
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BittorrentMeta {
    #[serde(default)]
    pub name: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct BittorrentInfo {
    #[serde(default)]
    pub info: Option<BittorrentMeta>,
}

/// 一个 aria2 下载任务。
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct DownloadTask {
    #[serde(default)]
    pub gid: String,
    #[serde(default)]
    pub status: DownloadStatus,
    #[serde(default, deserialize_with = "de_opt_u64")]
    pub total_length: Option<u64>,
    #[serde(default, deserialize_with = "de_u64")]
    pub completed_length: u64,
    #[serde(default, deserialize_with = "de_u64")]
    pub upload_length: u64,
    #[serde(default, deserialize_with = "de_u64")]
    pub download_speed: u64,
    #[serde(default, deserialize_with = "de_u64")]
    pub upload_speed: u64,
    #[serde(default)]
    pub dir: String,
    #[serde(default)]
    pub files: Vec<DownloadFile>,
    #[serde(default)]
    pub bittorrent: Option<BittorrentInfo>,
    #[serde(default, deserialize_with = "de_opt_string")]
    pub error_code: Option<String>,
    #[serde(default)]
    pub error_message: String,
    #[serde(default)]
    pub uris: Vec<UriInfo>,
}

impl DownloadTask {
    /// 进度百分比（0–100）。
    pub fn progress(&self) -> f64 {
        match self.total_length {
            Some(total) if total > 0 => self.completed_length as f64 / total as f64 * 100.0,
            _ => 0.0,
        }
    }

    pub fn progress_string(&self) -> String {
        format!("{:.2}%", self.progress())
    }

    pub fn download_speed_string(&self) -> String {
        format::human_readable_speed(self.download_speed)
    }

    pub fn upload_speed_string(&self) -> String {
        format::human_readable_speed(self.upload_speed)
    }

    /// 剩余秒数；速度未知时返回 None（显示为 `-`）。
    pub fn eta_seconds(&self) -> Option<u64> {
        let total = self.total_length?;
        if self.download_speed == 0 {
            return None;
        }
        let remaining = total.saturating_sub(self.completed_length);
        Some(remaining / self.download_speed)
    }

    pub fn eta_string(&self) -> String {
        match self.eta_seconds() {
            Some(seconds) => format::human_readable_timedelta(seconds),
            None => "-".to_string(),
        }
    }

    /// 是否为纯 metadata 任务（所有文件路径都以 `[METADATA]` 开头）。
    ///
    /// 对齐 aria2p `Download.is_metadata`；空文件列表按 Python `all([])` 视为 true。
    pub fn is_metadata(&self) -> bool {
        self.files.iter().all(DownloadFile::is_metadata)
    }

    /// 对齐 `aria2p.Download.name` 的取值顺序。
    pub fn name(&self) -> String {
        if let Some(name) = self
            .bittorrent
            .as_ref()
            .and_then(|bittorrent| bittorrent.info.as_ref())
            .map(|info| info.name.as_str())
            .filter(|name| !name.is_empty())
        {
            return name.to_string();
        }

        if let Some(first) = self.files.first() {
            if first.is_metadata() {
                return first.path.clone();
            }

            let dir = self.dir.trim_end_matches('/');
            if !dir.is_empty() {
                if let Some(rest) = first
                    .path
                    .strip_prefix(dir)
                    .and_then(|rest| rest.strip_prefix('/'))
                {
                    if let Some(segment) = rest.split('/').next() {
                        if !segment.is_empty() {
                            return segment.to_string();
                        }
                    }
                }
            }

            if let Some(uri) = first.uris.first() {
                if !uri.uri.is_empty() {
                    return uri.uri.rsplit('/').next().unwrap_or_default().to_string();
                }
            }
        }

        String::new()
    }

    /// 对齐 `aria2p.Download.root_files_paths`：取每个文件相对 dir 的第一段。
    pub fn root_files_paths(&self) -> Vec<String> {
        let mut paths: Vec<String> = Vec::new();
        let dir = Path::new(&self.dir);

        for file in &self.files {
            if file.is_metadata() {
                continue;
            }
            let Ok(relative) = Path::new(&file.path).strip_prefix(dir) else {
                continue;
            };
            let Some(first) = relative.components().next() else {
                continue;
            };
            let full = dir.join(first.as_os_str()).to_string_lossy().into_owned();
            if !paths.contains(&full) {
                paths.push(full);
            }
        }

        paths
    }

    /// 与 `task_briefing()` 完全一致的 7 列行。
    pub fn briefing(&self) -> String {
        format!(
            "{:<17} {:<9} {:>8} {:>12} {:>12} {:>8}  {}",
            self.gid,
            self.status.as_str(),
            self.progress_string(),
            self.download_speed_string(),
            self.upload_speed_string(),
            self.eta_string(),
            self.name()
        )
    }

    /// aria2 的 `.aria2` 控制文件路径。
    pub fn control_file_path(&self) -> Option<PathBuf> {
        let name = self.name();
        if name.is_empty() {
            return None;
        }
        Some(Path::new(&self.dir).join(format!("{name}.aria2")))
    }
}

/// 任务管理器：在 RPC 客户端之上提供任务级操作。
pub struct TaskManager {
    client: Aria2RpcClient,
}

impl TaskManager {
    pub fn new(client: Aria2RpcClient) -> Self {
        Self { client }
    }

    pub fn client(&self) -> &Aria2RpcClient {
        &self.client
    }

    /// 对应 `aria2p.API.get_downloads`：active + waiting(0,1000) + stopped(0,1000)。
    pub async fn get_downloads(&self) -> Result<Vec<DownloadTask>, TaskError> {
        let mut tasks = Vec::new();

        for value in self.client.tell_active().await? {
            tasks.push(serde_json::from_value(value)?);
        }
        for value in self.client.tell_waiting(0, 1000).await? {
            tasks.push(serde_json::from_value(value)?);
        }
        for value in self.client.tell_stopped(0, 1000).await? {
            tasks.push(serde_json::from_value(value)?);
        }

        Ok(tasks)
    }

    pub async fn get_download(&self, gid: &str) -> Result<DownloadTask, TaskError> {
        let value = self.client.tell_status(gid).await?;
        Ok(serde_json::from_value(value)?)
    }

    pub async fn add_uri(
        &self,
        uris: &[String],
        options: &HashMap<String, String>,
    ) -> Result<String, TaskError> {
        Ok(self.client.add_uri(uris, options).await?)
    }

    pub async fn add_torrent(
        &self,
        torrent_base64: &str,
        options: &HashMap<String, String>,
    ) -> Result<String, TaskError> {
        Ok(self
            .client
            .add_torrent(torrent_base64, &[], options)
            .await?)
    }

    pub async fn pause(&self, gid: &str) -> Result<String, TaskError> {
        Ok(self.client.pause(gid).await?)
    }

    /// 对齐 `aria2p.Client.force_pause` / `aria2.forcePause`：
    /// 与 `pause` 相同，但跳过 BT tracker 注销等耗时动作，用于普通暂停迟迟不生效时兜底。
    pub async fn force_pause(&self, gid: &str) -> Result<String, TaskError> {
        Ok(self.client.force_pause(gid).await?)
    }

    /// `aria2.stop`：停止任务（状态变 paused）。`pause` / `forcePause` 都不生效时
    /// 作为替代手段，成功后用 `unpause` 重新启动。
    pub async fn stop(&self, gid: &str) -> Result<String, TaskError> {
        Ok(self.client.stop(gid).await?)
    }

    pub async fn unpause(&self, gid: &str) -> Result<String, TaskError> {
        Ok(self.client.unpause(gid).await?)
    }

    /// 对齐 `aria2p.Download.move_to_bottom`：`changePosition(gid, 0, "POS_END")`。
    pub async fn move_to_bottom(&self, gid: &str) -> Result<i64, TaskError> {
        Ok(self.client.change_position(gid, 0, "POS_END").await?)
    }

    /// 对齐 `aria2p.API.remove(download, clean=True)`：
    /// 已完成/已移除/出错的任务只清结果，其余先 remove 再清结果，最后删 `.aria2` 控制文件。
    pub async fn remove_task(&self, task: &DownloadTask) -> Result<(), TaskError> {
        if matches!(
            task.status,
            DownloadStatus::Complete | DownloadStatus::Removed | DownloadStatus::Error
        ) {
            self.client.remove_download_result(&task.gid).await?;
        } else {
            let removed_gid = self.client.remove(&task.gid).await?;
            let _ = self.client.remove_download_result(&removed_gid).await;
            if removed_gid != task.gid {
                let _ = self.client.remove_download_result(&task.gid).await;
            }
        }

        if let Some(path) = task.control_file_path() {
            if path.exists() {
                let _ = std::fs::remove_file(path);
            }
        }

        Ok(())
    }
}

fn de_u64<'de, D>(deserializer: D) -> Result<u64, D::Error>
where
    D: Deserializer<'de>,
{
    struct U64Visitor;

    impl<'de> serde::de::Visitor<'de> for U64Visitor {
        type Value = u64;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a non-negative integer or numeric string")
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
            Ok(value)
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
            Ok(value.max(0) as u64)
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            Ok(value.trim().parse().unwrap_or(0))
        }
    }

    deserializer.deserialize_any(U64Visitor)
}

fn de_opt_u64<'de, D>(deserializer: D) -> Result<Option<u64>, D::Error>
where
    D: Deserializer<'de>,
{
    struct OptU64Visitor;

    impl<'de> serde::de::Visitor<'de> for OptU64Visitor {
        type Value = Option<u64>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("an optional non-negative integer or numeric string")
        }

        fn visit_none<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_unit<E>(self) -> Result<Self::Value, E> {
            Ok(None)
        }

        fn visit_some<D>(self, deserializer: D) -> Result<Self::Value, D::Error>
        where
            D: Deserializer<'de>,
        {
            de_u64(deserializer).map(Some)
        }

        fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E> {
            Ok(Some(value))
        }

        fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E> {
            Ok(Some(value.max(0) as u64))
        }

        fn visit_str<E>(self, value: &str) -> Result<Self::Value, E> {
            let value = value.trim();
            if value.is_empty() {
                Ok(None)
            } else {
                Ok(value.parse().ok())
            }
        }
    }

    deserializer.deserialize_any(OptU64Visitor)
}

fn de_opt_string<'de, D>(deserializer: D) -> Result<Option<String>, D::Error>
where
    D: Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    Ok(match value {
        Value::Null => None,
        Value::String(text) => Some(text),
        other => Some(other.to_string()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> DownloadTask {
        serde_json::from_value(serde_json::json!({
            "gid": "2089b05ecca3d829",
            "status": "active",
            "totalLength": "1048576",
            "completedLength": "524288",
            "uploadLength": "0",
            "downloadSpeed": "1024",
            "uploadSpeed": "0",
            "dir": "/downloads",
            "files": [
                {
                    "index": "1",
                    "path": "/downloads/ubuntu.iso",
                    "length": "1048576",
                    "completedLength": "524288",
                    "selected": "true",
                    "uris": [{"uri": "http://example.com/ubuntu.iso", "status": "used"}]
                }
            ],
            "uris": [{"uri": "http://example.com/ubuntu.iso", "status": "used"}],
            "errorCode": "0",
            "errorMessage": ""
        }))
        .unwrap()
    }

    #[test]
    fn parses_aria2_response_and_formats() {
        let task = sample();
        assert_eq!(task.progress(), 50.0);
        assert_eq!(task.progress_string(), "50.00%");
        assert_eq!(task.download_speed_string(), "1.00 KiB/s");
        assert_eq!(task.eta_string(), "8m32s");
        assert_eq!(task.name(), "ubuntu.iso");
        assert_eq!(
            task.root_files_paths(),
            vec!["/downloads/ubuntu.iso".to_string()]
        );
        assert_eq!(
            task.briefing(),
            "2089b05ecca3d829  active      50.00%   1.00 KiB/s     0.00 B/s    8m32s  ubuntu.iso"
        );
    }

    #[test]
    fn torrent_name_prefers_info_name() {
        let task: DownloadTask = serde_json::from_value(serde_json::json!({
            "gid": "abc",
            "status": "complete",
            "dir": "/downloads",
            "bittorrent": {"info": {"name": "debian"}},
            "files": [{"path": "/downloads/debian/a.iso", "length": "1"}]
        }))
        .unwrap();
        assert_eq!(task.name(), "debian");
        assert_eq!(
            task.control_file_path().unwrap(),
            Path::new("/downloads/debian.aria2")
        );
    }

    #[test]
    fn total_length_empty_string_is_none() {
        let task: DownloadTask = serde_json::from_value(serde_json::json!({
            "gid": "abc",
            "status": "active",
            "totalLength": "",
            "completedLength": "0"
        }))
        .unwrap();
        assert_eq!(task.total_length, None);
        assert_eq!(task.progress(), 0.0);
    }
}
