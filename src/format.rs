//! 输出格式化工具。
//!
//! 尽量与 Python 端 `aria2p` / `aria2rpc-cli.py` 的显示格式保持一致，
//! 这样两个实现产生的命令行输出可以直接对照。

use std::io::IsTerminal;

/// 终端颜色（对应 click 的 `fg=` 取值）。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Color {
    Green,
    Red,
    Yellow,
    Cyan,
    BrightBlack,
}

impl Color {
    fn code(self) -> &'static str {
        match self {
            Color::Green => "32",
            Color::Red => "31",
            Color::Yellow => "33",
            Color::Cyan => "36",
            Color::BrightBlack => "90",
        }
    }
}

/// 仅在 stdout 是终端时添加 ANSI 颜色，管道重定向时保持纯文本。
pub fn style(text: &str, color: Color) -> String {
    if std::io::stdout().is_terminal() {
        format!("\x1b[{}m{}\x1b[0m", color.code(), text)
    } else {
        text.to_string()
    }
}

/// `aria2p._internal.utils._human_readable_bytes` 的等价实现。
///
/// 注意阈值是 `> 1000`，但换算除数是 1024 —— 与 Python 完全一致。
pub fn human_readable_bytes(value: u64, delimiter: &str, postfix: &str) -> String {
    let mut value = value as f64;
    let mut unit = "B";
    for next in ["KiB", "MiB", "GiB", "TiB", "PiB", "EiB", "ZiB", "YiB"] {
        if value > 1000.0 {
            value /= 1024.0;
            unit = next;
        } else {
            break;
        }
    }
    format!("{value:.2}{delimiter}{unit}{postfix}")
}

/// 下载/上传速度显示，例如 `1.00 KiB/s`。
pub fn human_readable_speed(value: u64) -> String {
    human_readable_bytes(value, " ", "/s")
}

/// `aria2p._internal.utils._human_readable_timedelta` 的等价实现。
pub fn human_readable_timedelta(mut seconds: u64) -> String {
    let mut pieces = Vec::new();

    let days = seconds / 86_400;
    if days > 0 {
        pieces.push(format!("{days}d"));
        seconds -= days * 86_400;
    }

    if seconds >= 3_600 {
        let hours = seconds / 3_600;
        pieces.push(format!("{hours}h"));
        seconds -= hours * 3_600;
    }

    if seconds >= 60 {
        let minutes = seconds / 60;
        pieces.push(format!("{minutes}m"));
        seconds -= minutes * 60;
    }

    if seconds > 0 || pieces.is_empty() {
        pieces.push(format!("{seconds}s"));
    }

    pieces.concat()
}

/// `aria2rpc-cli.py:convert_bytes` 的等价实现（用于 add 的 torrent 体积估计）。
pub fn convert_bytes(mut num: f64) -> String {
    for unit in ["bytes", "KB", "MB", "GB", "TB"] {
        if num < 1024.0 {
            return format!("{num:3.1} {unit}");
        }
        num /= 1024.0;
    }
    // Python 版在这里会落空返回 None；超大值按 TB 显示更合理。
    format!("{num:3.1} TB")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn human_bytes_matches_python_thresholds() {
        assert_eq!(human_readable_speed(0), "0.00 B/s");
        assert_eq!(human_readable_speed(1000), "1000.00 B/s");
        assert_eq!(human_readable_speed(1001), "0.98 KiB/s");
        assert_eq!(human_readable_speed(1024), "1.00 KiB/s");
        assert_eq!(human_readable_speed(1024 * 1024), "1.00 MiB/s");
        assert_eq!(human_readable_speed(1536), "1.50 KiB/s");
    }

    #[test]
    fn timedelta_matches_python() {
        assert_eq!(human_readable_timedelta(0), "0s");
        assert_eq!(human_readable_timedelta(45), "45s");
        assert_eq!(human_readable_timedelta(60), "1m");
        assert_eq!(human_readable_timedelta(61), "1m1s");
        assert_eq!(human_readable_timedelta(3661), "1h1m1s");
        assert_eq!(human_readable_timedelta(90_061), "1d1h1m1s");
    }

    #[test]
    fn convert_bytes_matches_python() {
        assert_eq!(convert_bytes(0.0), "0.0 bytes");
        assert_eq!(convert_bytes(512.0), "512.0 bytes");
        assert_eq!(convert_bytes(1024.0), "1.0 KB");
        assert_eq!(convert_bytes(1024.0 * 1024.0), "1.0 MB");
        assert_eq!(convert_bytes(12.34 * 1024.0), "12.3 KB");
    }
}
