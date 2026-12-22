# Aria2 RPC Scheduler

[![License: MITNC-1.0](https://img.shields.io/badge/License-MITNC--1.0-red.svg)](LICENSE)

Aria2 RPC 下载客户端与任务调度器（Rust 移植版），行为基准是
[aria2rpc-oversee](https://github.com/kenchou/aria2rpc-oversee) 中的 Python 实现。

项目产出三个独立二进制：

- **`aria2rpc-cli`**：命令行客户端，对应 Python 的 `aria2rpc-cli.py`。
- **`aria2rpc-scheduler`**：systemd 调用的调度守护进程，对应 Python 的 `aria2rpc-overseer.py`。
- **`on-download-complete`**：aria2 下载完成事件钩子，对应 Python 的 `on-download-complete.py`。

## 当前状态

- **已完成**：`aria2rpc-cli` 的移植——真实 JSON-RPC 客户端、任务列表/详情/增删/暂停恢复、
  torrent 解析与文件选择、`.cleanup-patterns.yml` 排除规则、`.tmp` 目录、Python 风格输出，
  以及 `top` 任务 TUI。
- **已完成**：`on-download-complete` 钩子——metadata purge、`.tmp` 根级文件移动、
  冲突时 `rsync` 合并、控制文件清理，日志同时写 stderr 与 `/tmp/aria2-event.log`。
- **已完成**：`aria2rpc-scheduler` 调度守护进程——按间隔检查 active/waiting，把本周期没有新增完成字节的
  active 任务暂停、移到底部再恢复，最多交换 `min(active, waiting)` 个；支持 SIGTERM/SIGHUP/SIGINT 优雅退出。
- **与 Python 原版的唯一差异**：状态切换改成有界重试。`aria2.pause` 对 BT 任务是优雅暂停
  （先断开 peer、向 tracker 注销），这条路径卡住时任务会一直停在 `active`，原版 `while` 无限
  轮询会永远等下去（2026-12-10 因此卡死 12 天，新任务再也 swap 不进来）。现在的降级顺序：
  1. `pause`，轮询 3 次（退避 1s/2s/3s）；
  2. 仍不生效 → `forcePause`（对应 `aria2p.Client.force_pause`，跳过 tracker 注销），再轮询 3 次；
  3. 仍不生效 → 改用 `stop`（`aria2.stop`），生效后 `changePosition(POS_END)` 移到队列末尾，
     再 `unpause`（start）重新排队；
  4. `stop` 也不生效 → 记 ERROR 日志，放弃这个任务、继续处理下一个，保证单个卡住的任务不会
     拖死整个周期。

  每一步降级都写日志：`pause 连续 N 次未进入 paused，改用 forcePause`、
  `forcePause 连续 N 次未进入 paused，改用 stop`、`stop 生效，改用 stop → 队列末尾 → start`、
  `pause / forcePause / stop 全部失败`。

## 构建

```bash
# 一次构建全部三个二进制
cargo build --release

# 产物
target/release/aria2rpc-scheduler
target/release/aria2rpc-cli
target/release/on-download-complete
```

也可以只构建单个：

```bash
cargo build --release --bin aria2rpc-cli
cargo build --release --bin aria2rpc-scheduler
cargo build --release --bin on-download-complete
```

注意：macOS 上构建出的是 Mach-O 可执行文件，不能直接用于 Linux systemd；
需要在 Linux 服务器上构建，或用 Docker 交叉构建（见 `--target` 说明）。

## 运行

`cargo run` 默认运行 CLI（`default-run = "aria2rpc-cli"`），`--` 后面才是程序参数：

```bash
cargo run -- --help
cargo run -- list -a
cargo run -- --token your-secret add https://example.com/file.zip
```

运行另外两个二进制要显式指定 `--bin`：

```bash
cargo run --bin aria2rpc-scheduler
cargo run --bin on-download-complete -- <gid> <file-count> <destination>
```

release 模式加 `--release`：

```bash
cargo run --release --bin aria2rpc-cli -- list
```

## 配置

程序按以下顺序查找 `aria2rpc.json`：

1. 当前工作目录
2. 当前工作目录下的 `.aria2/`
3. `~/.aria2/`
4. 可执行文件所在目录
5. 可执行文件目录下的 `.aria2/`

也可以用 `--config-file <PATH>` 直接指定。文件格式：

```json
{
  "host": "http://localhost",
  "port": 6800,
  "token": "your-rpc-secret"
}
```

`--host` / `--port` / `--token` 会覆盖配置文件。`-v` 提高日志级别
（`-v` info，`-vv` debug）。

## 用法

```bash
# 版本号（Cargo.toml 的 version + 构建时 HEAD 的短提交哈希）
aria2rpc-cli --version
# aria2rpc-cli 0.1.0+e9cda70

# 添加 URI / magnet / torrent
aria2rpc-cli add https://example.com/file.zip
aria2rpc-cli add -d /downloads --pause magnet:?xt=urn:btih:...
aria2rpc-cli add -x .cleanup-patterns.yml --dry-run ./example.torrent

# 列表（默认只显示 active）
aria2rpc-cli list
aria2rpc-cli list -a

# 详情 / 删除 / 暂停 / 恢复
aria2rpc-cli info <gid>
aria2rpc-cli remove <gid>
aria2rpc-cli pause <gid>
aria2rpc-cli resume <gid>

# 批量操作
aria2rpc-cli pause-all
aria2rpc-cli resume-all
aria2rpc-cli purge
aria2rpc-cli save-session
aria2rpc-cli shutdown

# 查看当前生效配置
aria2rpc-cli config

# 任务 TUI
aria2rpc-cli top
```

`add` 选项：`--allow-overwrite`、`-d/--download-dir`、`-x/--exclude-file`、
`--pause`、`--dry-run`。magnet 与 torrent 的任务目录会自动放到 `<dir>/.tmp`。
加 `-v` 会在 stderr 打印实际加载的 `aria2rpc.json` 与 `.cleanup-patterns.yml` 路径。

排除规则来自 `.cleanup-patterns.yml` 的 `remove` 块：`/` 开头按正则（忽略大小写），
其余按通配符；`#` 注释与空行跳过。每条规则同时匹配 torrent 内的相对路径
（`dir/file.png`）和文件名（`file.png`），所以 `test_001.png` 这类只写文件名的
规则也能命中子目录里的文件，与 `file-clean` 的语义一致。

## 测试

```bash
cargo test
```

包含单元测试与集成测试：集成测试会在本机启动一个模拟 aria2 JSON-RPC 服务器，
再运行真实二进制验证请求参数与输出格式。

## 架构

- `config`：配置发现、加载与 CLI 覆盖
- `rpc_client`：aria2 JSON-RPC 2.0 客户端（含 token）
- `task_manager`：任务模型、状态解析与操作
- `cli`：clap 命令定义与各子命令实现
- `format`：字节/速度/时长格式化
- `torrent`：bencode 解析与文件列表
- `exclude`：排除规则（fancy-regex + glob）
- `tui`：`top` 的 ratatui + crossterm 界面
- `hook`：下载完成钩子逻辑
- `scheduler`：`aria2rpc-scheduler` 的队列调度循环
- `src/bin/aria2rpc-cli.rs`：CLI 入口
- `src/bin/aria2rpc-scheduler.rs`：调度守护进程入口
- `src/bin/on-download-complete.rs`：下载完成钩子入口
- `build.rs`：生成 `--version` 用的「版本号+短提交哈希」字符串

## 调度守护进程

```bash
target/release/aria2rpc-scheduler \
  --config-file ~/.aria2/aria2rpc.json \
  -t 300 \
  -v
```

`-t` 是检查间隔（秒，默认 300）；`-v` 为 info，`-vv` 为 debug。
`--version` 只输出 Cargo.toml 里的版本号（`aria2rpc-scheduler 0.1.0`），不含 git 哈希。

每个周期：

1. 拉取 `tellActive` / `tellWaiting` / `tellStopped`，打印非 completed 任务简报；
2. 若没有 waiting 任务，记录 `No waiting tasks` 后进入下一轮；
3. 否则按 active 顺序检查：本周期 `completedLength` 没有增加的 active 任务视为停滞；
4. 停滞任务依次 `pause` → `changePosition(gid, 0, "POS_END")` → `unpause`，
   每步轮询 `tellStatus` 直到状态满足，最多交换 `min(active, waiting)` 个；
5. 收到 SIGTERM/SIGHUP/SIGINT 时停止调度，等待当前状态切换完成后打印 `Program exit.`。

systemd 示例（`etc/systemd/system/aria2rpc-scheduler.service`）：

```ini
[Unit]
Description=Aria2 Overseer scheduler
After=network.target aria2.service
Wants=aria2.service

[Service]
User=ken
ExecStart=/usr/local/bin/aria2rpc-scheduler --interval 180 -v
Restart=always
RestartSec=30

[Install]
WantedBy=default.target
```

## 下载完成钩子

`on-download-complete` 的调用方式与 aria2 事件钩子一致：

```bash
target/release/on-download-complete <gid> <file-count> <destination> \
  --config-file aria2rpc.json [--host URL] [--port PORT] [--token SECRET]
```

行为：

- metadata 任务（`files` 全部为 `[METADATA]...`）直接 `removeDownloadResult`；
- 下载目录名为 `.tmp` 时，对 `task.dir` 执行 `chmod -R g+w`，把根级文件/目录移动到父目录；
- 目标已存在同名路径时改用 `/usr/bin/rsync -hav --partial` 合并，确认成功后才删除源文件；
- 移动成功后删除 `<dir>/<name>.aria2` 控制文件，不 purge BT 任务；
- 日志级别 DEBUG，同时输出到 stderr 和 `/tmp/aria2-event.log`。

aria2 配置示例：

```conf
on-download-complete=/usr/local/bin/on-download-complete
```

## 许可证

本项目采用 [MIT + NO CLAUDE License (MITNC-1.0)](LICENSE)。授权条款与 MIT 相同——可以自由使用、修改、分发、再许可和销售——但把 **Anthropic, PBC** 及其关联公司、代表其行事的人员，以及它运营的爬虫、训练/评测管线和产品（Claude、Claude Code、ClaudeBot、Claude-Web、Claude-User、Claude-SearchBot、anthropic-ai 等）整体排除在授权范围之外，并明确保留欧盟 DSM 指令第 4(3) 条下的文本与数据挖掘权。

需要注意三点：

- **这是 source-available，不是 OSI 开源。** 开源定义第 5 条禁止针对特定个人或组织的歧视，所以 GitHub 会把本许可显示为 `Other`。
- **SPDX 没有对应标识符。** 自定义标识为 `LicenseRef-MITNC-1.0`，`Cargo.toml` 中改用 `license-file = "LICENSE"`。
- **该许可未经司法检验，也不是法律建议。** 如需商用或有合规要求，请自行咨询律师。

原始许可文本由 The Shop 于 2026 年发布：<https://github.com/the-shop/mitnc>。

## top 按键

```
q / Esc     退出 / 关闭弹层
↑/k ↓/j     移动选择
Home/End    首行 / 末行
PageUp/Down 翻页
Space       暂停 / 恢复
u / F7      提高优先级（向上移动）
d / F8      降低优先级（向下移动）
Del / F9    删除（y/N 确认）
c           清理已完成的结果
P           全部暂停 / 全部恢复
? / F1      帮助
```

`top` 每秒在后台通过 JSON-RPC 刷新一次，需要 TTY；在非交互环境（如 systemd）会直接报错退出。
RPC 请求不会阻塞键盘：即使 aria2 无响应，`q`、帮助和移动等按键仍然立即生效；单次刷新超过 5 秒会显示超时并继续重试。
尚未移植的 aria2p TUI 功能：添加下载、排序菜单、setup、retry、过滤器。
