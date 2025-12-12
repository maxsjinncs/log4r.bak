//! 消息队列模块
//!
//! 使用 crossbeam-channel 实现无锁消息队列，支持背压控制和非阻塞发送。
//!
//! # 功能特性
//!
//! - 有界队列：防止内存无限增长
//! - 背压控制：队列满时提供多种处理策略（零丢失设计）
//! - 非阻塞发送：不阻塞调用线程
//! - 线程安全：支持多生产者多消费者
//!
//! # 背压策略
//!
//! 本模块遵循"日志零丢失"原则，提供以下背压策略：
//!
//! - `Block`: 阻塞等待直到有空间（默认，保证顺序和完整性）
//! - `Synchronous`: 队列满时同步写入（不丢失但可能乱序）
//! - `DiscardByLevel`: 按日志级别丢弃（保留高优先级日志）
//!
//! # 示例
//!
//! ```rust
//! use log4r::async_runtime::channel::{LogChannel, ChannelConfig, BackpressureStrategy};
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建配置
//! let config = ChannelConfig {
//!     capacity: 1000,
//!     backpressure: BackpressureStrategy::Block,
//!     discard_threshold: Level::Info,
//! };
//!
//! // 创建通道
//! let channel = LogChannel::new(config);
//!
//! // 发送日志事件
//! let event = LogEvent::new(Level::Info, "test", "Hello, world!");
//! channel.send(event).unwrap();
//!
//! // 接收日志事件
//! if let Ok(received) = channel.try_recv() {
//!     println!("Received: {}", received.message);
//! }
//! ```

use crossbeam_channel::{bounded, Receiver, Sender, TryRecvError, TrySendError};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::Duration;

use crate::error::RuntimeError;
use crate::event::LogEvent;
use crate::level::Level;

/// 同步写入回调类型
///
/// 当使用 `Synchronous` 背压策略时，队列满时会调用此回调同步写入日志。
pub type SyncWriteCallback = Arc<dyn Fn(&LogEvent) + Send + Sync>;

/// 背压策略
///
/// 当队列满时的处理策略。遵循"日志零丢失"原则。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackpressureStrategy {
    /// 阻塞等待直到有空间（默认）
    ///
    /// 保证日志顺序和完整性，但可能影响应用性能。
    #[default]
    Block,

    /// 队列满时同步写入
    ///
    /// 不丢失日志，但可能导致日志乱序（同步写入的日志可能先于队列中的日志）。
    /// 需要配合 `sync_write_callback` 使用。
    Synchronous,

    /// 按日志级别丢弃
    ///
    /// 当队列满时，只丢弃低于阈值级别的日志，高优先级日志会阻塞等待。
    /// 阈值由 `discard_threshold` 配置，默认为 INFO。
    /// 例如：阈值为 INFO 时，TRACE 和 DEBUG 级别的日志会被丢弃，
    /// INFO、WARN、ERROR、FATAL 级别的日志会阻塞等待。
    DiscardByLevel,
}

impl BackpressureStrategy {
    /// 转换为字符串
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Block => "block",
            Self::Synchronous => "synchronous",
            Self::DiscardByLevel => "discard_by_level",
        }
    }
}

impl std::str::FromStr for BackpressureStrategy {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.to_lowercase().as_str() {
            "block" => Ok(Self::Block),
            "synchronous" | "sync" => Ok(Self::Synchronous),
            "discard_by_level" | "discardbylevel" => Ok(Self::DiscardByLevel),
            _ => Err(format!("Unknown backpressure strategy: {}", s)),
        }
    }
}

impl std::fmt::Display for BackpressureStrategy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// 通道配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChannelConfig {
    /// 队列容量
    #[serde(default = "default_capacity")]
    pub capacity: usize,

    /// 背压策略
    #[serde(default)]
    pub backpressure: BackpressureStrategy,

    /// 丢弃阈值级别（用于 DiscardByLevel 策略）
    ///
    /// 低于此级别的日志在队列满时会被丢弃。
    /// 默认为 INFO，即 TRACE 和 DEBUG 会被丢弃。
    #[serde(default = "default_discard_threshold")]
    pub discard_threshold: Level,
}

/// 默认队列容量
fn default_capacity() -> usize {
    10000
}

/// 默认丢弃阈值
fn default_discard_threshold() -> Level {
    Level::Info
}

impl Default for ChannelConfig {
    fn default() -> Self {
        Self {
            capacity: default_capacity(),
            backpressure: BackpressureStrategy::default(),
            discard_threshold: default_discard_threshold(),
        }
    }
}

impl ChannelConfig {
    /// 创建新的配置
    pub fn new(capacity: usize, backpressure: BackpressureStrategy) -> Self {
        Self {
            capacity,
            backpressure,
            discard_threshold: default_discard_threshold(),
        }
    }

    /// 使用默认背压策略创建配置
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            capacity,
            ..Default::default()
        }
    }

    /// 设置丢弃阈值
    pub fn with_discard_threshold(mut self, threshold: Level) -> Self {
        self.discard_threshold = threshold;
        self
    }
}

/// 通道统计信息
#[derive(Debug, Default)]
pub struct ChannelStats {
    /// 发送成功计数（异步入队）
    sent: AtomicU64,
    /// 发送失败计数（因背压丢弃，仅 DiscardByLevel 策略）
    dropped: AtomicU64,
    /// 接收成功计数
    received: AtomicU64,
    /// 阻塞等待次数
    blocked: AtomicU64,
    /// 同步写入次数（Synchronous 策略）
    sync_writes: AtomicU64,
}

impl ChannelStats {
    /// 创建新的统计信息
    pub fn new() -> Self {
        Self::default()
    }

    /// 记录发送成功
    #[inline]
    pub fn record_sent(&self) {
        self.sent.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录消息丢弃
    #[inline]
    pub fn record_dropped(&self) {
        self.dropped.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录接收成功
    #[inline]
    pub fn record_received(&self) {
        self.received.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录阻塞等待
    #[inline]
    pub fn record_blocked(&self) {
        self.blocked.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录同步写入
    #[inline]
    pub fn record_sync_write(&self) {
        self.sync_writes.fetch_add(1, Ordering::Relaxed);
    }

    /// 获取发送成功计数
    pub fn sent_count(&self) -> u64 {
        self.sent.load(Ordering::Relaxed)
    }

    /// 获取丢弃计数
    pub fn dropped_count(&self) -> u64 {
        self.dropped.load(Ordering::Relaxed)
    }

    /// 获取接收成功计数
    pub fn received_count(&self) -> u64 {
        self.received.load(Ordering::Relaxed)
    }

    /// 获取阻塞等待次数
    pub fn blocked_count(&self) -> u64 {
        self.blocked.load(Ordering::Relaxed)
    }

    /// 获取同步写入次数
    pub fn sync_write_count(&self) -> u64 {
        self.sync_writes.load(Ordering::Relaxed)
    }

    /// 获取统计快照
    pub fn snapshot(&self) -> ChannelStatsSnapshot {
        ChannelStatsSnapshot {
            sent: self.sent_count(),
            dropped: self.dropped_count(),
            received: self.received_count(),
            blocked: self.blocked_count(),
            sync_writes: self.sync_write_count(),
        }
    }
}

/// 通道统计快照
#[derive(Debug, Clone, Copy)]
pub struct ChannelStatsSnapshot {
    /// 发送成功计数
    pub sent: u64,
    /// 丢弃计数
    pub dropped: u64,
    /// 接收成功计数
    pub received: u64,
    /// 阻塞等待次数
    pub blocked: u64,
    /// 同步写入次数
    pub sync_writes: u64,
}

/// 发送结果
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendResult {
    /// 发送成功（异步入队）
    Success,
    /// 同步写入成功（Synchronous 策略）
    SyncWritten,
    /// 消息被丢弃（DiscardByLevel 策略，低优先级日志）
    Dropped,
    /// 通道已关闭
    Closed,
}

/// 日志消息通道
///
/// 基于 crossbeam-channel 的有界队列，支持背压控制。
/// 遵循"日志零丢失"原则设计。
pub struct LogChannel {
    /// 发送端
    sender: Sender<LogEvent>,
    /// 接收端
    receiver: Receiver<LogEvent>,
    /// 配置
    config: ChannelConfig,
    /// 统计信息
    stats: Arc<ChannelStats>,
    /// 是否已关闭
    closed: AtomicBool,
    /// 同步写入回调（用于 Synchronous 策略）
    sync_write_callback: Option<SyncWriteCallback>,
}

impl LogChannel {
    /// 创建新的日志通道
    ///
    /// # 参数
    ///
    /// * `config` - 通道配置
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::async_runtime::channel::{LogChannel, ChannelConfig};
    ///
    /// let channel = LogChannel::new(ChannelConfig::default());
    /// ```
    pub fn new(config: ChannelConfig) -> Self {
        let (sender, receiver) = bounded(config.capacity);
        Self {
            sender,
            receiver,
            config,
            stats: Arc::new(ChannelStats::new()),
            closed: AtomicBool::new(false),
            sync_write_callback: None,
        }
    }

    /// 使用默认配置创建通道
    pub fn with_defaults() -> Self {
        Self::new(ChannelConfig::default())
    }

    /// 使用指定容量创建通道
    pub fn with_capacity(capacity: usize) -> Self {
        Self::new(ChannelConfig::with_capacity(capacity))
    }

    /// 设置同步写入回调
    ///
    /// 当使用 `Synchronous` 背压策略且队列满时，会调用此回调同步写入日志。
    pub fn with_sync_callback(mut self, callback: SyncWriteCallback) -> Self {
        self.sync_write_callback = Some(callback);
        self
    }

    /// 发送日志事件（非阻塞）
    ///
    /// 根据配置的背压策略处理队列满的情况。
    ///
    /// # 返回值
    ///
    /// - `Ok(SendResult::Success)` - 异步入队成功
    /// - `Ok(SendResult::SyncWritten)` - 同步写入成功（Synchronous 策略）
    /// - `Ok(SendResult::Dropped)` - 消息被丢弃（DiscardByLevel 策略）
    /// - `Ok(SendResult::Closed)` - 通道已关闭
    /// - `Err(RuntimeError)` - 发送错误
    pub fn send(&self, event: LogEvent) -> Result<SendResult, RuntimeError> {
        if self.is_closed() {
            return Ok(SendResult::Closed);
        }

        match self.sender.try_send(event) {
            Ok(()) => {
                self.stats.record_sent();
                Ok(SendResult::Success)
            }
            Err(TrySendError::Full(event)) => self.handle_backpressure(event),
            Err(TrySendError::Disconnected(_)) => {
                self.closed.store(true, Ordering::SeqCst);
                Ok(SendResult::Closed)
            }
        }
    }

    /// 处理背压
    fn handle_backpressure(&self, event: LogEvent) -> Result<SendResult, RuntimeError> {
        match self.config.backpressure {
            BackpressureStrategy::Block => {
                self.stats.record_blocked();
                // 阻塞发送，保证顺序和完整性
                match self.sender.send(event) {
                    Ok(()) => {
                        self.stats.record_sent();
                        Ok(SendResult::Success)
                    }
                    Err(_) => {
                        self.closed.store(true, Ordering::SeqCst);
                        Ok(SendResult::Closed)
                    }
                }
            }
            BackpressureStrategy::Synchronous => {
                // 同步写入，不丢失但可能乱序
                if let Some(ref callback) = self.sync_write_callback {
                    callback(&event);
                    self.stats.record_sync_write();
                    Ok(SendResult::SyncWritten)
                } else {
                    // 没有配置回调，降级为阻塞策略
                    self.stats.record_blocked();
                    match self.sender.send(event) {
                        Ok(()) => {
                            self.stats.record_sent();
                            Ok(SendResult::Success)
                        }
                        Err(_) => {
                            self.closed.store(true, Ordering::SeqCst);
                            Ok(SendResult::Closed)
                        }
                    }
                }
            }
            BackpressureStrategy::DiscardByLevel => {
                // 按级别丢弃：低于阈值的丢弃，高于等于阈值的阻塞等待
                if event.level < self.config.discard_threshold {
                    // 低优先级日志，丢弃
                    self.stats.record_dropped();
                    Ok(SendResult::Dropped)
                } else {
                    // 高优先级日志，阻塞等待
                    self.stats.record_blocked();
                    match self.sender.send(event) {
                        Ok(()) => {
                            self.stats.record_sent();
                            Ok(SendResult::Success)
                        }
                        Err(_) => {
                            self.closed.store(true, Ordering::SeqCst);
                            Ok(SendResult::Closed)
                        }
                    }
                }
            }
        }
    }

    /// 尝试发送（纯非阻塞，不应用背压策略）
    ///
    /// 如果队列满，立即返回错误。
    pub fn try_send(&self, event: LogEvent) -> Result<(), RuntimeError> {
        if self.is_closed() {
            return Err(RuntimeError::ChannelSend("Channel is closed".to_string()));
        }

        match self.sender.try_send(event) {
            Ok(()) => {
                self.stats.record_sent();
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                Err(RuntimeError::Backpressure("Channel is full".to_string()))
            }
            Err(TrySendError::Disconnected(_)) => {
                self.closed.store(true, Ordering::SeqCst);
                Err(RuntimeError::ChannelSend(
                    "Channel disconnected".to_string(),
                ))
            }
        }
    }

    /// 带超时发送
    ///
    /// 在指定时间内尝试发送，超时后返回错误。
    pub fn send_timeout(
        &self,
        event: LogEvent,
        timeout: Duration,
    ) -> Result<SendResult, RuntimeError> {
        if self.is_closed() {
            return Ok(SendResult::Closed);
        }

        match self.sender.send_timeout(event, timeout) {
            Ok(()) => {
                self.stats.record_sent();
                Ok(SendResult::Success)
            }
            Err(crossbeam_channel::SendTimeoutError::Timeout(_)) => Err(
                RuntimeError::Backpressure(format!("Send timeout after {:?}", timeout)),
            ),
            Err(crossbeam_channel::SendTimeoutError::Disconnected(_)) => {
                self.closed.store(true, Ordering::SeqCst);
                Ok(SendResult::Closed)
            }
        }
    }

    /// 尝试接收（非阻塞）
    pub fn try_recv(&self) -> Result<LogEvent, RuntimeError> {
        match self.receiver.try_recv() {
            Ok(event) => {
                self.stats.record_received();
                Ok(event)
            }
            Err(TryRecvError::Empty) => {
                Err(RuntimeError::ChannelReceive("Channel is empty".to_string()))
            }
            Err(TryRecvError::Disconnected) => {
                self.closed.store(true, Ordering::SeqCst);
                Err(RuntimeError::ChannelReceive(
                    "Channel disconnected".to_string(),
                ))
            }
        }
    }

    /// 阻塞接收
    pub fn recv(&self) -> Result<LogEvent, RuntimeError> {
        match self.receiver.recv() {
            Ok(event) => {
                self.stats.record_received();
                Ok(event)
            }
            Err(_) => {
                self.closed.store(true, Ordering::SeqCst);
                Err(RuntimeError::ChannelReceive(
                    "Channel disconnected".to_string(),
                ))
            }
        }
    }

    /// 带超时接收
    pub fn recv_timeout(&self, timeout: Duration) -> Result<LogEvent, RuntimeError> {
        match self.receiver.recv_timeout(timeout) {
            Ok(event) => {
                self.stats.record_received();
                Ok(event)
            }
            Err(crossbeam_channel::RecvTimeoutError::Timeout) => Err(RuntimeError::ChannelReceive(
                format!("Receive timeout after {:?}", timeout),
            )),
            Err(crossbeam_channel::RecvTimeoutError::Disconnected) => {
                self.closed.store(true, Ordering::SeqCst);
                Err(RuntimeError::ChannelReceive(
                    "Channel disconnected".to_string(),
                ))
            }
        }
    }

    /// 批量接收
    ///
    /// 尝试接收最多 `max_count` 个事件，返回实际接收到的事件。
    pub fn recv_batch(&self, max_count: usize) -> Vec<LogEvent> {
        let mut batch = Vec::with_capacity(max_count);
        for _ in 0..max_count {
            match self.receiver.try_recv() {
                Ok(event) => {
                    self.stats.record_received();
                    batch.push(event);
                }
                Err(_) => break,
            }
        }
        batch
    }

    /// 获取当前队列长度
    #[inline]
    pub fn len(&self) -> usize {
        self.receiver.len()
    }

    /// 检查队列是否为空
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.receiver.is_empty()
    }

    /// 检查队列是否已满
    #[inline]
    pub fn is_full(&self) -> bool {
        self.receiver.is_full()
    }

    /// 获取队列容量
    #[inline]
    pub fn capacity(&self) -> usize {
        self.config.capacity
    }

    /// 获取剩余容量
    #[inline]
    pub fn remaining_capacity(&self) -> usize {
        self.capacity().saturating_sub(self.len())
    }

    /// 获取填充率（0.0 - 1.0）
    pub fn fill_ratio(&self) -> f64 {
        if self.capacity() == 0 {
            return 0.0;
        }
        self.len() as f64 / self.capacity() as f64
    }

    /// 检查通道是否已关闭
    #[inline]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 关闭通道
    ///
    /// 关闭后，发送操作将返回 `SendResult::Closed`。
    pub fn close(&self) {
        self.closed.store(true, Ordering::SeqCst);
    }

    /// 获取统计信息
    pub fn stats(&self) -> &ChannelStats {
        &self.stats
    }

    /// 获取统计快照
    pub fn stats_snapshot(&self) -> ChannelStatsSnapshot {
        self.stats.snapshot()
    }

    /// 获取配置
    pub fn config(&self) -> &ChannelConfig {
        &self.config
    }

    /// 获取发送端克隆
    ///
    /// 用于多生产者场景。
    pub fn sender(&self) -> LogChannelSender {
        LogChannelSender {
            sender: self.sender.clone(),
            stats: Arc::clone(&self.stats),
            config: self.config.clone(),
            closed: &self.closed as *const AtomicBool,
            sync_write_callback: self.sync_write_callback.clone(),
        }
    }

    /// 获取接收端引用
    ///
    /// 用于消费者。
    pub fn receiver(&self) -> &Receiver<LogEvent> {
        &self.receiver
    }
}

/// 日志通道发送端
///
/// 可克隆的发送端，用于多生产者场景。
pub struct LogChannelSender {
    sender: Sender<LogEvent>,
    stats: Arc<ChannelStats>,
    config: ChannelConfig,
    closed: *const AtomicBool,
    sync_write_callback: Option<SyncWriteCallback>,
}

// SAFETY: LogChannelSender 内部的 closed 指针指向 LogChannel 中的 AtomicBool，
// 只要 LogChannel 存活，该指针就是有效的。AtomicBool 本身是线程安全的。
unsafe impl Send for LogChannelSender {}
unsafe impl Sync for LogChannelSender {}

impl LogChannelSender {
    /// 检查通道是否已关闭
    #[inline]
    fn is_closed(&self) -> bool {
        // SAFETY: 只要 LogChannel 存活，closed 指针就是有效的
        unsafe { (*self.closed).load(Ordering::SeqCst) }
    }

    /// 发送日志事件（非阻塞）
    pub fn send(&self, event: LogEvent) -> Result<SendResult, RuntimeError> {
        if self.is_closed() {
            return Ok(SendResult::Closed);
        }

        match self.sender.try_send(event) {
            Ok(()) => {
                self.stats.record_sent();
                Ok(SendResult::Success)
            }
            Err(TrySendError::Full(event)) => self.handle_backpressure(event),
            Err(TrySendError::Disconnected(_)) => Ok(SendResult::Closed),
        }
    }

    /// 处理背压
    fn handle_backpressure(&self, event: LogEvent) -> Result<SendResult, RuntimeError> {
        match self.config.backpressure {
            BackpressureStrategy::Block => {
                self.stats.record_blocked();
                match self.sender.send(event) {
                    Ok(()) => {
                        self.stats.record_sent();
                        Ok(SendResult::Success)
                    }
                    Err(_) => Ok(SendResult::Closed),
                }
            }
            BackpressureStrategy::Synchronous => {
                if let Some(ref callback) = self.sync_write_callback {
                    callback(&event);
                    self.stats.record_sync_write();
                    Ok(SendResult::SyncWritten)
                } else {
                    // 没有配置回调，降级为阻塞策略
                    self.stats.record_blocked();
                    match self.sender.send(event) {
                        Ok(()) => {
                            self.stats.record_sent();
                            Ok(SendResult::Success)
                        }
                        Err(_) => Ok(SendResult::Closed),
                    }
                }
            }
            BackpressureStrategy::DiscardByLevel => {
                if event.level < self.config.discard_threshold {
                    self.stats.record_dropped();
                    Ok(SendResult::Dropped)
                } else {
                    self.stats.record_blocked();
                    match self.sender.send(event) {
                        Ok(()) => {
                            self.stats.record_sent();
                            Ok(SendResult::Success)
                        }
                        Err(_) => Ok(SendResult::Closed),
                    }
                }
            }
        }
    }

    /// 尝试发送（纯非阻塞）
    pub fn try_send(&self, event: LogEvent) -> Result<(), RuntimeError> {
        if self.is_closed() {
            return Err(RuntimeError::ChannelSend("Channel is closed".to_string()));
        }

        match self.sender.try_send(event) {
            Ok(()) => {
                self.stats.record_sent();
                Ok(())
            }
            Err(TrySendError::Full(_)) => {
                Err(RuntimeError::Backpressure("Channel is full".to_string()))
            }
            Err(TrySendError::Disconnected(_)) => Err(RuntimeError::ChannelSend(
                "Channel disconnected".to_string(),
            )),
        }
    }

    /// 获取统计信息
    pub fn stats(&self) -> &ChannelStats {
        &self.stats
    }
}

impl Clone for LogChannelSender {
    fn clone(&self) -> Self {
        Self {
            sender: self.sender.clone(),
            stats: Arc::clone(&self.stats),
            config: self.config.clone(),
            closed: self.closed,
            sync_write_callback: self.sync_write_callback.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use std::thread;

    #[test]
    fn test_channel_config_default() {
        let config = ChannelConfig::default();
        assert_eq!(config.capacity, 10000);
        assert_eq!(config.backpressure, BackpressureStrategy::Block);
        assert_eq!(config.discard_threshold, Level::Info);
    }

    #[test]
    fn test_channel_config_with_capacity() {
        let config = ChannelConfig::with_capacity(500);
        assert_eq!(config.capacity, 500);
        assert_eq!(config.backpressure, BackpressureStrategy::Block);
    }

    #[test]
    fn test_channel_config_with_discard_threshold() {
        let config = ChannelConfig::default().with_discard_threshold(Level::Warn);
        assert_eq!(config.discard_threshold, Level::Warn);
    }

    #[test]
    fn test_backpressure_strategy_from_str() {
        use std::str::FromStr;

        assert_eq!(
            BackpressureStrategy::from_str("block"),
            Ok(BackpressureStrategy::Block)
        );
        assert_eq!(
            BackpressureStrategy::from_str("synchronous"),
            Ok(BackpressureStrategy::Synchronous)
        );
        assert_eq!(
            BackpressureStrategy::from_str("sync"),
            Ok(BackpressureStrategy::Synchronous)
        );
        assert_eq!(
            BackpressureStrategy::from_str("discard_by_level"),
            Ok(BackpressureStrategy::DiscardByLevel)
        );
        assert_eq!(
            BackpressureStrategy::from_str("BLOCK"),
            Ok(BackpressureStrategy::Block)
        );
        assert!(BackpressureStrategy::from_str("invalid").is_err());
    }

    #[test]
    fn test_backpressure_strategy_as_str() {
        assert_eq!(BackpressureStrategy::Block.as_str(), "block");
        assert_eq!(BackpressureStrategy::Synchronous.as_str(), "synchronous");
        assert_eq!(
            BackpressureStrategy::DiscardByLevel.as_str(),
            "discard_by_level"
        );
    }

    #[test]
    fn test_channel_send_recv() {
        let channel = LogChannel::with_capacity(10);
        let event = LogEvent::new(Level::Info, "test", "Hello");

        let result = channel.send(event).unwrap();
        assert_eq!(result, SendResult::Success);
        assert_eq!(channel.len(), 1);

        let received = channel.try_recv().unwrap();
        assert_eq!(received.message, "Hello");
        assert_eq!(channel.len(), 0);
    }

    #[test]
    fn test_channel_is_empty_is_full() {
        let channel = LogChannel::with_capacity(2);
        assert!(channel.is_empty());
        assert!(!channel.is_full());

        channel
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();
        assert!(!channel.is_empty());
        assert!(!channel.is_full());

        channel
            .send(LogEvent::new(Level::Info, "test", "2"))
            .unwrap();
        assert!(!channel.is_empty());
        assert!(channel.is_full());
    }

    #[test]
    fn test_channel_backpressure_discard_by_level() {
        let config = ChannelConfig {
            capacity: 2,
            backpressure: BackpressureStrategy::DiscardByLevel,
            discard_threshold: Level::Info, // TRACE, DEBUG 会被丢弃
        };
        let channel = LogChannel::new(config);

        // 填满队列
        channel
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();
        channel
            .send(LogEvent::new(Level::Info, "test", "2"))
            .unwrap();
        assert!(channel.is_full());

        // 发送 DEBUG 级别消息，应该被丢弃
        let result = channel
            .send(LogEvent::new(Level::Debug, "test", "debug_msg"))
            .unwrap();
        assert_eq!(result, SendResult::Dropped);
        assert_eq!(channel.stats().dropped_count(), 1);

        // 发送 TRACE 级别消息，也应该被丢弃
        let result = channel
            .send(LogEvent::new(Level::Trace, "test", "trace_msg"))
            .unwrap();
        assert_eq!(result, SendResult::Dropped);
        assert_eq!(channel.stats().dropped_count(), 2);

        // 队列中仍然是前两个消息
        let msg1 = channel.try_recv().unwrap();
        assert_eq!(msg1.message, "1");
        let msg2 = channel.try_recv().unwrap();
        assert_eq!(msg2.message, "2");
    }

    #[test]
    fn test_channel_backpressure_discard_by_level_high_priority() {
        let config = ChannelConfig {
            capacity: 2,
            backpressure: BackpressureStrategy::DiscardByLevel,
            discard_threshold: Level::Warn, // TRACE, DEBUG, INFO 会被丢弃
        };
        let channel = LogChannel::new(config);

        // 填满队列
        channel
            .send(LogEvent::new(Level::Error, "test", "1"))
            .unwrap();
        channel
            .send(LogEvent::new(Level::Error, "test", "2"))
            .unwrap();
        assert!(channel.is_full());

        // 发送 INFO 级别消息，应该被丢弃
        let result = channel
            .send(LogEvent::new(Level::Info, "test", "info_msg"))
            .unwrap();
        assert_eq!(result, SendResult::Dropped);

        // ERROR 和 FATAL 级别不会被丢弃（会阻塞，但这里我们先消费一个）
        channel.try_recv().unwrap();

        let result = channel
            .send(LogEvent::new(Level::Error, "test", "error_msg"))
            .unwrap();
        assert_eq!(result, SendResult::Success);
    }

    #[test]
    fn test_channel_backpressure_synchronous() {
        let write_count = Arc::new(AtomicUsize::new(0));
        let write_count_clone = Arc::clone(&write_count);

        let callback: SyncWriteCallback = Arc::new(move |_event| {
            write_count_clone.fetch_add(1, Ordering::SeqCst);
        });

        let config = ChannelConfig::new(2, BackpressureStrategy::Synchronous);
        let channel = LogChannel::new(config).with_sync_callback(callback);

        // 填满队列
        channel
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();
        channel
            .send(LogEvent::new(Level::Info, "test", "2"))
            .unwrap();
        assert!(channel.is_full());

        // 发送第三个消息，应该同步写入
        let result = channel
            .send(LogEvent::new(Level::Info, "test", "3"))
            .unwrap();
        assert_eq!(result, SendResult::SyncWritten);
        assert_eq!(write_count.load(Ordering::SeqCst), 1);
        assert_eq!(channel.stats().sync_write_count(), 1);

        // 队列中仍然是前两个消息
        assert_eq!(channel.len(), 2);
    }

    #[test]
    fn test_channel_backpressure_synchronous_no_callback() {
        // 没有配置回调时，降级为阻塞策略
        let config = ChannelConfig::new(2, BackpressureStrategy::Synchronous);
        let channel = LogChannel::new(config);

        // 填满队列
        channel
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();
        channel
            .send(LogEvent::new(Level::Info, "test", "2"))
            .unwrap();

        // 消费一个，让下一个发送成功
        channel.try_recv().unwrap();

        let result = channel
            .send(LogEvent::new(Level::Info, "test", "3"))
            .unwrap();
        assert_eq!(result, SendResult::Success);
    }

    #[test]
    fn test_channel_try_send_full() {
        let channel = LogChannel::with_capacity(1);
        channel
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();

        // try_send 应该返回背压错误
        let result = channel.try_send(LogEvent::new(Level::Info, "test", "2"));
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), RuntimeError::Backpressure(_)));
    }

    #[test]
    fn test_channel_recv_batch() {
        let channel = LogChannel::with_capacity(10);

        // 发送 5 个消息
        for i in 0..5 {
            channel
                .send(LogEvent::new(Level::Info, "test", format!("msg{}", i)))
                .unwrap();
        }

        // 批量接收最多 3 个
        let batch = channel.recv_batch(3);
        assert_eq!(batch.len(), 3);
        assert_eq!(batch[0].message, "msg0");
        assert_eq!(batch[1].message, "msg1");
        assert_eq!(batch[2].message, "msg2");

        // 剩余 2 个
        assert_eq!(channel.len(), 2);

        // 批量接收剩余的
        let batch = channel.recv_batch(10);
        assert_eq!(batch.len(), 2);
    }

    #[test]
    fn test_channel_close() {
        let channel = LogChannel::with_capacity(10);
        assert!(!channel.is_closed());

        channel.close();
        assert!(channel.is_closed());

        // 关闭后发送应该返回 Closed
        let result = channel
            .send(LogEvent::new(Level::Info, "test", "msg"))
            .unwrap();
        assert_eq!(result, SendResult::Closed);
    }

    #[test]
    fn test_channel_stats() {
        let channel = LogChannel::with_capacity(10);

        // 发送 3 个消息
        for _ in 0..3 {
            channel
                .send(LogEvent::new(Level::Info, "test", "msg"))
                .unwrap();
        }
        assert_eq!(channel.stats().sent_count(), 3);

        // 接收 2 个消息
        channel.try_recv().unwrap();
        channel.try_recv().unwrap();
        assert_eq!(channel.stats().received_count(), 2);

        // 获取快照
        let snapshot = channel.stats_snapshot();
        assert_eq!(snapshot.sent, 3);
        assert_eq!(snapshot.received, 2);
        assert_eq!(snapshot.dropped, 0);
        assert_eq!(snapshot.sync_writes, 0);
    }

    #[test]
    fn test_channel_fill_ratio() {
        let channel = LogChannel::with_capacity(10);
        assert_eq!(channel.fill_ratio(), 0.0);

        for _ in 0..5 {
            channel
                .send(LogEvent::new(Level::Info, "test", "msg"))
                .unwrap();
        }
        assert!((channel.fill_ratio() - 0.5).abs() < 0.001);

        for _ in 0..5 {
            channel
                .send(LogEvent::new(Level::Info, "test", "msg"))
                .unwrap();
        }
        assert!((channel.fill_ratio() - 1.0).abs() < 0.001);
    }

    #[test]
    fn test_channel_remaining_capacity() {
        let channel = LogChannel::with_capacity(10);
        assert_eq!(channel.remaining_capacity(), 10);

        for _ in 0..3 {
            channel
                .send(LogEvent::new(Level::Info, "test", "msg"))
                .unwrap();
        }
        assert_eq!(channel.remaining_capacity(), 7);
    }

    #[test]
    fn test_channel_sender_clone() {
        let channel = LogChannel::with_capacity(10);
        let sender1 = channel.sender();
        let sender2 = sender1.clone();

        // 两个发送端都能发送
        sender1
            .send(LogEvent::new(Level::Info, "test", "from sender1"))
            .unwrap();
        sender2
            .send(LogEvent::new(Level::Info, "test", "from sender2"))
            .unwrap();

        assert_eq!(channel.len(), 2);
        assert_eq!(channel.stats().sent_count(), 2);
    }

    #[test]
    fn test_channel_multi_producer() {
        let channel = LogChannel::with_capacity(100);
        let sender = channel.sender();

        let handles: Vec<_> = (0..4)
            .map(|i| {
                let s = sender.clone();
                thread::spawn(move || {
                    for j in 0..10 {
                        s.send(LogEvent::new(Level::Info, "test", format!("t{}m{}", i, j)))
                            .unwrap();
                    }
                })
            })
            .collect();

        for h in handles {
            h.join().unwrap();
        }

        assert_eq!(channel.len(), 40);
        assert_eq!(channel.stats().sent_count(), 40);
    }

    #[test]
    fn test_channel_recv_timeout() {
        let channel = LogChannel::with_capacity(10);

        // 空队列接收应该超时
        let result = channel.recv_timeout(Duration::from_millis(10));
        assert!(result.is_err());

        // 发送后应该能接收
        channel
            .send(LogEvent::new(Level::Info, "test", "msg"))
            .unwrap();
        let result = channel.recv_timeout(Duration::from_millis(100));
        assert!(result.is_ok());
    }

    #[test]
    fn test_sender_with_sync_callback() {
        let write_count = Arc::new(AtomicUsize::new(0));
        let write_count_clone = Arc::clone(&write_count);

        let callback: SyncWriteCallback = Arc::new(move |_event| {
            write_count_clone.fetch_add(1, Ordering::SeqCst);
        });

        let config = ChannelConfig::new(1, BackpressureStrategy::Synchronous);
        let channel = LogChannel::new(config).with_sync_callback(callback);
        let sender = channel.sender();

        // 填满队列
        sender
            .send(LogEvent::new(Level::Info, "test", "1"))
            .unwrap();

        // 通过 sender 发送，应该同步写入
        let result = sender
            .send(LogEvent::new(Level::Info, "test", "2"))
            .unwrap();
        assert_eq!(result, SendResult::SyncWritten);
        assert_eq!(write_count.load(Ordering::SeqCst), 1);
    }
}
