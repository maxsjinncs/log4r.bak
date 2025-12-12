//! 系统日志模块
//!
//! 提供跨平台系统日志统一接口，支持：
//! - Windows Event Log
//! - macOS Console.app (os_log)
//! - Linux systemd journal
//!
//! # 概述
//!
//! 系统日志模块为 FATAL 级别日志提供同步写入系统日志的能力。
//! 当 FATAL 日志写入系统日志失败时，会生成 ERROR 级别日志记录失败详情。
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::appender::syslog::SystemLogAppender;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建系统日志 Appender
//! let appender = SystemLogAppender::new("my_app").unwrap();
//!
//! // 写入 FATAL 日志到系统日志
//! let event = LogEvent::new(Level::Fatal, "my_app::core", "Critical error occurred");
//! if let Err(e) = appender.write_fatal_sync(&event) {
//!     eprintln!("Failed to write to system log: {}", e);
//! }
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F001.3: FATAL 日志写入配置的 Appenders
//! - F001.4: FATAL 日志同步写入系统日志
//! - F001.5: 系统日志写入失败时生成 ERROR 日志
//! - F015: 系统日志集成（跨平台）

pub mod linux;
pub mod macos;
pub mod windows;

use crate::error::SyslogError;
use crate::event::LogEvent;
use crate::level::Level;
use crate::util::app_name::AppNameResolver;
use std::fmt;
use time::OffsetDateTime;

/// 平台特定系统日志 trait
///
/// 所有平台特定的系统日志实现都必须实现此 trait。
/// 提供同步写入系统日志的能力。
///
/// # 线程安全
///
/// 实现必须是 `Send + Sync`，以支持在多线程环境中安全使用。
///
/// # Requirements
///
/// - F015.1: Windows Event Log 集成
/// - F015.2: macOS Console.app 集成
/// - F015.3: Linux systemd journal 集成
/// - F015.4: 统一接口
pub trait PlatformSyslog: Send + Sync + fmt::Debug {
    /// 同步写入系统日志
    ///
    /// 将日志事件同步写入平台特定的系统日志。
    /// 此方法会阻塞直到写入完成或失败。
    ///
    /// # 参数
    ///
    /// * `event` - 要写入的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(SyslogError)` - 写入失败，包含具体错误信息
    ///
    /// # 错误
    ///
    /// 可能返回以下错误：
    /// - `SyslogError::WindowsEventLog` - Windows Event Log 写入失败
    /// - `SyslogError::MacOsConsole` - macOS Console 写入失败
    /// - `SyslogError::LinuxJournal` - Linux journal 写入失败
    /// - `SyslogError::Unsupported` - 平台不支持
    fn write_sync(&self, event: &LogEvent) -> Result<(), SyslogError>;

    /// 获取平台名称
    ///
    /// 返回当前平台的名称，用于日志和诊断。
    fn platform_name(&self) -> &'static str;

    /// 检查系统日志是否可用
    ///
    /// 检查当前平台的系统日志服务是否可用。
    fn is_available(&self) -> bool;
}

/// 系统日志 Appender
///
/// 提供跨平台的系统日志写入能力。根据运行平台自动选择合适的实现：
/// - Windows: Windows Event Log
/// - macOS: Console.app (os_log)
/// - Linux: systemd journal
///
/// # FATAL 日志处理
///
/// 当 FATAL 级别日志被写入时，会同步写入系统日志。
/// 如果写入失败，会生成包含失败详情的 ERROR 级别日志事件。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::appender::syslog::SystemLogAppender;
///
/// // 使用默认应用名创建
/// let appender = SystemLogAppender::new("my_app")?;
///
/// // 使用构建器模式创建
/// let appender = SystemLogAppender::builder()
///     .app_name("my_app")
///     .build()?;
/// ```
pub struct SystemLogAppender {
    /// 平台特定实现
    inner: Box<dyn PlatformSyslog>,
    /// 应用名称
    app_name: String,
}

impl fmt::Debug for SystemLogAppender {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("SystemLogAppender")
            .field("app_name", &self.app_name)
            .field("platform", &self.inner.platform_name())
            .finish()
    }
}

impl SystemLogAppender {
    /// 创建一个新的系统日志 Appender
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称，用于在系统日志中标识来源
    ///
    /// # 返回值
    ///
    /// - `Ok(SystemLogAppender)` - 创建成功
    /// - `Err(SyslogError)` - 创建失败（如平台不支持）
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// let appender = SystemLogAppender::new("my_app")?;
    /// ```
    pub fn new(app_name: impl Into<String>) -> Result<Self, SyslogError> {
        let app_name = app_name.into();
        let inner = Self::create_platform_syslog(&app_name)?;
        Ok(Self { inner, app_name })
    }

    /// 使用自动检测的应用名创建系统日志 Appender
    ///
    /// 从可执行文件路径自动获取应用名称。
    ///
    /// # 返回值
    ///
    /// - `Ok(SystemLogAppender)` - 创建成功
    /// - `Err(SyslogError)` - 创建失败
    pub fn with_auto_app_name() -> Result<Self, SyslogError> {
        let app_name = AppNameResolver::resolve();
        Self::new(app_name)
    }

    /// 创建一个构建器
    pub fn builder() -> SystemLogAppenderBuilder {
        SystemLogAppenderBuilder::new()
    }

    /// 获取应用名称
    #[inline]
    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    /// 获取平台名称
    #[inline]
    pub fn platform_name(&self) -> &'static str {
        self.inner.platform_name()
    }

    /// 检查系统日志是否可用
    #[inline]
    pub fn is_available(&self) -> bool {
        self.inner.is_available()
    }

    /// FATAL 日志同步写入系统日志
    ///
    /// 将 FATAL 级别的日志事件同步写入系统日志。
    /// 此方法会阻塞直到写入完成或失败。
    ///
    /// # 参数
    ///
    /// * `event` - 要写入的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(SyslogError)` - 写入失败，包含具体错误信息
    ///
    /// # Requirements
    ///
    /// - F001.4: FATAL 日志同步写入系统日志
    pub fn write_fatal_sync(&self, event: &LogEvent) -> Result<(), SyslogError> {
        self.inner.write_sync(event)
    }

    /// 处理 FATAL 日志事件
    ///
    /// 尝试将 FATAL 日志写入系统日志。如果写入失败，
    /// 返回一个 ERROR 级别的日志事件，包含失败详情。
    ///
    /// # 参数
    ///
    /// * `event` - FATAL 级别的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(Box<LogEvent>)` - 写入失败，返回包含错误信息的 ERROR 日志事件
    ///
    /// # Requirements
    ///
    /// - F001.5: 系统日志写入失败时生成 ERROR 日志
    pub fn handle_fatal_event(&self, event: &LogEvent) -> Result<(), Box<LogEvent>> {
        match self.write_fatal_sync(event) {
            Ok(()) => Ok(()),
            Err(e) => {
                // 生成 ERROR 级别日志，包含失败详情
                let error_event = Self::create_error_event_for_failure(event, &e);
                Err(Box::new(error_event))
            }
        }
    }

    /// 创建系统日志写入失败的 ERROR 日志事件
    ///
    /// # 参数
    ///
    /// * `original_event` - 原始的 FATAL 日志事件
    /// * `error` - 系统日志写入错误
    ///
    /// # 返回值
    ///
    /// 包含失败详情的 ERROR 级别日志事件
    fn create_error_event_for_failure(original_event: &LogEvent, error: &SyslogError) -> LogEvent {
        let message = format!(
            "Failed to write FATAL log to system log: {}. Original message: {}",
            error, original_event.message
        );

        LogEvent {
            timestamp: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()),
            level: Level::Error,
            thread_id: std::thread::current().id(),
            thread_name: std::thread::current().name().map(String::from),
            target: original_event.target.clone(),
            message,
            fields: original_event.fields.clone(),
            location: original_event.location.clone(),
        }
    }

    /// 创建平台特定的系统日志实现
    #[cfg(target_os = "windows")]
    fn create_platform_syslog(app_name: &str) -> Result<Box<dyn PlatformSyslog>, SyslogError> {
        Ok(Box::new(windows::WindowsEventLog::new(app_name)?))
    }

    #[cfg(target_os = "macos")]
    fn create_platform_syslog(app_name: &str) -> Result<Box<dyn PlatformSyslog>, SyslogError> {
        Ok(Box::new(macos::MacOsConsole::new(app_name)?))
    }

    #[cfg(target_os = "linux")]
    fn create_platform_syslog(app_name: &str) -> Result<Box<dyn PlatformSyslog>, SyslogError> {
        Ok(Box::new(linux::LinuxJournal::new(app_name)?))
    }

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    fn create_platform_syslog(_app_name: &str) -> Result<Box<dyn PlatformSyslog>, SyslogError> {
        // 不支持的平台使用 NoOp 实现
        Ok(Box::new(NoOpSyslog))
    }
}

/// 系统日志 Appender 构建器
///
/// 提供流式 API 来配置和创建 SystemLogAppender。
#[derive(Debug, Default)]
pub struct SystemLogAppenderBuilder {
    app_name: Option<String>,
}

impl SystemLogAppenderBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置应用名称
    ///
    /// # 参数
    ///
    /// * `name` - 应用名称
    pub fn app_name(mut self, name: impl Into<String>) -> Self {
        self.app_name = Some(name.into());
        self
    }

    /// 构建 SystemLogAppender
    ///
    /// 如果未设置应用名称，将自动从可执行文件路径获取。
    ///
    /// # 返回值
    ///
    /// - `Ok(SystemLogAppender)` - 创建成功
    /// - `Err(SyslogError)` - 创建失败
    pub fn build(self) -> Result<SystemLogAppender, SyslogError> {
        let app_name = self.app_name.unwrap_or_else(AppNameResolver::resolve);
        SystemLogAppender::new(app_name)
    }
}

/// 空操作系统日志实现
///
/// 用于不支持的平台，所有操作都是空操作。
#[derive(Debug, Clone, Copy, Default)]
pub struct NoOpSyslog;

impl PlatformSyslog for NoOpSyslog {
    fn write_sync(&self, _event: &LogEvent) -> Result<(), SyslogError> {
        // 不支持的平台，返回错误
        Err(SyslogError::Unsupported)
    }

    fn platform_name(&self) -> &'static str {
        "unsupported"
    }

    fn is_available(&self) -> bool {
        false
    }
}

/// 日志级别到系统日志级别的映射
///
/// 将 log4r 的日志级别映射到各平台系统日志的级别。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyslogLevel {
    /// 调试级别
    Debug,
    /// 信息级别
    Info,
    /// 警告级别
    Warning,
    /// 错误级别
    Error,
    /// 严重错误级别
    Critical,
}

impl From<Level> for SyslogLevel {
    fn from(level: Level) -> Self {
        match level {
            Level::Trace | Level::Debug => SyslogLevel::Debug,
            Level::Info => SyslogLevel::Info,
            Level::Warn => SyslogLevel::Warning,
            Level::Error => SyslogLevel::Error,
            Level::Fatal => SyslogLevel::Critical,
        }
    }
}

impl SyslogLevel {
    /// 获取 Windows Event Log 的事件类型
    ///
    /// 返回 Windows Event Log API 使用的事件类型常量。
    #[cfg(target_os = "windows")]
    pub fn to_windows_event_type(&self) -> u16 {
        // EVENTLOG_ERROR_TYPE = 0x0001
        // EVENTLOG_WARNING_TYPE = 0x0002
        // EVENTLOG_INFORMATION_TYPE = 0x0004
        match self {
            SyslogLevel::Debug | SyslogLevel::Info => 0x0004, // INFORMATION
            SyslogLevel::Warning => 0x0002,                   // WARNING
            SyslogLevel::Error | SyslogLevel::Critical => 0x0001, // ERROR
        }
    }

    /// 获取 syslog 优先级
    ///
    /// 返回 Unix syslog 使用的优先级值。
    #[cfg(any(target_os = "linux", target_os = "macos"))]
    pub fn to_syslog_priority(&self) -> i32 {
        // LOG_DEBUG = 7, LOG_INFO = 6, LOG_WARNING = 4, LOG_ERR = 3, LOG_CRIT = 2
        match self {
            SyslogLevel::Debug => 7,
            SyslogLevel::Info => 6,
            SyslogLevel::Warning => 4,
            SyslogLevel::Error => 3,
            SyslogLevel::Critical => 2,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_syslog_level_from_level() {
        assert_eq!(SyslogLevel::from(Level::Trace), SyslogLevel::Debug);
        assert_eq!(SyslogLevel::from(Level::Debug), SyslogLevel::Debug);
        assert_eq!(SyslogLevel::from(Level::Info), SyslogLevel::Info);
        assert_eq!(SyslogLevel::from(Level::Warn), SyslogLevel::Warning);
        assert_eq!(SyslogLevel::from(Level::Error), SyslogLevel::Error);
        assert_eq!(SyslogLevel::from(Level::Fatal), SyslogLevel::Critical);
    }

    #[test]
    fn test_noop_syslog() {
        let syslog = NoOpSyslog;
        let event = LogEvent::new(Level::Fatal, "test", "test message");

        assert!(!syslog.is_available());
        assert_eq!(syslog.platform_name(), "unsupported");
        assert!(matches!(
            syslog.write_sync(&event),
            Err(SyslogError::Unsupported)
        ));
    }

    #[test]
    fn test_create_error_event_for_failure() {
        let original_event = LogEvent::new(
            Level::Fatal,
            "my_app::core",
            "Critical database connection lost",
        );
        let error = SyslogError::WindowsEventLog("Access denied".to_string());

        let error_event =
            SystemLogAppender::create_error_event_for_failure(&original_event, &error);

        assert_eq!(error_event.level, Level::Error);
        assert_eq!(error_event.target, "my_app::core");
        assert!(error_event.message.contains("Failed to write FATAL log"));
        assert!(error_event.message.contains("Access denied"));
        assert!(error_event
            .message
            .contains("Critical database connection lost"));
    }

    #[test]
    fn test_system_log_appender_builder() {
        let builder = SystemLogAppender::builder().app_name("test_app");

        // 构建器应该正确设置应用名
        assert!(builder.app_name.is_some());
        assert_eq!(builder.app_name.as_ref().unwrap(), "test_app");
    }

    #[test]
    fn test_system_log_appender_debug() {
        // 测试 Debug trait 实现
        let builder = SystemLogAppender::builder();
        let debug_str = format!("{:?}", builder);
        assert!(debug_str.contains("SystemLogAppenderBuilder"));
    }

    // 平台特定测试
    #[cfg(target_os = "windows")]
    mod windows_tests {
        use super::*;

        #[test]
        fn test_windows_event_type() {
            assert_eq!(SyslogLevel::Debug.to_windows_event_type(), 0x0004);
            assert_eq!(SyslogLevel::Info.to_windows_event_type(), 0x0004);
            assert_eq!(SyslogLevel::Warning.to_windows_event_type(), 0x0002);
            assert_eq!(SyslogLevel::Error.to_windows_event_type(), 0x0001);
            assert_eq!(SyslogLevel::Critical.to_windows_event_type(), 0x0001);
        }
    }

    #[cfg(any(target_os = "linux", target_os = "macos"))]
    mod unix_tests {
        use super::*;

        #[test]
        fn test_syslog_priority() {
            assert_eq!(SyslogLevel::Debug.to_syslog_priority(), 7);
            assert_eq!(SyslogLevel::Info.to_syslog_priority(), 6);
            assert_eq!(SyslogLevel::Warning.to_syslog_priority(), 4);
            assert_eq!(SyslogLevel::Error.to_syslog_priority(), 3);
            assert_eq!(SyslogLevel::Critical.to_syslog_priority(), 2);
        }
    }
}
