//! 错误类型模块
//!
//! 定义 log4r 的错误类型，包括错误分类和错误码。
//!
//! # 错误分类
//!
//! - `ConfigError`: 配置相关错误 (错误码 1xxx)
//! - `AppenderError`: 输出目标相关错误 (错误码 2xxx)
//! - `RuntimeError`: 运行时相关错误 (错误码 3xxx)
//! - `SyslogError`: 系统日志相关错误 (错误码 4xxx)
//! - `FormatError`: 格式化相关错误 (错误码 5xxx)
//!
//! # 示例
//!
//! ```rust
//! use log4r::error::{Log4rError, ConfigError, ErrorCode};
//!
//! fn load_config() -> Result<(), Log4rError> {
//!     Err(ConfigError::FileNotFound("config.toml".into()).into())
//! }
//!
//! fn main() {
//!     if let Err(e) = load_config() {
//!         eprintln!("Error [{}]: {}", e.error_code(), e);
//!     }
//! }
//! ```

use std::path::PathBuf;
use thiserror::Error;

/// 错误码 trait
///
/// 所有错误类型都实现此 trait 以提供唯一的错误码
pub trait ErrorCode {
    /// 返回错误码
    fn error_code(&self) -> u32;

    /// 返回错误分类名称
    fn category(&self) -> &'static str;
}

/// Log4r 主错误类型
///
/// 这是 log4r 库的顶层错误类型，包含所有可能的错误变体。
#[derive(Debug, Error)]
pub enum Log4rError {
    /// 配置错误 (错误码 1xxx)
    #[error("Configuration error: {0}")]
    Config(#[from] ConfigError),

    /// Appender 错误 (错误码 2xxx)
    #[error("Appender error: {0}")]
    Appender(#[from] AppenderError),

    /// 运行时错误 (错误码 3xxx)
    #[error("Runtime error: {0}")]
    Runtime(#[from] RuntimeError),

    /// I/O 错误 (错误码 9001)
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// 系统日志错误 (错误码 4xxx)
    #[error("System log error: {0}")]
    Syslog(#[from] SyslogError),

    /// 格式化错误 (错误码 5xxx)
    #[error("Format error: {0}")]
    Format(#[from] FormatError),
}

impl ErrorCode for Log4rError {
    fn error_code(&self) -> u32 {
        match self {
            Log4rError::Config(e) => e.error_code(),
            Log4rError::Appender(e) => e.error_code(),
            Log4rError::Runtime(e) => e.error_code(),
            Log4rError::Io(_) => 9001,
            Log4rError::Syslog(e) => e.error_code(),
            Log4rError::Format(e) => e.error_code(),
        }
    }

    fn category(&self) -> &'static str {
        match self {
            Log4rError::Config(e) => e.category(),
            Log4rError::Appender(e) => e.category(),
            Log4rError::Runtime(e) => e.category(),
            Log4rError::Io(_) => "IO",
            Log4rError::Syslog(e) => e.category(),
            Log4rError::Format(e) => e.category(),
        }
    }
}

impl Log4rError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        match self {
            Log4rError::Config(e) => e.is_recoverable(),
            Log4rError::Appender(e) => e.is_recoverable(),
            Log4rError::Runtime(e) => e.is_recoverable(),
            Log4rError::Io(_) => true, // I/O 错误通常可重试
            Log4rError::Syslog(e) => e.is_recoverable(),
            Log4rError::Format(_) => false, // 格式化错误通常不可恢复
        }
    }
}

// ============================================================================
// 配置错误 (错误码 1xxx)
// ============================================================================

/// 配置错误
///
/// 与配置文件加载、解析、验证相关的错误。
#[derive(Debug, Error)]
pub enum ConfigError {
    /// 文件未找到 (错误码 1001)
    #[error("File not found: {0}")]
    FileNotFound(PathBuf),

    /// 解析错误 (错误码 1002)
    #[error("Parse error: {0}")]
    Parse(String),

    /// 验证错误 (错误码 1003)
    #[error("Validation error: {0}")]
    Validation(String),

    /// 热加载错误 (错误码 1004)
    #[error("Hot reload error: {0}")]
    HotReload(String),

    /// 环境变量错误 (错误码 1005)
    #[error("Environment variable error: {0}")]
    EnvVar(String),

    /// 类型转换错误 (错误码 1006)
    #[error("Type conversion error: {0}")]
    TypeConversion(String),

    /// 环境变量解析错误 (错误码 1010)
    #[error("Environment variable parse error: {var}={value}, expected {expected}")]
    EnvParse {
        /// 环境变量名
        var: String,
        /// 环境变量值
        value: String,
        /// 期望的类型描述
        expected: String,
    },

    /// 配置冲突 (错误码 1007)
    #[error("Configuration conflict: {0}")]
    Conflict(String),

    /// 缺少必需配置 (错误码 1008)
    #[error("Missing required configuration: {0}")]
    MissingRequired(String),

    /// I/O 错误 (错误码 1009)
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
}

impl ErrorCode for ConfigError {
    fn error_code(&self) -> u32 {
        match self {
            ConfigError::FileNotFound(_) => 1001,
            ConfigError::Parse(_) => 1002,
            ConfigError::Validation(_) => 1003,
            ConfigError::HotReload(_) => 1004,
            ConfigError::EnvVar(_) => 1005,
            ConfigError::TypeConversion(_) => 1006,
            ConfigError::Conflict(_) => 1007,
            ConfigError::MissingRequired(_) => 1008,
            ConfigError::Io(_) => 1009,
            ConfigError::EnvParse { .. } => 1010,
        }
    }

    fn category(&self) -> &'static str {
        "CONFIG"
    }
}

impl ConfigError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        match self {
            ConfigError::FileNotFound(_) => false,
            ConfigError::Parse(_) => false,
            ConfigError::Validation(_) => false,
            ConfigError::HotReload(_) => true, // 热加载失败可回退到旧配置
            ConfigError::EnvVar(_) => false,
            ConfigError::TypeConversion(_) => false,
            ConfigError::Conflict(_) => false,
            ConfigError::MissingRequired(_) => false,
            ConfigError::Io(_) => true,
            ConfigError::EnvParse { .. } => false,
        }
    }
}

// ============================================================================
// Appender 错误 (错误码 2xxx)
// ============================================================================

/// Appender 错误
///
/// 与日志输出目标相关的错误。
#[derive(Debug, Error)]
pub enum AppenderError {
    /// I/O 错误 (错误码 2001)
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// 配置错误 (错误码 2002)
    #[error("Configuration error: {0}")]
    Config(String),

    /// 连接错误 (错误码 2003)
    #[error("Connection error: {0}")]
    Connection(String),

    /// 权限错误 (错误码 2004)
    #[error("Permission denied: {0}")]
    Permission(String),

    /// 缓冲区满 (错误码 2005)
    #[error("Buffer full: {0}")]
    BufferFull(String),

    /// 文件轮转错误 (错误码 2006)
    #[error("Rolling error: {0}")]
    Rolling(String),

    /// 压缩错误 (错误码 2007)
    #[error("Compression error: {0}")]
    Compression(String),

    /// 数据库错误 (错误码 2008)
    #[error("Database error: {0}")]
    Database(String),

    /// Appender 已关闭 (错误码 2009)
    #[error("Appender closed: {0}")]
    Closed(String),

    /// 写入超时 (错误码 2010)
    #[error("Write timeout: {0}")]
    Timeout(String),
}

impl ErrorCode for AppenderError {
    fn error_code(&self) -> u32 {
        match self {
            AppenderError::Io(_) => 2001,
            AppenderError::Config(_) => 2002,
            AppenderError::Connection(_) => 2003,
            AppenderError::Permission(_) => 2004,
            AppenderError::BufferFull(_) => 2005,
            AppenderError::Rolling(_) => 2006,
            AppenderError::Compression(_) => 2007,
            AppenderError::Database(_) => 2008,
            AppenderError::Closed(_) => 2009,
            AppenderError::Timeout(_) => 2010,
        }
    }

    fn category(&self) -> &'static str {
        "APPENDER"
    }
}

impl AppenderError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        match self {
            AppenderError::Io(_) => true,
            AppenderError::Config(_) => false,
            AppenderError::Connection(_) => true, // 连接错误可重试
            AppenderError::Permission(_) => false,
            AppenderError::BufferFull(_) => true, // 缓冲区满可等待
            AppenderError::Rolling(_) => true,
            AppenderError::Compression(_) => true,
            AppenderError::Database(_) => true, // 数据库错误可重试
            AppenderError::Closed(_) => false,
            AppenderError::Timeout(_) => true, // 超时可重试
        }
    }
}

// ============================================================================
// 运行时错误 (错误码 3xxx)
// ============================================================================

/// 运行时错误
///
/// 与异步运行时、通道、批处理相关的错误。
#[derive(Debug, Error)]
pub enum RuntimeError {
    /// 通道发送错误 (错误码 3001)
    #[error("Channel send error: {0}")]
    ChannelSend(String),

    /// 通道接收错误 (错误码 3002)
    #[error("Channel receive error: {0}")]
    ChannelReceive(String),

    /// 关闭错误 (错误码 3003)
    #[error("Shutdown error: {0}")]
    Shutdown(String),

    /// 初始化错误 (错误码 3004)
    #[error("Initialization error: {0}")]
    Init(String),

    /// 批处理错误 (错误码 3005)
    #[error("Batch processing error: {0}")]
    BatchProcessing(String),

    /// 背压错误 (错误码 3006)
    #[error("Backpressure error: {0}")]
    Backpressure(String),

    /// 任务执行错误 (错误码 3007)
    #[error("Task execution error: {0}")]
    TaskExecution(String),

    /// 运行时已停止 (错误码 3008)
    #[error("Runtime stopped: {0}")]
    Stopped(String),
}

impl ErrorCode for RuntimeError {
    fn error_code(&self) -> u32 {
        match self {
            RuntimeError::ChannelSend(_) => 3001,
            RuntimeError::ChannelReceive(_) => 3002,
            RuntimeError::Shutdown(_) => 3003,
            RuntimeError::Init(_) => 3004,
            RuntimeError::BatchProcessing(_) => 3005,
            RuntimeError::Backpressure(_) => 3006,
            RuntimeError::TaskExecution(_) => 3007,
            RuntimeError::Stopped(_) => 3008,
        }
    }

    fn category(&self) -> &'static str {
        "RUNTIME"
    }
}

impl RuntimeError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        match self {
            RuntimeError::ChannelSend(_) => true, // 可重试
            RuntimeError::ChannelReceive(_) => true,
            RuntimeError::Shutdown(_) => false,
            RuntimeError::Init(_) => false,
            RuntimeError::BatchProcessing(_) => true,
            RuntimeError::Backpressure(_) => true, // 等待后可重试
            RuntimeError::TaskExecution(_) => true,
            RuntimeError::Stopped(_) => false,
        }
    }
}

// ============================================================================
// 系统日志错误 (错误码 4xxx)
// ============================================================================

/// 系统日志错误
///
/// 与操作系统日志系统集成相关的错误。
#[derive(Debug, Error)]
pub enum SyslogError {
    /// Windows Event Log 错误 (错误码 4001)
    #[error("Windows Event Log error: {0}")]
    WindowsEventLog(String),

    /// macOS Console 错误 (错误码 4002)
    #[error("macOS Console error: {0}")]
    MacOsConsole(String),

    /// Linux journal 错误 (错误码 4003)
    #[error("Linux journal error: {0}")]
    LinuxJournal(String),

    /// 平台不支持 (错误码 4004)
    #[error("Platform not supported")]
    Unsupported,

    /// 注册错误 (错误码 4005)
    #[error("Registration error: {0}")]
    Registration(String),

    /// 权限不足 (错误码 4006)
    #[error("Insufficient permissions: {0}")]
    InsufficientPermissions(String),
}

impl ErrorCode for SyslogError {
    fn error_code(&self) -> u32 {
        match self {
            SyslogError::WindowsEventLog(_) => 4001,
            SyslogError::MacOsConsole(_) => 4002,
            SyslogError::LinuxJournal(_) => 4003,
            SyslogError::Unsupported => 4004,
            SyslogError::Registration(_) => 4005,
            SyslogError::InsufficientPermissions(_) => 4006,
        }
    }

    fn category(&self) -> &'static str {
        "SYSLOG"
    }
}

impl SyslogError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        match self {
            SyslogError::WindowsEventLog(_) => true, // 可重试
            SyslogError::MacOsConsole(_) => true,
            SyslogError::LinuxJournal(_) => true,
            SyslogError::Unsupported => false,
            SyslogError::Registration(_) => true,
            SyslogError::InsufficientPermissions(_) => false,
        }
    }
}

// ============================================================================
// 格式化错误 (错误码 5xxx)
// ============================================================================

/// 格式化错误
///
/// 与日志格式化和解析相关的错误。
#[derive(Debug, Error)]
pub enum FormatError {
    /// 格式化失败 (错误码 5001)
    #[error("Formatting failed: {0}")]
    Format(String),

    /// 解析失败 (错误码 5002)
    #[error("Parse failed: {0}")]
    Parse(String),

    /// 无效模式 (错误码 5003)
    #[error("Invalid pattern: {0}")]
    InvalidPattern(String),

    /// JSON 序列化错误 (错误码 5004)
    #[error("JSON serialization error: {0}")]
    JsonSerialization(String),

    /// JSON 反序列化错误 (错误码 5005)
    #[error("JSON deserialization error: {0}")]
    JsonDeserialization(String),

    /// 编码错误 (错误码 5006)
    #[error("Encoding error: {0}")]
    Encoding(String),
}

impl ErrorCode for FormatError {
    fn error_code(&self) -> u32 {
        match self {
            FormatError::Format(_) => 5001,
            FormatError::Parse(_) => 5002,
            FormatError::InvalidPattern(_) => 5003,
            FormatError::JsonSerialization(_) => 5004,
            FormatError::JsonDeserialization(_) => 5005,
            FormatError::Encoding(_) => 5006,
        }
    }

    fn category(&self) -> &'static str {
        "FORMAT"
    }
}

impl FormatError {
    /// 检查错误是否可恢复
    pub fn is_recoverable(&self) -> bool {
        false // 格式化错误通常不可恢复
    }
}

// ============================================================================
// 结果类型别名
// ============================================================================

/// Log4r 操作的结果类型
pub type Result<T> = std::result::Result<T, Log4rError>;

/// 配置操作的结果类型
pub type ConfigResult<T> = std::result::Result<T, ConfigError>;

/// Appender 操作的结果类型
pub type AppenderResult<T> = std::result::Result<T, AppenderError>;

/// 运行时操作的结果类型
pub type RuntimeResult<T> = std::result::Result<T, RuntimeError>;

/// 系统日志操作的结果类型
pub type SyslogResult<T> = std::result::Result<T, SyslogError>;

/// 格式化操作的结果类型
pub type FormatResult<T> = std::result::Result<T, FormatError>;

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_config_error_codes() {
        assert_eq!(ConfigError::FileNotFound("test".into()).error_code(), 1001);
        assert_eq!(ConfigError::Parse("test".into()).error_code(), 1002);
        assert_eq!(ConfigError::Validation("test".into()).error_code(), 1003);
        assert_eq!(ConfigError::HotReload("test".into()).error_code(), 1004);
        assert_eq!(ConfigError::EnvVar("test".into()).error_code(), 1005);
        assert_eq!(
            ConfigError::TypeConversion("test".into()).error_code(),
            1006
        );
        assert_eq!(ConfigError::Conflict("test".into()).error_code(), 1007);
        assert_eq!(
            ConfigError::MissingRequired("test".into()).error_code(),
            1008
        );
    }

    #[test]
    fn test_appender_error_codes() {
        assert_eq!(AppenderError::Config("test".into()).error_code(), 2002);
        assert_eq!(AppenderError::Connection("test".into()).error_code(), 2003);
        assert_eq!(AppenderError::Permission("test".into()).error_code(), 2004);
        assert_eq!(AppenderError::BufferFull("test".into()).error_code(), 2005);
        assert_eq!(AppenderError::Rolling("test".into()).error_code(), 2006);
        assert_eq!(AppenderError::Compression("test".into()).error_code(), 2007);
        assert_eq!(AppenderError::Database("test".into()).error_code(), 2008);
        assert_eq!(AppenderError::Closed("test".into()).error_code(), 2009);
        assert_eq!(AppenderError::Timeout("test".into()).error_code(), 2010);
    }

    #[test]
    fn test_runtime_error_codes() {
        assert_eq!(RuntimeError::ChannelSend("test".into()).error_code(), 3001);
        assert_eq!(
            RuntimeError::ChannelReceive("test".into()).error_code(),
            3002
        );
        assert_eq!(RuntimeError::Shutdown("test".into()).error_code(), 3003);
        assert_eq!(RuntimeError::Init("test".into()).error_code(), 3004);
        assert_eq!(
            RuntimeError::BatchProcessing("test".into()).error_code(),
            3005
        );
        assert_eq!(RuntimeError::Backpressure("test".into()).error_code(), 3006);
        assert_eq!(
            RuntimeError::TaskExecution("test".into()).error_code(),
            3007
        );
        assert_eq!(RuntimeError::Stopped("test".into()).error_code(), 3008);
    }

    #[test]
    fn test_syslog_error_codes() {
        assert_eq!(
            SyslogError::WindowsEventLog("test".into()).error_code(),
            4001
        );
        assert_eq!(SyslogError::MacOsConsole("test".into()).error_code(), 4002);
        assert_eq!(SyslogError::LinuxJournal("test".into()).error_code(), 4003);
        assert_eq!(SyslogError::Unsupported.error_code(), 4004);
        assert_eq!(SyslogError::Registration("test".into()).error_code(), 4005);
        assert_eq!(
            SyslogError::InsufficientPermissions("test".into()).error_code(),
            4006
        );
    }

    #[test]
    fn test_format_error_codes() {
        assert_eq!(FormatError::Format("test".into()).error_code(), 5001);
        assert_eq!(FormatError::Parse("test".into()).error_code(), 5002);
        assert_eq!(
            FormatError::InvalidPattern("test".into()).error_code(),
            5003
        );
        assert_eq!(
            FormatError::JsonSerialization("test".into()).error_code(),
            5004
        );
        assert_eq!(
            FormatError::JsonDeserialization("test".into()).error_code(),
            5005
        );
        assert_eq!(FormatError::Encoding("test".into()).error_code(), 5006);
    }

    #[test]
    fn test_error_categories() {
        assert_eq!(ConfigError::Parse("test".into()).category(), "CONFIG");
        assert_eq!(AppenderError::Config("test".into()).category(), "APPENDER");
        assert_eq!(RuntimeError::Init("test".into()).category(), "RUNTIME");
        assert_eq!(SyslogError::Unsupported.category(), "SYSLOG");
        assert_eq!(FormatError::Parse("test".into()).category(), "FORMAT");
    }

    #[test]
    fn test_error_conversion() {
        // ConfigError -> Log4rError
        let config_err = ConfigError::Parse("invalid toml".into());
        let log4r_err: Log4rError = config_err.into();
        assert_eq!(log4r_err.error_code(), 1002);
        assert_eq!(log4r_err.category(), "CONFIG");

        // AppenderError -> Log4rError
        let appender_err = AppenderError::Connection("timeout".into());
        let log4r_err: Log4rError = appender_err.into();
        assert_eq!(log4r_err.error_code(), 2003);
        assert_eq!(log4r_err.category(), "APPENDER");
    }

    #[test]
    fn test_is_recoverable() {
        // 可恢复的错误
        assert!(AppenderError::Connection("timeout".into()).is_recoverable());
        assert!(RuntimeError::ChannelSend("full".into()).is_recoverable());
        assert!(ConfigError::HotReload("failed".into()).is_recoverable());

        // 不可恢复的错误
        assert!(!ConfigError::FileNotFound("config.toml".into()).is_recoverable());
        assert!(!AppenderError::Permission("denied".into()).is_recoverable());
        assert!(!RuntimeError::Init("failed".into()).is_recoverable());
        assert!(!SyslogError::Unsupported.is_recoverable());
        assert!(!FormatError::Parse("invalid".into()).is_recoverable());
    }

    #[test]
    fn test_error_display() {
        let err = ConfigError::FileNotFound("/path/to/config.toml".into());
        assert_eq!(err.to_string(), "File not found: /path/to/config.toml");

        let err = AppenderError::Permission("write access denied".into());
        assert_eq!(err.to_string(), "Permission denied: write access denied");

        let err = RuntimeError::Shutdown("timeout waiting for flush".into());
        assert_eq!(err.to_string(), "Shutdown error: timeout waiting for flush");

        let err = SyslogError::Unsupported;
        assert_eq!(err.to_string(), "Platform not supported");

        let err = FormatError::InvalidPattern("%invalid".into());
        assert_eq!(err.to_string(), "Invalid pattern: %invalid");
    }

    #[test]
    fn test_log4r_error_is_recoverable() {
        let err: Log4rError = AppenderError::Connection("timeout".into()).into();
        assert!(err.is_recoverable());

        let err: Log4rError = ConfigError::FileNotFound("config.toml".into()).into();
        assert!(!err.is_recoverable());
    }
}
