# Aria2 Overseer

Aria2 RPC下载任务调度程序，实现智能任务调度以优化下载效率。

## 功能特性

- 定期检查Aria2下载任务进度
- 自动检测停滞任务并将其移动到队列末尾
- 当所有任务长时间无变化时，按进度从大到小重新排序
- 完整的命令行界面，支持添加、暂停、恢复、列出和重新排序下载任务
- 配置文件支持（JSON格式）

## 安装

首先确保系统中已安装Rust工具链（1.75+版本）和Aria2（启用RPC模式）。

1. 克隆仓库
   ```bash
   git clone <repository-url>
   cd aria2-overseer
   ```

2. 构建项目
   ```bash
   cargo build --release
   ```

## 配置

创建配置文件 `config.json`:

```json
{
  "aria2_rpc_url": "http://localhost:6800/jsonrpc",
  "check_interval_minutes": 5,
  "stall_detection_cycles": 3,
  "log_level": "info"
}
```

### 配置选项

- `aria2_rpc_url`: Aria2 RPC接口的URL
- `check_interval_minutes`: 检查间隔（分钟），范围1-60
- `stall_detection_cycles`: 停滞检测周期数
- `log_level`: 日志级别（info, debug, warn, error）

## 使用方法

### 启动Aria2 RPC服务

```bash
aria2c --enable-rpc --rpc-listen-port=6800 --rpc-allow-origin-all
```

### 基本命令

1. 添加下载任务
   ```bash
   ./aria2-overseer add https://example.com/file.zip
   ```

2. 查看任务列表
   ```bash
   ./aria2-overseer list
   ```

3. 暂停/恢复任务
   ```bash
   ./aria2-overseer pause [task_gid]
   ./aria2-overseer resume [task_gid]
   ```

4. 调整任务优先级
   ```bash
   ./aria2-overseer move [task_gid] [position]
   ```

5. 启动调度守护进程
   ```bash
   ./aria2-overseer daemon
   ```

### 帮助信息

查看所有可用命令和选项：

```bash
./aria2-overseer --help
./aria2-overseer add --help
```

## 调度逻辑

Aria2 Overseer 使用智能调度算法来优化下载队列：

1. 定期（默认每5分钟）检查所有下载任务的进度
2. 比较当前进度与上次检查时的进度
3. 没有进度增长的任务会被移动到等待队列的末尾
4. 有进展的任务会保持或提升优先级
5. 如果所有任务在几个检查周期内都没有变化，则按进度从大到小重新排序

## 架构

项目采用模块化架构，主要包括：

- `config`: 配置管理
- `rpc_client`: 与Aria2 RPC接口通信
- `scheduler`: 调度逻辑实现
- `task_manager`: 任务管理
- `cli`: 命令行界面

## 测试

运行所有测试：

```bash
cargo test
```

运行特定类型的测试：

```bash
# 单元测试
cargo test --lib

# 集成测试
cargo test --test integration
```

## 贡献

欢迎提交Issue和Pull Request。

## 许可证

[MIT License]