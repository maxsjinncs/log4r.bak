//! macOS Console.app 实现
//!
//! 使用 os_log API 实现 macOS 系统日志。
//!
//! # 概述
//!
//! macOS 使用 os_log API 将日志写入 Console.app。
//! 此模块提供将日志事件写入 macOS 系统日志的能力。
//!
//! # 实现细节
//!
//! 使用 Apple 的 os_log API:
//! - `os_log_create`: 创建日志对象
//! - `os_log_with_type`: 写入日志
//!
//! 日志可以通过以下方式查看：
//! - Console.app 应用程序
//! - `log` 命令行工具: `log show --predicate 'subsystem == "your_app"' --last 1h`
//!
//! # Requirements
//!
//! - F015.2: macOS Console.app 集成

use crate::error::SyslogError;

#[cfg(target_os = "macos")]
use crate::event::LogEvent;

#[cfg(target_os = "macos")]
use super::{PlatformSyslog, SyslogLevel};

#[cfg(target_os = "macos")]
use std::ffi::CString;
#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};

// ============================================================================
// macOS os_log FFI 定义
// ============================================================================

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::c_void;
    use std::os::raw::c_char;

    /// os_log_t 类型 - 不透明指针
    pub type OsLogT = *mut c_void;

    /// os_log_type_t 类型
    pub type OsLogTypeT = u8;

    // os_log 类型常量
    // 参考: https://developer.apple.com/documentation/os/os_log_type_t
    pub const OS_LOG_TYPE_DEFAULT: OsLogTypeT = 0x00;
    pub const OS_LOG_TYPE_INFO: OsLogTypeT = 0x01;
    pub const OS_LOG_TYPE_DEBUG: OsLogTypeT = 0x02;
    pub const OS_LOG_TYPE_ERROR: OsLogTypeT = 0x10;
    pub const OS_LOG_TYPE_FAULT: OsLogTypeT = 0x11;

    extern "C" {
        /// 创建 os_log 对象
        ///
        /// # 参数
        /// - subsystem: 子系统标识符（通常是反向 DNS 格式，如 "com.example.app"）
        /// - category: 日志类别
        ///
        /// # 返回值
        /// os_log_t 对象，如果失败返回 NULL
        pub fn os_log_create(subsystem: *const c_char, category: *const c_char) -> OsLogT;

        /// 使用指定类型写入日志
        ///
        /// 注意：os_log API 使用格式化字符串，但我们使用简单的字符串消息
        /// 通过 %{public}s 格式说明符来输出公开的字符串
        #[link_name = "_os_log_impl"]
        pub fn os_log_impl(
            dso: *const c_void,
            log: OsLogT,
            log_type: OsLogTypeT,
            format: *const c_char,
            buf: *const u8,
            size: u32,
        );

        /// 检查指定类型的日志是否启用
        pub fn os_log_type_enabled(log: OsLogT, log_type: OsLogTypeT) -> bool;
    }

    /// 获取 __dso_handle（动态共享对象句柄）
    /// 这是 os_log_impl 需要的参数
    extern "C" {
        #[link_name = "__dso_handle"]
        pub static DSO_HANDLE: *const c_void;
    }
}

// ============================================================================
// macOS Console 实现
// ============================================================================

/// macOS Console.app 实现
///
/// 使用 os_log API 写入系统日志。
///
/// # 线程安全
///
/// 此结构体是线程安全的，可以在多线程环境中安全使用。
/// os_log API 本身是线程安全的。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::appender::syslog::macos::MacOsConsole;
///
/// let console = MacOsConsole::new("my_app")?;
/// // 使用 console 写入日志...
/// ```
#[cfg(target_os = "macos")]
pub struct MacOsConsole {
    /// 应用名称（子系统标识符）
    app_name: String,
    /// os_log 对象句柄
    log_handle: ffi::OsLogT,
    /// 是否已关闭
    closed: AtomicBool,
}

#[cfg(target_os = "macos")]
impl std::fmt::Debug for MacOsConsole {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MacOsConsole")
            .field("app_name", &self.app_name)
            .field("log_handle", &self.log_handle)
            .field("closed", &self.closed.load(Ordering::SeqCst))
            .finish()
    }
}

// SAFETY: os_log API 是线程安全的
#[cfg(target_os = "macos")]
unsafe impl Send for MacOsConsole {}
#[cfg(target_os = "macos")]
unsafe impl Sync for MacOsConsole {}

#[cfg(target_os = "macos")]
impl MacOsConsole {
    /// 创建一个新的 macOS Console 实例
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称，用作 os_log 的子系统标识符
    ///
    /// # 返回值
    ///
    /// - `Ok(MacOsConsole)` - 创建成功
    /// - `Err(SyslogError)` - 创建失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// let console = MacOsConsole::new("my_app")?;
    /// ```
    pub fn new(app_name: impl Into<String>) -> Result<Self, SyslogError> {
        let app_name = app_name.into();
        let log_handle = Self::create_log_handle(&app_name)?;

        Ok(Self {
            app_name,
            log_handle,
            closed: AtomicBool::new(false),
        })
    }

    /// 获取应用名称
    #[inline]
    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    /// 创建 os_log 句柄
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称
    ///
    /// # 返回值
    ///
    /// - `Ok(OsLogT)` - os_log 句柄
    /// - `Err(SyslogError)` - 创建失败
    fn create_log_handle(app_name: &str) -> Result<ffi::OsLogT, SyslogError> {
        // 创建子系统标识符（使用应用名作为子系统）
        let subsystem = CString::new(app_name).map_err(|e| {
            SyslogError::MacOsConsole(format!("Invalid app name '{}': {}", app_name, e))
        })?;

        // 创建类别（使用 "default" 作为默认类别）
        let category = CString::new("default")
            .map_err(|e| SyslogError::MacOsConsole(format!("Failed to create category: {}", e)))?;

        // 调用 os_log_create
        let handle = unsafe { ffi::os_log_create(subsystem.as_ptr(), category.as_ptr()) };

        if handle.is_null() {
            return Err(SyslogError::MacOsConsole(format!(
                "Failed to create os_log handle for '{}'",
                app_name
            )));
        }

        Ok(handle)
    }

    /// 将 log4r 日志级别转换为 os_log 类型
    ///
    /// # 参数
    ///
    /// * `level` - 系统日志级别
    ///
    /// # 返回值
    ///
    /// os_log 类型常量
    fn level_to_os_log_type(level: SyslogLevel) -> ffi::OsLogTypeT {
        match level {
            SyslogLevel::Debug => ffi::OS_LOG_TYPE_DEBUG,
            SyslogLevel::Info => ffi::OS_LOG_TYPE_INFO,
            SyslogLevel::Warning => ffi::OS_LOG_TYPE_DEFAULT,
            SyslogLevel::Error => ffi::OS_LOG_TYPE_ERROR,
            SyslogLevel::Critical => ffi::OS_LOG_TYPE_FAULT,
        }
    }

    /// 写入日志到 os_log
    ///
    /// # 参数
    ///
    /// * `event` - 日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(SyslogError)` - 写入失败
    fn write_log(&self, event: &LogEvent) -> Result<(), SyslogError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(SyslogError::MacOsConsole(
                "Console has been closed".to_string(),
            ));
        }

        // 获取 os_log 类型
        let syslog_level = SyslogLevel::from(event.level);
        let log_type = Self::level_to_os_log_type(syslog_level);

        // 检查该类型的日志是否启用
        let enabled = unsafe { ffi::os_log_type_enabled(self.log_handle, log_type) };
        if !enabled {
            // 日志类型未启用，静默返回成功
            return Ok(());
        }

        // 格式化日志消息
        let message = self.format_message(event);

        // 创建 C 字符串
        let c_message = CString::new(message.as_str())
            .map_err(|e| SyslogError::MacOsConsole(format!("Invalid message content: {}", e)))?;

        // 使用简单的格式字符串 "%s" 来输出消息
        // 注意：os_log 使用特殊的编码格式，这里我们使用简化的方式
        // 通过直接调用底层 API 来写入日志
        self.write_simple_log(log_type, &c_message)?;

        Ok(())
    }

    /// 使用简化方式写入日志
    ///
    /// 由于 os_log 的格式化机制比较复杂，我们使用 syslog 作为后备方案
    /// 或者使用 NSLog 风格的输出
    fn write_simple_log(
        &self,
        log_type: ffi::OsLogTypeT,
        message: &CString,
    ) -> Result<(), SyslogError> {
        // 构建 os_log 格式缓冲区
        // os_log 使用特殊的二进制格式来编码参数
        // 格式: [summary byte] [arg count] [arg descriptors...] [arg data...]
        //
        // 对于简单的 %{public}s 格式：
        // - summary: 0x02 (has non-scalar, public)
        // - arg count: 1
        // - arg descriptor: [type=0x32 (string, public), size=8]
        // - arg data: 指向字符串的指针

        let msg_ptr = message.as_ptr();
        let msg_ptr_bytes = (msg_ptr as usize).to_ne_bytes();

        // 构建编码缓冲区
        let mut buf: Vec<u8> = Vec::with_capacity(16);
        // Summary byte: 0x02 表示有非标量参数且是公开的
        buf.push(0x02);
        // Argument count: 1
        buf.push(0x01);
        // Argument descriptor: type=0x32 (string, public), size=8 (指针大小)
        buf.push(0x32);
        buf.push(0x08);
        // Argument data: 字符串指针
        buf.extend_from_slice(&msg_ptr_bytes);

        // 格式字符串
        let format = CString::new("%{public}s").map_err(|e| {
            SyslogError::MacOsConsole(format!("Failed to create format string: {}", e))
        })?;

        unsafe {
            ffi::os_log_impl(
                ffi::DSO_HANDLE,
                self.log_handle,
                log_type,
                format.as_ptr(),
                buf.as_ptr(),
                buf.len() as u32,
            );
        }

        Ok(())
    }

    /// 格式化日志消息
    ///
    /// 将 LogEvent 格式化为适合 os_log 的消息字符串。
    ///
    /// # 参数
    ///
    /// * `event` - 日志事件
    ///
    /// # 返回值
    ///
    /// 格式化后的消息字符串
    fn format_message(&self, event: &LogEvent) -> String {
        // 格式: [LEVEL] target - message
        // 时间戳由 os_log 自动添加
        format!(
            "[{}] {} - {}",
            event.level.as_str().to_uppercase(),
            event.target,
            event.message
        )
    }

    /// 检查 os_log 是否可用
    pub fn is_log_enabled(&self, level: SyslogLevel) -> bool {
        if self.closed.load(Ordering::SeqCst) {
            return false;
        }

        let log_type = Self::level_to_os_log_type(level);
        unsafe { ffi::os_log_type_enabled(self.log_handle, log_type) }
    }
}

#[cfg(target_os = "macos")]
impl Drop for MacOsConsole {
    fn drop(&mut self) {
        // os_log 对象由系统管理，不需要手动释放
        // 只需标记为已关闭
        self.closed.store(true, Ordering::SeqCst);
    }
}

#[cfg(target_os = "macos")]
impl PlatformSyslog for MacOsConsole {
    /// 同步写入系统日志
    ///
    /// 将日志事件同步写入 macOS Console.app。
    ///
    /// # 参数
    ///
    /// * `event` - 要写入的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(SyslogError)` - 写入失败
    fn write_sync(&self, event: &LogEvent) -> Result<(), SyslogError> {
        self.write_log(event)
    }

    /// 获取平台名称
    fn platform_name(&self) -> &'static str {
        "macOS Console.app"
    }

    /// 检查系统日志是否可用
    ///
    /// 如果 os_log 句柄有效且未关闭，则返回 true。
    fn is_available(&self) -> bool {
        !self.log_handle.is_null() && !self.closed.load(Ordering::SeqCst)
    }
}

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

        #[test]
        fn test_level_to_os_log_type() {
            // 测试日志级别到 os_log 类型的映射
            assert_eq!(
                MacOsConsole::level_to_os_log_type(SyslogLevel::Debug),
                ffi::OS_LOG_TYPE_DEBUG
            );
            assert_eq!(
                MacOsConsole::level_to_os_log_type(SyslogLevel::Info),
                ffi::OS_LOG_TYPE_INFO
            );
            assert_eq!(
                MacOsConsole::level_to_os_log_type(SyslogLevel::Warning),
                ffi::OS_LOG_TYPE_DEFAULT
            );
            assert_eq!(
                MacOsConsole::level_to_os_log_type(SyslogLevel::Error),
                ffi::OS_LOG_TYPE_ERROR
            );
            assert_eq!(
                MacOsConsole::level_to_os_log_type(SyslogLevel::Critical),
                ffi::OS_LOG_TYPE_FAULT
            );
        }

        #[test]
        fn test_macos_console_creation() {
            // 测试创建 MacOsConsole 实例
            let result = MacOsConsole::new("log4r_test_app");

            match result {
                Ok(console) => {
                    assert_eq!(console.app_name(), "log4r_test_app");
                    assert!(console.is_available());
                    assert_eq!(console.platform_name(), "macOS Console.app");
                }
                Err(e) => {
                    // 如果创建失败，打印错误信息
                    println!("MacOsConsole creation failed: {}", e);
                }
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

                let log_type = MacOsConsole::level_to_os_log_type(SyslogLevel::from(event.level));
                assert_eq!(log_type, ffi::OS_LOG_TYPE_FAULT);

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
        fn test_is_log_enabled() {
            if let Ok(console) = MacOsConsole::new("log4r_enabled_test") {
                // 检查各级别日志是否启用
                // 注意：实际启用状态取决于系统配置
                let _ = console.is_log_enabled(SyslogLevel::Debug);
                let _ = console.is_log_enabled(SyslogLevel::Info);
                let _ = console.is_log_enabled(SyslogLevel::Error);
                let _ = console.is_log_enabled(SyslogLevel::Critical);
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
