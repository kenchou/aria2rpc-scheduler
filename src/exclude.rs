//! `.cleanup-patterns.yml` 的 `remove` 排除表。
//!
//! 对齐 Python 端 `build_exclude_list` / `match_remove_pattern`：
//! - 以 `/` 开头的行是正则（忽略大小写）；
//! - 其余行是 fnmatch 通配符（对转小写的路径做大小写敏感匹配）。
//!
//! 相对 Python 版多一步：同一条规则会分别匹配 torrent 内的相对路径
//! （`dir/file.png`）和文件名（`file.png`）。这份配置与 `file-clean`
//! 共用，而 `file-clean` 是对文件名做匹配的，所以 `test_001.png`、
//! `/^test_001\.(txt|png)$` 这类“只写文件名”的规则在只匹配完整路径时
//! 永远命中不了子目录里的文件。

use fancy_regex::Regex;
use std::path::{Path, PathBuf};

/// Python 端 `DEFAULT_TORRENT_EXCLUDE_LIST_FILE`。
pub const DEFAULT_EXCLUDE_FILE: &str = ".cleanup-patterns.yml";

/// 一条排除规则。
#[derive(Debug, Clone)]
pub struct ExcludePattern {
    /// 用于调试输出的原始模式（正则去掉前导 `/`）。
    pub pattern: String,
    matcher: Matcher,
}

#[derive(Debug, Clone)]
enum Matcher {
    Regex(Regex),
    Glob(Regex),
}

impl ExcludePattern {
    /// 解析一行排除规则。
    pub fn parse(line: &str) -> Result<Self, String> {
        if let Some(regex_source) = line.strip_prefix('/') {
            let regex = Regex::new(&format!("(?i:{regex_source})"))
                .map_err(|error| format!("invalid exclude regex {regex_source:?}: {error}"))?;
            return Ok(Self {
                pattern: regex_source.to_string(),
                matcher: Matcher::Regex(regex),
            });
        }

        // Python 端只把待匹配路径转小写，模式本身保持原样。
        let translated = glob_to_regex(line);
        let regex = Regex::new(&translated)
            .map_err(|error| format!("invalid exclude glob {line:?}: {error}"))?;
        Ok(Self {
            pattern: line.to_string(),
            matcher: Matcher::Glob(regex),
        })
    }

    /// 判断路径是否命中该规则。
    ///
    /// 规则同时尝试完整相对路径和文件名（最后一段），任一命中即视为排除：
    /// 配置里既有 `sub/*` 这样的整路径规则，也有 `test_001.png` 这样的纯文件名规则。
    pub fn matches(&self, path: &str) -> bool {
        let basename = path.rsplit('/').next().unwrap_or(path);

        match &self.matcher {
            Matcher::Regex(regex) => {
                regex.is_match(path).unwrap_or(false)
                    || (basename != path && regex.is_match(basename).unwrap_or(false))
            }
            Matcher::Glob(regex) => {
                let lowered_path = path.to_lowercase();
                if regex.is_match(&lowered_path).unwrap_or(false) {
                    return true;
                }
                let lowered_basename = basename.to_lowercase();
                lowered_basename != lowered_path
                    && regex.is_match(&lowered_basename).unwrap_or(false)
            }
        }
    }
}

/// 读取 YAML 中的 `remove` 块并编译为规则列表。
///
/// 文件不存在时返回空列表（与 Python 的 `if not filename` 分支一致；
/// 但显式传入不存在的文件会返回错误，与 Python 打开失败一致）。
pub fn build_exclude_list(path: Option<&Path>) -> Result<Vec<ExcludePattern>, String> {
    let Some(path) = path else {
        return Ok(Vec::new());
    };

    let content = std::fs::read_to_string(path)
        .map_err(|error| format!("read exclude file {}: {error}", path.display()))?;
    let document: serde_yaml::Value = serde_yaml::from_str(&content)
        .map_err(|error| format!("parse exclude file {}: {error}", path.display()))?;

    let remove = match &document {
        serde_yaml::Value::Mapping(mapping) => mapping
            .get(serde_yaml::Value::String("remove".to_string()))
            .and_then(serde_yaml::Value::as_str),
        _ => None,
    }
    .ok_or_else(|| format!("exclude file {} has no `remove` block", path.display()))?;

    let mut patterns = Vec::new();
    for raw_line in remove.lines() {
        // 与 file-clean 一致：去掉首尾空白；`#` 开头是注释。
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        patterns.push(ExcludePattern::parse(line)?);
    }
    Ok(patterns)
}

/// 按 Python `add` 的顺序猜测排除表位置：
/// `[download_dir, download_dir 的绝对父链..., home, home/.aria2, exe_dir, exe_dir/.aria2]`。
pub fn guess_exclude_path(file: Option<&str>, download_dir: Option<&Path>) -> Option<PathBuf> {
    let file = file.unwrap_or(DEFAULT_EXCLUDE_FILE);
    crate::config::guess_path(Some(file), &exclude_bases(download_dir))
}

/// 排除表的搜索目录列表（按查找顺序），供 `-v` 调试输出。
pub fn exclude_bases(download_dir: Option<&Path>) -> Vec<PathBuf> {
    let mut bases = Vec::new();

    if let Some(dir) = download_dir {
        bases.push(dir.to_path_buf());
        let absolute = if dir.is_absolute() {
            dir.to_path_buf()
        } else {
            std::env::current_dir()
                .map(|cwd| cwd.join(dir))
                .unwrap_or_else(|_| dir.to_path_buf())
        };
        for parent in absolute.ancestors().skip(1) {
            bases.push(parent.to_path_buf());
        }
    }

    if let Some(home) = crate::config::home_dir() {
        bases.push(home.clone());
        bases.push(home.join(".aria2"));
    }

    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        bases.push(exe_dir.clone());
        bases.push(exe_dir.join(".aria2"));
    }

    bases
}

/// fnmatch 通配符转正则（输入已转小写）。
fn glob_to_regex(glob: &str) -> String {
    let mut output = String::from("^");
    let chars: Vec<char> = glob.chars().collect();
    let mut index = 0;

    while index < chars.len() {
        match chars[index] {
            '*' => output.push_str(".*"),
            '?' => output.push('.'),
            '[' => {
                let mut cursor = index + 1;
                let mut class = String::from("[");
                if cursor < chars.len() && chars[cursor] == '!' {
                    class.push('^');
                    cursor += 1;
                }
                let start = cursor;
                while cursor < chars.len() && chars[cursor] != ']' {
                    if chars[cursor] == '\\' {
                        class.push_str("\\\\");
                    } else {
                        class.push(chars[cursor]);
                    }
                    cursor += 1;
                }
                if cursor < chars.len() && cursor > start {
                    class.push(']');
                    output.push_str(&class);
                    index = cursor;
                } else {
                    output.push_str("\\[");
                }
            }
            character => output.push_str(&escape_regex_char(character)),
        }
        index += 1;
    }

    output.push('$');
    output
}

fn escape_regex_char(character: char) -> String {
    if "\\.^$|()[]{}*+?".contains(character) {
        format!("\\{character}")
    } else {
        character.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn regex_patterns_are_case_insensitive() {
        let pattern = ExcludePattern::parse(r"/\.txt$").unwrap();
        assert!(pattern.matches("/tmp/README.TXT"));
        assert!(!pattern.matches("/tmp/README.bin"));
    }

    #[test]
    fn glob_patterns_match_lowercased_paths() {
        let pattern = ExcludePattern::parse("*.appimage").unwrap();
        assert!(pattern.matches("dir/foo.AppImage"));
        assert!(!pattern.matches("dir/foo.iso"));
    }

    #[test]
    fn basename_only_patterns_match_files_in_subdirs() {
        let glob = ExcludePattern::parse("test_001.png").unwrap();
        assert!(glob.matches("case_001/test_001.png"));
        assert!(!glob.matches("case_001/test_001.txt"));

        let regex = ExcludePattern::parse(r"/^test_001\.(txt|png)$").unwrap();
        assert!(regex.matches("case_001/test_001.txt"));
        assert!(regex.matches("case_001/test_001.png"));
        assert!(!regex.matches("case_001/test_001.url"));
    }

    #[test]
    fn full_path_patterns_still_match() {
        let pattern = ExcludePattern::parse("sub/*").unwrap();
        assert!(pattern.matches("sub/b.txt"));
        assert!(!pattern.matches("other/b.txt"));

        let regex = ExcludePattern::parse(r"/^test_002").unwrap();
        assert!(regex.matches("test_002/a.txt"));
        assert!(!regex.matches("a.txt"));
    }

    #[test]
    fn comments_and_blank_lines_are_skipped() {
        let dir = std::env::temp_dir().join(format!(
            "aria2-exclude-comment-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".cleanup-patterns.yml");
        std::fs::write(
            &path,
            "remove: |\n  # --- 注释 ---\n\n  *.tmp   \n    # 缩进更深的注释\n",
        )
        .unwrap();

        let patterns = build_exclude_list(Some(&path)).unwrap();
        assert_eq!(patterns.len(), 1);
        assert_eq!(patterns[0].pattern, "*.tmp");
        assert!(patterns[0].matches("a/a.tmp"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn glob_character_classes() {
        let pattern = ExcludePattern::parse("file[0-9].tmp").unwrap();
        assert!(pattern.matches("file7.tmp"));
        assert!(!pattern.matches("filex.tmp"));
    }

    #[test]
    fn builds_from_yaml_remove_block() {
        let dir = std::env::temp_dir().join(format!(
            "aria2-exclude-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(".cleanup-patterns.yml");
        std::fs::write(&path, "remove: |\n  *.tmp\n  /\\.bak$\n").unwrap();

        let patterns = build_exclude_list(Some(&path)).unwrap();
        assert_eq!(patterns.len(), 2);
        assert!(patterns[0].matches("a.tmp"));
        assert!(patterns[1].matches("a.BAK"));

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn missing_file_is_empty_list_only_when_not_given() {
        assert!(build_exclude_list(None).unwrap().is_empty());
        assert!(build_exclude_list(Some(Path::new("/nonexistent/exclude.yml"))).is_err());
    }
}
