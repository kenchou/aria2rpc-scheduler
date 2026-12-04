//! 调度器模块
//! 处理下载任务的调度逻辑

use crate::task_manager::{DownloadTask, TaskStatus};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::SystemTime;
use serde::{Deserialize, Serialize};

/// 调度器状态
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SchedulerState {
    /// 上次检查时的任务状态
    pub last_task_states: HashMap<String, DownloadTask>,
    /// 上次调度时间
    pub last_schedule_time: SystemTime,
    /// 连续停滞周期计数
    pub stall_cycles_count: u32,
}

impl Default for SchedulerState {
    fn default() -> Self {
        Self {
            last_task_states: HashMap::new(),
            last_schedule_time: SystemTime::now(),
            stall_cycles_count: 0,
        }
    }
}

impl SchedulerState {
    /// 创建新的调度器状态
    pub fn new() -> Self {
        Self::default()
    }

    /// 更新任务状态
    pub fn update_task_state(&mut self, task: DownloadTask) {
        self.last_task_states.insert(task.gid.clone(), task);
    }

    /// 获取任务上次的状态
    pub fn get_last_task_state(&self, gid: &str) -> Option<&DownloadTask> {
        self.last_task_states.get(gid)
    }

    /// 检查任务是否停滞
    pub fn is_task_stalled(&self, current_task: &DownloadTask) -> bool {
        if let Some(last_task) = self.get_last_task_state(&current_task.gid) {
            // 比较当前进度和上次进度
            current_task.completed_length == last_task.completed_length
        } else {
            // 如果是新任务，不认为是停滞
            false
        }
    }

    /// 重置停滞周期计数
    pub fn reset_stall_cycles(&mut self) {
        self.stall_cycles_count = 0;
    }

    /// 增加停滞周期计数
    pub fn increment_stall_cycles(&mut self) {
        self.stall_cycles_count += 1;
    }

    /// 检查是否所有任务都停滞
    pub fn all_tasks_stalled(&self, current_tasks: &[DownloadTask]) -> bool {
        if current_tasks.is_empty() {
            return false;
        }

        for task in current_tasks {
            if !self.is_task_stalled(task) {
                return false;
            }
        }
        true
    }

    /// 保存状态到文件
    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<(), Box<dyn std::error::Error>> {
        let content = serde_json::to_string_pretty(self)?;
        fs::write(path, content)?;
        Ok(())
    }

    /// 从文件加载状态
    pub fn load_from_file<P: AsRef<Path>>(path: P) -> Result<Self, Box<dyn std::error::Error>> {
        let content = fs::read_to_string(path)?;
        let state: SchedulerState = serde_json::from_str(&content)?;
        Ok(state)
    }

    /// 检查状态文件是否存在
    pub fn exists<P: AsRef<Path>>(path: P) -> bool {
        Path::new(path.as_ref()).exists()
    }
}

/// 调度器
pub struct TaskScheduler {
    /// 调度器状态
    pub state: SchedulerState,
    /// 检查间隔（秒）
    pub check_interval: u64,
    /// 停滞检测周期数
    pub stall_detection_cycles: u32,
    /// 状态文件路径
    pub state_file_path: String,
}

impl TaskScheduler {
    /// 创建新的调度器
    pub fn new(check_interval_minutes: u64, stall_detection_cycles: u32, state_file_path: &str) -> Self {
        // 检查状态文件是否存在，如果存在则加载
        let state = if SchedulerState::exists(state_file_path) {
            match SchedulerState::load_from_file(state_file_path) {
                Ok(loaded_state) => loaded_state,
                Err(_) => SchedulerState::new(), // 如果加载失败，使用默认状态
            }
        } else {
            SchedulerState::new()
        };

        Self {
            state,
            check_interval: check_interval_minutes * 60, // 转换为秒
            stall_detection_cycles,
            state_file_path: state_file_path.to_string(),
        }
    }

    /// 检查任务是否应该被调度（移动到队列末尾）
    pub fn should_reschedule(&self, task: &DownloadTask) -> bool {
        // 只对等待和活跃状态的任务进行调度
        matches!(task.status, TaskStatus::Waiting | TaskStatus::Active)
            && task.status != TaskStatus::Complete
            && task.status != TaskStatus::Removed
    }

    /// 获取需要重新调度的任务列表
    pub fn get_tasks_to_reschedule(&mut self, current_tasks: Vec<DownloadTask>) -> Vec<DownloadTask> {
        let mut tasks_to_move = Vec::new();

        for current_task in &current_tasks {
            if self.should_reschedule(current_task) {
                // 检查是否停滞
                if self.state.is_task_stalled(current_task) {
                    tasks_to_move.push(current_task.clone());
                }
            }
        }

        // 更新状态中的任务
        for task in current_tasks {
            self.state.update_task_state(task);
        }

        tasks_to_move
    }

    /// 根据进度重新排序任务
    pub fn reorder_by_progress(&self, tasks: &mut Vec<DownloadTask>) {
        // 按进度从大到小排序
        tasks.sort_by(|a, b| b.progress.partial_cmp(&a.progress).unwrap_or(std::cmp::Ordering::Equal));
    }

    /// 更新调度时间
    pub fn update_schedule_time(&mut self) {
        self.state.last_schedule_time = SystemTime::now();
    }

    /// 保存调度器状态到文件
    pub fn save_state(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.state.save_to_file(&self.state_file_path)
    }

    /// 加载调度器状态从文件
    pub fn load_state(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        if SchedulerState::exists(&self.state_file_path) {
            self.state = SchedulerState::load_from_file(&self.state_file_path)?;
        }
        Ok(())
    }
}