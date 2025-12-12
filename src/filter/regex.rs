//! 正则过滤器
//!
//! 使用正则表达式过滤日志事件。
//!
//! # 概述
//!
//! `RegexFilter` 使用正则表达式匹配日志消息内容，支持接受匹配或拒绝匹配两种模式。
//!
//! # 示例
//!
//! ```rust
//! use log4r::filter::{Filter, FilterResult};
//! use log4r::filter::regex::RegexFilter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建一个匹配包含 "error" 的消息的过滤器（接受匹配）
//! let filter = RegexFilter::new(r"(?i)error").unwrap();
//!
//! let event = LogEvent::new(Level::Info, "test", "An error occurred");
//! assert_eq!(filter.filter(&event), FilterResult::Accept);
//!
//! let event = LogEvent::new(Level::Info, "test", "All is well");
//! assert_eq!(filter.filter(&event), FilterResult::Neutral);
//!
//! // 创建一个拒绝包含敏感信息的过滤器
//! let filter = RegexFilter::reject(r"password|secret|token").unwrap();
//!
//! let event = LogEvent::new(Level::Info, "test", "User password changed");
//! assert_eq!(filter.filter(&event), FilterResult::Reject);
//! ```

use regex::Regex;

use crate::event::LogEvent;
use crate::filter::{Filter, FilterResult};

/// 正则过滤器匹配模式
///
/// 定义当正则表达式匹配时的行为。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MatchMode {
    /// 匹配时接受（默认）
    ///
    /// - 正则匹配: 返回 `Accept`
    /// - 正则不匹配: 返回 `Neutral`
    #[default]
    AcceptOnMatch,
    /// 匹配时拒绝
    ///
    /// - 正则匹配: 返回 `Reject`
    /// - 正则不匹配: 返回 `Neutral`
    RejectOnMatch,
}

impl std::fmt::Display for MatchMode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MatchMode::AcceptOnMatch => write!(f, "AcceptOnMatch"),
            MatchMode::RejectOnMatch => write!(f, "RejectOnMatch"),
        }
    }
}

/// 正则过滤器匹配目标
///
/// 定义正则表达式匹配的目标字段。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum MatchTarget {
    /// 匹配消息内容（默认）
    #[default]
    Message,
    /// 匹配目标模块
    Target,
    /// 匹配消息和目标模块
    Both,
}

impl std::fmt::Display for MatchTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            MatchTarget::Message => write!(f, "Message"),
            MatchTarget::Target => write!(f, "Target"),
            MatchTarget::Both => write!(f, "Both"),
        }
    }
}

/// 正则过滤器错误
#[derive(Debug, Clone)]
pub struct RegexFilterError {
    /// 错误消息
    pub message: String,
}

impl std::fmt::Display for RegexFilterError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "RegexFilterError: {}", self.message)
    }
}

impl std::error::Error for RegexFilterError {}

impl From<regex::Error> for RegexFilterError {
    fn from(err: regex::Error) -> Self {
        Self {
            message: format!("Invalid regex pattern: {}", err),
        }
    }
}

/// 正则过滤器
///
/// 使用正则表达式匹配日志事件的消息内容或目标模块。
///
/// # 过滤规则
///
/// 根据 `MatchMode` 配置：
/// - `AcceptOnMatch`: 匹配时返回 `Accept`，不匹配时返回 `Neutral`
/// - `RejectOnMatch`: 匹配时返回 `Reject`，不匹配时返回 `Neutral`
///
/// # 线程安全
///
/// `RegexFilter` 是 `Send + Sync` 的，可以安全地在多线程环境中使用。
/// `Regex` 类型本身是线程安全的。
#[derive(Debug, Clone)]
pub struct RegexFilter {
    /// 编译后的正则表达式
    regex: Regex,
    /// 原始模式字符串（用于显示和调试）
    pattern: String,
    /// 匹配模式
    mode: MatchMode,
    /// 匹配目标
    target: MatchTarget,
    /// 过滤器名称
    name: String,
}

impl RegexFilter {
    /// 创建一个新的正则过滤器（接受匹配模式）
    ///
    /// # 参数
    ///
    /// * `pattern` - 正则表达式模式
    ///
    /// # 返回值
    ///
    /// 成功返回 `RegexFilter`，失败返回 `RegexFilterError`。
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::filter::regex::RegexFilter;
    ///
    /// // 匹配包含 "error" 的消息（不区分大小写）
    /// let filter = RegexFilter::new(r"(?i)error").unwrap();
    ///
    /// // 匹配以 "DEBUG:" 开头的消息
    /// let filter = RegexFilter::new(r"^DEBUG:").unwrap();
    /// ```
    pub fn new(pattern: &str) -> Result<Self, RegexFilterError> {
        let regex = Regex::new(pattern)?;
        Ok(Self {
            regex,
            pattern: pattern.to_string(),
            mode: MatchMode::AcceptOnMatch,
            target: MatchTarget::Message,
            name: "regex_filter".to_string(),
        })
    }

    /// 创建一个拒绝匹配的正则过滤器
    ///
    /// # 参数
    ///
    /// * `pattern` - 正则表达式模式
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::filter::regex::RegexFilter;
    ///
    /// // 拒绝包含敏感信息的日志
    /// let filter = RegexFilter::reject(r"password|secret|token").unwrap();
    /// ```
    pub fn reject(pattern: &str) -> Result<Self, RegexFilterError> {
        let mut filter = Self::new(pattern)?;
        filter.mode = MatchMode::RejectOnMatch;
        Ok(filter)
    }

    /// 设置匹配模式（链式调用）
    pub fn with_mode(mut self, mode: MatchMode) -> Self {
        self.mode = mode;
        self
    }

    /// 设置匹配目标（链式调用）
    pub fn with_target(mut self, target: MatchTarget) -> Self {
        self.target = target;
        self
    }

    /// 设置过滤器名称（链式调用）
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 获取正则表达式模式
    #[inline]
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// 获取匹配模式
    #[inline]
    pub fn mode(&self) -> MatchMode {
        self.mode
    }

    /// 获取匹配目标
    #[inline]
    pub fn match_target(&self) -> MatchTarget {
        self.target
    }

    /// 设置匹配模式
    pub fn set_mode(&mut self, mode: MatchMode) {
        self.mode = mode;
    }

    /// 设置匹配目标
    pub fn set_target(&mut self, target: MatchTarget) {
        self.target = target;
    }

    /// 检查给定文本是否匹配正则表达式
    #[inline]
    pub fn is_match(&self, text: &str) -> bool {
        self.regex.is_match(text)
    }

    /// 检查日志事件是否匹配
    fn matches_event(&self, event: &LogEvent) -> bool {
        match self.target {
            MatchTarget::Message => self.regex.is_match(&event.message),
            MatchTarget::Target => self.regex.is_match(&event.target),
            MatchTarget::Both => {
                self.regex.is_match(&event.message) || self.regex.is_match(&event.target)
            }
        }
    }
}

impl Filter for RegexFilter {
    /// 根据正则表达式匹配过滤事件
    ///
    /// # 过滤规则
    ///
    /// - `AcceptOnMatch` 模式：匹配返回 `Accept`，不匹配返回 `Neutral`
    /// - `RejectOnMatch` 模式：匹配返回 `Reject`，不匹配返回 `Neutral`
    fn filter(&self, event: &LogEvent) -> FilterResult {
        let matched = self.matches_event(event);

        match (matched, self.mode) {
            (true, MatchMode::AcceptOnMatch) => FilterResult::Accept,
            (true, MatchMode::RejectOnMatch) => FilterResult::Reject,
            (false, _) => FilterResult::Neutral,
        }
    }

    fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Display for RegexFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "RegexFilter(pattern=\"{}\", mode={}, target={})",
            self.pattern, self.mode, self.target
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    // 辅助函数：创建测试事件
    fn create_event(target: &str, message: &str) -> LogEvent {
        LogEvent::new(Level::Info, target, message)
    }

    #[test]
    fn test_regex_filter_new() {
        let filter = RegexFilter::new(r"error").unwrap();
        assert_eq!(filter.pattern(), "error");
        assert_eq!(filter.mode(), MatchMode::AcceptOnMatch);
        assert_eq!(filter.match_target(), MatchTarget::Message);
        assert_eq!(filter.name(), "regex_filter");
    }

    #[test]
    fn test_regex_filter_invalid_pattern() {
        let result = RegexFilter::new(r"[invalid");
        assert!(result.is_err());
        let err = result.unwrap_err();
        assert!(err.message.contains("Invalid regex pattern"));
    }

    #[test]
    fn test_regex_filter_reject() {
        let filter = RegexFilter::reject(r"password").unwrap();
        assert_eq!(filter.mode(), MatchMode::RejectOnMatch);
    }

    #[test]
    fn test_regex_filter_with_mode() {
        let filter = RegexFilter::new(r"test")
            .unwrap()
            .with_mode(MatchMode::RejectOnMatch);
        assert_eq!(filter.mode(), MatchMode::RejectOnMatch);
    }

    #[test]
    fn test_regex_filter_with_target() {
        let filter = RegexFilter::new(r"test")
            .unwrap()
            .with_target(MatchTarget::Target);
        assert_eq!(filter.match_target(), MatchTarget::Target);
    }

    #[test]
    fn test_regex_filter_with_name() {
        let filter = RegexFilter::new(r"test")
            .unwrap()
            .with_name("my_regex_filter");
        assert_eq!(filter.name(), "my_regex_filter");
    }

    #[test]
    fn test_regex_filter_set_mode() {
        let mut filter = RegexFilter::new(r"test").unwrap();
        filter.set_mode(MatchMode::RejectOnMatch);
        assert_eq!(filter.mode(), MatchMode::RejectOnMatch);
    }

    #[test]
    fn test_regex_filter_set_target() {
        let mut filter = RegexFilter::new(r"test").unwrap();
        filter.set_target(MatchTarget::Both);
        assert_eq!(filter.match_target(), MatchTarget::Both);
    }

    #[test]
    fn test_regex_filter_is_match() {
        let filter = RegexFilter::new(r"error").unwrap();
        assert!(filter.is_match("An error occurred"));
        assert!(!filter.is_match("All is well"));
    }

    #[test]
    fn test_regex_filter_accept_on_match() {
        let filter = RegexFilter::new(r"error").unwrap();

        // 匹配时返回 Accept
        let event = create_event("test", "An error occurred");
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 不匹配时返回 Neutral
        let event = create_event("test", "All is well");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_regex_filter_reject_on_match() {
        let filter = RegexFilter::reject(r"password").unwrap();

        // 匹配时返回 Reject
        let event = create_event("test", "User password changed");
        assert_eq!(filter.filter(&event), FilterResult::Reject);

        // 不匹配时返回 Neutral
        let event = create_event("test", "User logged in");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_regex_filter_case_insensitive() {
        let filter = RegexFilter::new(r"(?i)error").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "ERROR occurred")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "Error occurred")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "error occurred")),
            FilterResult::Accept
        );
    }

    #[test]
    fn test_regex_filter_target_message() {
        let filter = RegexFilter::new(r"error")
            .unwrap()
            .with_target(MatchTarget::Message);

        // 消息匹配
        let event = create_event("my_app::core", "An error occurred");
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 目标匹配但消息不匹配
        let event = create_event("error_handler", "Processing request");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_regex_filter_target_target() {
        let filter = RegexFilter::new(r"error")
            .unwrap()
            .with_target(MatchTarget::Target);

        // 目标匹配
        let event = create_event("error_handler", "Processing request");
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 消息匹配但目标不匹配
        let event = create_event("my_app::core", "An error occurred");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_regex_filter_target_both() {
        let filter = RegexFilter::new(r"error")
            .unwrap()
            .with_target(MatchTarget::Both);

        // 消息匹配
        let event = create_event("my_app::core", "An error occurred");
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 目标匹配
        let event = create_event("error_handler", "Processing request");
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 都不匹配
        let event = create_event("my_app::core", "All is well");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_regex_filter_complex_pattern() {
        // 匹配 IP 地址
        let filter = RegexFilter::new(r"\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3}").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "Connection from 192.168.1.100")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "Connection from localhost")),
            FilterResult::Neutral
        );
    }

    #[test]
    fn test_regex_filter_multiple_patterns() {
        // 使用 OR 模式匹配多个关键词（不区分大小写）
        let filter = RegexFilter::new(r"(?i)(error|warning|critical)").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "An error occurred")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "Warning: low memory")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "Critical failure")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "All is well")),
            FilterResult::Neutral
        );
    }

    #[test]
    fn test_regex_filter_sensitive_data() {
        // 拒绝包含敏感信息的日志
        let filter = RegexFilter::reject(r"(?i)(password|secret|token|api[_-]?key)").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "User password: 123456")),
            FilterResult::Reject
        );
        assert_eq!(
            filter.filter(&create_event("test", "API_KEY=abc123")),
            FilterResult::Reject
        );
        assert_eq!(
            filter.filter(&create_event("test", "User logged in")),
            FilterResult::Neutral
        );
    }

    #[test]
    fn test_regex_filter_display() {
        let filter = RegexFilter::new(r"error")
            .unwrap()
            .with_mode(MatchMode::RejectOnMatch)
            .with_target(MatchTarget::Both);

        let display = format!("{}", filter);
        assert!(display.contains("RegexFilter"));
        assert!(display.contains("error"));
        assert!(display.contains("RejectOnMatch"));
        assert!(display.contains("Both"));
    }

    #[test]
    fn test_regex_filter_clone() {
        let filter1 = RegexFilter::new(r"test").unwrap();
        let filter2 = filter1.clone();

        assert_eq!(filter1.pattern(), filter2.pattern());
        assert_eq!(filter1.mode(), filter2.mode());
        assert_eq!(filter1.match_target(), filter2.match_target());
    }

    #[test]
    fn test_match_mode_display() {
        assert_eq!(format!("{}", MatchMode::AcceptOnMatch), "AcceptOnMatch");
        assert_eq!(format!("{}", MatchMode::RejectOnMatch), "RejectOnMatch");
    }

    #[test]
    fn test_match_target_display() {
        assert_eq!(format!("{}", MatchTarget::Message), "Message");
        assert_eq!(format!("{}", MatchTarget::Target), "Target");
        assert_eq!(format!("{}", MatchTarget::Both), "Both");
    }

    #[test]
    fn test_regex_filter_error_display() {
        let err = RegexFilterError {
            message: "test error".to_string(),
        };
        assert_eq!(format!("{}", err), "RegexFilterError: test error");
    }

    #[test]
    fn test_regex_filter_empty_message() {
        let filter = RegexFilter::new(r".*").unwrap();

        // 空消息也应该匹配 .*
        let event = create_event("test", "");
        assert_eq!(filter.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_regex_filter_special_characters() {
        // 测试包含特殊字符的模式
        let filter = RegexFilter::new(r"\[ERROR\]").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "[ERROR] Something went wrong")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "ERROR Something went wrong")),
            FilterResult::Neutral
        );
    }

    #[test]
    fn test_regex_filter_anchors() {
        // 测试锚点
        let filter = RegexFilter::new(r"^ERROR:").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "ERROR: Something went wrong")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "An ERROR: occurred")),
            FilterResult::Neutral
        );
    }

    #[test]
    fn test_regex_filter_unicode() {
        // 测试 Unicode 字符
        let filter = RegexFilter::new(r"错误").unwrap();

        assert_eq!(
            filter.filter(&create_event("test", "发生了一个错误")),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event("test", "一切正常")),
            FilterResult::Neutral
        );
    }
}
