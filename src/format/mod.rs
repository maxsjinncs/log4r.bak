//! 格式化模块
//!
//! 定义日志格式化器 trait 和各种格式化器实现。
//!
//! # 概述
//!
//! 本模块提供了将 [`LogEvent`] 转换为字符串的格式化功能，
//! 以及从格式化字符串解析回 [`LogEvent`] 的能力（用于测试往返属性）。
//!
//! # 支持的格式化器
//!
//! - [`TextFormatter`](text::TextFormatter) - 纯文本格式化
//! - [`JsonFormatter`](json::JsonFormatter) - JSON 格式化
//! - [`PatternFormatter`](pattern::PatternFormatter) - 自定义模式格式化
//!
//! # 示例
//!
//! ```rust
//! use log4r::format::Formatter;
//! use log4r::format::text::TextFormatter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! let formatter = TextFormatter::new();
//! let event = LogEvent::new(Level::Info, "my_app", "Hello, world!");
//!
//! // 格式化日志事件
//! let formatted = formatter.format(&event).unwrap();
//! println!("{}", formatted);
//!
//! // 解析回日志事件（用于测试）
//! let parsed = formatter.parse(&formatted).unwrap();
//! assert_eq!(event.level, parsed.level);
//! ```

pub mod json;
pub mod pattern;
pub mod text;

use crate::event::LogEvent;

/// 格式化器 trait
///
/// 所有日志格式化器必须实现此 trait。格式化器负责将 [`LogEvent`] 转换为
/// 特定格式的字符串，并支持从格式化字符串解析回 [`LogEvent`]。
///
/// # 线程安全
///
/// 格式化器必须是 `Send + Sync`，以支持在多线程环境中使用。
///
/// # 往返属性
///
/// 格式化器应该支持往返（round-trip）属性：对于任何有效的 [`LogEvent`]，
/// 格式化后再解析应该能够恢复原始事件的关键字段（时间戳、级别、目标、消息）。
///
/// # 实现者注意事项
///
/// - `format()` 方法应该是高效的，避免不必要的内存分配
/// - `parse()` 方法主要用于测试，可以有合理的性能开销
/// - 解析时可能无法完全恢复所有字段（如 thread_id），这是可接受的
pub trait Formatter: Send + Sync {
    /// 格式化日志事件为字符串
    ///
    /// 将 [`LogEvent`] 转换为格式化的字符串表示。
    ///
    /// # 参数
    ///
    /// * `event` - 要格式化的日志事件
    ///
    /// # 返回值
    ///
    /// 成功时返回格式化后的字符串，失败时返回 [`FormatError`]。
    ///
    /// # 错误
    ///
    /// 当格式化过程中发生错误时返回 [`FormatError::Format`]。
    fn format(&self, event: &LogEvent) -> Result<String, FormatError>;

    /// 解析格式化后的字符串为日志事件
    ///
    /// 从格式化的字符串中解析出 [`LogEvent`]。此方法主要用于测试
    /// 格式化器的往返属性。
    ///
    /// # 参数
    ///
    /// * `formatted` - 格式化后的字符串
    ///
    /// # 返回值
    ///
    /// 成功时返回解析出的 [`LogEvent`]，失败时返回 [`FormatError`]。
    ///
    /// # 注意
    ///
    /// 解析后的 [`LogEvent`] 可能不包含所有原始字段：
    /// - `thread_id` 会使用当前线程的 ID
    /// - `fields` 可能为空（取决于格式化器实现）
    /// - `location` 可能为 None
    ///
    /// # 错误
    ///
    /// 当解析过程中发生错误时返回 [`FormatError::Parse`]。
    fn parse(&self, formatted: &str) -> Result<LogEvent, FormatError>;

    /// 获取格式化器名称
    ///
    /// 返回格式化器的标识名称，用于日志和调试。
    fn name(&self) -> &'static str {
        "unknown"
    }
}

/// 格式化错误
///
/// 表示格式化或解析过程中可能发生的错误。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum FormatError {
    /// 格式化失败
    ///
    /// 当将 [`LogEvent`] 转换为字符串时发生错误。
    Format(String),

    /// 解析失败
    ///
    /// 当从字符串解析 [`LogEvent`] 时发生错误。
    Parse(String),

    /// 无效的时间戳格式
    InvalidTimestamp(String),

    /// 无效的日志级别
    InvalidLevel(String),

    /// 缺少必需字段
    MissingField(String),

    /// JSON 序列化/反序列化错误
    Json(String),

    /// I/O 错误
    Io(String),
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FormatError::Format(msg) => write!(f, "Format error: {}", msg),
            FormatError::Parse(msg) => write!(f, "Parse error: {}", msg),
            FormatError::InvalidTimestamp(msg) => write!(f, "Invalid timestamp: {}", msg),
            FormatError::InvalidLevel(msg) => write!(f, "Invalid level: {}", msg),
            FormatError::MissingField(field) => write!(f, "Missing field: {}", field),
            FormatError::Json(msg) => write!(f, "JSON error: {}", msg),
            FormatError::Io(msg) => write!(f, "I/O error: {}", msg),
        }
    }
}

impl std::error::Error for FormatError {}

impl FormatError {
    /// 创建格式化错误
    pub fn format(msg: impl Into<String>) -> Self {
        FormatError::Format(msg.into())
    }

    /// 创建解析错误
    pub fn parse(msg: impl Into<String>) -> Self {
        FormatError::Parse(msg.into())
    }

    /// 创建无效时间戳错误
    pub fn invalid_timestamp(msg: impl Into<String>) -> Self {
        FormatError::InvalidTimestamp(msg.into())
    }

    /// 创建无效级别错误
    pub fn invalid_level(msg: impl Into<String>) -> Self {
        FormatError::InvalidLevel(msg.into())
    }

    /// 创建缺少字段错误
    pub fn missing_field(field: impl Into<String>) -> Self {
        FormatError::MissingField(field.into())
    }

    /// 创建 JSON 错误
    pub fn json(msg: impl Into<String>) -> Self {
        FormatError::Json(msg.into())
    }

    /// 创建 I/O 错误
    pub fn io(msg: impl Into<String>) -> Self {
        FormatError::Io(msg.into())
    }
}

impl From<std::io::Error> for FormatError {
    fn from(err: std::io::Error) -> Self {
        FormatError::Io(err.to_string())
    }
}

impl From<std::fmt::Error> for FormatError {
    fn from(err: std::fmt::Error) -> Self {
        FormatError::Format(err.to_string())
    }
}

/// 格式化器类型枚举
///
/// 用于配置文件中指定格式化器类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FormatterType {
    /// 纯文本格式
    #[default]
    Text,
    /// JSON 格式
    Json,
    /// 自定义模式格式
    Pattern,
}

impl FormatterType {
    /// 转换为字符串
    pub fn as_str(&self) -> &'static str {
        match self {
            FormatterType::Text => "text",
            FormatterType::Json => "json",
            FormatterType::Pattern => "pattern",
        }
    }
}

/// 格式化器类型解析错误
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseFormatterTypeError(String);

impl std::fmt::Display for ParseFormatterTypeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "unknown formatter type: {}", self.0)
    }
}

impl std::error::Error for ParseFormatterTypeError {}

impl std::str::FromStr for FormatterType {
    type Err = ParseFormatterTypeError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "text" | "plain" => Ok(FormatterType::Text),
            "json" => Ok(FormatterType::Json),
            "pattern" | "custom" => Ok(FormatterType::Pattern),
            _ => Err(ParseFormatterTypeError(s.to_string())),
        }
    }
}

impl std::fmt::Display for FormatterType {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_error_display() {
        let err = FormatError::format("test error");
        assert_eq!(format!("{}", err), "Format error: test error");

        let err = FormatError::parse("parse failed");
        assert_eq!(format!("{}", err), "Parse error: parse failed");

        let err = FormatError::invalid_timestamp("bad timestamp");
        assert_eq!(format!("{}", err), "Invalid timestamp: bad timestamp");

        let err = FormatError::invalid_level("bad level");
        assert_eq!(format!("{}", err), "Invalid level: bad level");

        let err = FormatError::missing_field("timestamp");
        assert_eq!(format!("{}", err), "Missing field: timestamp");

        let err = FormatError::json("json error");
        assert_eq!(format!("{}", err), "JSON error: json error");

        let err = FormatError::io("io error");
        assert_eq!(format!("{}", err), "I/O error: io error");
    }

    #[test]
    fn test_format_error_equality() {
        let err1 = FormatError::format("test");
        let err2 = FormatError::format("test");
        let err3 = FormatError::parse("test");

        assert_eq!(err1, err2);
        assert_ne!(err1, err3);
    }

    #[test]
    fn test_formatter_type_from_str() {
        assert_eq!(
            "text".parse::<FormatterType>().ok(),
            Some(FormatterType::Text)
        );
        assert_eq!(
            "TEXT".parse::<FormatterType>().ok(),
            Some(FormatterType::Text)
        );
        assert_eq!(
            "plain".parse::<FormatterType>().ok(),
            Some(FormatterType::Text)
        );
        assert_eq!(
            "json".parse::<FormatterType>().ok(),
            Some(FormatterType::Json)
        );
        assert_eq!(
            "JSON".parse::<FormatterType>().ok(),
            Some(FormatterType::Json)
        );
        assert_eq!(
            "pattern".parse::<FormatterType>().ok(),
            Some(FormatterType::Pattern)
        );
        assert_eq!(
            "custom".parse::<FormatterType>().ok(),
            Some(FormatterType::Pattern)
        );
        assert!("invalid".parse::<FormatterType>().is_err());
    }

    #[test]
    fn test_formatter_type_as_str() {
        assert_eq!(FormatterType::Text.as_str(), "text");
        assert_eq!(FormatterType::Json.as_str(), "json");
        assert_eq!(FormatterType::Pattern.as_str(), "pattern");
    }

    #[test]
    fn test_formatter_type_display() {
        assert_eq!(format!("{}", FormatterType::Text), "text");
        assert_eq!(format!("{}", FormatterType::Json), "json");
        assert_eq!(format!("{}", FormatterType::Pattern), "pattern");
    }

    #[test]
    fn test_formatter_type_default() {
        assert_eq!(FormatterType::default(), FormatterType::Text);
    }

    #[test]
    fn test_format_error_from_io_error() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let format_err: FormatError = io_err.into();
        assert!(matches!(format_err, FormatError::Io(_)));
    }

    #[test]
    fn test_format_error_from_fmt_error() {
        let fmt_err = std::fmt::Error;
        let format_err: FormatError = fmt_err.into();
        assert!(matches!(format_err, FormatError::Format(_)));
    }
}
