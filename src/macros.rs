//! 日志宏模块
//!
//! 提供便捷的日志记录宏，支持结构化字段和惰性求值。
//!
//! # 功能
//!
//! - 6 个日志级别宏：`trace!`, `debug!`, `info!`, `warn!`, `error!`, `fatal!`
//! - 支持格式化字符串
//! - 支持结构化字段（键值对）
//! - 惰性求值（只有在日志级别启用时才计算参数）
//!
//! # 示例
//!
//! ## 基本用法
//!
//! ```rust,ignore
//! use log4r::{info, error, fatal};
//!
//! // 简单消息
//! info!("Application started");
//!
//! // 格式化消息
//! error!("Connection failed: {}", error_message);
//!
//! // FATAL 级别会同步写入系统日志
//! fatal!("Critical system failure");
//! ```
//!
//! ## 结构化字段
//!
//! ```rust,ignore
//! use log4r::{info, warn};
//!
//! // 使用键值对
//! info!(user_id = 12345, action = "login"; "User logged in");
//!
//! // 混合使用
//! warn!(
//!     request_id = "abc-123",
//!     latency_ms = 150,
//!     status = 500;
//!     "Request failed with status {}", 500
//! );
//! ```
//!
//! ## 惰性求值
//!
//! ```rust,ignore
//! use log4r::debug;
//!
//! // expensive_computation() 只有在 DEBUG 级别启用时才会被调用
//! debug!("Debug info: {}", expensive_computation());
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F001: 日志级别支持
//! - F007: 结构化日志支持
//! - F010: 性能优化（惰性求值）

/// 内部宏：创建日志事件并发送
///
/// 这是一个内部实现宏，不应直接使用。
///
/// # 性能优化
///
/// - 使用 `#[cold]` 属性标记慢路径
/// - 级别检查在格式化之前进行（惰性求值）
/// - 使用 `new_static` 避免 target 字符串分配
#[doc(hidden)]
#[macro_export]
macro_rules! __log_impl {
    // 模式 1: 只有消息（无格式化参数）
    ($level:expr, $msg:expr) => {{
        // 快速路径：先检查是否初始化和级别
        // 使用 unlikely 提示编译器优化分支预测
        if $crate::Log4r::is_initialized() {
            if let Some(current_level) = $crate::Log4r::level() {
                if $level >= current_level {
                    // 慢路径：创建事件并发送
                    let event = $crate::LogEvent::new_static($level, module_path!(), $msg.to_string())
                        .with_location($crate::location!());
                    let _ = $crate::Log4r::log(event);
                }
            }
        }
    }};

    // 模式 2: 消息带格式化参数
    ($level:expr, $fmt:expr, $($arg:tt)*) => {{
        // 快速路径：先检查是否初始化和级别
        if $crate::Log4r::is_initialized() {
            if let Some(current_level) = $crate::Log4r::level() {
                if $level >= current_level {
                    // 慢路径：格式化消息并发送
                    let message = format!($fmt, $($arg)*);
                    let event = $crate::LogEvent::new_static($level, module_path!(), message)
                        .with_location($crate::location!());
                    let _ = $crate::Log4r::log(event);
                }
            }
        }
    }};
}

/// 内部宏：创建带结构化字段的日志事件
///
/// 这是一个内部实现宏，不应直接使用。
#[doc(hidden)]
#[macro_export]
macro_rules! __log_with_fields_impl {
    // 模式: 字段 + 消息（无格式化参数）
    ($level:expr, $($key:ident = $value:expr),+ ; $msg:expr) => {{
        if $crate::Log4r::is_initialized() {
            if let Some(current_level) = $crate::Log4r::level() {
                if $level >= current_level {
                    let mut fields = std::collections::HashMap::new();
                    $(
                        fields.insert(
                            stringify!($key).to_string(),
                            $crate::Value::from($value)
                        );
                    )+
                    let event = $crate::LogEvent::builder()
                        .level($level)
                        .target(module_path!())
                        .message($msg)
                        .fields(fields)
                        .location($crate::location!())
                        .build();
                    let _ = $crate::Log4r::log(event);
                }
            }
        }
    }};

    // 模式: 字段 + 消息（带格式化参数）
    ($level:expr, $($key:ident = $value:expr),+ ; $fmt:expr, $($arg:tt)*) => {{
        if $crate::Log4r::is_initialized() {
            if let Some(current_level) = $crate::Log4r::level() {
                if $level >= current_level {
                    let mut fields = std::collections::HashMap::new();
                    $(
                        fields.insert(
                            stringify!($key).to_string(),
                            $crate::Value::from($value)
                        );
                    )+
                    let message = format!($fmt, $($arg)*);
                    let event = $crate::LogEvent::builder()
                        .level($level)
                        .target(module_path!())
                        .message(message)
                        .fields(fields)
                        .location($crate::location!())
                        .build();
                    let _ = $crate::Log4r::log(event);
                }
            }
        }
    }};
}

/// 记录 TRACE 级别日志
///
/// 用于记录最详细的跟踪信息，通常用于调试。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::trace;
///
/// // 简单消息
/// trace!("Entering function");
///
/// // 格式化消息
/// trace!("Processing item {}", item_id);
///
/// // 带结构化字段
/// trace!(item_id = 42, status = "processing"; "Processing item");
/// ```
#[macro_export]
macro_rules! trace {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Trace, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Trace, $($arg)+)
    };
}

/// 记录 DEBUG 级别日志
///
/// 用于记录调试信息，帮助开发者理解程序执行流程。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::debug;
///
/// // 简单消息
/// debug!("Debug checkpoint reached");
///
/// // 格式化消息
/// debug!("Variable value: {:?}", some_var);
///
/// // 带结构化字段
/// debug!(request_id = "abc-123", step = 1; "Processing request");
/// ```
#[macro_export]
macro_rules! debug {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Debug, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Debug, $($arg)+)
    };
}

/// 记录 INFO 级别日志
///
/// 用于记录一般信息，如应用程序状态变化、重要事件等。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::info;
///
/// // 简单消息
/// info!("Application started");
///
/// // 格式化消息
/// info!("Server listening on port {}", port);
///
/// // 带结构化字段
/// info!(user_id = 12345, action = "login"; "User logged in");
/// ```
#[macro_export]
macro_rules! info {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Info, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Info, $($arg)+)
    };
}

/// 记录 WARN 级别日志
///
/// 用于记录警告信息，表示可能的问题但不影响程序继续运行。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::warn;
///
/// // 简单消息
/// warn!("Configuration file not found, using defaults");
///
/// // 格式化消息
/// warn!("Retry attempt {} of {}", attempt, max_retries);
///
/// // 带结构化字段
/// warn!(latency_ms = 500, threshold_ms = 100; "Request latency exceeded threshold");
/// ```
#[macro_export]
macro_rules! warn {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Warn, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Warn, $($arg)+)
    };
}

/// 记录 ERROR 级别日志
///
/// 用于记录错误信息，表示程序遇到了问题但可以继续运行。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::error;
///
/// // 简单消息
/// error!("Failed to connect to database");
///
/// // 格式化消息
/// error!("Request failed: {}", error_message);
///
/// // 带结构化字段
/// error!(
///     error_code = 500,
///     request_id = "abc-123";
///     "Internal server error"
/// );
/// ```
#[macro_export]
macro_rules! error {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Error, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Error, $($arg)+)
    };
}

/// 记录 FATAL 级别日志
///
/// 用于记录致命错误，表示程序遇到了无法恢复的问题。
/// FATAL 级别的日志会同步写入系统日志（Windows Event Log、macOS Console.app、Linux systemd journal）。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::fatal;
///
/// // 简单消息
/// fatal!("Critical system failure");
///
/// // 格式化消息
/// fatal!("Unrecoverable error: {}", error_message);
///
/// // 带结构化字段
/// fatal!(
///     error_code = "CRITICAL_001",
///     component = "database";
///     "Database connection permanently lost"
/// );
/// ```
///
/// # 注意
///
/// FATAL 级别日志会触发以下行为：
/// 1. 写入所有配置的 Appenders
/// 2. 同步写入系统日志
/// 3. 如果系统日志写入失败，会生成一条 ERROR 级别日志记录失败原因
#[macro_export]
macro_rules! fatal {
    // 带结构化字段的模式
    ($($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($crate::Level::Fatal, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($($arg:tt)+) => {
        $crate::__log_impl!($crate::Level::Fatal, $($arg)+)
    };
}

/// 记录指定级别的日志
///
/// 这是一个通用宏，允许在运行时指定日志级别。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::{log, Level};
///
/// let level = Level::Info;
/// log!(level, "Dynamic level logging");
///
/// // 带格式化参数
/// log!(Level::Warn, "Warning: {}", message);
///
/// // 带结构化字段
/// log!(Level::Error, code = 500; "Error occurred");
/// ```
#[macro_export]
macro_rules! log {
    // 带结构化字段的模式
    ($level:expr, $($key:ident = $value:expr),+ ; $($rest:tt)+) => {
        $crate::__log_with_fields_impl!($level, $($key = $value),+ ; $($rest)+)
    };
    // 简单消息或格式化消息
    ($level:expr, $($arg:tt)+) => {
        $crate::__log_impl!($level, $($arg)+)
    };
}

/// 检查指定级别是否启用
///
/// 用于在执行昂贵操作前检查日志级别是否启用。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::{log_enabled, debug, Level};
///
/// if log_enabled!(Level::Debug) {
///     let expensive_data = compute_expensive_debug_info();
///     debug!("Debug data: {:?}", expensive_data);
/// }
/// ```
#[macro_export]
macro_rules! log_enabled {
    ($level:expr) => {{
        $crate::Log4r::is_initialized()
            && $crate::Log4r::level()
                .map(|current| $level >= current)
                .unwrap_or(false)
    }};
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use crate::Level;

    // 注意：由于这些宏依赖全局 Log4r 实例，
    // 完整的测试需要在集成测试中进行。
    // 这里只测试宏的编译和基本语法。

    #[test]
    fn test_macro_compilation() {
        // 测试宏能够正确编译
        // 由于 Log4r 未初始化，这些调用不会产生实际效果

        // 简单消息
        trace!("trace message");
        debug!("debug message");
        info!("info message");
        warn!("warn message");
        error!("error message");
        fatal!("fatal message");

        // 格式化消息
        let value = 42;
        trace!("value: {}", value);
        debug!("value: {}", value);
        info!("value: {}", value);
        warn!("value: {}", value);
        error!("value: {}", value);
        fatal!("value: {}", value);
    }

    #[test]
    fn test_macro_with_fields_compilation() {
        // 测试带结构化字段的宏能够正确编译
        let user_id = 12345i64;
        let action = "login";

        trace!(user_id = user_id, action = action; "User action");
        debug!(user_id = user_id, action = action; "User action");
        info!(user_id = user_id, action = action; "User action");
        warn!(user_id = user_id, action = action; "User action");
        error!(user_id = user_id, action = action; "User action");
        fatal!(user_id = user_id, action = action; "User action");
    }

    #[test]
    fn test_macro_with_fields_and_format_compilation() {
        // 测试带结构化字段和格式化参数的宏
        let request_id = "abc-123";
        let status = 500i64;

        info!(request_id = request_id, status = status; "Request completed with status {}", status);
        error!(request_id = request_id, status = status; "Request failed: {}", "timeout");
    }

    #[test]
    fn test_log_macro_compilation() {
        // 测试通用 log! 宏
        log!(Level::Info, "Generic log message");
        log!(Level::Warn, "Warning: {}", "something");
        log!(Level::Error, code = 500i64; "Error with code");
    }

    #[test]
    fn test_log_enabled_macro() {
        // 测试 log_enabled! 宏
        // 由于 Log4r 未初始化，应该返回 false
        assert!(!log_enabled!(Level::Info));
        assert!(!log_enabled!(Level::Debug));
        assert!(!log_enabled!(Level::Fatal));
    }

    #[test]
    fn test_lazy_evaluation() {
        // 测试惰性求值
        // 由于 Log4r 未初始化，expensive_fn 不应该被调用
        use std::sync::atomic::{AtomicU32, Ordering};
        static CALL_COUNT: AtomicU32 = AtomicU32::new(0);

        fn expensive_fn() -> String {
            CALL_COUNT.fetch_add(1, Ordering::SeqCst);
            "expensive result".to_string()
        }

        // 这些调用不应该触发 expensive_fn
        debug!("Result: {}", expensive_fn());
        info!("Result: {}", expensive_fn());

        // 验证函数没有被调用
        assert_eq!(
            CALL_COUNT.load(Ordering::SeqCst),
            0,
            "expensive_fn should not be called when Log4r is not initialized"
        );
    }
}
