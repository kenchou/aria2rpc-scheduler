# 手动测试指南

## 测试环境准备

1. 确保Aria2已安装并以RPC模式运行：
   ```bash
   aria2c --enable-rpc --rpc-listen-port=6800 --rpc-allow-origin-all
   ```

2. 确保Rust工具链已安装（1.75+版本）

## 功能测试

### 1. 配置管理测试
- [ ] 创建配置文件 `aria2rpc.json`
- [ ] 验证配置文件加载功能
- [ ] 修改配置参数并验证生效

### 2. CLI命令测试
- [ ] 运行 `./target/debug/aria2rpc-cli --help`
- [ ] 测试添加下载任务：`./target/debug/aria2rpc-cli add http://example.com/file.zip`
- [ ] 测试列出任务：`./target/debug/aria2rpc-cli list`
- [ ] 测试暂停/恢复任务：`./target/debug/aria2rpc-cli pause [GID]`
- [ ] 测试移动任务：`./target/debug/aria2rpc-cli move [GID] [position]`
- [ ] 测试守护进程：`./target/debug/aria2rpc-scheduler -t 1 -v`

### 3. 调度功能测试
- [ ] 启动多个下载任务
- [ ] 等待一段时间观察调度器是否移动停滞任务
- [ ] 验证有进展的任务保持优先级
- [ ] 验证所有任务长时间无变化时按进度排序

### 4. 状态持久化测试
- [ ] 启动程序并生成状态数据
- [ ] 停止程序
- [ ] 重启程序并验证状态恢复

### 5. 错误处理测试
- [ ] 在Aria2未运行时测试程序行为
- [ ] 测试无效GID的情况
- [ ] 测试网络超时情况

## 性能测试

### 1. RPC调用响应时间
- [ ] 测试单次RPC调用的响应时间
- [ ] 测试批量RPC调用的效率
- [ ] 测试高负载情况下的响应时间

### 2. 资源使用情况
- [ ] 监控程序的CPU使用率
- [ ] 监控程序的内存使用量
- [ ] 测试长时间运行的资源泄漏情况

## 验证标准

- [ ] 所有CLI命令正常工作
- [ ] 调度器正确识别和移动停滞任务
- [ ] 程序在各种错误情况下优雅处理
- [ ] 配置管理功能按预期工作
- [ ] 状态持久化功能正常
- [ ] 性能指标满足要求（响应时间<500ms，内存使用<100MB）