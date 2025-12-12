//! 异步运行时模块
//!
//! 实现异步日志处理运行时，包括消息队列和批处理。
//!
//! # 模块结构
//!
//! - `channel`: 基于 crossbeam-channel 的无锁消息队列
//! - `batch`: 批量处理器
//! - `AsyncRuntime`: 异步日志运行时，协调通道和批处理器
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::async_runtime::{AsyncRuntime, AsyncRuntimeConfig};
//! use log4r::appender::NullAppender;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//! use std::sync::Arc;
//!
//! #[tokio::main]
//! async fn main() {
//!     // 创建 Appender
//!     let appender = Arc::new(NullAppender::new("test"));
//!
//!     // 创建异步运行时
//!     let runtime = AsyncRuntime::new(
//!         AsyncRuntimeConfig::default(),
//!         vec![appender],
//!     ).unwrap();
//!
//!     // 发送日志事件
//!     let event = LogEvent::new(Level::Info, "my_app", "Application started");
//!     runtime.send(event).unwrap();
//!
//!     // 优雅关闭
//!     runtime.shutdown().await.unwrap();
//! }
//! ```
//!
//! # 多 Appender 路由
//!
//! 支持配置多个 Appender 同时输出日志：
//! - **并发写入**: 使用 tokio::spawn 并发写入所有 Appender，提高吞吐量
//! - **故障隔离**: 单个 Appender 失败不会阻止其他 Appender 接收日志
//! - **错误聚合**: 收集所有失败的 Appender 错误信息
//!
//! # FATAL 日志处理
//!
//! 当发送 FATAL 级别的日志时，运行时会：
//! 1. 将日志事件发送到异步队列
//! 2. 同步写入系统日志（Windows Event Log / macOS Console / Linux journal）
//! 3. 如果系统日志写入失败，生成 ERROR 级别日志记录失败详情
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F005: 异步日志处理
//! - F001.4: FATAL 日志同步写入系统日志
//! - F016: 多输出路由（并发写入、故障隔离）

pub mod batch;
pub mod channel;

use crate::appender::syslog::SystemLogAppender;
use crate::appender::Appender;
use crate::error::RuntimeError;
use crate::event::LogEvent;
use crate::level::Level;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::Notify;
use tokio::task::JoinHandle;

// 重新导出常用类型
pub use batch::{BatchConfig, BatchProcessor, BatchStats, BatchStatsSnapshot};
pub use channel::{
    BackpressureStrategy, ChannelConfig, ChannelStats, ChannelStatsSnapshot, LogChannel,
    LogChannelSender, SendResult, SyncWriteCallback,
};

/// 默认关闭超时（秒）
const DEFAULT_SHUTDOWN_TIMEOUT_SECS: u64 = 30;

/// 默认刷新检查间隔（毫秒）
const DEFAULT_FLUSH_CHECK_INTERVAL_MS: u64 = 100;

/// 异步运行时配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncRuntimeConfig {
    /// 通道配置
    #[serde(default)]
    pub channel: ChannelConfig,

    /// 批处理配置
    #[serde(default)]
    pub batch: BatchConfig,

    /// 关闭超时（秒）
    #[serde(default = "default_shutdown_timeout_secs")]
    pub shutdown_timeout_secs: u64,

    /// 刷新检查间隔（毫秒）
    #[serde(default = "default_flush_check_interval_ms")]
    pub flush_check_interval_ms: u64,

    /// 是否启用系统日志（用于 FATAL 级别）
    #[serde(default = "default_syslog_enabled")]
    pub syslog_enabled: bool,
}

fn default_shutdown_timeout_secs() -> u64 {
    DEFAULT_SHUTDOWN_TIMEOUT_SECS
}

fn default_flush_check_interval_ms() -> u64 {
    DEFAULT_FLUSH_CHECK_INTERVAL_MS
}

fn default_syslog_enabled() -> bool {
    true
}

impl Default for AsyncRuntimeConfig {
    fn default() -> Self {
        Self {
            channel: ChannelConfig::default(),
            batch: BatchConfig::default(),
            shutdown_timeout_secs: DEFAULT_SHUTDOWN_TIMEOUT_SECS,
            flush_check_interval_ms: DEFAULT_FLUSH_CHECK_INTERVAL_MS,
            syslog_enabled: true,
        }
    }
}

impl AsyncRuntimeConfig {
    /// 创建新的配置
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置通道配置
    pub fn with_channel(mut self, config: ChannelConfig) -> Self {
        self.channel = config;
        self
    }

    /// 设置批处理配置
    pub fn with_batch(mut self, config: BatchConfig) -> Self {
        self.batch = config;
        self
    }

    /// 设置关闭超时
    pub fn with_shutdown_timeout(mut self, timeout_secs: u64) -> Self {
        self.shutdown_timeout_secs = timeout_secs;
        self
    }

    /// 设置刷新检查间隔
    pub fn with_flush_check_interval(mut self, interval_ms: u64) -> Self {
        self.flush_check_interval_ms = interval_ms;
        self
    }

    /// 设置是否启用系统日志
    pub fn with_syslog_enabled(mut self, enabled: bool) -> Self {
        self.syslog_enabled = enabled;
        self
    }

    /// 验证配置
    pub fn validate(&self) -> Result<(), RuntimeError> {
        self.batch.validate()?;
        if self.shutdown_timeout_secs == 0 {
            return Err(RuntimeError::Init(
                "Shutdown timeout must be greater than 0".to_string(),
            ));
        }
        if self.flush_check_interval_ms == 0 {
            return Err(RuntimeError::Init(
                "Flush check interval must be greater than 0".to_string(),
            ));
        }
        Ok(())
    }
}

/// 异步日志运行时
///
/// 协调消息队列、批处理器和 Appender，提供异步日志处理能力。
///
/// # 设计原则
///
/// - **零日志丢失**: 通过有界队列和背压控制确保日志不丢失
/// - **高性能**: 使用无锁队列和批量 I/O 优化性能
/// - **优雅关闭**: 确保所有待处理日志在关闭前写入完成
/// - **FATAL 同步写入**: FATAL 级别日志同步写入系统日志
///
/// # 线程安全
///
/// AsyncRuntime 是线程安全的，可以在多线程环境中共享使用。
///
/// # Requirements
///
/// - F005: 异步日志处理
/// - F001.4: FATAL 日志同步写入系统日志
pub struct AsyncRuntime {
    /// 日志通道
    channel: LogChannel,
    /// 配置
    config: AsyncRuntimeConfig,
    /// 是否已关闭
    shutdown: Arc<AtomicBool>,
    /// 关闭通知
    shutdown_notify: Arc<Notify>,
    /// 处理任务句柄
    processor_handle: Option<JoinHandle<()>>,
    /// 刷新检查任务句柄
    flush_checker_handle: Option<JoinHandle<()>>,
    /// 系统日志 Appender（用于 FATAL 级别）
    syslog_appender: Option<SystemLogAppender>,
    /// 批处理器（用于外部访问统计信息）
    batch_processor: Arc<BatchProcessor>,
}

impl AsyncRuntime {
    /// 创建新的异步运行时
    ///
    /// # 参数
    ///
    /// * `config` - 运行时配置
    /// * `appenders` - Appender 列表
    ///
    /// # 返回值
    ///
    /// - `Ok(AsyncRuntime)` - 创建成功
    /// - `Err(RuntimeError)` - 创建失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::async_runtime::{AsyncRuntime, AsyncRuntimeConfig};
    /// use log4r::appender::NullAppender;
    /// use std::sync::Arc;
    ///
    /// let appender = Arc::new(NullAppender::new("test"));
    /// let runtime = AsyncRuntime::new(
    ///     AsyncRuntimeConfig::default(),
    ///     vec![appender],
    /// ).unwrap();
    /// ```
    pub fn new(
        config: AsyncRuntimeConfig,
        appenders: Vec<Arc<dyn Appender>>,
    ) -> Result<Self, RuntimeError> {
        // 验证配置
        config.validate()?;

        // 创建通道
        let channel = LogChannel::new(config.channel.clone());

        // 创建批处理器
        let batch_processor = Arc::new(BatchProcessor::new(config.batch.clone(), appenders));

        // 创建系统日志 Appender
        let syslog_appender = if config.syslog_enabled {
            match SystemLogAppender::with_auto_app_name() {
                Ok(appender) => Some(appender),
                Err(e) => {
                    // 系统日志不可用时记录警告，但不阻止运行时启动
                    eprintln!("Warning: System log not available: {}", e);
                    None
                }
            }
        } else {
            None
        };

        // 创建关闭信号
        let shutdown = Arc::new(AtomicBool::new(false));
        let shutdown_notify = Arc::new(Notify::new());

        // 启动处理任务
        let processor_handle = Self::start_processor(
            channel.receiver().clone(),
            Arc::clone(&batch_processor),
            Arc::clone(&shutdown),
            Arc::clone(&shutdown_notify),
        );

        // 启动刷新检查任务
        let flush_checker_handle = Self::start_flush_checker(
            Arc::clone(&batch_processor),
            Arc::clone(&shutdown),
            Arc::clone(&shutdown_notify),
            config.flush_check_interval_ms,
        );

        Ok(Self {
            channel,
            config,
            shutdown,
            shutdown_notify,
            processor_handle: Some(processor_handle),
            flush_checker_handle: Some(flush_checker_handle),
            syslog_appender,
            batch_processor,
        })
    }

    /// 使用默认配置创建运行时
    pub fn with_defaults(appenders: Vec<Arc<dyn Appender>>) -> Result<Self, RuntimeError> {
        Self::new(AsyncRuntimeConfig::default(), appenders)
    }

    /// 发送日志事件
    ///
    /// 将日志事件发送到异步队列。如果是 FATAL 级别，还会同步写入系统日志。
    ///
    /// # 参数
    ///
    /// * `event` - 要发送的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(SendResult)` - 发送结果
    /// - `Err(RuntimeError)` - 发送失败
    ///
    /// # FATAL 日志处理
    ///
    /// 当发送 FATAL 级别日志时：
    /// 1. 日志事件会被发送到异步队列
    /// 2. 同时同步写入系统日志
    /// 3. 如果系统日志写入失败，会生成 ERROR 级别日志
    ///
    /// # Requirements
    ///
    /// - F001.4: FATAL 日志同步写入系统日志
    /// - F001.5: 系统日志写入失败时生成 ERROR 日志
    pub fn send(&self, event: LogEvent) -> Result<SendResult, RuntimeError> {
        if self.is_shutdown() {
            return Err(RuntimeError::Stopped(
                "AsyncRuntime is shutdown".to_string(),
            ));
        }

        // 处理 FATAL 级别日志的系统日志写入
        if event.level == Level::Fatal {
            self.handle_fatal_event(&event);
        }

        // 发送到异步队列
        self.channel.send(event)
    }

    /// 处理 FATAL 级别日志事件
    ///
    /// 同步写入系统日志，如果失败则生成 ERROR 日志。
    fn handle_fatal_event(&self, event: &LogEvent) {
        if let Some(ref syslog) = self.syslog_appender {
            if let Err(error_event) = syslog.handle_fatal_event(event) {
                // 系统日志写入失败，将错误日志发送到队列
                // 忽略发送结果，因为这是尽力而为的操作
                let _ = self.channel.send(*error_event);
            }
        }
    }

    /// 获取发送端
    ///
    /// 返回可克隆的发送端，用于多生产者场景。
    pub fn sender(&self) -> LogChannelSender {
        self.channel.sender()
    }

    /// 刷新所有待处理的日志
    ///
    /// 强制刷新批处理器中的所有待处理日志。
    pub async fn flush(&self) -> Result<(), RuntimeError> {
        self.batch_processor.flush().await
    }

    /// 优雅关闭运行时
    ///
    /// 等待所有待处理的日志写入完成后关闭运行时。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 关闭成功
    /// - `Err(RuntimeError)` - 关闭失败或超时
    ///
    /// # 超时
    ///
    /// 如果在配置的超时时间内无法完成关闭，将返回错误。
    ///
    /// # Requirements
    ///
    /// - F005.4: 应用终止时刷新所有待处理日志
    pub async fn shutdown(&mut self) -> Result<(), RuntimeError> {
        if self.shutdown.swap(true, Ordering::SeqCst) {
            // 已经关闭
            return Ok(());
        }

        // 关闭通道，停止接收新日志
        self.channel.close();

        // 通知处理任务关闭
        self.shutdown_notify.notify_waiters();

        let timeout = Duration::from_secs(self.config.shutdown_timeout_secs);

        // 等待处理任务完成
        if let Some(handle) = self.processor_handle.take() {
            match tokio::time::timeout(timeout, handle).await {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    return Err(RuntimeError::Shutdown(format!(
                        "Processor task panicked: {}",
                        e
                    )));
                }
                Err(_) => {
                    return Err(RuntimeError::Shutdown(format!(
                        "Shutdown timeout after {} seconds",
                        self.config.shutdown_timeout_secs
                    )));
                }
            }
        }

        // 等待刷新检查任务完成
        if let Some(handle) = self.flush_checker_handle.take() {
            // 刷新检查任务应该很快完成，使用较短的超时
            let _ = tokio::time::timeout(Duration::from_secs(5), handle).await;
        }

        // 关闭批处理器
        self.batch_processor.close().await?;

        Ok(())
    }

    /// 检查运行时是否已关闭
    #[inline]
    pub fn is_shutdown(&self) -> bool {
        self.shutdown.load(Ordering::SeqCst)
    }

    /// 获取通道统计信息
    pub fn channel_stats(&self) -> ChannelStatsSnapshot {
        self.channel.stats_snapshot()
    }

    /// 获取批处理统计信息
    pub fn batch_stats(&self) -> BatchStatsSnapshot {
        self.batch_processor.stats_snapshot()
    }

    /// 获取当前队列长度
    #[inline]
    pub fn queue_len(&self) -> usize {
        self.channel.len()
    }

    /// 检查队列是否为空
    #[inline]
    pub fn is_queue_empty(&self) -> bool {
        self.channel.is_empty()
    }

    /// 获取队列容量
    #[inline]
    pub fn queue_capacity(&self) -> usize {
        self.channel.capacity()
    }

    /// 获取队列填充率
    pub fn queue_fill_ratio(&self) -> f64 {
        self.channel.fill_ratio()
    }

    /// 获取配置
    pub fn config(&self) -> &AsyncRuntimeConfig {
        &self.config
    }

    /// 检查系统日志是否可用
    pub fn is_syslog_available(&self) -> bool {
        self.syslog_appender
            .as_ref()
            .map(|s| s.is_available())
            .unwrap_or(false)
    }

    /// 启动处理任务
    fn start_processor(
        receiver: crossbeam_channel::Receiver<LogEvent>,
        batch_processor: Arc<BatchProcessor>,
        shutdown: Arc<AtomicBool>,
        shutdown_notify: Arc<Notify>,
    ) -> JoinHandle<()> {
        tokio::spawn(async move {
            loop {
                // 检查是否需要关闭
                if shutdown.load(Ordering::SeqCst) {
                    // 处理剩余的日志
                    Self::drain_remaining(&receiver, &batch_processor).await;
                    break;
                }

                // 尝试接收日志事件（带超时）
                match receiver.recv_timeout(Duration::from_millis(100)) {
                    Ok(event) => {
                        // 处理日志事件
                        if let Err(e) = batch_processor.process(event).await {
                            eprintln!("Error processing log event: {}", e);
                        }
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Timeout) => {
                        // 超时，继续循环
                        continue;
                    }
                    Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                        // 通道已断开，处理剩余日志后退出
                        Self::drain_remaining(&receiver, &batch_processor).await;
                        break;
                    }
                }

                // 检查关闭通知
                tokio::select! {
                    _ = shutdown_notify.notified() => {
                        // 收到关闭通知，处理剩余日志后退出
                        Self::drain_remaining(&receiver, &batch_processor).await;
                        break;
                    }
                    _ = tokio::time::sleep(Duration::from_millis(1)) => {
                        // 继续处理
                    }
                }
            }
        })
    }

    /// 处理剩余的日志事件
    async fn drain_remaining(
        receiver: &crossbeam_channel::Receiver<LogEvent>,
        batch_processor: &BatchProcessor,
    ) {
        // 批量接收剩余的日志
        while let Ok(event) = receiver.try_recv() {
            if let Err(e) = batch_processor.process(event).await {
                eprintln!("Error processing remaining log event: {}", e);
            }
        }

        // 最终刷新
        if let Err(e) = batch_processor.flush().await {
            eprintln!("Error flushing remaining logs: {}", e);
        }
    }

    /// 启动刷新检查任务
    fn start_flush_checker(
        batch_processor: Arc<BatchProcessor>,
        shutdown: Arc<AtomicBool>,
        shutdown_notify: Arc<Notify>,
        interval_ms: u64,
    ) -> JoinHandle<()> {
        tokio::spawn(async move {
            let interval = Duration::from_millis(interval_ms);

            loop {
                // 检查是否需要关闭
                if shutdown.load(Ordering::SeqCst) {
                    break;
                }

                // 等待间隔或关闭通知
                tokio::select! {
                    _ = shutdown_notify.notified() => {
                        break;
                    }
                    _ = tokio::time::sleep(interval) => {
                        // 检查是否需要刷新
                        if let Err(e) = batch_processor.check_timeout().await {
                            eprintln!("Error checking flush timeout: {}", e);
                        }
                    }
                }
            }
        })
    }
}

impl Drop for AsyncRuntime {
    fn drop(&mut self) {
        // 优雅关闭：确保所有缓冲日志写入完成
        //
        // # Requirements
        //
        // - F005.4: 应用终止时刷新所有待处理日志
        // - NF012: 优雅关闭

        // 如果已经关闭，直接返回
        if self.shutdown.swap(true, Ordering::SeqCst) {
            return;
        }

        // 关闭通道，停止接收新日志
        self.channel.close();

        // 通知处理任务关闭
        self.shutdown_notify.notify_waiters();

        // 注意：在 Drop 中执行异步操作是有风险的，可能导致死锁
        // 特别是在测试环境中，tokio 运行时可能已经在关闭过程中
        //
        // 我们采用以下策略：
        // 1. 设置关闭标志和关闭通道（已完成）
        // 2. 通知任务关闭（已完成）
        // 3. 任务会在下一次循环检查时退出并处理剩余日志
        //
        // 如果需要确保所有日志都被写入，应该显式调用 shutdown() 方法
        // 而不是依赖 Drop
        //
        // 这里我们只做基本清理，不阻塞等待
        // 处理任务和刷新检查任务会在收到通知后自行退出
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appender::NullAppender;

    #[test]
    fn test_async_runtime_config_default() {
        let config = AsyncRuntimeConfig::default();
        assert_eq!(config.shutdown_timeout_secs, DEFAULT_SHUTDOWN_TIMEOUT_SECS);
        assert_eq!(
            config.flush_check_interval_ms,
            DEFAULT_FLUSH_CHECK_INTERVAL_MS
        );
        assert!(config.syslog_enabled);
    }

    #[test]
    fn test_async_runtime_config_builder() {
        let config = AsyncRuntimeConfig::new()
            .with_shutdown_timeout(60)
            .with_flush_check_interval(200)
            .with_syslog_enabled(false);

        assert_eq!(config.shutdown_timeout_secs, 60);
        assert_eq!(config.flush_check_interval_ms, 200);
        assert!(!config.syslog_enabled);
    }

    #[test]
    fn test_async_runtime_config_validate() {
        let valid_config = AsyncRuntimeConfig::default();
        assert!(valid_config.validate().is_ok());

        let invalid_config = AsyncRuntimeConfig {
            shutdown_timeout_secs: 0,
            ..Default::default()
        };
        assert!(invalid_config.validate().is_err());

        let invalid_config = AsyncRuntimeConfig {
            flush_check_interval_ms: 0,
            ..Default::default()
        };
        assert!(invalid_config.validate().is_err());
    }

    #[tokio::test]
    async fn test_async_runtime_new() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]);

        assert!(runtime.is_ok());
        let runtime = runtime.unwrap();
        assert!(!runtime.is_shutdown());
    }

    #[tokio::test]
    async fn test_async_runtime_send() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        let event = LogEvent::new(Level::Info, "test", "Hello");
        let result = runtime.send(event);

        assert!(result.is_ok());
        assert_eq!(result.unwrap(), SendResult::Success);
    }

    #[tokio::test]
    async fn test_async_runtime_shutdown() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let mut runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        // 发送一些日志
        for i in 0..10 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            runtime.send(event).unwrap();
        }

        // 关闭运行时
        let result = runtime.shutdown().await;
        assert!(result.is_ok());
        assert!(runtime.is_shutdown());

        // 关闭后发送应该失败
        let event = LogEvent::new(Level::Info, "test", "after shutdown");
        let result = runtime.send(event);
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_async_runtime_stats() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        // 发送一些日志
        for i in 0..5 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            runtime.send(event).unwrap();
        }

        // 检查统计信息
        let channel_stats = runtime.channel_stats();
        assert!(channel_stats.sent >= 5);
    }

    #[tokio::test]
    async fn test_async_runtime_queue_info() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        assert_eq!(runtime.queue_capacity(), 10000); // 默认容量
        assert!(runtime.queue_fill_ratio() >= 0.0);
        assert!(runtime.queue_fill_ratio() <= 1.0);
    }

    #[tokio::test]
    async fn test_async_runtime_with_defaults() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let runtime = AsyncRuntime::with_defaults(vec![appender]);

        assert!(runtime.is_ok());
    }

    #[tokio::test]
    async fn test_async_runtime_flush() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        // 发送日志
        let event = LogEvent::new(Level::Info, "test", "Hello");
        runtime.send(event).unwrap();

        // 刷新
        let result = runtime.flush().await;
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_async_runtime_sender() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let runtime = AsyncRuntime::new(config, vec![appender]).unwrap();

        // 获取发送端
        let sender = runtime.sender();

        // 使用发送端发送日志
        let event = LogEvent::new(Level::Info, "test", "From sender");
        let result = sender.send(event);
        assert!(result.is_ok());
    }
}
