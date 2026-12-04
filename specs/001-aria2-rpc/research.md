# Research: Aria2 RPC下载任务调度程序

## Aria2 RPC 接口研究

### Aria2 RPC 方法分析
- `aria2.addUri` - 添加下载任务（URI方式）
- `aria2.tellActive` - 获取活动任务
- `aria2.tellWaiting` - 获取等待任务
- `aria2.tellStopped` - 获取停止任务
- `aria2.pause` - 暂停任务
- `aria2.unpause` - 恢复暂停任务
- `aria2.remove` - 删除任务
- `aria2.changePosition` - 更改任务队列位置

### Aria2 任务状态分析
- active: 正在下载
- waiting: 等待下载
- paused: 已暂停
- error: 错误状态
- complete: 完成
- removed: 已移除

## Rust Aria2 RPC 客户端库选择

### 选项对比
1. 自实现基于 reqwest 的 JSON-RPC 客户端
2. 使用现有的 aria2-rpc Rust 库 (如果有)
3. 基于 jsonrpc 或类似的通用库构建

**决策**: 自实现基于 reqwest 的 JSON-RPC 客户端
**理由**: 更好的灵活性和对Aria2特定功能的控制
**备选方案**: 使用通用JSON-RPC库，但可能需要额外封装

## 配置管理策略

### JSON 配置格式设计
```json
{
  "aria2_rpc_url": "http://localhost:6800/jsonrpc",
  "check_interval_minutes": 5,
  "stall_detection_cycles": 3,
  "log_level": "info"
}
```

**决策**: 使用 serde_json 解析配置文件
**理由**: Rust生态系统标准，类型安全
**备选方案**: 使用配置文件宏，但灵活性较差

## 调度算法设计

### 状态跟踪策略
- 跟踪每个任务的上次进度和当前进度
- 记录任务移动历史，避免频繁重复操作

**决策**: 在内存中维护任务状态，定期持久化到文件
**理由**: 平衡性能和持久性需求
**备选方案**: 完全基于Aria2状态，但可能遗漏中间状态变化

## CLI 参数设计

### 命令结构
- `overseer add <url>` - 添加下载任务（到队列前端）
- `overseer list` - 列出所有任务
- `overseer pause <gid>` - 暂停任务
- `overseer resume <gid>` - 恢复任务
- `overseer move <gid> <position>` - 移动任务位置
- `overseer daemon` - 启动调度守护进程

**决策**: 使用 clap 库实现命令行参数解析
**理由**: Rust生态系统标准，功能完整，易于使用
**备选方案**: 手动解析，但容易出错且维护困难

## 错误处理策略

### 可能的错误场景
- Aria2 RPC 服务不可用
- 任务ID不存在
- 网络超时
- JSON解析错误

**决策**: 实现统一的错误处理模块，使用Result类型
**理由**: 符合Rust错误处理最佳实践
**备选方案**: 使用panic，但不够优雅，不适合生产环境