//! 本地化模块
//! 提供多语言支持功能

use std::collections::HashMap;
use locale_config::Locale;

/// 支持的语言类型
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Language {
    English,
    Chinese,
}

impl Language {
    /// 从字符串解析语言
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "en" | "english" => Some(Language::English),
            "zh" | "chinese" | "中文" => Some(Language::Chinese),
            _ => None,
        }
    }

    /// 获取语言的字符串表示
    pub fn as_str(&self) -> &'static str {
        match self {
            Language::English => "en",
            Language::Chinese => "zh",
        }
    }
}

/// 获取系统默认语言
pub fn get_system_language() -> Language {
    let locale = Locale::current();
    let locale_str = locale.to_string();
    
    if locale_str.starts_with("zh") {
        Language::Chinese
    } else {
        Language::English
    }
}

// 英语文本
const ENGLISH_TEXTS: &[(&str, &str)] = &[
    // CLI 相关消息
    ("cli_add_description", "Add download task to Aria2 (added to front of queue)"),
    ("cli_list_description", "List all download tasks"),
    ("cli_pause_description", "Pause specified task"),
    ("cli_resume_description", "Resume paused task"),
    ("cli_move_description", "Move task to specified position"),
    ("cli_daemon_description", "Start scheduler daemon"),
    
    // 输出消息
    ("task_added", "Task added, GID: "),
    ("task_list_header", "Download task list (total: "),
    ("daemon_started", "Scheduler daemon started, check interval: "),
    ("minutes", " minutes"),
    ("tasks_found", " tasks found"),
    ("tasks_to_reschedule", " tasks to reschedule"),
    ("task_paused", " task paused"),
    ("task_resumed", " task resumed"),
    ("task_moved_to_position", " task moved to position "),
    ("status_active", "Active"),
    ("status_waiting", "Waiting"),
    ("status_paused", "Paused"),
    ("status_error", "Error"),
    ("status_complete", "Complete"),
    ("status_removed", "Removed"),
    ("status", "Status"),
    ("task", "task"),
    
    // 更多英语消息...
    ("app_starting", "Aria2 Overseer starting"),
    ("loading_config", "Loading config from"),
    ("using_default_config", "using default config"),
    ("config_validation_failed", "Config validation failed:"),
    ("adding_task", "Adding download task:"),
    ("task_added_successfully", "Task added successfully"),
    ("listing_tasks", "Listing all tasks"),
    ("pausing_task", "Pausing task:"),
    ("resuming_task", "Resuming task:"),
    ("moving_task", "Moving task"),
    ("to_position", "to position"),
    ("starting_daemon", "Starting scheduler daemon"),
    ("error_starting_daemon", "Error starting daemon:"),
    ("app_completed", "Aria2 Overseer completed"),
    
    // 错误消息
    ("error_loading_config", "Error loading config: "),
    ("error_saving_state", "Error saving scheduler state: "),
    ("error_adding_task", "Error adding task: "),
    ("error_listing_tasks", "Error listing tasks: "),
    ("error_pausing_task", "Error pausing task: "),
    ("error_resuming_task", "Error resuming task: "),
    ("error_moving_task", "Error moving task: "),
];

// 中文文本
const CHINESE_TEXTS: &[(&str, &str)] = &[
    // CLI 相关消息
    ("cli_add_description", "添加下载任务到Aria2（添加到队列前端）"),
    ("cli_list_description", "列出所有下载任务"),
    ("cli_pause_description", "暂停指定任务"),
    ("cli_resume_description", "恢复暂停的任务"),
    ("cli_move_description", "移动任务到指定位置"),
    ("cli_daemon_description", "启动调度守护进程"),
    
    // 输出消息
    ("task_added", "任务已添加，GID: "),
    ("task_list_header", "下载任务列表 (总数: "),
    ("daemon_started", "调度守护进程已启动，检查间隔: "),
    ("minutes", " 分钟"),
    ("tasks_found", " 个任务"),
    ("tasks_to_reschedule", " 个任务需要重新调度"),
    ("task_paused", " 任务已暂停"),
    ("task_resumed", " 任务已恢复"),
    ("task_moved_to_position", " 任务已移动到位置 "),
    ("status_active", "活跃"),
    ("status_waiting", "等待"),
    ("status_paused", "暂停"),
    ("status_error", "错误"),
    ("status_complete", "完成"),
    ("status_removed", "已移除"),
    ("status", "状态"),
    ("task", "任务"),
    
    // 更多中文消息...
    ("app_starting", "Aria2 Overseer 启动"),
    ("loading_config", "从配置加载"),
    ("using_default_config", "使用默认配置"),
    ("config_validation_failed", "配置验证失败:"),
    ("adding_task", "添加下载任务:"),
    ("task_added_successfully", "任务添加成功"),
    ("listing_tasks", "列出所有任务"),
    ("pausing_task", "暂停任务:"),
    ("resuming_task", "恢复任务:"),
    ("moving_task", "移动任务"),
    ("to_position", "到位置"),
    ("starting_daemon", "启动调度守护进程"),
    ("error_starting_daemon", "启动守护进程错误:"),
    ("app_completed", "Aria2 Overseer 完成"),
    
    // 错误消息
    ("error_loading_config", "加载配置错误: "),
    ("error_saving_state", "保存调度器状态错误: "),
    ("error_adding_task", "添加任务错误: "),
    ("error_listing_tasks", "列出任务错误: "),
    ("error_pausing_task", "暂停任务错误: "),
    ("error_resuming_task", "恢复任务错误: "),
    ("error_moving_task", "移动任务错误: "),
];

/// 消息字典
#[derive(Debug, Clone)]
pub struct MessageCatalog {
    /// 存储本地化的消息
    messages: HashMap<String, String>,
}

impl MessageCatalog {
    /// 创建英语消息目录
    pub fn english() -> Self {
        let mut messages = HashMap::new();
        
        for &(key, value) in ENGLISH_TEXTS {
            messages.insert(key.to_string(), value.to_string());
        }

        Self { messages }
    }

    /// 创建中文消息目录
    pub fn chinese() -> Self {
        let mut messages = HashMap::new();
        
        for &(key, value) in CHINESE_TEXTS {
            messages.insert(key.to_string(), value.to_string());
        }

        Self { messages }
    }

    /// 获取本地化消息
    pub fn get<'a>(&'a self, key: &'a str) -> &'a str {
        if let Some(message) = self.messages.get(key) {
            message.as_str()
        } else {
            // 返回一个内部字符串，而不是外部传入的key
            static UNKNOWN_KEY: &str = "Unknown key";
            UNKNOWN_KEY
        }
    }
}

/// 本地化管理器
#[derive(Debug, Clone)]
pub struct I18nManager {
    /// 当前语言
    pub language: Language,
    /// 消息目录
    pub catalog: MessageCatalog,
}

impl I18nManager {
    /// 创建新的本地化管理器
    pub fn new(language: Language) -> Self {
        let catalog = match language {
            Language::English => MessageCatalog::english(),
            Language::Chinese => MessageCatalog::chinese(),
        };

        Self { language, catalog }
    }

    /// 根据系统语言创建本地化管理器
    pub fn with_system_language() -> Self {
        let language = get_system_language();
        Self::new(language)
    }

    /// 获取本地化消息
    pub fn t<'a>(&'a self, key: &'a str) -> &'a str {
        self.catalog.get(key)
    }

    /// 切换语言
    pub fn set_language(&mut self, language: Language) {
        if self.language != language {
            self.language = language.clone();
            self.catalog = match language {
                Language::English => MessageCatalog::english(),
                Language::Chinese => MessageCatalog::chinese(),
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_language_parsing() {
        assert_eq!(Language::from_str("en"), Some(Language::English));
        assert_eq!(Language::from_str("english"), Some(Language::English));
        assert_eq!(Language::from_str("zh"), Some(Language::Chinese));
        assert_eq!(Language::from_str("chinese"), Some(Language::Chinese));
        assert_eq!(Language::from_str("中文"), Some(Language::Chinese));
        assert_eq!(Language::from_str("fr"), None);
    }

    #[test]
    fn test_language_strings() {
        assert_eq!(Language::English.as_str(), "en");
        assert_eq!(Language::Chinese.as_str(), "zh");
    }

    #[test]
    fn test_message_catalogs() {
        let en_catalog = MessageCatalog::english();
        let zh_catalog = MessageCatalog::chinese();
        
        assert!(en_catalog.get("cli_add_description").contains("Add"));
        assert!(zh_catalog.get("cli_add_description").contains("添加"));
    }

    #[test]
    fn test_i18n_manager() {
        let mut manager = I18nManager::new(Language::English);
        
        assert_eq!(manager.language, Language::English);
        assert!(manager.t("cli_add_description").contains("Add"));
        
        manager.set_language(Language::Chinese);
        assert_eq!(manager.language, Language::Chinese);
        assert!(manager.t("cli_add_description").contains("添加"));
    }
}