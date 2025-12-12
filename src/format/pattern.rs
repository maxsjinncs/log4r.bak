//! 模式格式化器
//!
//! 支持自定义格式模式的日志格式化。
//!
//! # 占位符
//!
//! - `%d` - 时间戳 (YYYY-MM-DD HH:mm:ss.SSS)
//! - `%t` - 线程标识符
//! - `%l` - 日志级别
//! - `%c` - 目标模块 (target/category)
//! - `%m` - 日志消息
//! - `%%` - 字面量 `%`
//!
//! # 示例
//!
//! ```rust
//! use log4r::format::pattern::PatternFormatter;
//! use log4r::format::Formatter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建自定义模式格式化器
//! let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
//! let event = LogEvent::new(Level::Info, "my_app::core", "Hello, world!");
//!
//! let formatted = formatter.format(&event).unwrap();
//! // 输出类似：2025-12-11 14:30:45.123 [INFO] my_app::core - Hello, world!
//! ```

use crate::event::LogEvent;
use crate::format::{FormatError, Formatter};
use crate::level::Level;
use crate::util::time::{format_timestamp, parse_timestamp_with_offset};
use std::collections::HashMap;
use time::UtcOffset;

/// 编译后的模式片段
#[derive(Debug, Clone, PartialEq, Eq)]
enum PatternPart {
    /// 字面量文本
    Literal(String),
    /// 时间戳占位符 %d
    Timestamp,
    /// 线程标识符占位符 %t
    Thread,
    /// 日志级别占位符 %l
    Level,
    /// 目标模块占位符 %c
    Target,
    /// 消息占位符 %m
    Message,
}

/// 编译后的模式
#[derive(Debug, Clone)]
struct CompiledPattern {
    /// 模式片段列表
    parts: Vec<PatternPart>,
}

impl CompiledPattern {
    /// 编译模式字符串
    fn compile(pattern: &str) -> Result<Self, FormatError> {
        let mut parts = Vec::new();
        let mut chars = pattern.chars().peekable();
        let mut literal = String::new();

        while let Some(c) = chars.next() {
            if c == '%' {
                // 处理占位符
                match chars.next() {
                    Some('d') => {
                        // 时间戳
                        if !literal.is_empty() {
                            parts.push(PatternPart::Literal(std::mem::take(&mut literal)));
                        }
                        parts.push(PatternPart::Timestamp);
                    }
                    Some('t') => {
                        // 线程
                        if !literal.is_empty() {
                            parts.push(PatternPart::Literal(std::mem::take(&mut literal)));
                        }
                        parts.push(PatternPart::Thread);
                    }
                    Some('l') => {
                        // 级别
                        if !literal.is_empty() {
                            parts.push(PatternPart::Literal(std::mem::take(&mut literal)));
                        }
                        parts.push(PatternPart::Level);
                    }
                    Some('c') => {
                        // 目标
                        if !literal.is_empty() {
                            parts.push(PatternPart::Literal(std::mem::take(&mut literal)));
                        }
                        parts.push(PatternPart::Target);
                    }
                    Some('m') => {
                        // 消息
                        if !literal.is_empty() {
                            parts.push(PatternPart::Literal(std::mem::take(&mut literal)));
                        }
                        parts.push(PatternPart::Message);
                    }
                    Some('%') => {
                        // 转义的 %
                        literal.push('%');
                    }
                    Some(other) => {
                        // 未知占位符，作为字面量处理
                        literal.push('%');
                        literal.push(other);
                    }
                    None => {
                        // 模式以 % 结尾，作为字面量处理
                        literal.push('%');
                    }
                }
            } else {
                literal.push(c);
            }
        }

        // 添加剩余的字面量
        if !literal.is_empty() {
            parts.push(PatternPart::Literal(literal));
        }

        Ok(CompiledPattern { parts })
    }
}

/// 模式格式化器
///
/// 使用自定义模式字符串格式化日志事件。
///
/// # 占位符
///
/// - `%d` - 时间戳 (YYYY-MM-DD HH:mm:ss.SSS)
/// - `%t` - 线程标识符
/// - `%l` - 日志级别
/// - `%c` - 目标模块 (target/category)
/// - `%m` - 日志消息
/// - `%%` - 字面量 `%`
#[derive(Debug, Clone)]
pub struct PatternFormatter {
    /// 原始模式字符串
    pattern: String,
    /// 编译后的模式
    compiled: CompiledPattern,
    /// 解析时使用的时区偏移（默认 UTC）
    parse_offset: UtcOffset,
}

impl PatternFormatter {
    /// 创建一个新的模式格式化器
    ///
    /// # 参数
    ///
    /// * `pattern` - 模式字符串
    ///
    /// # 返回值
    ///
    /// 成功返回 `Ok(PatternFormatter)`，模式无效时返回 `Err(FormatError)`。
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::format::pattern::PatternFormatter;
    ///
    /// let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
    /// ```
    pub fn new(pattern: impl Into<String>) -> Result<Self, FormatError> {
        let pattern = pattern.into();
        let compiled = CompiledPattern::compile(&pattern)?;
        Ok(Self {
            pattern,
            compiled,
            parse_offset: UtcOffset::UTC,
        })
    }

    /// 创建一个构建器
    pub fn builder() -> PatternFormatterBuilder {
        PatternFormatterBuilder::new()
    }

    /// 获取原始模式字符串
    pub fn pattern(&self) -> &str {
        &self.pattern
    }

    /// 设置解析时使用的时区偏移
    pub fn set_parse_offset(&mut self, offset: UtcOffset) {
        self.parse_offset = offset;
    }

    /// 创建默认模式格式化器
    ///
    /// 默认模式：`%d [%l] %c - %m`
    pub fn default_pattern() -> Self {
        Self::new("%d [%l] %c - %m").expect("default pattern should be valid")
    }
}

/// 模式格式化器构建器
#[derive(Debug)]
pub struct PatternFormatterBuilder {
    pattern: Option<String>,
    parse_offset: UtcOffset,
}

impl Default for PatternFormatterBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl PatternFormatterBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            pattern: None,
            parse_offset: UtcOffset::UTC,
        }
    }

    /// 设置模式字符串
    pub fn pattern(mut self, pattern: impl Into<String>) -> Self {
        self.pattern = Some(pattern.into());
        self
    }

    /// 设置解析时使用的时区偏移
    pub fn parse_offset(mut self, offset: UtcOffset) -> Self {
        self.parse_offset = offset;
        self
    }

    /// 构建模式格式化器
    ///
    /// 如果未设置模式，使用默认模式 `%d [%l] %c - %m`
    pub fn build(self) -> Result<PatternFormatter, FormatError> {
        let pattern = self
            .pattern
            .unwrap_or_else(|| "%d [%l] %c - %m".to_string());
        let compiled = CompiledPattern::compile(&pattern)?;
        Ok(PatternFormatter {
            pattern,
            compiled,
            parse_offset: self.parse_offset,
        })
    }
}

impl Formatter for PatternFormatter {
    fn format(&self, event: &LogEvent) -> Result<String, FormatError> {
        let mut result = String::new();

        for part in &self.compiled.parts {
            match part {
                PatternPart::Literal(s) => result.push_str(s),
                PatternPart::Timestamp => {
                    result.push_str(&format_timestamp(&event.timestamp));
                }
                PatternPart::Thread => {
                    result.push_str(&event.thread_identifier());
                }
                PatternPart::Level => {
                    result.push_str(event.level.as_str());
                }
                PatternPart::Target => {
                    result.push_str(&event.target);
                }
                PatternPart::Message => {
                    result.push_str(&event.message);
                }
            }
        }

        Ok(result)
    }

    fn parse(&self, formatted: &str) -> Result<LogEvent, FormatError> {
        // 解析是复杂的，因为我们需要根据模式反向匹配
        // 这里实现一个简化版本，假设模式中的占位符之间有明确的分隔符

        let mut timestamp = None;
        let mut thread_name = None;
        let mut level = None;
        let mut target = None;
        let mut message = None;

        let mut remaining = formatted;

        for (i, part) in self.compiled.parts.iter().enumerate() {
            match part {
                PatternPart::Literal(lit) => {
                    // 查找并跳过字面量
                    if let Some(pos) = remaining.find(lit.as_str()) {
                        remaining = &remaining[pos + lit.len()..];
                    } else {
                        return Err(FormatError::parse(format!(
                            "expected literal '{}' not found",
                            lit
                        )));
                    }
                }
                PatternPart::Timestamp => {
                    // 时间戳格式固定为 23 个字符：YYYY-MM-DD HH:mm:ss.SSS
                    if remaining.len() < 23 {
                        return Err(FormatError::parse("timestamp too short"));
                    }
                    let ts_str = &remaining[..23];
                    timestamp = Some(
                        parse_timestamp_with_offset(ts_str, self.parse_offset)
                            .map_err(|e| FormatError::invalid_timestamp(e.to_string()))?,
                    );
                    remaining = &remaining[23..];
                }
                PatternPart::Thread => {
                    // 线程标识符：读取到下一个分隔符
                    let end = find_next_delimiter(remaining, &self.compiled.parts, i);
                    thread_name = Some(remaining[..end].to_string());
                    remaining = &remaining[end..];
                }
                PatternPart::Level => {
                    // 级别：读取到下一个分隔符
                    let end = find_next_delimiter(remaining, &self.compiled.parts, i);
                    let level_str = remaining[..end].trim();
                    level = Some(
                        Level::from_str_ignore_case(level_str)
                            .map_err(|e| FormatError::invalid_level(e.to_string()))?,
                    );
                    remaining = &remaining[end..];
                }
                PatternPart::Target => {
                    // 目标：读取到下一个分隔符
                    let end = find_next_delimiter(remaining, &self.compiled.parts, i);
                    target = Some(remaining[..end].to_string());
                    remaining = &remaining[end..];
                }
                PatternPart::Message => {
                    // 消息：读取到下一个分隔符或字符串末尾
                    let end = find_next_delimiter(remaining, &self.compiled.parts, i);
                    message = Some(remaining[..end].to_string());
                    remaining = &remaining[end..];
                }
            }
        }

        // 如果模式中没有时间戳占位符，使用当前时间
        let timestamp = timestamp.unwrap_or_else(|| {
            time::OffsetDateTime::now_local().unwrap_or_else(|_| time::OffsetDateTime::now_utc())
        });

        // 如果模式中没有级别占位符，使用默认级别 Info
        let level = level.unwrap_or(Level::Info);

        Ok(LogEvent {
            timestamp,
            level,
            thread_id: std::thread::current().id(),
            thread_name,
            target: target.unwrap_or_default(),
            message: message.unwrap_or_default(),
            fields: HashMap::new(),
            location: None,
        })
    }

    fn name(&self) -> &'static str {
        "pattern"
    }
}

/// 查找下一个分隔符的位置
///
/// 根据模式中的下一个部分确定当前字段的结束位置
fn find_next_delimiter(remaining: &str, parts: &[PatternPart], current_index: usize) -> usize {
    // 查找下一个字面量部分
    for part in parts.iter().skip(current_index + 1) {
        if let PatternPart::Literal(lit) = part {
            if let Some(pos) = remaining.find(lit.as_str()) {
                return pos;
            }
        }
    }
    // 如果没有找到下一个字面量，返回剩余字符串的长度
    remaining.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::{Date, Month, OffsetDateTime, Time};

    /// 创建一个测试用的日志事件
    fn create_test_event() -> LogEvent {
        let timestamp = OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        );

        LogEvent {
            timestamp,
            level: Level::Info,
            thread_id: std::thread::current().id(),
            thread_name: Some("main".to_string()),
            target: "my_app::core".to_string(),
            message: "User logged in successfully".to_string(),
            fields: HashMap::new(),
            location: None,
        }
    }

    #[test]
    fn test_pattern_formatter_new() {
        let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
        assert_eq!(formatter.pattern(), "%d [%l] %c - %m");
    }

    #[test]
    fn test_pattern_formatter_default() {
        let formatter = PatternFormatter::default_pattern();
        assert_eq!(formatter.pattern(), "%d [%l] %c - %m");
    }

    #[test]
    fn test_pattern_formatter_builder() {
        let formatter = PatternFormatterBuilder::new()
            .pattern("%d %l %m")
            .parse_offset(UtcOffset::from_hms(8, 0, 0).unwrap())
            .build()
            .unwrap();

        assert_eq!(formatter.pattern(), "%d %l %m");
    }

    #[test]
    fn test_pattern_formatter_builder_default() {
        let formatter = PatternFormatterBuilder::new().build().unwrap();
        assert_eq!(formatter.pattern(), "%d [%l] %c - %m");
    }

    #[test]
    fn test_format_basic() {
        let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.contains("2025-12-11 14:30:45.123"));
        assert!(formatted.contains("[INFO]"));
        assert!(formatted.contains("my_app::core"));
        assert!(formatted.contains("User logged in successfully"));
    }

    #[test]
    fn test_format_with_thread() {
        let formatter = PatternFormatter::new("%d@%t [%l] %c - %m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.contains("@main"));
    }

    #[test]
    fn test_format_simple_pattern() {
        let formatter = PatternFormatter::new("[%l] %m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert_eq!(formatted, "[INFO] User logged in successfully");
    }

    #[test]
    fn test_format_escaped_percent() {
        let formatter = PatternFormatter::new("100%% complete: %m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.starts_with("100% complete:"));
    }

    #[test]
    fn test_format_all_levels() {
        let formatter = PatternFormatter::new("[%l] %m").unwrap();

        for level in Level::ALL {
            let mut event = create_test_event();
            event.level = level;

            let formatted = formatter.format(&event).unwrap();
            assert!(formatted.contains(&format!("[{}]", level.as_str())));
        }
    }

    #[test]
    fn test_format_only_message() {
        let formatter = PatternFormatter::new("%m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert_eq!(formatted, "User logged in successfully");
    }

    #[test]
    fn test_format_only_timestamp() {
        let formatter = PatternFormatter::new("%d").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert_eq!(formatted, "2025-12-11 14:30:45.123");
    }

    #[test]
    fn test_format_literal_only() {
        let formatter = PatternFormatter::new("Hello World").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert_eq!(formatted, "Hello World");
    }

    #[test]
    fn test_format_unknown_placeholder() {
        // 未知占位符应该作为字面量处理
        let formatter = PatternFormatter::new("%x %m").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.starts_with("%x "));
    }

    #[test]
    fn test_format_trailing_percent() {
        let formatter = PatternFormatter::new("%m %").unwrap();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.ends_with(" %"));
    }

    #[test]
    fn test_parse_basic() {
        let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
        let input = "2025-12-11 14:30:45.123 [INFO] my_app::core - User logged in";

        let event = formatter.parse(input).unwrap();

        assert_eq!(event.level, Level::Info);
        assert_eq!(event.target, "my_app::core");
        assert_eq!(event.message, "User logged in");
    }

    #[test]
    fn test_parse_with_thread() {
        let formatter = PatternFormatter::new("%d@%t [%l] %c - %m").unwrap();
        let input = "2025-12-11 14:30:45.123@worker-1 [ERROR] my_app::api - Error occurred";

        let event = formatter.parse(input).unwrap();

        assert_eq!(event.level, Level::Error);
        assert_eq!(event.thread_name, Some("worker-1".to_string()));
        assert_eq!(event.target, "my_app::api");
        assert_eq!(event.message, "Error occurred");
    }

    #[test]
    fn test_parse_simple_pattern() {
        let formatter = PatternFormatter::new("[%l] %m").unwrap();
        let input = "[WARN] Something happened";

        let event = formatter.parse(input).unwrap();

        assert_eq!(event.level, Level::Warn);
        assert_eq!(event.message, "Something happened");
    }

    #[test]
    fn test_roundtrip() {
        let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
        let original = create_test_event();

        // 格式化
        let formatted = formatter.format(&original).unwrap();

        // 解析
        let parsed = formatter.parse(&formatted).unwrap();

        // 验证关键字段
        assert_eq!(parsed.level, original.level);
        assert_eq!(parsed.target, original.target);
        assert_eq!(parsed.message, original.message);

        // 验证时间戳
        assert_eq!(parsed.timestamp.year(), original.timestamp.year());
        assert_eq!(parsed.timestamp.month(), original.timestamp.month());
        assert_eq!(parsed.timestamp.day(), original.timestamp.day());
        assert_eq!(parsed.timestamp.hour(), original.timestamp.hour());
        assert_eq!(parsed.timestamp.minute(), original.timestamp.minute());
        assert_eq!(parsed.timestamp.second(), original.timestamp.second());
        assert_eq!(
            parsed.timestamp.millisecond(),
            original.timestamp.millisecond()
        );
    }

    #[test]
    fn test_roundtrip_with_thread() {
        let formatter = PatternFormatter::new("%d@%t [%l] %c - %m").unwrap();
        let original = create_test_event();

        let formatted = formatter.format(&original).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();

        assert_eq!(parsed.thread_name, original.thread_name);
    }

    #[test]
    fn test_parse_error_missing_literal() {
        let formatter = PatternFormatter::new("%d [%l] %c - %m").unwrap();
        let input = "2025-12-11 14:30:45.123 INFO my_app - message"; // 缺少 [ ]

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_invalid_level() {
        let formatter = PatternFormatter::new("[%l] %m").unwrap();
        let input = "[INVALID] message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_short_timestamp() {
        let formatter = PatternFormatter::new("%d %m").unwrap();
        let input = "2025-12-11 message"; // 时间戳太短

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_formatter_name() {
        let formatter = PatternFormatter::new("%m").unwrap();
        assert_eq!(formatter.name(), "pattern");
    }

    #[test]
    fn test_compiled_pattern_parts() {
        let compiled = CompiledPattern::compile("%d [%l] %c - %m").unwrap();

        assert_eq!(compiled.parts.len(), 7);
        assert_eq!(compiled.parts[0], PatternPart::Timestamp);
        assert_eq!(compiled.parts[1], PatternPart::Literal(" [".to_string()));
        assert_eq!(compiled.parts[2], PatternPart::Level);
        assert_eq!(compiled.parts[3], PatternPart::Literal("] ".to_string()));
        assert_eq!(compiled.parts[4], PatternPart::Target);
        assert_eq!(compiled.parts[5], PatternPart::Literal(" - ".to_string()));
        assert_eq!(compiled.parts[6], PatternPart::Message);
    }

    #[test]
    fn test_compiled_pattern_escaped_percent() {
        let compiled = CompiledPattern::compile("100%% done").unwrap();

        assert_eq!(compiled.parts.len(), 1);
        assert_eq!(
            compiled.parts[0],
            PatternPart::Literal("100% done".to_string())
        );
    }

    #[test]
    fn test_format_empty_message() {
        let formatter = PatternFormatter::new("[%l] %m").unwrap();
        let mut event = create_test_event();
        event.message = String::new();

        let formatted = formatter.format(&event).unwrap();
        assert_eq!(formatted, "[INFO] ");
    }

    #[test]
    fn test_format_empty_target() {
        let formatter = PatternFormatter::new("%c: %m").unwrap();
        let mut event = create_test_event();
        event.target = String::new();

        let formatted = formatter.format(&event).unwrap();
        assert!(formatted.starts_with(": "));
    }

    #[test]
    fn test_set_parse_offset() {
        let mut formatter = PatternFormatter::new("%d - %m").unwrap();
        formatter.set_parse_offset(UtcOffset::from_hms(8, 0, 0).unwrap());

        let input = "2025-12-11 14:30:45.123 - Hello";
        let event = formatter.parse(input).unwrap();

        assert_eq!(event.timestamp.offset().whole_hours(), 8);
    }
}
