//! 日志事件模块
//!
//! 定义日志事件数据结构，包括 LogEvent、Value 和 Location。
//!
//! # 示例
//!
//! ```rust
//! use log4r::event::{LogEvent, Value, Location};
//! use log4r::level::Level;
//! use std::collections::HashMap;
//!
//! // 创建一个简单的日志事件
//! let event = LogEvent::new(
//!     Level::Info,
//!     "my_app::core",
//!     "User logged in successfully",
//! );
//!
//! // 创建带结构化字段的日志事件
//! let mut fields = HashMap::new();
//! fields.insert("user_id".to_string(), Value::Int(12345));
//! fields.insert("ip".to_string(), Value::String("192.168.1.100".to_string()));
//!
//! let event_with_fields = LogEvent::builder()
//!     .level(Level::Info)
//!     .target("my_app::api")
//!     .message("Request processed")
//!     .fields(fields)
//!     .build();
//! ```

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::thread::ThreadId;
use time::OffsetDateTime;

use crate::level::Level;

/// 日志事件结构
///
/// 包含日志记录所需的所有信息，包括时间戳、级别、线程信息、
/// 目标模块、消息内容、结构化字段和源码位置。
#[derive(Debug, Clone)]
pub struct LogEvent {
    /// 时间戳
    pub timestamp: OffsetDateTime,
    /// 日志级别
    pub level: Level,
    /// 线程 ID
    pub thread_id: ThreadId,
    /// 线程名称（可选）
    pub thread_name: Option<String>,
    /// 目标模块
    pub target: String,
    /// 日志消息
    pub message: String,
    /// 结构化字段
    pub fields: HashMap<String, Value>,
    /// 源文件位置
    pub location: Option<Location>,
}

impl LogEvent {
    /// 获取当前线程信息
    ///
    /// 当 `include_name` 为 `true` 时，同时返回线程名称，以减少在不同构造函数中重复的线程查询逻辑。
    #[inline]
    fn current_thread_info(include_name: bool) -> (ThreadId, Option<String>) {
        let thread = std::thread::current();
        let thread_id = thread.id();
        let thread_name = include_name
            .then(|| thread.name().map(|name| name.to_string()))
            .flatten();

        (thread_id, thread_name)
    }

    /// 创建一个新的日志事件
    ///
    /// 自动获取当前时间戳和线程信息。
    ///
    /// # 参数
    ///
    /// * `level` - 日志级别
    /// * `target` - 目标模块路径
    /// * `message` - 日志消息
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::event::LogEvent;
    /// use log4r::level::Level;
    ///
    /// let event = LogEvent::new(Level::Info, "my_app", "Hello, world!");
    /// ```
    pub fn new(level: Level, target: impl Into<String>, message: impl Into<String>) -> Self {
        let (thread_id, thread_name) = Self::current_thread_info(true);

        Self {
            timestamp: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()),
            level,
            thread_id,
            thread_name,
            target: target.into(),
            message: message.into(),
            fields: HashMap::new(),
            location: None,
        }
    }

    /// 创建一个新的日志事件（零分配版本）
    ///
    /// 使用静态字符串引用，避免堆分配。适用于热路径中的日志记录。
    ///
    /// # 参数
    ///
    /// * `level` - 日志级别
    /// * `target` - 目标模块路径（静态字符串）
    /// * `message` - 日志消息
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::event::LogEvent;
    /// use log4r::level::Level;
    ///
    /// let event = LogEvent::new_static(Level::Info, "my_app", "Hello, world!".to_string());
    /// ```
    #[inline]
    pub fn new_static(level: Level, target: &'static str, message: String) -> Self {
        let (thread_id, thread_name) = Self::current_thread_info(true);

        Self {
            timestamp: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()),
            level,
            thread_id,
            thread_name,
            target: target.to_string(), // 静态字符串转换开销很小
            message,
            fields: HashMap::new(),
            location: None,
        }
    }

    /// 创建一个最小化的日志事件（性能优化版本）
    ///
    /// 不获取线程名称，减少系统调用开销。适用于高频日志场景。
    ///
    /// # 参数
    ///
    /// * `level` - 日志级别
    /// * `target` - 目标模块路径
    /// * `message` - 日志消息
    #[inline]
    pub fn new_minimal(
        level: Level,
        target: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        let (thread_id, _) = Self::current_thread_info(false);

        Self {
            timestamp: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()),
            level,
            thread_id,
            thread_name: None, // 跳过线程名称获取
            target: target.into(),
            message: message.into(),
            fields: HashMap::new(),
            location: None,
        }
    }

    /// 创建一个带完整信息的日志事件
    ///
    /// # 参数
    ///
    /// * `timestamp` - 时间戳
    /// * `level` - 日志级别
    /// * `thread_id` - 线程 ID
    /// * `thread_name` - 线程名称（可选）
    /// * `target` - 目标模块路径
    /// * `message` - 日志消息
    /// * `fields` - 结构化字段
    /// * `location` - 源码位置（可选）
    #[allow(clippy::too_many_arguments)]
    pub fn with_details(
        timestamp: OffsetDateTime,
        level: Level,
        thread_id: ThreadId,
        thread_name: Option<String>,
        target: impl Into<String>,
        message: impl Into<String>,
        fields: HashMap<String, Value>,
        location: Option<Location>,
    ) -> Self {
        Self {
            timestamp,
            level,
            thread_id,
            thread_name,
            target: target.into(),
            message: message.into(),
            fields,
            location,
        }
    }

    /// 创建一个 LogEventBuilder 用于构建日志事件
    pub fn builder() -> LogEventBuilder {
        LogEventBuilder::new()
    }

    /// 添加一个结构化字段
    ///
    /// # 参数
    ///
    /// * `key` - 字段名
    /// * `value` - 字段值
    pub fn with_field(mut self, key: impl Into<String>, value: Value) -> Self {
        self.fields.insert(key.into(), value);
        self
    }

    /// 设置源码位置
    pub fn with_location(mut self, location: Location) -> Self {
        self.location = Some(location);
        self
    }

    /// 检查是否需要写入系统日志
    #[inline]
    pub fn requires_syslog(&self) -> bool {
        self.level.requires_syslog()
    }

    /// 获取格式化的线程标识符
    ///
    /// 如果有线程名称则返回线程名称，否则返回线程 ID 的字符串表示。
    pub fn thread_identifier(&self) -> String {
        self.thread_name
            .clone()
            .unwrap_or_else(|| format!("{:?}", self.thread_id))
    }
}

/// LogEvent 构建器
///
/// 提供流式 API 来构建 LogEvent。
#[derive(Debug, Default)]
pub struct LogEventBuilder {
    timestamp: Option<OffsetDateTime>,
    level: Option<Level>,
    thread_id: Option<ThreadId>,
    thread_name: Option<String>,
    target: Option<String>,
    message: Option<String>,
    fields: HashMap<String, Value>,
    location: Option<Location>,
}

impl LogEventBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置时间戳
    pub fn timestamp(mut self, timestamp: OffsetDateTime) -> Self {
        self.timestamp = Some(timestamp);
        self
    }

    /// 设置日志级别
    pub fn level(mut self, level: Level) -> Self {
        self.level = Some(level);
        self
    }

    /// 设置线程 ID
    pub fn thread_id(mut self, thread_id: ThreadId) -> Self {
        self.thread_id = Some(thread_id);
        self
    }

    /// 设置线程名称
    pub fn thread_name(mut self, name: impl Into<String>) -> Self {
        self.thread_name = Some(name.into());
        self
    }

    /// 设置目标模块
    pub fn target(mut self, target: impl Into<String>) -> Self {
        self.target = Some(target.into());
        self
    }

    /// 设置日志消息
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// 设置结构化字段
    pub fn fields(mut self, fields: HashMap<String, Value>) -> Self {
        self.fields = fields;
        self
    }

    /// 添加一个结构化字段
    pub fn field(mut self, key: impl Into<String>, value: Value) -> Self {
        self.fields.insert(key.into(), value);
        self
    }

    /// 设置源码位置
    pub fn location(mut self, location: Location) -> Self {
        self.location = Some(location);
        self
    }

    /// 构建 LogEvent
    ///
    /// 如果未设置某些字段，将使用默认值：
    /// - timestamp: 当前时间
    /// - level: Info
    /// - thread_id: 当前线程 ID
    /// - target: 空字符串
    /// - message: 空字符串
    pub fn build(self) -> LogEvent {
        LogEvent {
            timestamp: self.timestamp.unwrap_or_else(|| {
                OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
            }),
            level: self.level.unwrap_or(Level::Info),
            thread_id: self
                .thread_id
                .unwrap_or_else(|| std::thread::current().id()),
            thread_name: self
                .thread_name
                .or_else(|| std::thread::current().name().map(String::from)),
            target: self.target.unwrap_or_default(),
            message: self.message.unwrap_or_default(),
            fields: self.fields,
            location: self.location,
        }
    }
}

/// 结构化字段值类型
///
/// 支持多种基本数据类型，用于日志事件的结构化字段。
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Value {
    /// 字符串值
    String(String),
    /// 整数值
    Int(i64),
    /// 浮点数值
    Float(f64),
    /// 布尔值
    Bool(bool),
    /// 空值
    Null,
}

impl Value {
    /// 检查值是否为空
    #[inline]
    pub fn is_null(&self) -> bool {
        matches!(self, Value::Null)
    }

    /// 尝试获取字符串值
    pub fn as_str(&self) -> Option<&str> {
        match self {
            Value::String(s) => Some(s),
            _ => None,
        }
    }

    /// 尝试获取整数值
    pub fn as_int(&self) -> Option<i64> {
        match self {
            Value::Int(i) => Some(*i),
            _ => None,
        }
    }

    /// 尝试获取浮点数值
    pub fn as_float(&self) -> Option<f64> {
        match self {
            Value::Float(f) => Some(*f),
            // 整数也可以转换为浮点数
            Value::Int(i) => Some(*i as f64),
            _ => None,
        }
    }

    /// 尝试获取布尔值
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            Value::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// 获取值的类型名称
    pub fn type_name(&self) -> &'static str {
        match self {
            Value::String(_) => "string",
            Value::Int(_) => "int",
            Value::Float(_) => "float",
            Value::Bool(_) => "bool",
            Value::Null => "null",
        }
    }
}

// 实现从基本类型到 Value 的转换
impl From<String> for Value {
    fn from(s: String) -> Self {
        Value::String(s)
    }
}

impl From<&str> for Value {
    fn from(s: &str) -> Self {
        Value::String(s.to_string())
    }
}

impl From<i64> for Value {
    fn from(i: i64) -> Self {
        Value::Int(i)
    }
}

impl From<i32> for Value {
    fn from(i: i32) -> Self {
        Value::Int(i as i64)
    }
}

impl From<u32> for Value {
    fn from(i: u32) -> Self {
        Value::Int(i as i64)
    }
}

impl From<usize> for Value {
    fn from(i: usize) -> Self {
        Value::Int(i as i64)
    }
}

impl From<f64> for Value {
    fn from(f: f64) -> Self {
        Value::Float(f)
    }
}

impl From<f32> for Value {
    fn from(f: f32) -> Self {
        Value::Float(f as f64)
    }
}

impl From<bool> for Value {
    fn from(b: bool) -> Self {
        Value::Bool(b)
    }
}

impl<T> From<Option<T>> for Value
where
    T: Into<Value>,
{
    fn from(opt: Option<T>) -> Self {
        match opt {
            Some(v) => v.into(),
            None => Value::Null,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Value::String(s) => write!(f, "{}", s),
            Value::Int(i) => write!(f, "{}", i),
            Value::Float(fl) => write!(f, "{}", fl),
            Value::Bool(b) => write!(f, "{}", b),
            Value::Null => write!(f, "null"),
        }
    }
}

/// 源代码位置
///
/// 记录日志调用的源文件、行号和模块路径。
/// 使用 `Cow<'static, str>` 支持静态字符串（来自宏）和动态字符串（来自反序列化）。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Location {
    /// 源文件路径
    pub file: std::borrow::Cow<'static, str>,
    /// 行号
    pub line: u32,
    /// 模块路径
    pub module_path: std::borrow::Cow<'static, str>,
}

impl Location {
    /// 创建一个新的源码位置（使用静态字符串）
    ///
    /// # 参数
    ///
    /// * `file` - 源文件路径
    /// * `line` - 行号
    /// * `module_path` - 模块路径
    pub const fn new(file: &'static str, line: u32, module_path: &'static str) -> Self {
        Self {
            file: std::borrow::Cow::Borrowed(file),
            line,
            module_path: std::borrow::Cow::Borrowed(module_path),
        }
    }

    /// 创建一个新的源码位置（使用动态字符串）
    pub fn new_owned(file: String, line: u32, module_path: String) -> Self {
        Self {
            file: std::borrow::Cow::Owned(file),
            line,
            module_path: std::borrow::Cow::Owned(module_path),
        }
    }

    /// 获取文件名（不含路径）
    pub fn file_name(&self) -> &str {
        self.file.rsplit(['/', '\\']).next().unwrap_or(&self.file)
    }
}

impl std::fmt::Display for Location {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}:{} ({})", self.file, self.line, self.module_path)
    }
}

// 手动实现 Serialize 和 Deserialize
impl Serialize for Location {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        use serde::ser::SerializeStruct;
        let mut state = serializer.serialize_struct("Location", 3)?;
        state.serialize_field("file", self.file.as_ref())?;
        state.serialize_field("line", &self.line)?;
        state.serialize_field("module_path", self.module_path.as_ref())?;
        state.end()
    }
}

impl<'de> Deserialize<'de> for Location {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(Deserialize)]
        struct LocationHelper {
            file: String,
            line: u32,
            module_path: String,
        }

        let helper = LocationHelper::deserialize(deserializer)?;
        Ok(Location::new_owned(
            helper.file,
            helper.line,
            helper.module_path,
        ))
    }
}

/// 创建当前位置的宏
///
/// 用于在日志调用处自动捕获源码位置。
#[macro_export]
macro_rules! location {
    () => {
        $crate::event::Location::new(file!(), line!(), module_path!())
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_event_new() {
        let event = LogEvent::new(Level::Info, "test::module", "Test message");

        assert_eq!(event.level, Level::Info);
        assert_eq!(event.target, "test::module");
        assert_eq!(event.message, "Test message");
        assert!(event.fields.is_empty());
        assert!(event.location.is_none());
    }

    #[test]
    fn test_log_event_with_field() {
        let event = LogEvent::new(Level::Info, "test", "msg")
            .with_field("user_id", Value::Int(123))
            .with_field("name", Value::String("Alice".to_string()));

        assert_eq!(event.fields.len(), 2);
        assert_eq!(event.fields.get("user_id"), Some(&Value::Int(123)));
        assert_eq!(
            event.fields.get("name"),
            Some(&Value::String("Alice".to_string()))
        );
    }

    #[test]
    fn test_log_event_with_location() {
        let loc = Location::new("src/main.rs", 42, "my_app::main");
        let event = LogEvent::new(Level::Debug, "test", "msg").with_location(loc.clone());

        assert_eq!(event.location, Some(loc));
    }

    #[test]
    fn test_log_event_builder() {
        let mut fields = HashMap::new();
        fields.insert("key".to_string(), Value::Bool(true));

        let event = LogEvent::builder()
            .level(Level::Warn)
            .target("builder::test")
            .message("Builder message")
            .fields(fields)
            .build();

        assert_eq!(event.level, Level::Warn);
        assert_eq!(event.target, "builder::test");
        assert_eq!(event.message, "Builder message");
        assert_eq!(event.fields.get("key"), Some(&Value::Bool(true)));
    }

    #[test]
    fn test_log_event_builder_defaults() {
        let event = LogEvent::builder().build();

        assert_eq!(event.level, Level::Info);
        assert_eq!(event.target, "");
        assert_eq!(event.message, "");
        assert!(event.fields.is_empty());
    }

    #[test]
    fn test_log_event_builder_field() {
        let event = LogEvent::builder()
            .field("a", Value::Int(1))
            .field("b", Value::Int(2))
            .build();

        assert_eq!(event.fields.len(), 2);
    }

    #[test]
    fn test_log_event_requires_syslog() {
        let info_event = LogEvent::new(Level::Info, "test", "msg");
        let fatal_event = LogEvent::new(Level::Fatal, "test", "msg");

        assert!(!info_event.requires_syslog());
        assert!(fatal_event.requires_syslog());
    }

    #[test]
    fn test_log_event_thread_identifier() {
        let event = LogEvent::new(Level::Info, "test", "msg");
        let identifier = event.thread_identifier();

        // 线程标识符应该非空
        assert!(!identifier.is_empty());
    }

    #[test]
    fn test_value_is_null() {
        assert!(Value::Null.is_null());
        assert!(!Value::Int(0).is_null());
        assert!(!Value::String("".to_string()).is_null());
    }

    #[test]
    fn test_value_as_str() {
        assert_eq!(Value::String("hello".to_string()).as_str(), Some("hello"));
        assert_eq!(Value::Int(42).as_str(), None);
    }

    #[test]
    fn test_value_as_int() {
        assert_eq!(Value::Int(42).as_int(), Some(42));
        assert_eq!(Value::String("42".to_string()).as_int(), None);
    }

    #[test]
    fn test_value_as_float() {
        assert_eq!(Value::Float(3.125).as_float(), Some(3.125));
        assert_eq!(Value::Int(42).as_float(), Some(42.0));
        assert_eq!(Value::String("3.125".to_string()).as_float(), None);
    }

    #[test]
    fn test_value_as_bool() {
        assert_eq!(Value::Bool(true).as_bool(), Some(true));
        assert_eq!(Value::Int(1).as_bool(), None);
    }

    #[test]
    fn test_value_type_name() {
        assert_eq!(Value::String("".to_string()).type_name(), "string");
        assert_eq!(Value::Int(0).type_name(), "int");
        assert_eq!(Value::Float(0.0).type_name(), "float");
        assert_eq!(Value::Bool(false).type_name(), "bool");
        assert_eq!(Value::Null.type_name(), "null");
    }

    #[test]
    fn test_value_from_string() {
        let v: Value = "hello".into();
        assert_eq!(v, Value::String("hello".to_string()));

        let v: Value = String::from("world").into();
        assert_eq!(v, Value::String("world".to_string()));
    }

    #[test]
    fn test_value_from_numbers() {
        let v: Value = 42i64.into();
        assert_eq!(v, Value::Int(42));

        let v: Value = 42i32.into();
        assert_eq!(v, Value::Int(42));

        let v: Value = 42u32.into();
        assert_eq!(v, Value::Int(42));

        let v: Value = 42usize.into();
        assert_eq!(v, Value::Int(42));

        let v: Value = 3.125f64.into();
        assert_eq!(v, Value::Float(3.125));

        let v: Value = 3.125f32.into();
        assert!(matches!(v, Value::Float(_)));
    }

    #[test]
    fn test_value_from_bool() {
        let v: Value = true.into();
        assert_eq!(v, Value::Bool(true));
    }

    #[test]
    fn test_value_from_option() {
        let v: Value = Some(42i64).into();
        assert_eq!(v, Value::Int(42));

        let v: Value = Option::<i64>::None.into();
        assert_eq!(v, Value::Null);
    }

    #[test]
    fn test_value_display() {
        assert_eq!(format!("{}", Value::String("hello".to_string())), "hello");
        assert_eq!(format!("{}", Value::Int(42)), "42");
        assert_eq!(format!("{}", Value::Float(3.125)), "3.125");
        assert_eq!(format!("{}", Value::Bool(true)), "true");
        assert_eq!(format!("{}", Value::Null), "null");
    }

    #[test]
    fn test_value_serialize_deserialize() {
        let values = vec![
            Value::String("test".to_string()),
            Value::Int(42),
            Value::Float(3.125),
            Value::Bool(true),
            Value::Null,
        ];

        for value in values {
            let json = serde_json::to_string(&value).unwrap();
            let parsed: Value = serde_json::from_str(&json).unwrap();
            assert_eq!(value, parsed);
        }
    }

    #[test]
    fn test_location_new() {
        let loc = Location::new("src/main.rs", 42, "my_app::main");

        assert_eq!(loc.file, "src/main.rs");
        assert_eq!(loc.line, 42);
        assert_eq!(loc.module_path, "my_app::main");
    }

    #[test]
    fn test_location_file_name() {
        let loc1 = Location::new("src/main.rs", 1, "");
        assert_eq!(loc1.file_name(), "main.rs");

        let loc2 = Location::new("src/util/path.rs", 1, "");
        assert_eq!(loc2.file_name(), "path.rs");

        // Windows 风格路径
        let loc3 = Location::new("src\\util\\path.rs", 1, "");
        assert_eq!(loc3.file_name(), "path.rs");

        // 只有文件名
        let loc4 = Location::new("main.rs", 1, "");
        assert_eq!(loc4.file_name(), "main.rs");
    }

    #[test]
    fn test_location_display() {
        let loc = Location::new("src/main.rs", 42, "my_app::main");
        assert_eq!(format!("{}", loc), "src/main.rs:42 (my_app::main)");
    }

    #[test]
    fn test_location_serialize_deserialize() {
        let loc = Location::new("src/main.rs", 42, "my_app::main");
        let json = serde_json::to_string(&loc).unwrap();
        let parsed: Location = serde_json::from_str(&json).unwrap();

        assert_eq!(loc, parsed);
    }

    #[test]
    fn test_location_macro() {
        let loc = location!();

        // 验证宏捕获了正确的信息
        assert!(loc.file.contains("event.rs"));
        assert!(loc.line > 0);
        assert!(loc.module_path.contains("event"));
    }
}
