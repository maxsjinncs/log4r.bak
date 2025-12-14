//! Linux systemd journal 实现
//!
//! 使用 libsystemd 库实现 Linux 系统日志。
//!
//! # 概述
//!
//! Linux 使用 systemd journal 作为系统日志。
//! 此模块提供将日志事件写入 systemd journal 的能力。
//!
//! # 实现细节
//!
//! 使用 libsystemd crate 调用 sd_journal_send API:
//! - 支持结构化日志字段
//! - 自动映射日志级别到 syslog 优先级
//!
//! 日志可以通过以下方式查看：
//! - `journalctl -t <app_name>` 按应用名过滤
//! - `journalctl --user` 查看用户日志
//! - `journalctl -f` 实时查看日志
//!
//! # Requirements
//!
//! - F015.3: Linux systemd journal 集成

use crate::error::SyslogError;

// ============================================================================
// Linux systemd journal 实现
// ============================================================================

#[cfg(target_os = "linux")]
mod platform {
    use super::super::{PlatformSyslog, SyslogLevel};
    use super::*;
    use crate::event::LogEvent;
    use std::sync::atomic::{AtomicBool, Ordering};

    /// Linux systemd journal 实现
    ///
    /// 使用 libsystemd 库写入 systemd journal。
    ///
    /// # 线程安全
    ///
    /// 此结构体是线程安全的，可以在多线程环境中安全使用。
    /// libsystemd 的 journal API 本身是线程安全的。
    pub struct LinuxJournal {
        /// 应用名称（用作 SYSLOG_IDENTIFIER）
        app_name: String,
        /// 是否已关闭
        closed: AtomicBool,
    }

    impl std::fmt::Debug for LinuxJournal {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("LinuxJournal")
                .field("app_name", &self.app_name)
                .field("closed", &self.closed.load(Ordering::SeqCst))
                .finish()
        }
    }

    impl LinuxJournal {
        /// 创建一个新的 Linux Journal 实例
        pub fn new(app_name: impl Into<String>) -> Result<Self, SyslogError> {
            let app_name = app_name.into();

            if app_name.is_empty() {
                return Err(SyslogError::LinuxJournal(
                    "Application name cannot be empty".to_string(),
                ));
            }

            Ok(Self {
                app_name,
                closed: AtomicBool::new(false),
            })
        }

        /// 获取应用名称
        #[inline]
        pub fn app_name(&self) -> &str {
            &self.app_name
        }

        /// 将 log4r 日志级别转换为 syslog 优先级
        fn level_to_priority(level: SyslogLevel) -> i32 {
            level.to_syslog_priority()
        }

        /// 写入日志到 systemd journal
        fn write_journal(&self, event: &LogEvent) -> Result<(), SyslogError> {
            if self.closed.load(Ordering::SeqCst) {
                return Err(SyslogError::LinuxJournal(
                    "Journal has been closed".to_string(),
                ));
            }

            let syslog_level = SyslogLevel::from(event.level);
            let priority = Self::level_to_priority(syslog_level);
            let message = self.format_message(event);

            self.send_to_journal(priority, &message, event)
        }

        /// 发送日志到 systemd journal
        fn send_to_journal(
            &self,
            priority: i32,
            message: &str,
            event: &LogEvent,
        ) -> Result<(), SyslogError> {
            use libsystemd::logging::{journal_send, Priority};

            let log_priority = match priority {
                0 => Priority::Emergency,
                1 => Priority::Alert,
                2 => Priority::Critical,
                3 => Priority::Error,
                4 => Priority::Warning,
                5 => Priority::Notice,
                6 => Priority::Info,
                _ => Priority::Debug,
            };

            let mut fields: Vec<(&str, String)> = Vec::with_capacity(8);

            fields.push(("SYSLOG_IDENTIFIER", self.app_name.clone()));
            fields.push(("LOG4R_LEVEL", event.level.as_str().to_uppercase()));
            fields.push(("LOG4R_TARGET", event.target.clone()));

            let thread_id = event.thread_identifier();
            fields.push(("LOG4R_THREAD", thread_id));

            if let Some(ref location) = event.location {
                fields.push(("CODE_FILE", location.file.to_string()));
                fields.push(("CODE_LINE", location.line.to_string()));
                fields.push(("CODE_FUNC", location.module_path.to_string()));
            }

            for (key, value) in &event.fields {
                let field_name = format!("LOG4R_{}", key.to_uppercase());
                fields.push(("LOG4R_FIELD", format!("{}={}", field_name, value)));
            }

            let field_refs: Vec<(&str, &str)> =
                fields.iter().map(|(k, v)| (*k, v.as_str())).collect();

            journal_send(log_priority, message, field_refs.into_iter())
                .map_err(|e| SyslogError::LinuxJournal(format!("Failed to send to journal: {}", e)))
        }

        /// 格式化日志消息
        fn format_message(&self, event: &LogEvent) -> String {
            format!(
                "[{}] {} - {}",
                event.level.as_str().to_uppercase(),
                event.target,
                event.message
            )
        }

        /// 检查 systemd journal 是否可用
        fn check_journal_available() -> bool {
            std::path::Path::new("/run/systemd/journal/socket").exists()
        }
    }

    impl Drop for LinuxJournal {
        fn drop(&mut self) {
            self.closed.store(true, Ordering::SeqCst);
        }
    }

    impl PlatformSyslog for LinuxJournal {
        fn write_sync(&self, event: &LogEvent) -> Result<(), SyslogError> {
            self.write_journal(event)
        }

        fn platform_name(&self) -> &'static str {
            "Linux systemd journal"
        }

        fn is_available(&self) -> bool {
            !self.closed.load(Ordering::SeqCst) && Self::check_journal_available()
        }
    }
}

#[cfg(target_os = "linux")]
pub use platform::LinuxJournal;

// ============================================================================
// 非 Linux 平台的占位实现
// ============================================================================

/// Linux Journal 占位实现 (非 Linux 平台)
///
/// 在非 Linux 平台上，此结构体仅作为占位符存在，
/// 所有操作都会返回 `SyslogError::Unsupported`。
#[cfg(not(target_os = "linux"))]
#[derive(Debug)]
pub struct LinuxJournal;

#[cfg(not(target_os = "linux"))]
impl LinuxJournal {
    /// 创建一个新的 Linux Journal 实例
    ///
    /// 在非 Linux 平台上，此方法总是返回 `SyslogError::Unsupported`。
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

    #[cfg(target_os = "linux")]
    mod linux_tests {
        use super::*;
        use crate::level::Level;

        #[test]
        fn test_level_to_priority() {
            // 测试日志级别到 syslog 优先级的映射
            assert_eq!(LinuxJournal::level_to_priority(SyslogLevel::Debug), 7);
            assert_eq!(LinuxJournal::level_to_priority(SyslogLevel::Info), 6);
            assert_eq!(LinuxJournal::level_to_priority(SyslogLevel::Warning), 4);
            assert_eq!(LinuxJournal::level_to_priority(SyslogLevel::Error), 3);
            assert_eq!(LinuxJournal::level_to_priority(SyslogLevel::Critical), 2);
        }

        #[test]
        fn test_linux_journal_creation() {
            // 测试创建 LinuxJournal 实例
            let result = LinuxJournal::new("log4r_test_app");

            match result {
                Ok(journal) => {
                    assert_eq!(journal.app_name(), "log4r_test_app");
                    assert_eq!(journal.platform_name(), "Linux systemd journal");
                }
                Err(e) => {
                    // 如果创建失败，打印错误信息
                    println!("LinuxJournal creation failed: {}", e);
                }
            }
        }

        #[test]
        fn test_linux_journal_empty_name() {
            // 测试空应用名应该返回错误
            let result = LinuxJournal::new("");
            assert!(result.is_err());
            if let Err(SyslogError::LinuxJournal(msg)) = result {
                assert!(msg.contains("empty"));
            }
        }

        #[test]
        fn test_format_message() {
            if let Ok(journal) = LinuxJournal::new("log4r_test") {
                let event = LogEvent::new(Level::Error, "my_app::core", "Test error message");
                let message = journal.format_message(&event);

                assert!(message.contains("[ERROR]"));
                assert!(message.contains("my_app::core"));
                assert!(message.contains("Test error message"));
            }
        }

        #[test]
        fn test_check_journal_available() {
            // 测试 journal 可用性检查
            // 在有 systemd 的系统上应该返回 true
            let available = LinuxJournal::check_journal_available();
            println!("Journal available: {}", available);
        }

        #[test]
        fn test_write_event() {
            // 测试写入事件
            // 注意：这个测试需要在有 systemd 的 Linux 系统上运行
            if let Ok(journal) = LinuxJournal::new("log4r_test_write") {
                if journal.is_available() {
                    let event = LogEvent::new(
                        Level::Info,
                        "log4r::test",
                        "This is a test message from log4r",
                    );

                    // 尝试写入事件
                    let result = journal.write_sync(&event);

                    match result {
                        Ok(()) => {
                            println!("Successfully wrote event to systemd journal");
                            println!(
                                "View with: journalctl -t log4r_test_write --since '1 minute ago'"
                            );
                        }
                        Err(e) => {
                            println!("Write failed: {}", e);
                        }
                    }
                } else {
                    println!("Journal not available, skipping write test");
                }
            }
        }

        #[test]
        fn test_write_fatal_event() {
            // 测试写入 FATAL 级别事件
            if let Ok(journal) = LinuxJournal::new("log4r_fatal_test") {
                if journal.is_available() {
                    let event = LogEvent::new(
                        Level::Fatal,
                        "log4r::critical",
                        "FATAL: Critical system failure!",
                    );

                    // 尝试写入 FATAL 事件
                    let result = journal.write_sync(&event);

                    match result {
                        Ok(()) => {
                            println!("Successfully wrote FATAL event to systemd journal");
                        }
                        Err(e) => {
                            println!("Write failed: {}", e);
                        }
                    }
                }
            }
        }

        #[test]
        fn test_write_with_fields() {
            // 测试写入带结构化字段的事件
            if let Ok(journal) = LinuxJournal::new("log4r_fields_test") {
                if journal.is_available() {
                    use crate::event::Value;

                    let event = LogEvent::new(Level::Info, "log4r::test", "User action logged")
                        .with_field("user_id", Value::Int(12345))
                        .with_field("action", Value::String("login".to_string()));

                    let result = journal.write_sync(&event);

                    match result {
                        Ok(()) => {
                            println!("Successfully wrote event with fields to journal");
                        }
                        Err(e) => {
                            println!("Write failed: {}", e);
                        }
                    }
                }
            }
        }

        #[test]
        fn test_write_with_location() {
            // 测试写入带源码位置的事件
            if let Ok(journal) = LinuxJournal::new("log4r_location_test") {
                if journal.is_available() {
                    use crate::event::Location;

                    let location = Location::new("src/main.rs", 42, "my_app::main");
                    let event = LogEvent::new(Level::Debug, "log4r::test", "Debug message")
                        .with_location(location);

                    let result = journal.write_sync(&event);

                    match result {
                        Ok(()) => {
                            println!("Successfully wrote event with location to journal");
                        }
                        Err(e) => {
                            println!("Write failed: {}", e);
                        }
                    }
                }
            }
        }

        #[test]
        fn test_linux_journal_debug() {
            // 测试 Debug trait 实现
            if let Ok(journal) = LinuxJournal::new("log4r_debug_test") {
                let debug_str = format!("{:?}", journal);
                assert!(debug_str.contains("LinuxJournal"));
                assert!(debug_str.contains("log4r_debug_test"));
            }
        }

        #[test]
        fn test_write_after_drop() {
            // 测试 drop 后的行为
            // 由于 Rust 的所有权系统，我们无法在 drop 后使用对象
            // 但我们可以测试 closed 标志
            if let Ok(journal) = LinuxJournal::new("log4r_drop_test") {
                assert!(!journal.closed.load(Ordering::SeqCst));
                // drop 会在作用域结束时自动调用
            }
        }
    }

    #[cfg(not(target_os = "linux"))]
    mod non_linux_tests {
        use super::*;

        #[test]
        fn test_non_linux_returns_unsupported() {
            let result = LinuxJournal::new("test_app");
            assert!(matches!(result, Err(SyslogError::Unsupported)));
        }
    }
}
