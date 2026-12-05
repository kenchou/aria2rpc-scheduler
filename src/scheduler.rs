//! 下载队列调度器，对应 Python `aria2rpc-oversee.py` + `Aria2QueueManager`。
//!
//! 策略与 Python 原版一致：
//! - 每个周期取出 active / waiting 任务；
//! - 只对 active 任务按“本周期完成字节数是否增加”判断停滞；
//! - 停滞任务 pause → move to bottom → resume，最多交换
//!   `min(active_count, waiting_count)` 个；
//! - 没有 waiting 任务时不做任何操作。

use crate::task_manager::{DownloadStatus, DownloadTask, TaskError, TaskManager};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::watch;

/// 调度器对单个任务执行的动作。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TaskAction {
    Pause,
    Resume,
}

impl TaskAction {
    fn name(self) -> &'static str {
        match self {
            TaskAction::Pause => "pause",
            TaskAction::Resume => "resume",
        }
    }
}

/// 一个周期内的队列管理器。
pub struct QueueManager {
    manager: TaskManager,
    /// 每个 gid 上一次看到的 completedLength；对应 Python 的 `statistics`。
    statistics: HashMap<String, u64>,
}

impl QueueManager {
    pub fn new(manager: TaskManager) -> Self {
        Self {
            manager,
            statistics: HashMap::new(),
        }
    }

    pub fn manager(&self) -> &TaskManager {
        &self.manager
    }

    /// 执行一个调度周期（对应 Python `Aria2QueueManager.run`）。
    pub async fn run(&mut self, shutdown: &mut watch::Receiver<bool>) -> Result<(), TaskError> {
        let (active, waiting) = self.get_data().await?;

        if waiting.is_empty() {
            log::info!("No waiting tasks");
            return Ok(());
        }

        let max_count = active.len().min(waiting.len());
        self.update(&active, max_count, shutdown).await;
        Ok(())
    }

    /// 拉取任务并分类，打印每个非 complete 任务的简报。
    async fn get_data(&self) -> Result<(Vec<DownloadTask>, Vec<DownloadTask>), TaskError> {
        log::debug!("Fetch tasks from RPC");
        let tasks = self.manager.get_downloads().await?;

        let mut active = Vec::new();
        let mut waiting = Vec::new();

        for task in tasks {
            match task.status {
                DownloadStatus::Active => active.push(task.clone()),
                DownloadStatus::Waiting => waiting.push(task.clone()),
                DownloadStatus::Complete => continue,
                _ => {}
            }
            log::info!("{}", task.briefing());
        }

        log::info!("Task Active: {}, Waiting: {}", active.len(), waiting.len());
        Ok((active, waiting))
    }

    /// 对停滞的 active 任务执行 pause → move to bottom → resume。
    async fn update(
        &mut self,
        active: &[DownloadTask],
        max_count: usize,
        shutdown: &mut watch::Receiver<bool>,
    ) {
        let mut swap_count = 0usize;

        for (idx, task) in active.iter().enumerate() {
            let completed = task.completed_length;
            let previous = self.statistics.get(&task.gid).copied().unwrap_or(0);
            self.statistics.insert(task.gid.clone(), completed);

            // Python 用 `if not increment`：只有“本周期没有新增完成字节”才算停滞。
            // 进度倒退（理论上不会发生）时 Python 也不会交换，这里保持一致。
            if completed != previous {
                continue;
            }

            swap_count += 1;
            log::info!(
                "{}: swap out ({}/{}) task {} \"{}\"",
                idx + 1,
                swap_count,
                max_count,
                task.gid,
                task.name()
            );

            if !self
                .change_task_status(
                    task,
                    TaskAction::Pause,
                    |download| download.status.is_paused(),
                    "paused",
                    shutdown,
                )
                .await
            {
                log::warn!(
                    "Program is exiting. And the task( {} ) is switching to the pause status, \
                     which may cause the status of the task to not resume normally",
                    task.gid
                );
                break;
            }

            log::debug!("task( {} ) move to bottom", task.gid);
            if let Err(error) = self.manager.move_to_bottom(&task.gid).await {
                log::error!("failed to move task({}) to bottom: {error}", task.gid);
            }

            if !self
                .change_task_status(
                    task,
                    TaskAction::Resume,
                    |download| !download.status.is_paused(),
                    "not paused",
                    shutdown,
                )
                .await
            {
                break;
            }

            if swap_count >= max_count {
                break;
            }
        }

        if swap_count > 0 {
            log::info!("Swap {swap_count} tasks. Good luck!");
        } else {
            log::info!("No need to swap, all tasks are downloading ^_^");
        }
    }

    /// 调用动作并轮询任务状态，直到满足条件；退出信号会中断等待。
    async fn change_task_status<F>(
        &self,
        task: &DownloadTask,
        action: TaskAction,
        condition: F,
        hint: &str,
        shutdown: &mut watch::Receiver<bool>,
    ) -> bool
    where
        F: Fn(&DownloadTask) -> bool,
    {
        if *shutdown.borrow() {
            return false;
        }

        log::debug!(">>> task( {} ).{}()", task.gid, action.name());
        let result = match action {
            TaskAction::Pause => self.manager.pause(&task.gid).await,
            TaskAction::Resume => self.manager.unpause(&task.gid).await,
        };
        if let Err(error) = result {
            // Python 只捕获 ClientException，然后继续轮询状态。
            log::error!("ClientException: {error}");
        }

        let mut attempt = 0u32;
        loop {
            if *shutdown.borrow() {
                return false;
            }

            let delay = 2u64.saturating_pow(attempt).min(10);

            match self.manager.get_download(&task.gid).await {
                Ok(download) => {
                    if condition(&download) {
                        log::debug!(
                            ">>> task( {} ).status={}, meet the condition <{}>",
                            task.gid,
                            download.status.as_str(),
                            hint
                        );
                        return true;
                    }
                    log::debug!(
                        ">>> task( {} ).status={}, wait {}s for status {}",
                        task.gid,
                        download.status.as_str(),
                        delay,
                        hint
                    );
                }
                Err(error) => {
                    log::error!("failed to refresh task({}): {error}", task.gid);
                }
            }

            attempt += 1;

            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return false;
                    }
                }
                _ = tokio::time::sleep(Duration::from_secs(delay)) => {}
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn task(gid: &str, completed: u64) -> DownloadTask {
        DownloadTask {
            gid: gid.to_string(),
            status: DownloadStatus::Active,
            total_length: Some(1000),
            completed_length: completed,
            ..DownloadTask::default()
        }
    }

    #[test]
    fn statistics_tracks_completed_length_per_gid() {
        let mut manager = QueueManager::new(TaskManager::new(
            crate::rpc_client::Aria2RpcClient::new("http://localhost:1/jsonrpc", ""),
        ));

        manager.statistics.insert("a".to_string(), 10);
        manager.statistics.insert("b".to_string(), 20);

        assert_eq!(manager.statistics.get("a"), Some(&10));
        assert_eq!(manager.statistics.get("b"), Some(&20));
        assert_eq!(task("a", 10).completed_length, 10);
    }
}
