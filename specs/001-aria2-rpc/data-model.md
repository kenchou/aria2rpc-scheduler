# Data Model: Aria2 RPC下载任务调度程序

## 核心实体

### 下载任务 (DownloadTask)
```rust
struct DownloadTask {
    gid: String,                 // Aria2任务全局ID
    url: String,                 // 下载URL
    status: TaskStatus,          // 任务状态 (active, waiting, paused, etc.)
    total_length: u64,           // 总大小（字节）
    completed_length: u64,       // 已完成大小（字节）
    upload_length: u64,          // 上传大小（字节）
    progress: f64,               // 进度百分比
    download_speed: u64,         // 下载速度（字节/秒）
    last_progress: u64,          // 上次检查时的完成大小
    last_check_time: SystemTime, // 上次检查时间
    position: i32,               // 在队列中的位置
}
```

### 任务状态 (TaskStatus)
```rust
enum TaskStatus {
    Active,      // 活跃下载
    Waiting,     // 等待下载
    Paused,      // 已暂停
    Error,       // 错误状态
    Complete,    // 已完成
    Removed,     // 已移除
}
```

### 调度配置 (SchedulerConfig)
```rust
struct SchedulerConfig {
    aria2_rpc_url: String,           // Aria2 RPC接口URL
    check_interval_minutes: u64,     // 检查间隔分钟数（默认5分钟，范围1-60）
    stall_detection_cycles: u32,     // 停滞检测周期数（默认3个周期）
    log_level: String,               // 日志级别
    config_file_path: String,        // 配置文件路径
}
```

### 任务调度器状态 (SchedulerState)
```rust
struct SchedulerState {
    last_task_states: HashMap<String, DownloadTask>, // 上次检查时的任务状态
    last_schedule_time: SystemTime,                  // 上次调度时间
    stall_cycles_count: u32,                        // 连续停滞周期计数
}
```

### RPC响应结构
```rust
struct Aria2StatusResponse {
    gid: String,
    status: String,
    totalLength: String,
    completedLength: String,
    uploadLength: String,
    downloadSpeed: String,
}
```

## 关系模型

### 任务状态转换
```
Waiting ──┐
   ↓      │ (调度移动)
[被调度]   │
   ↓      │
Active ←──┘
   ↓
Complete/Removed/Error
```

### 调度逻辑关系
- 调度器定期检查所有等待和活跃任务的状态
- 对比上次检查时的进度与当前进度
- 无进度增长的任务移动到队列末尾
- 所有任务停滞时按进度从大到小排序

## 状态持久化

### 本地状态文件格式
```json
{
    "last_task_states": {
        "gid_string": {
            "gid": "任务ID",
            "url": "下载URL",
            "status": "任务状态",
            "completed_length": 12345,
            "last_progress": 10000,
            "last_check_time": 1620000000
        }
    },
    "last_schedule_time": 1620000000,
    "stall_cycles_count": 0
}
```