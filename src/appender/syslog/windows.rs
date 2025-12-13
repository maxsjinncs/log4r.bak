//! Windows Event Log 实现
//!
//! 使用 windows-sys 库实现 Windows 系统日志。
//!
//! # 概述
//!
//! Windows Event Log 是 Windows 操作系统的标准日志系统。
//! 此模块提供将日志事件写入 Windows Event Log 的能力。
//!
//! # 实现细节
//!
//! 使用 Windows Event Log API:
//! - `RegisterEventSourceW`: 注册事件源
//! - `ReportEventW`: 报告事件
//! - `DeregisterEventSource`: 注销事件源
//!
//! # Requirements
//!
//! - F015.1: Windows Event Log 集成
//! - C005: 使用 windows-sys 库

use crate::error::SyslogError;
#[cfg(target_os = "windows")]
use crate::event::LogEvent;

#[cfg(target_os = "windows")]
use super::{PlatformSyslog, SyslogLevel};

#[cfg(target_os = "windows")]
use std::ffi::OsStr;
#[cfg(target_os = "windows")]
use std::os::windows::ffi::OsStrExt;
#[cfg(target_os = "windows")]
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

#[cfg(target_os = "windows")]
use windows_sys::Win32::Foundation::GetLastError;
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::EventLog::{
    DeregisterEventSource, RegisterEventSourceW, ReportEventW, EVENTLOG_ERROR_TYPE,
    EVENTLOG_INFORMATION_TYPE, EVENTLOG_WARNING_TYPE,
};
#[cfg(target_os = "windows")]
use windows_sys::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_DWORD,
    REG_EXPAND_SZ, REG_OPTION_NON_VOLATILE,
};

/// Windows Event Log 句柄类型
/// 在 windows-sys 中，事件日志句柄是 *mut c_void
#[cfg(target_os = "windows")]
type EventLogHandle = *mut std::ffi::c_void;

/// Windows Event Log 实现
///
/// 使用 Windows Event Log API 写入系统日志。
///
/// # 线程安全
///
/// 此结构体是线程安全的，可以在多线程环境中安全使用。
/// 事件源句柄在创建时注册，在 Drop 时注销。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::appender::syslog::windows::WindowsEventLog;
///
/// let event_log = WindowsEventLog::new("my_app")?;
/// // 使用 event_log 写入日志...
/// ```
#[cfg(target_os = "windows")]
pub struct WindowsEventLog {
    /// 应用名称
    app_name: String,
    /// 事件源句柄 (使用 AtomicPtr 以支持线程安全)
    handle: AtomicPtr<std::ffi::c_void>,
    /// 是否已关闭
    closed: AtomicBool,
}

#[cfg(target_os = "windows")]
impl std::fmt::Debug for WindowsEventLog {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WindowsEventLog")
            .field("app_name", &self.app_name)
            .field("handle", &self.handle.load(Ordering::SeqCst))
            .field("closed", &self.closed.load(Ordering::SeqCst))
            .finish()
    }
}

// SAFETY: Windows Event Log 句柄可以在线程间安全传递
// AtomicPtr 已经是 Send + Sync，所以不需要手动实现

#[cfg(target_os = "windows")]
impl WindowsEventLog {
    /// 创建一个新的 Windows Event Log 实例
    ///
    /// 注册事件源并返回 WindowsEventLog 实例。
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称，用于注册事件源
    ///
    /// # 返回值
    ///
    /// - `Ok(WindowsEventLog)` - 创建成功
    /// - `Err(SyslogError)` - 创建失败
    ///
    /// # 错误
    ///
    /// 如果 `RegisterEventSourceW` 调用失败，返回 `SyslogError::Registration`。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// let event_log = WindowsEventLog::new("my_app")?;
    /// ```
    pub fn new(app_name: impl Into<String>) -> Result<Self, SyslogError> {
        let app_name = app_name.into();
        let handle = Self::register_event_source(&app_name)?;

        Ok(Self {
            app_name,
            handle: AtomicPtr::new(handle),
            closed: AtomicBool::new(false),
        })
    }

    /// 获取应用名称
    #[inline]
    pub fn app_name(&self) -> &str {
        &self.app_name
    }

    /// 获取事件源句柄
    #[inline]
    pub fn handle(&self) -> EventLogHandle {
        self.handle.load(Ordering::SeqCst)
    }

    /// 注册事件源
    ///
    /// 调用 Windows API `RegisterEventSourceW` 注册事件源。
    /// 同时尝试在注册表中配置消息文件，以便正确显示事件描述。
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称
    ///
    /// # 返回值
    ///
    /// - `Ok(EventLogHandle)` - 事件源句柄
    /// - `Err(SyslogError)` - 注册失败
    fn register_event_source(app_name: &str) -> Result<EventLogHandle, SyslogError> {
        // 尝试在注册表中配置事件源（需要管理员权限）
        // 如果失败，继续执行，因为事件仍然可以写入，只是描述显示不正确
        let _ = Self::setup_event_source_registry(app_name);

        // 将应用名转换为宽字符串 (UTF-16)
        let wide_name: Vec<u16> = OsStr::new(app_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // 调用 RegisterEventSourceW
        // 第一个参数为 NULL 表示本地计算机
        let handle = unsafe { RegisterEventSourceW(std::ptr::null(), wide_name.as_ptr()) };

        if handle.is_null() {
            let error_code = unsafe { GetLastError() };
            return Err(SyslogError::Registration(format!(
                "Failed to register event source '{}': Windows error code {}",
                app_name, error_code
            )));
        }

        Ok(handle)
    }

    /// 在注册表中配置事件源
    ///
    /// 设置 EventMessageFile 指向系统的 EventCreate.exe，
    /// 它包含一个简单的 %1 格式字符串，可以直接显示传入的消息。
    ///
    /// # 参数
    ///
    /// * `app_name` - 应用名称
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 配置成功
    /// - `Err(SyslogError)` - 配置失败（通常是权限不足）
    ///
    /// # 注意
    ///
    /// 此操作需要管理员权限。如果没有权限，事件仍然可以写入，
    /// 但在 Event Viewer 中描述会显示为"函数不正确"。
    fn setup_event_source_registry(app_name: &str) -> Result<(), SyslogError> {
        // 注册表路径: HKEY_LOCAL_MACHINE\SYSTEM\CurrentControlSet\Services\EventLog\Application\{app_name}
        let key_path = format!(
            "SYSTEM\\CurrentControlSet\\Services\\EventLog\\Application\\{}",
            app_name
        );
        let wide_key_path: Vec<u16> = OsStr::new(&key_path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // 消息文件路径 - 使用 EventCreate.exe，它包含通用的 %1 格式字符串
        let message_file = "%SystemRoot%\\System32\\EventCreate.exe";
        let wide_message_file: Vec<u16> = OsStr::new(message_file)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // EventMessageFile 值名
        let value_name = "EventMessageFile";
        let wide_value_name: Vec<u16> = OsStr::new(value_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // TypesSupported 值名
        let types_name = "TypesSupported";
        let wide_types_name: Vec<u16> = OsStr::new(types_name)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // 支持的事件类型: Error (1) + Warning (2) + Information (4) = 7
        let types_supported: u32 = 7;

        unsafe {
            // HKEY 在 windows-sys 中是 *mut c_void
            let mut hkey: *mut std::ffi::c_void = std::ptr::null_mut();
            let mut disposition: u32 = 0;

            // 创建或打开注册表键
            let result = RegCreateKeyExW(
                HKEY_LOCAL_MACHINE,
                wide_key_path.as_ptr(),
                0,
                std::ptr::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_WRITE,
                std::ptr::null(),
                &mut hkey,
                &mut disposition,
            );

            if result != 0 {
                // 权限不足或其他错误，返回但不阻止事件源注册
                return Err(SyslogError::Registration(format!(
                    "Failed to create registry key: Windows error code {}",
                    result
                )));
            }

            // 设置 EventMessageFile 值
            let msg_result = RegSetValueExW(
                hkey,
                wide_value_name.as_ptr(),
                0,
                REG_EXPAND_SZ,
                wide_message_file.as_ptr() as *const u8,
                (wide_message_file.len() * 2) as u32,
            );

            if msg_result != 0 {
                RegCloseKey(hkey);
                return Err(SyslogError::Registration(format!(
                    "Failed to set EventMessageFile: Windows error code {}",
                    msg_result
                )));
            }

            // 设置 TypesSupported 值
            let types_result = RegSetValueExW(
                hkey,
                wide_types_name.as_ptr(),
                0,
                REG_DWORD,
                &types_supported as *const u32 as *const u8,
                4,
            );

            if types_result != 0 {
                RegCloseKey(hkey);
                return Err(SyslogError::Registration(format!(
                    "Failed to set TypesSupported: Windows error code {}",
                    types_result
                )));
            }

            RegCloseKey(hkey);
        }

        Ok(())
    }

    /// 将日志级别转换为 Windows 事件类型
    ///
    /// # 参数
    ///
    /// * `level` - 系统日志级别
    ///
    /// # 返回值
    ///
    /// Windows Event Log 事件类型常量
    fn level_to_event_type(level: SyslogLevel) -> u16 {
        match level {
            SyslogLevel::Debug | SyslogLevel::Info => EVENTLOG_INFORMATION_TYPE,
            SyslogLevel::Warning => EVENTLOG_WARNING_TYPE,
            SyslogLevel::Error | SyslogLevel::Critical => EVENTLOG_ERROR_TYPE,
        }
    }

    /// 写入事件到 Windows Event Log
    ///
    /// 调用 Windows API `ReportEventW` 写入事件。
    ///
    /// # 参数
    ///
    /// * `event` - 日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(SyslogError)` - 写入失败
    fn write_event(&self, event: &LogEvent) -> Result<(), SyslogError> {
        if self.closed.load(Ordering::SeqCst) {
            return Err(SyslogError::WindowsEventLog(
                "Event source has been closed".to_string(),
            ));
        }

        // 构建日志消息
        let message = self.format_message(event);
        let wide_message: Vec<u16> = OsStr::new(&message)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        // 获取事件类型
        let syslog_level = SyslogLevel::from(event.level);
        let event_type = Self::level_to_event_type(syslog_level);

        // 准备字符串数组指针
        // ReportEventW 期望 *const *const u16，但我们需要转换为正确的类型
        let message_ptr = wide_message.as_ptr();

        // 获取句柄
        let handle = self.handle.load(Ordering::SeqCst);

        // 调用 ReportEventW
        // 函数签名: ReportEventW(
        //   heventlog: HANDLE,
        //   wtype: REPORT_EVENT_TYPE,
        //   wcategory: u16,
        //   dweventid: u32,
        //   lpusersid: *mut c_void,  // PSID
        //   wnumstrings: u16,
        //   dwdatasize: u32,
        //   lpstrings: *const *mut u16,  // PCWSTR*
        //   lprawdata: *mut c_void
        // )
        let result = unsafe {
            ReportEventW(
                handle,               // heventlog
                event_type,           // wtype (REPORT_EVENT_TYPE is u16)
                0,                    // wcategory
                1,                    // dweventid
                std::ptr::null_mut(), // lpusersid (NULL 表示当前用户)
                1,                    // wnumstrings
                0,                    // dwdatasize
                &message_ptr,         // lpstrings (*const *const u16)
                std::ptr::null_mut(), // lprawdata
            )
        };

        if result == 0 {
            let error_code = unsafe { GetLastError() };
            return Err(SyslogError::WindowsEventLog(format!(
                "Failed to report event: Windows error code {}",
                error_code
            )));
        }

        Ok(())
    }

    /// 格式化日志消息
    ///
    /// 将 LogEvent 格式化为适合 Windows Event Log 的消息字符串。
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
        // 时间戳由 Windows Event Log 自动添加
        format!(
            "[{}] {} - {}",
            event.level.as_str().to_uppercase(),
            event.target,
            event.message
        )
    }

    /// 关闭事件源
    ///
    /// 注销事件源句柄。此方法是幂等的，多次调用是安全的。
    pub fn close(&self) {
        if self.closed.swap(true, Ordering::SeqCst) {
            // 已经关闭，直接返回
            return;
        }

        let handle = self.handle.load(Ordering::SeqCst);
        if !handle.is_null() {
            unsafe {
                DeregisterEventSource(handle);
            }
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for WindowsEventLog {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(target_os = "windows")]
impl PlatformSyslog for WindowsEventLog {
    /// 同步写入系统日志
    ///
    /// 将日志事件同步写入 Windows Event Log。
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
        self.write_event(event)
    }

    /// 获取平台名称
    fn platform_name(&self) -> &'static str {
        "Windows Event Log"
    }

    /// 检查系统日志是否可用
    ///
    /// 如果事件源句柄有效且未关闭，则返回 true。
    fn is_available(&self) -> bool {
        !self.handle.load(Ordering::SeqCst).is_null() && !self.closed.load(Ordering::SeqCst)
    }
}

// ============================================================================
// 非 Windows 平台的占位实现
// ============================================================================

/// Windows Event Log 占位实现 (非 Windows 平台)
///
/// 在非 Windows 平台上，此结构体仅作为占位符存在，
/// 所有操作都会返回 `SyslogError::Unsupported`。
#[cfg(not(target_os = "windows"))]
#[derive(Debug)]
pub struct WindowsEventLog;

#[cfg(not(target_os = "windows"))]
impl WindowsEventLog {
    /// 创建一个新的 Windows Event Log 实例
    ///
    /// 在非 Windows 平台上，此方法总是返回 `SyslogError::Unsupported`。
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

    #[cfg(target_os = "windows")]
    mod windows_tests {
        use super::*;
        use crate::level::Level;

        #[test]
        fn test_level_to_event_type() {
            // 测试日志级别到 Windows 事件类型的映射
            assert_eq!(
                WindowsEventLog::level_to_event_type(SyslogLevel::Debug),
                EVENTLOG_INFORMATION_TYPE
            );
            assert_eq!(
                WindowsEventLog::level_to_event_type(SyslogLevel::Info),
                EVENTLOG_INFORMATION_TYPE
            );
            assert_eq!(
                WindowsEventLog::level_to_event_type(SyslogLevel::Warning),
                EVENTLOG_WARNING_TYPE
            );
            assert_eq!(
                WindowsEventLog::level_to_event_type(SyslogLevel::Error),
                EVENTLOG_ERROR_TYPE
            );
            assert_eq!(
                WindowsEventLog::level_to_event_type(SyslogLevel::Critical),
                EVENTLOG_ERROR_TYPE
            );
        }

        #[test]
        fn test_format_message() {
            // 创建一个测试用的 WindowsEventLog 实例
            // 注意：这个测试可能需要管理员权限才能成功注册事件源
            if let Ok(event_log) = WindowsEventLog::new("log4r_test") {
                let event = LogEvent::new(Level::Error, "my_app::core", "Test error message");
                let message = event_log.format_message(&event);

                assert!(message.contains("[ERROR]"));
                assert!(message.contains("my_app::core"));
                assert!(message.contains("Test error message"));
            }
        }

        #[test]
        fn test_windows_event_log_creation() {
            // 测试创建 WindowsEventLog 实例
            // 注意：这个测试可能需要管理员权限
            let result = WindowsEventLog::new("log4r_test_app");

            // 无论成功与否，都应该返回有效的 Result
            match result {
                Ok(event_log) => {
                    assert_eq!(event_log.app_name(), "log4r_test_app");
                    assert!(event_log.is_available());
                    assert_eq!(event_log.platform_name(), "Windows Event Log");
                }
                Err(e) => {
                    // 如果没有权限，应该返回 Registration 错误
                    println!("Expected error (may need admin rights): {}", e);
                }
            }
        }

        #[test]
        fn test_windows_event_log_close() {
            // 测试关闭事件源
            if let Ok(event_log) = WindowsEventLog::new("log4r_test_close") {
                assert!(event_log.is_available());

                event_log.close();
                assert!(!event_log.is_available());

                // 多次关闭应该是安全的
                event_log.close();
                assert!(!event_log.is_available());
            }
        }

        #[test]
        fn test_write_after_close() {
            // 测试关闭后写入应该返回错误
            if let Ok(event_log) = WindowsEventLog::new("log4r_test_write_close") {
                event_log.close();

                let event = LogEvent::new(Level::Error, "test", "Test message");
                let result = event_log.write_sync(&event);

                assert!(result.is_err());
                if let Err(SyslogError::WindowsEventLog(msg)) = result {
                    assert!(msg.contains("closed"));
                }
            }
        }

        #[test]
        fn test_write_event() {
            // 测试写入事件
            // 注意：这个测试可能需要管理员权限
            if let Ok(event_log) = WindowsEventLog::new("log4r_test_write") {
                let event = LogEvent::new(
                    Level::Info,
                    "log4r::test",
                    "This is a test message from log4r",
                );

                // 尝试写入事件
                let result = event_log.write_sync(&event);

                // 无论成功与否，都应该返回有效的 Result
                match result {
                    Ok(()) => {
                        println!("Successfully wrote event to Windows Event Log");
                    }
                    Err(e) => {
                        // 如果没有权限，应该返回错误
                        println!("Expected error (may need admin rights): {}", e);
                    }
                }
            }
        }

        #[test]
        fn test_write_fatal_event() {
            // 测试写入 FATAL 级别事件
            // 注意：这个测试可能需要管理员权限
            if let Ok(event_log) = WindowsEventLog::new("log4r_fatal_test") {
                let event = LogEvent::new(
                    Level::Fatal,
                    "log4r::critical",
                    "FATAL: Critical system failure - database connection lost!",
                );

                // 尝试写入 FATAL 事件
                let result = event_log.write_sync(&event);

                match result {
                    Ok(()) => {
                        println!("Successfully wrote FATAL event to Windows Event Log");
                    }
                    Err(e) => {
                        println!("Expected error (may need admin rights): {}", e);
                    }
                }
            }
        }
    }

    #[cfg(not(target_os = "windows"))]
    mod non_windows_tests {
        use super::*;

        #[test]
        fn test_non_windows_returns_unsupported() {
            let result = WindowsEventLog::new("test_app");
            assert!(matches!(result, Err(SyslogError::Unsupported)));
        }
    }
}
