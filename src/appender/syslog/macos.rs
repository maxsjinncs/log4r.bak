//! macOS Console.app (os_log) 实现
//!
//! 使用 oslog crate 实现 macOS 系统日志。
//!
//! # 概述
//!
//! macOS 使用 os_log 作为统一日志系统，日志可以在 Console.app 中查看。
//! 此模块提供将日志事件写入 os_log 的能力。
//!
//! # 实现细节
//!
//! 使用 oslog crate 调用 os_log API:
//! - 支持不同日志级别
//! - 自动映射日志级别到 os_log 级别
//!
//! 日志可以通过以下方式查看：
//! - Console.app 应用程序
//! - `log stream --predicate 'subsystem == "<app_name>"'` 命令
//! - `log show --predicate 'subsystem == "<app_name>"'` 命令
//!
//! # Requirements
//!
//! - F015.2: macOS Console.app 集成

use crate::error::SyslogError;

// ============================================================================
// macOS os_log 实现
// ============================================================================

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use crate::event::LogEvent;
    use super::super::{PlatformSyslog, SyslogLevel};
    use oslog::OsLog;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// macOS Console (os_log) 实现
    ///
    /// 使用 oslog crate 写入 macOS 统一日志系统。
    ///
    /// # 线程安全
    ///
    /// 此结构体是线程安全的，可以在多线程环境中安全使用。
    /// os_log API 本身是线程安全的。
    pub struct MacOsConsole {
        /// 应用名称（用作 subsystem）
        app_name: String,
        /// os_log 实例
        logger: OsLog,
        /// 是否已关闭
        closed: AtomicBool,
    }

    impl std::fmt::Debug for MacOsConsole {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("MacOsConsole")
                .field("app_name", &self.app_name)
                .field("closed", &self.closed.load(Ordering::SeqCst))
                .finish()
        }
    }


    impl MacOsConsole {
        /// 创建一个新的 macOS Console 实例
        pub fn new(app_name: impl Into<String>) -> Result<Self, SyslogError> {
            let app_name = app_name.into();

            if app_name.is_empty() {
                return Err(SyslogError::MacOsConsole(
                    "Application name cannot be empty".to_string(),
                ));
            }

            // 创建 os_log 实例，使用应用名作为 subsystem
            let logger = OsLog::new(&app_name, "default");

            Ok(Self {
                app_name,
                logger,
                closed: AtomicBool::new(false),
            })
        }

        /// 获取应用名称
        #[inline]
        pub fn app_name(&self) -> &str {
            &self.app_name
        }

        /// 写入日志到 os_log
        fn write_oslog(&self, event: &LogEvent) -> Result<(), SyslogError> {
            if self.closed.load(Ordering::SeqCst) {
                return Err(SyslogError::MacOsConsole(
                    "Logger has been closed".to_string(),
                ));
            }

            let syslog_level = SyslogLevel::from(event.level);
            let message = self.format_message(event);

            self.send_to_oslog(syslog_level, &message)
        }

        /// 发送日志到 os_log
        fn send_to_oslog(&self, level: SyslogLevel, message: &str) -> Result<(), SyslogError> {
            use oslog::OsLogType;

            let log_type = match level {
                SyslogLevel::Debug => OsLogType::Debug,
                SyslogLevel::Info => OsLogType::Info,
                SyslogLevel::Warning => OsLogType::Default,
                SyslogLevel::Error => OsLogType::Error,
                SyslogLevel::Critical => OsLogType::Fault,
            };

            self.logger.with_type(log_type).log(message);
            Ok(())
        }

        /// 格式化日志消息
        fn format_message(&self, event: &LogEvent) -> String {
            let mut message = format!(
                "[{}] {} - {}",
                event.level.as_str().to_uppercase(),
                event.target,
                event.message
            );

            // 添加结构化字段
            if !event.fields.is_empty() {
                let fields_str: Vec<String> = event
                    .fields
                    .iter()
                    .map(|(k, v)| format!("{}={}", k, v))
                    .collect();
                message.push_str(" | ");
                message.push_str(&fields_str.join(", "));
            }

            // 添加源码位置
            if let Some(ref location) = event.location {
                message.push_str(&format!(
                    " @ {}:{}",
                    location.file, location.line
                ));
            }

            message
        }
    }

    impl Drop for MacOsConsole {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    impl PlatformSyslog for MacOsConsole {
        fn write_sync(&self, event: &LogEvent) -> Result<(), SyslogError> {
            self.write_oslog(event)
        }

        fn platform_name(&self) -> &'static str {
            "macOS Console (os_log)"
        }

        fn is_available(&self) -> bool {
            !self.closed.load(Ordering::SeqCst)
        }
    }
}

#[cfg(target_os = "macos")]
pub use platform::MacOsConsole;


// ============================================================================
// 非 macOS 平台的占位实现
// ============================================================================

/// macOS Console 占位实现 (非 macOS 平台)
///
/// 在非 macOS 平台上，此结构体仅作为占位符存在，
/// 所有操作都会返回 `SyslogError::Unsupported`。
#[cfg(not(target_os = "macos"))]
#[derive(Debug)]
pub struct MacOsConsole;

#[cfg(not(target_os = "macos"))]
impl MacOsConsole {
    /// 创建一个新的 macOS Console 实例
    ///
    /// 在非 macOS 平台上，此方法总是返回 `SyslogError::Unsupported`。
    pub fn new(_app_name: impl Into<String>) -> Result<Self, SyslogError> {
        Err(SyslogError::Unsupported)
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(target_os = "macos")]
    mod macos_tests {
        use super::*;
        use crate::level::Level;
        use crate::event::LogEvent;
        use super::super::super::SyslogLevel;

        #[test]
        fn test_macos_console_creation() {
            // 测试创建 MacOsConsole 实例
            let result = MacOsConsole::new("log4r_test_app");

            match result {
                Ok(console) => {
                    assert_eq!(console.app_name(), "log4r_test_app");
                    assert_eq!(console.platform_name(), "macOS Console (os_log)");
                    assert!(console.is_available());
                }
                Err(e) => {
                    panic!("MacOsConsole creation failed: {}", e);
                }
            }
        }

        #[test]
        fn test_macos_console_empty_name() {
            // 测试空应用名应该返回错误
            let result = MacOsConsole::new("");
            assert!(result.is_err());
            if let Err(SyslogError::MacOsConsole(msg)) = result {
                assert!(msg.contains("empty"));
            }
        }

        #[test]
        fn test_format_message() {
            if let Ok(console) = MacOsConsole::new("log4r_test") {
                let event = LogEvent::new(Level::Error, "my_app::core", "Test error message");
                let message = console.format_message(&event);

                assert!(message.contains("[ERROR]"));
                assert!(message.contains("my_app::core"));
                assert!(message.contains("Test error message"));
            }
        }

        #[test]
        fn test_write_event() {
            // 测试写入事件
            if let Ok(console) = MacOsConsole::new("log4r_test_write") {
                let event = LogEvent::new(
                    Level::Info,
                    "log4r::test",
                    "This is a test message from log4r",
                );

                // 尝试写入事件
                let result = console.write_sync(&event);

                match result {
                    Ok(()) => {
                        println!("Successfully wrote event to macOS Console");
                        println!(
                            "View with: log stream --predicate 'subsystem == \"log4r_test_write\"'"
                        );
                    }
                    Err(e) => {
                        println!("Write failed: {}", e);
                    }
                }
            }
        }

        #[test]
        fn test_write_fatal_event() {
            // 测试写入 FATAL 级别事件
            if let Ok(console) = MacOsConsole::new("log4r_fatal_test") {
                let event = LogEvent::new(
                    Level::Fatal,
                    "log4r::critical",
                    "FATAL: Critical system failure!",
                );

                // 尝试写入 FATAL 事件
                let result = console.write_sync(&event);

                match result {
                    Ok(()) => {
                        println!("Successfully wrote FATAL event to macOS Console");
                    }
                    Err(e) => {
                        println!("Write failed: {}", e);
                    }
                }
            }
        }

        #[test]
        fn test_write_with_fields() {
            // 测试写入带结构化字段的事件
            if let Ok(console) = MacOsConsole::new("log4r_fields_test") {
                use crate::event::Value;

                let event = LogEvent::new(Level::Info, "log4r::test", "User action logged")
                    .with_field("user_id", Value::Int(12345))
                    .with_field("action", Value::String("login".to_string()));

                let result = console.write_sync(&event);

                match result {
                    Ok(()) => {
                        println!("Successfully wrote event with fields to Console");
                    }
                    Err(e) => {
                        println!("Write failed: {}", e);
                    }
                }
            }
        }

        #[test]
        fn test_write_with_location() {
            // 测试写入带源码位置的事件
            if let Ok(console) = MacOsConsole::new("log4r_location_test") {
                use crate::event::Location;

                let location = Location::new("src/main.rs", 42, "my_app::main");
                let event = LogEvent::new(Level::Debug, "log4r::test", "Debug message")
                    .with_location(location);

                let result = console.write_sync(&event);

                match result {
                    Ok(()) => {
                        println!("Successfully wrote event with location to Console");
                    }
                    Err(e) => {
                        println!("Write failed: {}", e);
                    }
                }
            }
        }

        #[test]
        fn test_macos_console_debug() {
            // 测试 Debug trait 实现
            if let Ok(console) = MacOsConsole::new("log4r_debug_test") {
                let debug_str = format!("{:?}", console);
                assert!(debug_str.contains("MacOsConsole"));
                assert!(debug_str.contains("log4r_debug_test"));
            }
        }

        #[test]
        fn test_syslog_level_mapping() {
            // 测试日志级别映射
            assert_eq!(SyslogLevel::from(Level::Trace), SyslogLevel::Debug);
            assert_eq!(SyslogLevel::from(Level::Debug), SyslogLevel::Debug);
            assert_eq!(SyslogLevel::from(Level::Info), SyslogLevel::Info);
            assert_eq!(SyslogLevel::from(Level::Warn), SyslogLevel::Warning);
            assert_eq!(SyslogLevel::from(Level::Error), SyslogLevel::Error);
            assert_eq!(SyslogLevel::from(Level::Fatal), SyslogLevel::Critical);
        }
    }

    #[cfg(not(target_os = "macos"))]
    mod non_macos_tests {
        use super::*;

        #[test]
        fn test_non_macos_returns_unsupported() {
            let result = MacOsConsole::new("test_app");
            assert!(matches!(result, Err(SyslogError::Unsupported)));
        }
    }
}
