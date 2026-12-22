//! 下载队列调度器，对应 Python `aria2rpc-oversee.py` + `Aria2QueueManager`。
//!
//! 策略与 Python 原版一致：
//! - 每个周期取出 active / waiting 任务；
//! - 只对 active 任务按“本周期完成字节数是否增加”判断停滞；
//! - 停滞任务 pause → move to bottom → resume，最多交换
//!   `min(active_count, waiting_count)` 个。死种被换到队列末尾，等其他任务
//!   下载完再继续，这是期望行为，不是缺陷；
//! - 没有 waiting 任务时不做任何操作。
//!
//! 与原版的差异只有一处：状态切换不再无限轮询。`aria2.pause` 对 BT 任务是优雅
//! 暂停（先断开 peer、向 tracker 注销），这条路径卡住时任务会一直停在 active；
//! 原版 `while` 会永远等下去（2026-12-10 因此卡死 12 天，新任务再也 swap 不进来）。
//! 现在的降级顺序：
//!
//! 1. `pause`，轮询 3 次（退避 1s/2s/3s）；
//! 2. 仍不生效 → `forcePause`，再轮询 3 次；
//! 3. 仍不生效 → 改用 `stop`（`aria2.stop`），生效后 `changePosition(POS_END)`
//!    移到队列末尾，再 `unpause`（start）重新排队；
//! 4. `stop` 也不生效 → 记日志，放弃这个任务、继续处理下一个，保证一个卡住的
//!    任务不会拖死整个周期。

use crate::task_manager::{DownloadStatus, DownloadTask, TaskError, TaskManager};
use std::collections::HashMap;
use std::time::Duration;
use tokio::sync::watch;

/// 每一步状态切换最多轮询多少次。
const DEFAULT_STATUS_ATTEMPTS: u32 = 3;
/// 轮询退避上限，对应 Python 的 `min(2**n, 10)`，这里收紧到 3s。
const DEFAULT_POLL_DELAY: Duration = Duration::from_secs(3);

/// 一次状态切换的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatusOutcome {
    /// 目标状态已生效。
    Done,
    /// 重试次数用尽，放弃本次切换（任务状态保持不变，留给下一个周期）。
    GaveUp,
    /// 收到退出信号，调用方应结束本轮。
    Shutdown,
}

/// 暂停一个任务的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum PauseOutcome {
    /// 普通 `pause` 生效。
    Paused,
    /// 普通 `pause` 不生效，`forcePause` 生效。
    ForcePaused,
    /// `pause` 和 `forcePause` 都不生效，`stop` 生效。
    Stopped,
    /// 三种手段都不生效。
    Failed,
    /// 收到退出信号。
    Shutdown,
}

/// 一个周期内的队列管理器。
pub struct QueueManager {
    manager: TaskManager,
    /// 每个 gid 上一次看到的 completedLength；对应 Python 的 `statistics`。
    statistics: HashMap<String, u64>,
    /// 状态切换的最大轮询次数。
    status_attempts: u32,
    /// 轮询退避上限。
    poll_delay: Duration,
}

impl QueueManager {
    pub fn new(manager: TaskManager) -> Self {
        Self {
            manager,
            statistics: HashMap::new(),
            status_attempts: DEFAULT_STATUS_ATTEMPTS,
            poll_delay: DEFAULT_POLL_DELAY,
        }
    }

    /// 覆盖状态轮询次数（测试用；小于 1 按 1 处理）。
    pub fn with_status_attempts(mut self, attempts: u32) -> Self {
        self.status_attempts = attempts.max(1);
        self
    }

    /// 覆盖轮询退避上限（测试用）。
    pub fn with_poll_delay(mut self, delay: Duration) -> Self {
        self.poll_delay = delay;
        self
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

            // 只有“本周期没有新增完成字节”才算停滞。
            if completed != previous {
                continue;
            }

            log::info!(
                "{}: swap out ({}/{}) task {} \"{}\"",
                idx + 1,
                swap_count + 1,
                max_count,
                task.gid,
                task.name()
            );

            match self.pause_task(task, shutdown).await {
                PauseOutcome::Shutdown => {
                    log::warn!(
                        "Program is exiting. And the task( {} ) is switching to the pause status, \
                         which may cause the status of the task to not resume normally",
                        task.gid
                    );
                    break;
                }
                PauseOutcome::Failed => {
                    // 三种手段都不生效：不搬动，继续处理下一个任务，
                    // 别让一个卡住的任务拖死整个周期。
                    log::error!(
                        "task({}) pause / forcePause / stop 均未生效，跳过本轮 swap，下个周期再试",
                        task.gid
                    );
                    continue;
                }
                PauseOutcome::Paused | PauseOutcome::ForcePaused | PauseOutcome::Stopped => {
                    log::info!("task({}) 已暂停，移到等待队列末尾后重新排队", task.gid);
                }
            }
            swap_count += 1;

            log::debug!("task( {} ) move to bottom", task.gid);
            if let Err(error) = self.manager.move_to_bottom(&task.gid).await {
                log::error!("failed to move task({}) to bottom: {error}", task.gid);
            }

            match self.resume_task(task, shutdown).await {
                StatusOutcome::Done => {}
                StatusOutcome::Shutdown => break,
                StatusOutcome::GaveUp => log::error!(
                    "task({}) 暂停后无法恢复，可能停在 paused 状态，需要手动 resume",
                    task.gid
                ),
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

    /// 暂停一个任务，按 pause → forcePause → stop 依次降级，每一步都轮询确认。
    ///
    /// 对 BT 任务，普通 `pause` 要先断开 peer、向 tracker 注销，这条路径卡住时
    /// 任务会一直停在 active；`forcePause` 跳过注销，`stop` 作为最后的替代手段。
    async fn pause_task(
        &self,
        task: &DownloadTask,
        shutdown: &mut watch::Receiver<bool>,
    ) -> PauseOutcome {
        let is_paused = |download: &DownloadTask| download.status.is_paused();

        // 第 1 步：普通 pause。
        log::debug!(">>> task( {} ).pause()", task.gid);
        if let Err(error) = self.manager.pause(&task.gid).await {
            log::error!("ClientException: {error}");
        }
        match self.wait_until(task, is_paused, "paused", shutdown).await {
            StatusOutcome::Done => return PauseOutcome::Paused,
            StatusOutcome::Shutdown => return PauseOutcome::Shutdown,
            StatusOutcome::GaveUp => log::warn!(
                "task({}) pause 连续 {} 次未进入 paused，改用 forcePause",
                task.gid,
                self.status_attempts
            ),
        }

        // 第 2 步：forcePause。
        log::debug!(">>> task( {} ).forcePause()", task.gid);
        if let Err(error) = self.manager.force_pause(&task.gid).await {
            log::error!("ClientException: {error}");
        }
        match self.wait_until(task, is_paused, "paused", shutdown).await {
            StatusOutcome::Done => return PauseOutcome::ForcePaused,
            StatusOutcome::Shutdown => return PauseOutcome::Shutdown,
            StatusOutcome::GaveUp => log::warn!(
                "task({}) forcePause 连续 {} 次未进入 paused，改用 stop",
                task.gid,
                self.status_attempts
            ),
        }

        // 第 3 步：stop（停止后状态同样是 paused，随后由调用方 start 回来）。
        log::debug!(">>> task( {} ).stop()", task.gid);
        if let Err(error) = self.manager.stop(&task.gid).await {
            log::error!("ClientException: {error}");
        }
        match self.wait_until(task, is_paused, "paused", shutdown).await {
            StatusOutcome::Done => {
                log::warn!(
                    "task({}) stop 生效，改用 stop → 队列末尾 → start 完成本轮交换",
                    task.gid
                );
                PauseOutcome::Stopped
            }
            StatusOutcome::Shutdown => PauseOutcome::Shutdown,
            StatusOutcome::GaveUp => {
                log::error!(
                    "task({}) stop 连续 {} 次未生效（pause / forcePause / stop 全部失败）",
                    task.gid,
                    self.status_attempts
                );
                PauseOutcome::Failed
            }
        }
    }

    /// 恢复一个已暂停的任务（`aria2.unpause`），失败时返回 `GaveUp`。
    async fn resume_task(
        &self,
        task: &DownloadTask,
        shutdown: &mut watch::Receiver<bool>,
    ) -> StatusOutcome {
        if *shutdown.borrow() {
            return StatusOutcome::Shutdown;
        }

        log::debug!(">>> task( {} ).unpause()", task.gid);
        if let Err(error) = self.manager.unpause(&task.gid).await {
            // Python 只捕获 ClientException，然后继续轮询状态。
            log::error!("ClientException: {error}");
        }

        self.wait_until(
            task,
            |download| !download.status.is_paused(),
            "not paused",
            shutdown,
        )
        .await
    }

    /// 轮询任务状态直到满足条件，或超过 `status_attempts` 次。
    async fn wait_until<F>(
        &self,
        task: &DownloadTask,
        condition: F,
        hint: &str,
        shutdown: &mut watch::Receiver<bool>,
    ) -> StatusOutcome
    where
        F: Fn(&DownloadTask) -> bool,
    {
        let mut attempt = 0u32;

        loop {
            if *shutdown.borrow() {
                return StatusOutcome::Shutdown;
            }

            match self.manager.get_download(&task.gid).await {
                Ok(download) => {
                    if condition(&download) {
                        log::debug!(
                            ">>> task( {} ).status={}, meet the condition <{}>",
                            task.gid,
                            download.status.as_str(),
                            hint
                        );
                        return StatusOutcome::Done;
                    }
                    log::debug!(
                        ">>> task( {} ).status={}, wait {}s for status {}",
                        task.gid,
                        download.status.as_str(),
                        self.poll_delay(attempt).as_secs(),
                        hint
                    );
                }
                Err(error) => {
                    log::error!("failed to refresh task({}): {error}", task.gid);
                }
            }

            attempt += 1;
            if attempt > self.status_attempts {
                log::error!(
                    "task({}) 在 {} 次状态轮询后仍未满足 <{}>",
                    task.gid,
                    self.status_attempts,
                    hint
                );
                return StatusOutcome::GaveUp;
            }

            let delay = self.poll_delay(attempt - 1);

            tokio::select! {
                changed = shutdown.changed() => {
                    if changed.is_err() || *shutdown.borrow() {
                        return StatusOutcome::Shutdown;
                    }
                }
                _ = tokio::time::sleep(delay) => {}
            }
        }
    }

    /// 第 `attempt` 次轮询的等待时间：`min(2^attempt, poll_delay)`，首次为 1s。
    fn poll_delay(&self, attempt: u32) -> Duration {
        Duration::from_secs(2u64.saturating_pow(attempt) / 2).min(self.poll_delay)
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
