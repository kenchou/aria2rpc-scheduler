# Quickstart Guide: Aria2 RPC下载任务调度程序

## 环境准备

1. 确保Aria2已安装并以RPC模式运行
```bash
aria2c --enable-rpc --rpc-listen-port=6800 --rpc-allow-origin-all
```

2. 确保Rust工具链已安装（1.75+版本）

## 配置文件

创建配置文件 `config.json`:
```json
{
  "aria2_rpc_url": "http://localhost:6800/jsonrpc",
  "check_interval_minutes": 5,
  "stall_detection_cycles": 3,
  "log_level": "info"
}
```

## 基本使用

### 1. 添加下载任务
```bash
# 添加新任务到队列前端
overseer add https://example.com/file.zip
```

### 2. 查看任务列表
```bash
# 列出所有任务
overseer list
```

### 3. 暂停/恢复任务
```bash
# 暂停指定任务
overseer pause [task_gid]

# 恢复暂停的任务
overseer resume [task_gid]
```

### 4. 调整任务优先级
```bash
# 移动任务到指定位置
overseer move [task_gid] [position]
```

## 启动调度守护进程

```bash
# 启动调度程序，自动检测停滞任务
overseer daemon
```

## 验证功能

1. 启动Aria2 RPC服务
2. 运行调度守护进程
3. 添加几个下载任务
4. 观察停滞任务是否被自动移动到队列末尾
5. 确认有进展的任务优先下载

## 期望结果

- 停滞的下载任务会被自动移动到队列末尾
- 有进展的任务会优先下载
- 所有任务长时间无变化时，按进度从大到小排序
- CLI命令能够与Aria2 RPC服务正常交互