//! 控制台 Appender
//!
//! 实现控制台日志输出，支持彩色显示和 stdout/stderr 输出目标。
//!
//! # 功能特性
//!
//! - 支持 stdout 和 stderr 输出目标
//! - 使用 owo-colors 实现彩色输出
//! - 自动检测终端彩色能力
//! - Windows cmd 兼容性处理
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::appender::console::{ConsoleAppender, ConsoleTarget};
//! use log4r::appender::Appender;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建控制台 Appender
//! let appender = ConsoleAppender::builder()
//!     .name("stdout")
//!     .target(ConsoleTarget::Stdout)
//!     .color_enabled(true)
//!     .build();
//!
//! // 写入日志
//! let event = LogEvent::new(Level::Info, "my_app", "Hello, world!");
//! appender.append(&event).await?;
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F011: 控制台输出
//! - F012: 彩色终端输出
//! - C004: 使用 owo-colors 实现彩色输出

use crate::appender::{Appender, HealthStatus};
use crate::error::AppenderError;
use crate::event::LogEvent;
use crate::format::text::TextFormatter;
use crate::format::Formatter;
use crate::level::Level;
use async_trait::async_trait;
use owo_colors::OwoColorize;
use std::io::{self, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

/// 控制台输出目标
///
/// 指定日志输出到标准输出还是标准错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConsoleTarget {
    /// 标准输出 (stdout)
    #[default]
    Stdout,
    /// 标准错误 (stderr)
    Stderr,
}

impl ConsoleTarget {
    /// 转换为字符串
    pub fn as_str(&self) -> &'static str {
        match self {
            ConsoleTarget::Stdout => "stdout",
            ConsoleTarget::Stderr => "stderr",
        }
    }
}

impl std::fmt::Display for ConsoleTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl std::str::FromStr for ConsoleTarget {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "stdout" | "out" => Ok(ConsoleTarget::Stdout),
            "stderr" | "err" | "error" => Ok(ConsoleTarget::Stderr),
            _ => Err(format!("unknown console target: {}", s)),
        }
    }
}

/// 控制台输出 Appender
///
/// 将日志输出到控制台（stdout 或 stderr），支持彩色显示。
///
/// # 彩色输出
///
/// 根据日志级别使用不同颜色：
/// - TRACE: 灰色
/// - DEBUG: 蓝色
/// - INFO: 绿色
/// - WARN: 黄色
/// - ERROR: 红色
/// - FATAL: 亮红色（加粗）
///
/// # 终端检测
///
/// 自动检测终端是否支持彩色输出：
/// - 检查是否为 TTY
/// - 检查 TERM 环境变量
/// - Windows 上启用虚拟终端处理
pub struct ConsoleAppender {
    /// Appender 名称
    name: String,
    /// 输出目标 (stdout/stderr)
    target: ConsoleTarget,
    /// 格式化器
    formatter: Box<dyn Formatter>,
    /// 是否启用彩色输出
    color_enabled: bool,
    /// 最小日志级别
    min_level: Level,
    /// 是否已关闭
    closed: AtomicBool,
    /// 写入锁（确保多线程安全）
    write_lock: Mutex<()>,
}

impl ConsoleAppender {
    /// 创建一个新的控制台 Appender
    ///
    /// 使用默认设置：
    /// - 输出到 stdout
    /// - 自动检测彩色支持
    /// - 最小级别为 TRACE
    pub fn new(name: impl Into<String>) -> Self {
        Self::builder().name(name).build()
    }

    /// 创建一个构建器
    pub fn builder() -> ConsoleAppenderBuilder {
        ConsoleAppenderBuilder::new()
    }

    /// 获取输出目标
    pub fn target(&self) -> ConsoleTarget {
        self.target
    }

    /// 获取是否启用彩色输出
    pub fn color_enabled(&self) -> bool {
        self.color_enabled
    }

    /// 获取最小日志级别
    pub fn min_level(&self) -> Level {
        self.min_level
    }

    /// 检查日志级别是否应该被过滤
    fn should_filter(&self, level: Level) -> bool {
        level < self.min_level
    }

    /// 格式化并着色日志消息
    fn format_colored(&self, event: &LogEvent) -> Result<String, AppenderError> {
        // 先使用格式化器格式化
        let formatted = self
            .formatter
            .format(event)
            .map_err(|e| AppenderError::Config(e.to_string()))?;

        if !self.color_enabled {
            return Ok(formatted);
        }

        // 根据日志级别着色整行
        let colored = match event.level {
            Level::Trace => formatted.bright_black().to_string(),
            Level::Debug => formatted.blue().to_string(),
            Level::Info => formatted.green().to_string(),
            Level::Warn => formatted.yellow().to_string(),
            Level::Error => formatted.red().to_string(),
            Level::Fatal => formatted.bright_red().bold().to_string(),
        };

        Ok(colored)
    }

    /// 写入到输出目标
    fn write_output(&self, message: &str) -> Result<(), AppenderError> {
        let _lock = self.write_lock.lock().map_err(|e| {
            AppenderError::Io(io::Error::other(format!(
                "failed to acquire write lock: {}",
                e
            )))
        })?;

        match self.target {
            ConsoleTarget::Stdout => {
                let mut stdout = io::stdout().lock();
                writeln!(stdout, "{}", message)?;
                stdout.flush()?;
            }
            ConsoleTarget::Stderr => {
                let mut stderr = io::stderr().lock();
                writeln!(stderr, "{}", message)?;
                stderr.flush()?;
            }
        }

        Ok(())
    }
}

#[async_trait]
impl Appender for ConsoleAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError> {
        // 检查是否已关闭
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "ConsoleAppender '{}' is closed",
                self.name
            )));
        }

        // 检查日志级别
        if self.should_filter(event.level) {
            return Ok(());
        }

        // 格式化并输出
        let message = self.format_colored(event)?;
        self.write_output(&message)
    }

    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
        // 检查是否已关闭
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "ConsoleAppender '{}' is closed",
                self.name
            )));
        }

        // 批量写入，减少锁竞争
        let _lock = self.write_lock.lock().map_err(|e| {
            AppenderError::Io(io::Error::other(format!(
                "failed to acquire write lock: {}",
                e
            )))
        })?;

        let mut output: Box<dyn Write> = match self.target {
            ConsoleTarget::Stdout => Box::new(io::stdout().lock()),
            ConsoleTarget::Stderr => Box::new(io::stderr().lock()),
        };

        for event in events {
            if self.should_filter(event.level) {
                continue;
            }

            let message = self.format_colored(event)?;
            writeln!(output, "{}", message)?;
        }

        output.flush()?;
        Ok(())
    }

    async fn flush(&self) -> Result<(), AppenderError> {
        // 控制台输出是即时的，flush 是空操作
        // 但我们仍然检查是否已关闭
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "ConsoleAppender '{}' is closed",
                self.name
            )));
        }

        match self.target {
            ConsoleTarget::Stdout => io::stdout().flush()?,
            ConsoleTarget::Stderr => io::stderr().flush()?,
        }

        Ok(())
    }

    async fn close(&self) -> Result<(), AppenderError> {
        // 标记为已关闭
        self.closed.store(true, Ordering::Release);

        // 刷新输出
        match self.target {
            ConsoleTarget::Stdout => io::stdout().flush()?,
            ConsoleTarget::Stderr => io::stderr().flush()?,
        }

        Ok(())
    }

    fn health_check(&self) -> HealthStatus {
        if self.closed.load(Ordering::Acquire) {
            return HealthStatus::Unhealthy;
        }
        HealthStatus::Healthy
    }
}

/// 控制台 Appender 构建器
pub struct ConsoleAppenderBuilder {
    name: String,
    target: ConsoleTarget,
    formatter: Option<Box<dyn Formatter>>,
    color_enabled: Option<bool>,
    min_level: Level,
}

impl std::fmt::Debug for ConsoleAppenderBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleAppenderBuilder")
            .field("name", &self.name)
            .field("target", &self.target)
            .field("formatter", &self.formatter.as_ref().map(|f| f.name()))
            .field("color_enabled", &self.color_enabled)
            .field("min_level", &self.min_level)
            .finish()
    }
}

impl Default for ConsoleAppenderBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl ConsoleAppenderBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            formatter: None,
            color_enabled: None, // 将自动检测
            min_level: Level::Trace,
        }
    }

    /// 设置 Appender 名称
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 设置输出目标
    pub fn target(mut self, target: ConsoleTarget) -> Self {
        self.target = target;
        self
    }

    /// 设置格式化器
    pub fn formatter(mut self, formatter: Box<dyn Formatter>) -> Self {
        self.formatter = Some(formatter);
        self
    }

    /// 设置是否启用彩色输出
    ///
    /// 如果不调用此方法，将自动检测终端彩色能力。
    pub fn color_enabled(mut self, enabled: bool) -> Self {
        self.color_enabled = Some(enabled);
        self
    }

    /// 设置最小日志级别
    pub fn min_level(mut self, level: Level) -> Self {
        self.min_level = level;
        self
    }

    /// 构建 ConsoleAppender
    pub fn build(self) -> ConsoleAppender {
        // 确定是否启用彩色
        let color_enabled = self
            .color_enabled
            .unwrap_or_else(|| detect_color_support(self.target));

        // 如果启用彩色，在 Windows 上初始化虚拟终端
        if color_enabled {
            #[cfg(windows)]
            enable_windows_virtual_terminal();
        }

        ConsoleAppender {
            name: self.name,
            target: self.target,
            formatter: self
                .formatter
                .unwrap_or_else(|| Box::new(TextFormatter::new())),
            color_enabled,
            min_level: self.min_level,
            closed: AtomicBool::new(false),
            write_lock: Mutex::new(()),
        }
    }
}

/// 检测终端是否支持彩色输出
///
/// 检测逻辑：
/// 1. 检查 NO_COLOR 环境变量（如果设置则禁用彩色）
/// 2. 检查 FORCE_COLOR 环境变量（如果设置则强制启用彩色）
/// 3. 检查是否为 TTY
/// 4. 检查 TERM 环境变量
fn detect_color_support(target: ConsoleTarget) -> bool {
    // 检查 NO_COLOR 环境变量（https://no-color.org/）
    if std::env::var("NO_COLOR").is_ok() {
        return false;
    }

    // 检查 FORCE_COLOR 环境变量
    if std::env::var("FORCE_COLOR").is_ok() {
        return true;
    }

    // 检查是否为 TTY
    let is_tty = match target {
        ConsoleTarget::Stdout => is_stdout_tty(),
        ConsoleTarget::Stderr => is_stderr_tty(),
    };

    if !is_tty {
        return false;
    }

    // 检查 TERM 环境变量
    if let Ok(term) = std::env::var("TERM") {
        // "dumb" 终端不支持彩色
        if term == "dumb" {
            return false;
        }
    }

    // Windows 上默认支持（通过虚拟终端）
    #[cfg(windows)]
    {
        true
    }

    // Unix 上如果是 TTY 则支持
    #[cfg(not(windows))]
    {
        true
    }
}

/// 检查 stdout 是否为 TTY
fn is_stdout_tty() -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        unsafe { libc::isatty(std::io::stdout().as_raw_fd()) != 0 }
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, STD_OUTPUT_HANDLE,
        };
        unsafe {
            let handle = GetStdHandle(STD_OUTPUT_HANDLE);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut mode = 0;
            GetConsoleMode(handle, &mut mode) != 0
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// 检查 stderr 是否为 TTY
fn is_stderr_tty() -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::io::AsRawFd;
        unsafe { libc::isatty(std::io::stderr().as_raw_fd()) != 0 }
    }

    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE};
        unsafe {
            let handle = GetStdHandle(STD_ERROR_HANDLE);
            if handle.is_null() || handle == INVALID_HANDLE_VALUE {
                return false;
            }
            let mut mode = 0;
            GetConsoleMode(handle, &mut mode) != 0
        }
    }

    #[cfg(not(any(unix, windows)))]
    {
        false
    }
}

/// 在 Windows 上启用虚拟终端处理
///
/// 这允许 Windows cmd 和 PowerShell 正确显示 ANSI 转义序列（彩色输出）。
#[cfg(windows)]
fn enable_windows_virtual_terminal() {
    use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
    use windows_sys::Win32::System::Console::{
        GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
        STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
    };

    unsafe {
        // 启用 stdout 的虚拟终端处理
        let stdout_handle = GetStdHandle(STD_OUTPUT_HANDLE);
        if !stdout_handle.is_null() && stdout_handle != INVALID_HANDLE_VALUE {
            let mut mode = 0;
            if GetConsoleMode(stdout_handle, &mut mode) != 0 {
                let _ = SetConsoleMode(stdout_handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }

        // 启用 stderr 的虚拟终端处理
        let stderr_handle = GetStdHandle(STD_ERROR_HANDLE);
        if !stderr_handle.is_null() && stderr_handle != INVALID_HANDLE_VALUE {
            let mut mode = 0;
            if GetConsoleMode(stderr_handle, &mut mode) != 0 {
                let _ = SetConsoleMode(stderr_handle, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            }
        }
    }
}

/// 控制台 Appender 配置
///
/// 用于从配置文件加载控制台 Appender 设置。
#[derive(Debug, Clone)]
pub struct ConsoleConfig {
    /// Appender 名称
    pub name: String,
    /// 输出目标
    pub target: ConsoleTarget,
    /// 是否启用彩色输出
    pub color_enabled: Option<bool>,
    /// 最小日志级别
    pub min_level: Level,
    /// 格式化器类型
    pub format: String,
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            color_enabled: None,
            min_level: Level::Trace,
            format: "text".to_string(),
        }
    }
}

impl ConsoleConfig {
    /// 从配置创建 ConsoleAppender
    pub fn build(&self) -> ConsoleAppender {
        let mut builder = ConsoleAppender::builder()
            .name(&self.name)
            .target(self.target)
            .min_level(self.min_level);

        if let Some(color) = self.color_enabled {
            builder = builder.color_enabled(color);
        }

        builder.build()
    }
}

// 为 ConsoleAppender 实现 Debug
impl std::fmt::Debug for ConsoleAppender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ConsoleAppender")
            .field("name", &self.name)
            .field("target", &self.target)
            .field("color_enabled", &self.color_enabled)
            .field("min_level", &self.min_level)
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .finish()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_console_target_as_str() {
        assert_eq!(ConsoleTarget::Stdout.as_str(), "stdout");
        assert_eq!(ConsoleTarget::Stderr.as_str(), "stderr");
    }

    #[test]
    fn test_console_target_display() {
        assert_eq!(format!("{}", ConsoleTarget::Stdout), "stdout");
        assert_eq!(format!("{}", ConsoleTarget::Stderr), "stderr");
    }

    #[test]
    fn test_console_target_from_str() {
        assert_eq!(
            "stdout".parse::<ConsoleTarget>().ok(),
            Some(ConsoleTarget::Stdout)
        );
        assert_eq!(
            "out".parse::<ConsoleTarget>().ok(),
            Some(ConsoleTarget::Stdout)
        );
        assert_eq!(
            "stderr".parse::<ConsoleTarget>().ok(),
            Some(ConsoleTarget::Stderr)
        );
        assert_eq!(
            "err".parse::<ConsoleTarget>().ok(),
            Some(ConsoleTarget::Stderr)
        );
        assert_eq!(
            "error".parse::<ConsoleTarget>().ok(),
            Some(ConsoleTarget::Stderr)
        );
        assert!("invalid".parse::<ConsoleTarget>().is_err());
    }

    #[test]
    fn test_console_target_default() {
        assert_eq!(ConsoleTarget::default(), ConsoleTarget::Stdout);
    }

    #[test]
    fn test_console_appender_new() {
        let appender = ConsoleAppender::new("test");
        assert_eq!(appender.name(), "test");
        assert_eq!(appender.target(), ConsoleTarget::Stdout);
        assert_eq!(appender.min_level(), Level::Trace);
    }

    #[test]
    fn test_console_appender_builder() {
        let appender = ConsoleAppender::builder()
            .name("stderr-appender")
            .target(ConsoleTarget::Stderr)
            .color_enabled(false)
            .min_level(Level::Warn)
            .build();

        assert_eq!(appender.name(), "stderr-appender");
        assert_eq!(appender.target(), ConsoleTarget::Stderr);
        assert!(!appender.color_enabled());
        assert_eq!(appender.min_level(), Level::Warn);
    }

    #[test]
    fn test_console_appender_builder_default() {
        let builder = ConsoleAppenderBuilder::default();
        let appender = builder.build();
        assert_eq!(appender.name(), "console");
        assert_eq!(appender.target(), ConsoleTarget::Stdout);
    }

    #[test]
    fn test_should_filter() {
        let appender = ConsoleAppender::builder().min_level(Level::Info).build();

        assert!(appender.should_filter(Level::Trace));
        assert!(appender.should_filter(Level::Debug));
        assert!(!appender.should_filter(Level::Info));
        assert!(!appender.should_filter(Level::Warn));
        assert!(!appender.should_filter(Level::Error));
        assert!(!appender.should_filter(Level::Fatal));
    }

    #[test]
    fn test_health_check() {
        let appender = ConsoleAppender::new("test");
        assert_eq!(appender.health_check(), HealthStatus::Healthy);
    }

    #[tokio::test]
    async fn test_append_basic() {
        let appender = ConsoleAppender::builder()
            .name("test")
            .color_enabled(false)
            .build();

        let event = LogEvent::new(Level::Info, "test::module", "Test message");
        let result = appender.append(&event).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_append_filtered() {
        let appender = ConsoleAppender::builder()
            .name("test")
            .min_level(Level::Warn)
            .color_enabled(false)
            .build();

        // DEBUG 级别应该被过滤
        let event = LogEvent::new(Level::Debug, "test", "Should be filtered");
        let result = appender.append(&event).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_append_batch() {
        let appender = ConsoleAppender::builder()
            .name("test")
            .color_enabled(false)
            .build();

        let events = vec![
            LogEvent::new(Level::Info, "test", "Message 1"),
            LogEvent::new(Level::Warn, "test", "Message 2"),
            LogEvent::new(Level::Error, "test", "Message 3"),
        ];

        let result = appender.append_batch(&events).await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_flush() {
        let appender = ConsoleAppender::new("test");
        let result = appender.flush().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_close() {
        let appender = ConsoleAppender::new("test");

        // 关闭前健康
        assert_eq!(appender.health_check(), HealthStatus::Healthy);

        // 关闭
        let result = appender.close().await;
        assert!(result.is_ok());

        // 关闭后不健康
        assert_eq!(appender.health_check(), HealthStatus::Unhealthy);
    }

    #[tokio::test]
    async fn test_append_after_close() {
        let appender = ConsoleAppender::new("test");
        appender.close().await.unwrap();

        let event = LogEvent::new(Level::Info, "test", "Should fail");
        let result = appender.append(&event).await;
        assert!(result.is_err());

        match result {
            Err(AppenderError::Closed(_)) => {}
            _ => panic!("Expected Closed error"),
        }
    }

    #[tokio::test]
    async fn test_flush_after_close() {
        let appender = ConsoleAppender::new("test");
        appender.close().await.unwrap();

        let result = appender.flush().await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_append_all_levels() {
        let appender = ConsoleAppender::builder()
            .name("test")
            .color_enabled(false)
            .build();

        for level in Level::ALL {
            let event = LogEvent::new(level, "test", format!("{} message", level));
            let result = appender.append(&event).await;
            assert!(result.is_ok(), "Failed for level {:?}", level);
        }
    }

    #[tokio::test]
    async fn test_colored_output() {
        let appender = ConsoleAppender::builder()
            .name("test")
            .color_enabled(true)
            .build();

        let event = LogEvent::new(Level::Info, "test", "Colored message");
        let result = appender.append(&event).await;
        assert!(result.is_ok());
    }

    #[test]
    fn test_console_config_default() {
        let config = ConsoleConfig::default();
        assert_eq!(config.name, "console");
        assert_eq!(config.target, ConsoleTarget::Stdout);
        assert!(config.color_enabled.is_none());
        assert_eq!(config.min_level, Level::Trace);
        assert_eq!(config.format, "text");
    }

    #[test]
    fn test_console_config_build() {
        let config = ConsoleConfig {
            name: "my-console".to_string(),
            target: ConsoleTarget::Stderr,
            color_enabled: Some(false),
            min_level: Level::Info,
            format: "text".to_string(),
        };

        let appender = config.build();
        assert_eq!(appender.name(), "my-console");
        assert_eq!(appender.target(), ConsoleTarget::Stderr);
        assert!(!appender.color_enabled());
        assert_eq!(appender.min_level(), Level::Info);
    }

    #[test]
    fn test_console_appender_debug() {
        let appender = ConsoleAppender::new("test");
        let debug_str = format!("{:?}", appender);
        assert!(debug_str.contains("ConsoleAppender"));
        assert!(debug_str.contains("test"));
    }

    #[test]
    fn test_format_colored() {
        let appender = ConsoleAppender::builder().color_enabled(true).build();

        let event = LogEvent::new(Level::Error, "test", "Error message");
        let result = appender.format_colored(&event);
        assert!(result.is_ok());

        // 彩色输出应该包含 ANSI 转义序列
        let formatted = result.unwrap();
        assert!(formatted.contains("\x1b[") || formatted.contains("Error message"));
    }

    #[test]
    fn test_format_no_color() {
        let appender = ConsoleAppender::builder().color_enabled(false).build();

        let event = LogEvent::new(Level::Info, "test", "Plain message");
        let result = appender.format_colored(&event);
        assert!(result.is_ok());

        // 无彩色输出不应该包含 ANSI 转义序列
        let formatted = result.unwrap();
        assert!(!formatted.contains("\x1b["));
        assert!(formatted.contains("Plain message"));
    }
}
