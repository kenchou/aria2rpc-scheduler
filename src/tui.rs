//! `top` 子命令：查看 aria2 任务的 TUI。
//!
//! 使用 ratatui + crossterm，数据全部来自 aria2 JSON-RPC。
//! 交互键位对齐 aria2p top 的常用部分；未实现的菜单项会在帮助中标注。
//!
//! RPC 请求在后台任务中执行，主循环只处理键盘和绘制。因此即使 aria2
//! 暂时不响应，`q` / 帮助 / 移动等按键仍然立即生效。

use crate::config::Aria2Config;
use crate::format::human_readable_bytes;
use crate::rpc_client::Aria2RpcClient;
use crate::task_manager::{DownloadStatus, DownloadTask, TaskError, TaskManager};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState};
use ratatui::{Frame, Terminal};
use std::io::{self, IsTerminal};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
use tokio::sync::mpsc;

const REFRESH_INTERVAL: Duration = Duration::from_secs(1);
const REFRESH_TIMEOUT: Duration = Duration::from_secs(5);
const ACTION_TIMEOUT: Duration = Duration::from_secs(10);
const EVENT_POLL: Duration = Duration::from_millis(50);

/// 运行 top 界面，直到用户按 `q`/`Esc` 退出。
pub async fn run(config: &Aria2Config) -> Result<(), String> {
    if !io::stdout().is_terminal() {
        return Err("top requires a terminal (TTY)".to_string());
    }

    enable_raw_mode().map_err(|error| format!("enable raw mode: {error}"))?;
    let _guard = TerminalGuard;
    execute!(io::stdout(), EnterAlternateScreen)
        .map_err(|error| format!("enter alternate screen: {error}"))?;

    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal =
        Terminal::new(backend).map_err(|error| format!("create terminal: {error}"))?;

    let manager = Arc::new(TaskManager::new(Aria2RpcClient::new(
        config.url(),
        config.token.clone(),
    )));
    let mut app = App::default();

    // 键盘读取放到独立线程，主循环永远不会被 RPC 请求卡住。
    let (key_tx, mut key_rx) = mpsc::unbounded_channel::<KeyEvent>();
    let _key_reader = KeyReader::spawn(key_tx);

    let (refresh_tx, mut refresh_rx) =
        mpsc::unbounded_channel::<Result<Vec<DownloadTask>, String>>();
    let (action_tx, mut action_rx) = mpsc::unbounded_channel::<Result<String, String>>();

    loop {
        if app.should_quit {
            break;
        }

        if !app.refreshing
            && app.busy.is_none()
            && app.next_refresh.is_none_or(|at| Instant::now() >= at)
        {
            app.refreshing = true;
            app.next_refresh = Some(Instant::now() + REFRESH_INTERVAL);

            let manager = Arc::clone(&manager);
            let tx = refresh_tx.clone();
            tokio::spawn(async move {
                let _ = tx.send(fetch_downloads(&manager, REFRESH_TIMEOUT).await);
            });
        }

        terminal
            .draw(|frame| app.render(frame))
            .map_err(|error| format!("draw: {error}"))?;

        let sleep_for = if app.refreshing || app.busy.is_some() {
            REFRESH_INTERVAL
        } else {
            app.next_refresh
                .map(|at| at.saturating_duration_since(Instant::now()))
                .unwrap_or(Duration::ZERO)
        };

        tokio::select! {
            biased;

            maybe_key = key_rx.recv() => {
                match maybe_key {
                    Some(key) => {
                        if let Some(action) = app.handle_key(key) {
                            if app.busy.is_none() {
                                let label = action.label();
                                app.busy = Some(label.to_string());
                                app.status = Some(format!("{label}..."));

                                let manager = Arc::clone(&manager);
                                let tx = action_tx.clone();
                                tokio::spawn(async move {
                                    let result = match tokio::time::timeout(
                                        ACTION_TIMEOUT,
                                        execute_action(&manager, action),
                                    )
                                    .await
                                    {
                                        Ok(Ok(message)) => Ok(message),
                                        Ok(Err(error)) => Err(format!("error: {error}")),
                                        Err(_) => Err(format!(
                                            "RPC timed out after {}s",
                                            ACTION_TIMEOUT.as_secs()
                                        )),
                                    };
                                    let _ = tx.send(result);
                                });
                            } else {
                                app.status = Some("waiting for RPC operation...".to_string());
                            }
                        }
                    }
                    // 键盘线程退出（读取错误或终端关闭）时直接结束，避免无键可退。
                    None => app.should_quit = true,
                }
            }

            Some(result) = refresh_rx.recv() => {
                app.refreshing = false;
                match result {
                    Ok(downloads) => {
                        app.downloads = downloads;
                        app.select(app.selected);
                        app.status = None;
                    }
                    Err(error) => app.status = Some(error),
                }
                app.next_refresh = Some(Instant::now() + REFRESH_INTERVAL);
            }

            Some(result) = action_rx.recv() => {
                app.busy = None;
                match result {
                    Ok(message) => {
                        app.status = (!message.is_empty()).then_some(message);
                    }
                    Err(error) => app.status = Some(error),
                }
                app.next_refresh = None;
            }

            _ = tokio::time::sleep(sleep_for) => {}
        }
    }

    Ok(())
}

/// 在独立线程中读键盘，避免 `event::poll` / `event::read` 与 RPC 互相阻塞。
struct KeyReader {
    stop: Arc<AtomicBool>,
    handle: Option<JoinHandle<()>>,
}

impl KeyReader {
    fn spawn(tx: mpsc::UnboundedSender<KeyEvent>) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);

        let handle = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                match event::poll(EVENT_POLL) {
                    Ok(true) => match event::read() {
                        Ok(Event::Key(key)) if key.kind == KeyEventKind::Press => {
                            if tx.send(key).is_err() {
                                break;
                            }
                        }
                        Ok(_) => {}
                        Err(_) => break,
                    },
                    Ok(false) => {}
                    Err(_) => break,
                }
            }
        });

        Self {
            stop,
            handle: Some(handle),
        }
    }
}

impl Drop for KeyReader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

struct TerminalGuard;

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

#[derive(Default)]
struct App {
    downloads: Vec<DownloadTask>,
    selected: usize,
    should_quit: bool,
    show_help: bool,
    confirm_remove: bool,
    status: Option<String>,
    refreshing: bool,
    busy: Option<String>,
    next_refresh: Option<Instant>,
    table_state: TableState,
}

enum Action {
    Pause(String),
    Resume(String),
    MoveUp(String),
    MoveDown(String),
    Remove(DownloadTask),
    Purge,
    PauseAll,
    ResumeAll,
}

impl Action {
    fn label(&self) -> &'static str {
        match self {
            Action::Pause(_) => "pause",
            Action::Resume(_) => "resume",
            Action::MoveUp(_) => "move up",
            Action::MoveDown(_) => "move down",
            Action::Remove(_) => "remove",
            Action::Purge => "purge",
            Action::PauseAll => "pause all",
            Action::ResumeAll => "resume all",
        }
    }
}

impl App {
    fn selected_task(&self) -> Option<&DownloadTask> {
        self.downloads.get(self.selected)
    }

    fn handle_key(&mut self, key: KeyEvent) -> Option<Action> {
        // 弹层状态下先处理关闭/确认。
        if self.confirm_remove {
            return match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.confirm_remove = false;
                    self.selected_task().cloned().map(Action::Remove)
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.confirm_remove = false;
                    None
                }
                _ => None,
            };
        }

        if self.show_help {
            if matches!(key.code, KeyCode::Esc | KeyCode::Char('?') | KeyCode::F(1)) {
                self.show_help = false;
            }
            return None;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::F(1) | KeyCode::Char('?') => self.show_help = true,
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Home | KeyCode::Char('g') => self.select(0),
            KeyCode::End | KeyCode::Char('G') => {
                if !self.downloads.is_empty() {
                    self.select(self.downloads.len() - 1);
                }
            }
            KeyCode::PageUp => self.move_selection(-10),
            KeyCode::PageDown => self.move_selection(10),
            KeyCode::Char(' ') => {
                return self.selected_task().and_then(|task| match task.status {
                    DownloadStatus::Active | DownloadStatus::Waiting => {
                        Some(Action::Pause(task.gid.clone()))
                    }
                    DownloadStatus::Paused => Some(Action::Resume(task.gid.clone())),
                    _ => None,
                });
            }
            KeyCode::Char('u') | KeyCode::F(7) => {
                return self
                    .selected_task()
                    .filter(|task| task.status != DownloadStatus::Active)
                    .map(|task| Action::MoveUp(task.gid.clone()));
            }
            KeyCode::Char('d') | KeyCode::F(8) => {
                return self
                    .selected_task()
                    .filter(|task| task.status != DownloadStatus::Active)
                    .map(|task| Action::MoveDown(task.gid.clone()));
            }
            KeyCode::Delete | KeyCode::F(9) => {
                if self.selected_task().is_some() {
                    self.confirm_remove = true;
                }
            }
            KeyCode::Char('c') => return Some(Action::Purge),
            KeyCode::Char('P') => {
                let has_running = self.downloads.iter().any(|task| {
                    matches!(
                        task.status,
                        DownloadStatus::Active | DownloadStatus::Waiting
                    )
                });
                return Some(if has_running {
                    Action::PauseAll
                } else {
                    Action::ResumeAll
                });
            }
            _ => {}
        }
        None
    }

    fn move_selection(&mut self, delta: isize) {
        if self.downloads.is_empty() {
            return;
        }
        let last = self.downloads.len() - 1;
        let next = self.selected as isize + delta;
        self.select(next.clamp(0, last as isize) as usize);
    }

    fn select(&mut self, index: usize) {
        if self.downloads.is_empty() {
            self.selected = 0;
            self.table_state.select(None);
        } else {
            self.selected = index.min(self.downloads.len() - 1);
            self.table_state.select(Some(self.selected));
        }
    }

    fn render(&self, frame: &mut Frame) {
        let area = frame.area();
        let chunks = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Min(3),
                Constraint::Length(2),
            ])
            .split(area);

        let activity = if self.busy.is_some() {
            "rpc busy"
        } else if self.refreshing {
            "refreshing"
        } else {
            ""
        };
        let title = format!(
            " aria2 top  {} tasks  {} {} ",
            self.downloads.len(),
            self.status.as_deref().unwrap_or(""),
            activity
        );
        let header = Paragraph::new(title).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Aria2 Scheduler "),
        );
        frame.render_widget(header, chunks[0]);

        let header_row = Row::new([
            "GID",
            "STATUS",
            "PROGRESS",
            "SIZE",
            "DOWN_SPEED",
            "UP_SPEED",
            "ETA",
            "NAME",
        ])
        .style(
            Style::default()
                .fg(Color::Black)
                .bg(Color::Green)
                .add_modifier(Modifier::BOLD),
        );

        let rows: Vec<Row> = self
            .downloads
            .iter()
            .map(|task| {
                let status_style = status_style(task.status);
                Row::new(vec![
                    Cell::from(task.gid.clone()),
                    Cell::from(task.status.as_str()).style(status_style),
                    Cell::from(task.progress_string()),
                    Cell::from(total_size_string(task)),
                    Cell::from(task.download_speed_string()),
                    Cell::from(task.upload_speed_string()),
                    Cell::from(task.eta_string()),
                    Cell::from(task.name()),
                ])
            })
            .collect();

        let table = Table::new(
            rows,
            [
                Constraint::Length(16),
                Constraint::Length(9),
                Constraint::Length(8),
                Constraint::Length(11),
                Constraint::Length(13),
                Constraint::Length(13),
                Constraint::Length(8),
                Constraint::Min(10),
            ],
        )
        .header(header_row)
        .block(Block::default().borders(Borders::ALL).title(" Downloads "))
        .row_highlight_style(
            Style::default()
                .bg(Color::Cyan)
                .fg(Color::Black)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

        let mut state = self.table_state.clone();
        if !self.downloads.is_empty() {
            state.select(Some(self.selected));
        }
        frame.render_stateful_widget(table, chunks[1], &mut state);

        let footer = Paragraph::new(
            "q quit  ↑/↓ move  Space pause/resume  u/d priority  Del remove  \
             c purge  P pause/resume all  ? help",
        )
        .style(Style::default().fg(Color::DarkGray));
        frame.render_widget(footer, chunks[2]);

        if self.show_help {
            render_help(frame, area);
        }
        if self.confirm_remove {
            render_confirm(frame, area, self.selected_task());
        }
    }
}

async fn fetch_downloads(
    manager: &TaskManager,
    timeout: Duration,
) -> Result<Vec<DownloadTask>, String> {
    match tokio::time::timeout(timeout, manager.get_downloads()).await {
        Ok(Ok(downloads)) => Ok(downloads),
        Ok(Err(error)) => Err(format!("refresh error: {error}")),
        Err(_) => Err(format!(
            "refresh timed out after {}s (aria2 RPC not responding)",
            timeout.as_secs()
        )),
    }
}

async fn execute_action(manager: &TaskManager, action: Action) -> Result<String, TaskError> {
    match action {
        Action::Pause(gid) => manager.pause(&gid).await.map(|_| "paused".to_string()),
        Action::Resume(gid) => manager.unpause(&gid).await.map(|_| "resumed".to_string()),
        Action::MoveUp(gid) => manager
            .client()
            .change_position(&gid, -1, "POS_CUR")
            .await
            .map(|position| format!("position -> {position}"))
            .map_err(TaskError::from),
        Action::MoveDown(gid) => manager
            .client()
            .change_position(&gid, 1, "POS_CUR")
            .await
            .map(|position| format!("position -> {position}"))
            .map_err(TaskError::from),
        Action::Remove(task) => manager
            .remove_task(&task)
            .await
            .map(|_| "removed".to_string()),
        Action::Purge => manager
            .client()
            .purge_download_result()
            .await
            .map(|ok| format!("purge: {ok}"))
            .map_err(TaskError::from),
        Action::PauseAll => manager
            .client()
            .pause_all()
            .await
            .map(|ok| format!("pause all: {ok}"))
            .map_err(TaskError::from),
        Action::ResumeAll => manager
            .client()
            .unpause_all()
            .await
            .map(|ok| format!("resume all: {ok}"))
            .map_err(TaskError::from),
    }
}

fn total_size_string(task: &DownloadTask) -> String {
    match task.total_length {
        Some(length) if length > 0 => human_readable_bytes(length, " ", ""),
        _ => "-".to_string(),
    }
}

fn status_style(status: DownloadStatus) -> Style {
    match status {
        DownloadStatus::Active => Style::default().fg(Color::Cyan),
        DownloadStatus::Waiting => Style::default()
            .fg(Color::White)
            .add_modifier(Modifier::BOLD),
        DownloadStatus::Paused => Style::default().fg(Color::Yellow),
        DownloadStatus::Error => Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
        DownloadStatus::Complete => Style::default().fg(Color::Green),
        DownloadStatus::Removed | DownloadStatus::Unknown => Style::default().fg(Color::DarkGray),
    }
}

fn render_help(frame: &mut Frame, area: Rect) {
    let popup = centered_rect(68, 60, area);
    let text = "\
q / Esc      quit / close
? / F1       close help
↑/k ↓/j      move selection
Home/End     first / last
PageUp/Down  page
Space        pause / resume
u / F7       move priority up
d / F8       move priority down
Del / F9     remove (asks y/N)
c            purge completed results
P            pause all / resume all

RPC runs in the background: these keys work even when aria2 is not responding.
Not ported yet: add downloads, sort menu, setup, retry, filters.";
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(text).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Help (any key closes) "),
        ),
        popup,
    );
}

fn render_confirm(frame: &mut Frame, area: Rect, task: Option<&DownloadTask>) {
    let popup = centered_rect(60, 20, area);
    let name = task.map(|task| task.name()).unwrap_or_default();
    let text = format!("Remove this task?\n\n{name}\n\n[y] yes   [n] no");
    frame.render_widget(Clear, popup);
    frame.render_widget(
        Paragraph::new(text).block(
            Block::default()
                .borders(Borders::ALL)
                .title(" Confirm remove "),
        ),
        popup,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, area: Rect) -> Rect {
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(area);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(vertical[1])[1]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_colors_are_mapped() {
        assert_eq!(status_style(DownloadStatus::Active).fg, Some(Color::Cyan));
        assert_eq!(status_style(DownloadStatus::Error).fg, Some(Color::Red));
        assert_eq!(
            status_style(DownloadStatus::Complete).fg,
            Some(Color::Green)
        );
    }

    #[test]
    fn centered_rect_stays_inside_area() {
        let area = Rect::new(0, 0, 80, 24);
        let popup = centered_rect(60, 50, area);
        assert!(popup.width <= area.width);
        assert!(popup.height <= area.height);
    }

    #[test]
    fn renders_download_table() {
        use ratatui::backend::TestBackend;

        let task: DownloadTask = serde_json::from_value(serde_json::json!({
            "gid": "gid-1",
            "status": "active",
            "totalLength": "1000",
            "completedLength": "500",
            "downloadSpeed": "100",
            "uploadSpeed": "0",
            "dir": "/downloads",
            "files": [{"index": "1", "path": "/downloads/file.bin", "length": "1000", "selected": "true"}]
        }))
        .unwrap();
        let app = App {
            downloads: vec![task],
            ..Default::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let buffer = terminal.backend().buffer();
        let rendered: String = buffer.content().iter().map(|cell| cell.symbol()).collect();
        assert!(rendered.contains("gid-1"));
        assert!(rendered.contains("50.00%"));
    }

    #[test]
    fn quit_key_works_while_refresh_is_pending() {
        use crossterm::event::KeyModifiers;

        let mut app = App {
            refreshing: true,
            ..Default::default()
        };
        app.handle_key(KeyEvent::new(KeyCode::Char('q'), KeyModifiers::NONE));
        assert!(app.should_quit);
    }

    #[test]
    fn header_shows_background_refresh_state() {
        use ratatui::backend::TestBackend;

        let app = App {
            refreshing: true,
            ..Default::default()
        };
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).unwrap();
        terminal.draw(|frame| app.render(frame)).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect();
        assert!(rendered.contains("refreshing"));
    }

    #[tokio::test]
    async fn refresh_times_out_when_server_does_not_respond() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            if let Ok((_stream, _)) = listener.accept() {
                std::thread::sleep(Duration::from_millis(500));
            }
        });

        let manager = TaskManager::new(Aria2RpcClient::new(
            format!("http://{addr}/jsonrpc"),
            String::new(),
        ));
        let started = Instant::now();
        let result = fetch_downloads(&manager, Duration::from_millis(100)).await;

        assert!(result.is_err());
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
