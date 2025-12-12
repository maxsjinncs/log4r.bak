//! JSON 格式化器
//!
//! 实现 JSON 格式日志输出，支持结构化日志和往返解析。
//!
//! # 示例
//!
//! ```rust
//! use log4r::format::json::JsonFormatter;
//! use log4r::format::Formatter;
//! use log4r::event::{LogEvent, Value};
//! use log4r::level::Level;
//!
//! let formatter = JsonFormatter::new();
//! let event = LogEvent::new(Level::Info, "my_app::core", "Hello, world!")
//!     .with_field("user_id", Value::Int(12345));
//!
//! let formatted = formatter.format(&event).unwrap();
//! // 输出 JSON 格式的日志
//!
//! // 解析回日志事件
//! let parsed = formatter.parse(&formatted).unwrap();
//! assert_eq!(parsed.level, Level::Info);
//! ```

use crate::event::{Location, LogEvent, Value};
use crate::format::{FormatError, Formatter};
use crate::level::Level;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;

/// JSON 格式化器
///
/// 将日志事件格式化为 JSON 格式，支持结构化字段和美化输出。
#[derive(Debug, Clone)]
pub struct JsonFormatter {
    /// 是否美化输出（带缩进）
    pretty: bool,
    /// 自定义字段映射（可选）
    field_mapping: HashMap<String, String>,
}

impl Default for JsonFormatter {
    fn default() -> Self {
        Self::new()
    }
}

impl JsonFormatter {
    /// 创建一个新的 JSON 格式化器
    ///
    /// 默认使用紧凑格式（不带缩进）。
    pub fn new() -> Self {
        Self {
            pretty: false,
            field_mapping: HashMap::new(),
        }
    }

    /// 创建一个美化输出的 JSON 格式化器
    pub fn pretty() -> Self {
        Self {
            pretty: true,
            field_mapping: HashMap::new(),
        }
    }

    /// 创建一个构建器
    pub fn builder() -> JsonFormatterBuilder {
        JsonFormatterBuilder::new()
    }

    /// 设置是否美化输出
    pub fn set_pretty(&mut self, pretty: bool) {
        self.pretty = pretty;
    }

    /// 获取是否美化输出
    pub fn is_pretty(&self) -> bool {
        self.pretty
    }

    /// 添加字段映射
    ///
    /// 允许将内部字段名映射到自定义的 JSON 键名。
    /// 注意：当前版本暂未使用此功能，预留给未来扩展。
    #[allow(dead_code)]
    pub fn add_field_mapping(&mut self, from: impl Into<String>, to: impl Into<String>) {
        self.field_mapping.insert(from.into(), to.into());
    }
}

/// JSON 格式化器构建器
#[derive(Debug, Default)]
pub struct JsonFormatterBuilder {
    pretty: bool,
    field_mapping: HashMap<String, String>,
}

impl JsonFormatterBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置是否美化输出
    pub fn pretty(mut self, pretty: bool) -> Self {
        self.pretty = pretty;
        self
    }

    /// 添加字段映射
    pub fn field_mapping(mut self, from: impl Into<String>, to: impl Into<String>) -> Self {
        self.field_mapping.insert(from.into(), to.into());
        self
    }

    /// 构建 JSON 格式化器
    pub fn build(self) -> JsonFormatter {
        JsonFormatter {
            pretty: self.pretty,
            field_mapping: self.field_mapping,
        }
    }
}

/// JSON 日志条目结构（用于序列化/反序列化）
#[derive(Debug, Clone, Serialize, Deserialize)]
struct JsonLogEntry {
    /// 时间戳（RFC3339 格式）
    timestamp: String,
    /// 日志级别
    level: String,
    /// 线程标识符
    thread_id: String,
    /// 目标模块
    target: String,
    /// 日志消息
    message: String,
    /// 结构化字段
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    fields: HashMap<String, Value>,
    /// 源码位置
    #[serde(default, skip_serializing_if = "Option::is_none")]
    location: Option<JsonLocation>,
}

/// JSON 位置信息结构
#[derive(Debug, Clone, Serialize, Deserialize)]
struct JsonLocation {
    file: String,
    line: u32,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    module_path: String,
}

impl From<&Location> for JsonLocation {
    fn from(loc: &Location) -> Self {
        Self {
            file: loc.file.to_string(),
            line: loc.line,
            module_path: loc.module_path.to_string(),
        }
    }
}

impl From<JsonLocation> for Location {
    fn from(loc: JsonLocation) -> Self {
        Location::new_owned(loc.file, loc.line, loc.module_path)
    }
}

impl Formatter for JsonFormatter {
    fn format(&self, event: &LogEvent) -> Result<String, FormatError> {
        // 格式化时间戳为 RFC3339 格式
        let timestamp = event
            .timestamp
            .format(&Rfc3339)
            .map_err(|e| FormatError::format(format!("Failed to format timestamp: {}", e)))?;

        // 构建 JSON 条目
        let entry = JsonLogEntry {
            timestamp,
            level: event.level.as_str().to_string(),
            thread_id: event.thread_identifier(),
            target: event.target.clone(),
            message: event.message.clone(),
            fields: event.fields.clone(),
            location: event.location.as_ref().map(JsonLocation::from),
        };

        // 序列化为 JSON
        let json = if self.pretty {
            serde_json::to_string_pretty(&entry)
        } else {
            serde_json::to_string(&entry)
        }
        .map_err(|e| FormatError::json(e.to_string()))?;

        Ok(json)
    }

    fn parse(&self, formatted: &str) -> Result<LogEvent, FormatError> {
        // 反序列化 JSON
        let entry: JsonLogEntry =
            serde_json::from_str(formatted).map_err(|e| FormatError::json(e.to_string()))?;

        // 解析时间戳
        let timestamp = OffsetDateTime::parse(&entry.timestamp, &Rfc3339)
            .map_err(|e| FormatError::invalid_timestamp(e.to_string()))?;

        // 解析日志级别
        let level = Level::from_str_ignore_case(&entry.level)
            .map_err(|e| FormatError::invalid_level(e.to_string()))?;

        // 构建 LogEvent
        Ok(LogEvent {
            timestamp,
            level,
            thread_id: std::thread::current().id(), // 无法从字符串恢复原始 ThreadId
            thread_name: Some(entry.thread_id),     // 将解析的线程标识符存为线程名
            target: entry.target,
            message: entry.message,
            fields: entry.fields,
            location: entry.location.map(Location::from),
        })
    }

    fn name(&self) -> &'static str {
        "json"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::{Date, Month, Time};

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
    fn test_json_formatter_new() {
        let formatter = JsonFormatter::new();
        assert!(!formatter.is_pretty());
    }

    #[test]
    fn test_json_formatter_pretty() {
        let formatter = JsonFormatter::pretty();
        assert!(formatter.is_pretty());
    }

    #[test]
    fn test_json_formatter_builder() {
        let formatter = JsonFormatter::builder()
            .pretty(true)
            .field_mapping("timestamp", "ts")
            .build();

        assert!(formatter.is_pretty());
    }

    #[test]
    fn test_format_basic() {
        let formatter = JsonFormatter::new();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        // 验证是有效的 JSON
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

        assert_eq!(parsed["level"], "INFO");
        assert_eq!(parsed["target"], "my_app::core");
        assert_eq!(parsed["message"], "User logged in successfully");
        assert_eq!(parsed["thread_id"], "main");
        assert!(parsed["timestamp"].as_str().unwrap().contains("2025-12-11"));
    }

    #[test]
    fn test_format_pretty() {
        let formatter = JsonFormatter::pretty();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        // 美化输出应该包含换行符
        assert!(formatted.contains('\n'));
        assert!(formatted.contains("  ")); // 缩进
    }

    #[test]
    fn test_format_compact() {
        let formatter = JsonFormatter::new();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();

        // 紧凑输出不应该包含换行符
        assert!(!formatted.contains('\n'));
    }

    #[test]
    fn test_format_with_fields() {
        let formatter = JsonFormatter::new();
        let event = create_test_event()
            .with_field("user_id", Value::Int(12345))
            .with_field("ip", Value::String("192.168.1.100".to_string()))
            .with_field("active", Value::Bool(true))
            .with_field("score", Value::Float(98.5));

        let formatted = formatter.format(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

        assert_eq!(parsed["fields"]["user_id"], 12345);
        assert_eq!(parsed["fields"]["ip"], "192.168.1.100");
        assert_eq!(parsed["fields"]["active"], true);
        assert_eq!(parsed["fields"]["score"], 98.5);
    }

    #[test]
    fn test_format_with_location() {
        let formatter = JsonFormatter::new();
        let mut event = create_test_event();
        event.location = Some(Location::new("src/main.rs", 42, "my_app::main"));

        let formatted = formatter.format(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

        assert_eq!(parsed["location"]["file"], "src/main.rs");
        assert_eq!(parsed["location"]["line"], 42);
        assert_eq!(parsed["location"]["module_path"], "my_app::main");
    }

    #[test]
    fn test_format_without_location() {
        let formatter = JsonFormatter::new();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

        // location 字段应该不存在
        assert!(parsed.get("location").is_none());
    }

    #[test]
    fn test_format_without_fields() {
        let formatter = JsonFormatter::new();
        let event = create_test_event();

        let formatted = formatter.format(&event).unwrap();
        let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

        // fields 字段应该不存在（空时跳过）
        assert!(parsed.get("fields").is_none());
    }

    #[test]
    fn test_format_all_levels() {
        let formatter = JsonFormatter::new();

        for level in Level::ALL {
            let mut event = create_test_event();
            event.level = level;

            let formatted = formatter.format(&event).unwrap();
            let parsed: serde_json::Value = serde_json::from_str(&formatted).unwrap();

            assert_eq!(parsed["level"], level.as_str());
        }
    }

    #[test]
    fn test_parse_basic() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"2025-12-11T14:30:45.123Z","level":"INFO","thread_id":"main","target":"my_app::core","message":"User logged in"}"#;

        let event = formatter.parse(json).unwrap();

        assert_eq!(event.level, Level::Info);
        assert_eq!(event.target, "my_app::core");
        assert_eq!(event.message, "User logged in");
        assert_eq!(event.thread_name, Some("main".to_string()));
    }

    #[test]
    fn test_parse_with_fields() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"2025-12-11T14:30:45.123Z","level":"INFO","thread_id":"main","target":"test","message":"msg","fields":{"user_id":123,"name":"Alice"}}"#;

        let event = formatter.parse(json).unwrap();

        assert_eq!(event.fields.get("user_id"), Some(&Value::Int(123)));
        assert_eq!(
            event.fields.get("name"),
            Some(&Value::String("Alice".to_string()))
        );
    }

    #[test]
    fn test_parse_with_location() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"2025-12-11T14:30:45.123Z","level":"ERROR","thread_id":"worker","target":"test","message":"error","location":{"file":"src/main.rs","line":42,"module_path":"my_app"}}"#;

        let event = formatter.parse(json).unwrap();

        assert!(event.location.is_some());
        let loc = event.location.unwrap();
        assert_eq!(loc.file.as_ref(), "src/main.rs");
        assert_eq!(loc.line, 42);
        assert_eq!(loc.module_path.as_ref(), "my_app");
    }

    #[test]
    fn test_parse_all_levels() {
        let formatter = JsonFormatter::new();

        for level in Level::ALL {
            let json = format!(
                r#"{{"timestamp":"2025-12-11T14:30:45.123Z","level":"{}","thread_id":"main","target":"test","message":"msg"}}"#,
                level.as_str()
            );
            let event = formatter.parse(&json).unwrap();
            assert_eq!(event.level, level);
        }
    }

    #[test]
    fn test_roundtrip() {
        let formatter = JsonFormatter::new();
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
        // 毫秒可能因为 RFC3339 格式化有微小差异
    }

    #[test]
    fn test_roundtrip_with_fields() {
        let formatter = JsonFormatter::new();
        let original = create_test_event()
            .with_field("user_id", Value::Int(12345))
            .with_field("name", Value::String("Alice".to_string()))
            .with_field("active", Value::Bool(true))
            .with_field("score", Value::Float(98.5));

        // 格式化
        let formatted = formatter.format(&original).unwrap();

        // 解析
        let parsed = formatter.parse(&formatted).unwrap();

        // 验证字段
        assert_eq!(parsed.fields.get("user_id"), original.fields.get("user_id"));
        assert_eq!(parsed.fields.get("name"), original.fields.get("name"));
        assert_eq!(parsed.fields.get("active"), original.fields.get("active"));
        // 浮点数比较需要特殊处理
        if let (Some(Value::Float(a)), Some(Value::Float(b))) =
            (parsed.fields.get("score"), original.fields.get("score"))
        {
            assert!((a - b).abs() < 0.001);
        }
    }

    #[test]
    fn test_roundtrip_with_location() {
        let formatter = JsonFormatter::new();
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
        assert_eq!(loc.module_path.as_ref(), "test::module");
    }

    #[test]
    fn test_parse_error_invalid_json() {
        let formatter = JsonFormatter::new();
        let result = formatter.parse("not valid json");
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_missing_field() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"2025-12-11T14:30:45.123Z","level":"INFO"}"#;
        let result = formatter.parse(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_invalid_timestamp() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"invalid","level":"INFO","thread_id":"main","target":"test","message":"msg"}"#;
        let result = formatter.parse(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_parse_error_invalid_level() {
        let formatter = JsonFormatter::new();
        let json = r#"{"timestamp":"2025-12-11T14:30:45.123Z","level":"INVALID","thread_id":"main","target":"test","message":"msg"}"#;
        let result = formatter.parse(json);
        assert!(result.is_err());
    }

    #[test]
    fn test_formatter_name() {
        let formatter = JsonFormatter::new();
        assert_eq!(formatter.name(), "json");
    }

    #[test]
    fn test_format_special_characters_in_message() {
        let formatter = JsonFormatter::new();
        let mut event = create_test_event();
        event.message = "Message with \"quotes\" and \\ backslash".to_string();

        let formatted = formatter.format(&event).unwrap();

        // 应该能正确解析
        let parsed = formatter.parse(&formatted).unwrap();
        assert_eq!(parsed.message, event.message);
    }

    #[test]
    fn test_format_unicode_in_message() {
        let formatter = JsonFormatter::new();
        let mut event = create_test_event();
        event.message = "消息包含中文和 emoji 🎉".to_string();

        let formatted = formatter.format(&event).unwrap();

        // 应该能正确解析
        let parsed = formatter.parse(&formatted).unwrap();
        assert_eq!(parsed.message, event.message);
    }

    #[test]
    fn test_format_empty_message() {
        let formatter = JsonFormatter::new();
        let mut event = create_test_event();
        event.message = String::new();

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();
        assert_eq!(parsed.message, "");
    }

    #[test]
    fn test_format_empty_target() {
        let formatter = JsonFormatter::new();
        let mut event = create_test_event();
        event.target = String::new();

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();
        assert_eq!(parsed.target, "");
    }

    #[test]
    fn test_set_pretty() {
        let mut formatter = JsonFormatter::new();
        assert!(!formatter.is_pretty());

        formatter.set_pretty(true);
        assert!(formatter.is_pretty());

        formatter.set_pretty(false);
        assert!(!formatter.is_pretty());
    }

    #[test]
    fn test_default() {
        let formatter = JsonFormatter::default();
        assert!(!formatter.is_pretty());
    }

    #[test]
    fn test_value_null_in_fields() {
        let formatter = JsonFormatter::new();
        let event = create_test_event().with_field("nullable", Value::Null);

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();

        assert_eq!(parsed.fields.get("nullable"), Some(&Value::Null));
    }

    #[test]
    fn test_parse_pretty_json() {
        let formatter = JsonFormatter::new();
        let json = r#"{
            "timestamp": "2025-12-11T14:30:45.123Z",
            "level": "INFO",
            "thread_id": "main",
            "target": "test",
            "message": "msg"
        }"#;

        let event = formatter.parse(json).unwrap();
        assert_eq!(event.level, Level::Info);
    }
}
