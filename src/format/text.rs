//! 文本格式化器
//!
//! 实现纯文本日志格式化，格式为：
//! `YYYY-MM-DD HH:mm:ss.SSS@ThreadID [LEVEL] target - message`
//!
//! # 示例
//!
//! ```rust
//! use log4r::format::text::TextFormatter;
//! use log4r::format::Formatter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! let formatter = TextFormatter::new();
//! let event = LogEvent::new(Level::Info, "my_app::core", "Hello, world!");
//!
//! let formatted = formatter.format(&event).unwrap();
//! // 输出类似：2025-12-11 14:30:45.123@main [INFO ] my_app::core - Hello, world!
//!
//! // 解析回日志事件
//! let parsed = formatter.parse(&formatted).unwrap();
//! assert_eq!(parsed.level, Level::Info);
//! assert_eq!(parsed.message, "Hello, world!");
//! ```

use crate::event::{Location, LogEvent};
use crate::format::{FormatError, Formatter};
use crate::level::Level;
use crate::util::time::{format_timestamp, parse_timestamp_with_offset};
use std::collections::HashMap;
use time::UtcOffset;

/// 文本格式化器
///
/// 将日志事件格式化为纯文本格式：
/// `YYYY-MM-DD HH:mm:ss.SSS@ThreadID [LEVEL] target - message`
///
/// 可选地在消息后附加源码位置信息。
#[derive(Debug, Clone)]
pub struct TextFormatter {
    /// 是否包含位置信息
    include_location: bool,
    /// 解析时使用的时区偏移（默认 UTC）
    parse_offset: UtcOffset,
}

impl Default for TextFormatter {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFormatter {
    /// 创建一个新的文本格式化器
    ///
    /// 默认不包含位置信息。
    pub fn new() -> Self {
        Self {
            include_location: false,
            parse_offset: UtcOffset::UTC,
        }
    }

    /// 创建一个包含位置信息的文本格式化器
    pub fn with_location() -> Self {
        Self {
            include_location: true,
            parse_offset: UtcOffset::UTC,
        }
    }

    /// 创建一个构建器
    pub fn builder() -> TextFormatterBuilder {
        TextFormatterBuilder::new()
    }

    /// 设置是否包含位置信息
    pub fn set_include_location(&mut self, include: bool) {
        self.include_location = include;
    }

    /// 设置解析时使用的时区偏移
    pub fn set_parse_offset(&mut self, offset: UtcOffset) {
        self.parse_offset = offset;
    }

    /// 获取是否包含位置信息
    pub fn include_location(&self) -> bool {
        self.include_location
    }
}

/// 文本格式化器构建器
#[derive(Debug)]
pub struct TextFormatterBuilder {
    include_location: bool,
    parse_offset: UtcOffset,
}

impl Default for TextFormatterBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TextFormatterBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            include_location: false,
            parse_offset: UtcOffset::UTC,
        }
    }

    /// 设置是否包含位置信息
    pub fn include_location(mut self, include: bool) -> Self {
        self.include_location = include;
        self
    }

    /// 设置解析时使用的时区偏移
    pub fn parse_offset(mut self, offset: UtcOffset) -> Self {
        self.parse_offset = offset;
        self
    }

    /// 构建文本格式化器
    pub fn build(self) -> TextFormatter {
        TextFormatter {
            include_location: self.include_location,
            parse_offset: self.parse_offset,
        }
    }
}

impl Formatter for TextFormatter {
    fn format(&self, event: &LogEvent) -> Result<String, FormatError> {
        // 使用预估容量创建字符串，减少重新分配
        // 典型日志行长度：时间戳(23) + @ + 线程ID(~10) + 空格 + [LEVEL](7) + 空格 + target(~30) + " - " + message(~100)
        let estimated_capacity = 180 + event.message.len() + event.target.len();
        let mut result = String::with_capacity(estimated_capacity);

        // 格式化时间戳（直接写入，避免中间字符串）
        use std::fmt::Write;
        let timestamp = format_timestamp(&event.timestamp);
        result.push_str(&timestamp);
        result.push('@');

        // 线程标识符
        if let Some(ref name) = event.thread_name {
            result.push_str(name);
        } else {
            write!(result, "{:?}", event.thread_id)
                .map_err(|e| FormatError::format(e.to_string()))?;
        }

        // 级别（固定 5 字符宽度）
        result.push_str(" [");
        write!(result, "{:5}", event.level.as_str())
            .map_err(|e| FormatError::format(e.to_string()))?;
        result.push_str("] ");

        // target 和 message
        result.push_str(&event.target);
        result.push_str(" - ");
        result.push_str(&event.message);

        // 可选：附加位置信息
        if self.include_location {
            if let Some(ref loc) = event.location {
                result.push_str(" (at ");
                result.push_str(&loc.file);
                result.push(':');
                write!(result, "{}", loc.line).map_err(|e| FormatError::format(e.to_string()))?;
                result.push(')');
            }
        }

        Ok(result)
    }

    fn parse(&self, formatted: &str) -> Result<LogEvent, FormatError> {
        // 解析格式：YYYY-MM-DD HH:mm:ss.SSS@ThreadID [LEVEL] target - message
        // 可选后缀：(at file:line)

        // 首先检查并移除可选的位置信息
        let (main_part, location) = parse_location_suffix(formatted);

        // 查找 @ 分隔符（时间戳和线程 ID 之间）
        let at_pos = main_part
            .find('@')
            .ok_or_else(|| FormatError::parse("missing '@' separator for thread ID"))?;

        // 时间戳部分：YYYY-MM-DD HH:mm:ss.SSS
        let timestamp_str = &main_part[..at_pos];

        // 查找 [ 分隔符（线程 ID 和级别之间）
        let bracket_pos = main_part[at_pos..]
            .find('[')
            .ok_or_else(|| FormatError::parse("missing '[' for level"))?
            + at_pos;

        // 线程 ID 部分
        let thread_id = main_part[at_pos + 1..bracket_pos].trim().to_string();

        // 查找 ] 分隔符
        let close_bracket_pos = main_part[bracket_pos..]
            .find(']')
            .ok_or_else(|| FormatError::parse("missing ']' for level"))?
            + bracket_pos;

        // 级别部分
        let level_str = main_part[bracket_pos + 1..close_bracket_pos].trim();
        let level = Level::from_str_ignore_case(level_str)
            .map_err(|e| FormatError::invalid_level(e.to_string()))?;

        // 查找 " - " 分隔符（target 和 message 之间）
        let remaining = &main_part[close_bracket_pos + 1..];
        let dash_pos = remaining
            .find(" - ")
            .ok_or_else(|| FormatError::parse("missing ' - ' separator"))?;

        // target 部分
        let target = remaining[..dash_pos].trim().to_string();

        // message 部分
        let message = remaining[dash_pos + 3..].to_string();

        // 解析时间戳
        let timestamp = parse_timestamp_with_offset(timestamp_str, self.parse_offset)
            .map_err(|e| FormatError::invalid_timestamp(e.to_string()))?;

        // 构建 LogEvent
        Ok(LogEvent {
            timestamp,
            level,
            thread_id: std::thread::current().id(), // 无法从字符串恢复原始 ThreadId
            thread_name: Some(thread_id),           // 将解析的线程标识符存为线程名
            target,
            message,
            fields: HashMap::new(),
            location,
        })
    }

    fn name(&self) -> &'static str {
        "text"
    }
}

/// 解析位置信息后缀
///
/// 如果字符串以 " (at file:line)" 结尾，则解析并返回位置信息。
fn parse_location_suffix(s: &str) -> (&str, Option<Location>) {
    // 查找 " (at " 模式
    if let Some(at_pos) = s.rfind(" (at ") {
        // 检查是否以 ")" 结尾
        if s.ends_with(')') {
            let location_part = &s[at_pos + 5..s.len() - 1]; // 去掉 " (at " 和 ")"

            // 解析 file:line
            if let Some(colon_pos) = location_part.rfind(':') {
                let file = &location_part[..colon_pos];
                if let Ok(line) = location_part[colon_pos + 1..].parse::<u32>() {
                    let location = Location::new_owned(file.to_string(), line, String::new());
                    return (&s[..at_pos], Some(location));
                }
            }
        }
    }

    (s, None)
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
    fn test_text_formatter_new() {
        let formatter = TextFormatter::new();
        assert!(!formatter.include_location());
    }

    #[test]
    fn test_text_formatter_with_location() {
        let formatter = TextFormatter::with_location();
        assert!(formatter.include_location());
    }

    #[test]
    fn test_text_formatter_builder() {
        let formatter = TextFormatter::builder()
            .include_location(true)
            .parse_offset(UtcOffset::from_hms(8, 0, 0).unwrap())
            .build();

        assert!(formatter.include_location());
    }

    #[test]
    fn test_format_basic() {
        let formatter = TextFormatter::new();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        // 验证格式
        assert!(formatted.contains("2025-12-11 14:30:45.123"));
        assert!(formatted.contains("@main"));
        assert!(formatted.contains("[INFO ]"));
        assert!(formatted.contains("my_app::core"));
        assert!(formatted.contains("User logged in successfully"));
    }

    #[test]
    fn test_format_with_location() {
        let formatter = TextFormatter::with_location();
        let mut event = create_test_event();
        event.location = Some(Location::new("src/main.rs", 42, "my_app::main"));

        let formatted = formatter.format(&event).unwrap();

        assert!(formatted.contains("(at src/main.rs:42)"));
    }

    #[test]
    fn test_format_without_location_when_disabled() {
        let formatter = TextFormatter::new();
        let mut event = create_test_event();
        event.location = Some(Location::new("src/main.rs", 42, "my_app::main"));

        let formatted = formatter.format(&event).unwrap();

        // 即使事件有位置信息，也不应该包含
        assert!(!formatted.contains("(at"));
    }

    #[test]
    fn test_format_all_levels() {
        let formatter = TextFormatter::new();

        for level in Level::ALL {
            let mut event = create_test_event();
            event.level = level;

            let formatted = formatter.format(&event).unwrap();
            assert!(formatted.contains(&format!("[{:5}]", level.as_str())));
        }
    }

    #[test]
    fn test_parse_basic() {
        let formatter = TextFormatter::new();
        let input = "2025-12-11 14:30:45.123@main [INFO ] my_app::core - User logged in";

        let event = formatter.parse(input).unwrap();

        assert_eq!(event.level, Level::Info);
        assert_eq!(event.target, "my_app::core");
        assert_eq!(event.message, "User logged in");
        assert_eq!(event.thread_name, Some("main".to_string()));
    }

    #[test]
    fn test_parse_with_location() {
        let formatter = TextFormatter::new();
        let input =
            "2025-12-11 14:30:45.123@worker-1 [ERROR] my_app::api - Error occurred (at src/api.rs:100)";

        let event = formatter.parse(input).unwrap();

        assert_eq!(event.level, Level::Error);
        assert_eq!(event.target, "my_app::api");
        assert_eq!(event.message, "Error occurred");
        assert!(event.location.is_some());

        let loc = event.location.unwrap();
        assert_eq!(loc.file.as_ref(), "src/api.rs");
        assert_eq!(loc.line, 100);
    }

    #[test]
    fn test_parse_all_levels() {
        let formatter = TextFormatter::new();

        for level in Level::ALL {
            let input = format!(
                "2025-12-11 14:30:45.123@main [{:5}] test - message",
                level.as_str()
            );
            let event = formatter.parse(&input).unwrap();
            assert_eq!(event.level, level);
        }
    }

    #[test]
    fn test_roundtrip() {
        let formatter = TextFormatter::new();
        let original = create_test_event();

        // 格式化
        let formatted = formatter.format(&original).unwrap();

        // 解析
        let parsed = formatter.parse(&formatted).unwrap();

        // 验证关键字段
        assert_eq!(parsed.level, original.level);
        assert_eq!(parsed.target, original.target);
        assert_eq!(parsed.message, original.message);

        // 验证时间戳（精确到毫秒）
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
    fn test_roundtrip_with_location() {
        let formatter = TextFormatter::with_location();
        let mut original = create_test_event();
        original.location = Some(Location::new("src/test.rs", 50, "test::module"));

        // 格式化
        let formatted = formatter.format(&original).unwrap();

        // 解析
        let parsed = formatter.parse(&formatted).unwrap();

        // 验证位置信息
        assert!(parsed.location.is_some());
        let loc = parsed.location.unwrap();
        assert_eq!(loc.file.as_ref(), "src/test.rs");
        assert_eq!(loc.line, 50);
    }

    #[test]
    fn test_parse_error_missing_at() {
        let formatter = TextFormatter::new();
        let input = "2025-12-11 14:30:45.123 [INFO ] test - message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_missing_bracket() {
        let formatter = TextFormatter::new();
        let input = "2025-12-11 14:30:45.123@main INFO test - message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_missing_dash() {
        let formatter = TextFormatter::new();
        let input = "2025-12-11 14:30:45.123@main [INFO ] test message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_invalid_level() {
        let formatter = TextFormatter::new();
        let input = "2025-12-11 14:30:45.123@main [INVALID] test - message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_invalid_timestamp() {
        let formatter = TextFormatter::new();
        let input = "invalid-timestamp@main [INFO ] test - message";

        let result = formatter.parse(input);
        assert!(result.is_err());
    }

    #[test]
    fn test_formatter_name() {
        let formatter = TextFormatter::new();
        assert_eq!(formatter.name(), "text");
    }

    #[test]
    fn test_format_special_characters_in_message() {
        let formatter = TextFormatter::new();
        let mut event = create_test_event();
        event.message = "Message with special chars: @#$%^&*()[]{}".to_string();

        let formatted = formatter.format(&event).unwrap();
        assert!(formatted.contains("Message with special chars: @#$%^&*()[]{}"));
    }

    #[test]
    fn test_format_empty_target() {
        let formatter = TextFormatter::new();
        let mut event = create_test_event();
        event.target = String::new();

        let formatted = formatter.format(&event).unwrap();
        assert!(formatted.contains(" -"));
    }

    #[test]
    fn test_format_empty_message() {
        let formatter = TextFormatter::new();
        let mut event = create_test_event();
        event.message = String::new();

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();
        assert_eq!(parsed.message, "");
    }

    #[test]
    fn test_parse_location_suffix() {
        // 有位置信息
        let (main, loc) = parse_location_suffix("message (at src/main.rs:42)");
        assert_eq!(main, "message");
        assert!(loc.is_some());
        let loc = loc.unwrap();
        assert_eq!(loc.file.as_ref(), "src/main.rs");
        assert_eq!(loc.line, 42);

        // 无位置信息
        let (main, loc) = parse_location_suffix("message without location");
        assert_eq!(main, "message without location");
        assert!(loc.is_none());

        // 不完整的位置信息
        let (main, loc) = parse_location_suffix("message (at incomplete");
        assert_eq!(main, "message (at incomplete");
        assert!(loc.is_none());
    }

    #[test]
    fn test_set_include_location() {
        let mut formatter = TextFormatter::new();
        assert!(!formatter.include_location());

        formatter.set_include_location(true);
        assert!(formatter.include_location());

        formatter.set_include_location(false);
        assert!(!formatter.include_location());
    }

    #[test]
    fn test_default() {
        let formatter = TextFormatter::default();
        assert!(!formatter.include_location());
    }
}
