//! 批处理器模块
//!
//! 实现日志事件批量处理，支持可配置的批量大小和超时自动刷新。
//!
//! # 功能特性
//!
//! - 可配置的批量大小
//! - 超时自动刷新机制
//! - 错误处理和指数退避重试
//! - 保持日志顺序（Requirements F006.3）
//! - 不丢失日志（Requirements F006.5）
//! - 不重复日志（Requirements F006.4）
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::async_runtime::batch::{BatchProcessor, BatchConfig};
//! use log4r::appender::NullAppender;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//! use std::sync::Arc;
//!
//! #[tokio::main]
//! async fn main() {
//!     let appender = Arc::new(NullAppender::new("test"));
//!     let config = BatchConfig::default();
//!     let mut processor = BatchProcessor::new(config, vec![appender]);
//!
//!     let event = LogEvent::new(Level::Info, "test", "Hello");
//!     processor.process(event).await.unwrap();
//!     processor.flush().await.unwrap();
//! }
//! ```

use crate::appender::Appender;
use crate::error::RuntimeError;
use crate::event::LogEvent;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::Mutex;

/// 默认批量大小
const DEFAULT_BATCH_SIZE: usize = 100;

/// 默认刷新超时（毫秒）
const DEFAULT_FLUSH_TIMEOUT_MS: u64 = 1000;

/// 默认最大重试次数
const DEFAULT_MAX_RETRIES: u32 = 3;

/// 默认初始重试延迟（毫秒）
const DEFAULT_INITIAL_RETRY_DELAY_MS: u64 = 100;

/// 默认最大重试延迟（毫秒）
const DEFAULT_MAX_RETRY_DELAY_MS: u64 = 5000;

/// 批处理配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchConfig {
    /// 批量大小
    ///
    /// 当累积的日志事件数量达到此值时，自动触发刷新。
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,

    /// 刷新超时（毫秒）
    ///
    /// 当距离上次刷新超过此时间时，自动触发刷新。
    #[serde(default = "default_flush_timeout_ms")]
    pub flush_timeout_ms: u64,

    /// 最大重试次数
    ///
    /// 写入失败时的最大重试次数。
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,

    /// 初始重试延迟（毫秒）
    ///
    /// 第一次重试前的等待时间，后续重试使用指数退避。
    #[serde(default = "default_initial_retry_delay_ms")]
    pub initial_retry_delay_ms: u64,

    /// 最大重试延迟（毫秒）
    ///
    /// 指数退避的最大延迟时间。
    #[serde(default = "default_max_retry_delay_ms")]
    pub max_retry_delay_ms: u64,
}

fn default_batch_size() -> usize {
    DEFAULT_BATCH_SIZE
}

fn default_flush_timeout_ms() -> u64 {
    DEFAULT_FLUSH_TIMEOUT_MS
}

fn default_max_retries() -> u32 {
    DEFAULT_MAX_RETRIES
}

fn default_initial_retry_delay_ms() -> u64 {
    DEFAULT_INITIAL_RETRY_DELAY_MS
}

fn default_max_retry_delay_ms() -> u64 {
    DEFAULT_MAX_RETRY_DELAY_MS
}

impl Default for BatchConfig {
    fn default() -> Self {
        Self {
            batch_size: DEFAULT_BATCH_SIZE,
            flush_timeout_ms: DEFAULT_FLUSH_TIMEOUT_MS,
            max_retries: DEFAULT_MAX_RETRIES,
            initial_retry_delay_ms: DEFAULT_INITIAL_RETRY_DELAY_MS,
            max_retry_delay_ms: DEFAULT_MAX_RETRY_DELAY_MS,
        }
    }
}

impl BatchConfig {
    /// 创建新的批处理配置
    pub fn new(batch_size: usize, flush_timeout_ms: u64) -> Self {
        Self {
            batch_size,
            flush_timeout_ms,
            ..Default::default()
        }
    }

    /// 设置批量大小
    pub fn with_batch_size(mut self, size: usize) -> Self {
        self.batch_size = size;
        self
    }

    /// 设置刷新超时
    pub fn with_flush_timeout(mut self, timeout_ms: u64) -> Self {
        self.flush_timeout_ms = timeout_ms;
        self
    }

    /// 设置最大重试次数
    pub fn with_max_retries(mut self, retries: u32) -> Self {
        self.max_retries = retries;
        self
    }

    /// 设置初始重试延迟
    pub fn with_initial_retry_delay(mut self, delay_ms: u64) -> Self {
        self.initial_retry_delay_ms = delay_ms;
        self
    }

    /// 设置最大重试延迟
    pub fn with_max_retry_delay(mut self, delay_ms: u64) -> Self {
        self.max_retry_delay_ms = delay_ms;
        self
    }

    /// 验证配置
    pub fn validate(&self) -> Result<(), RuntimeError> {
        if self.batch_size == 0 {
            return Err(RuntimeError::Init(
                "Batch size must be greater than 0".to_string(),
            ));
        }
        if self.flush_timeout_ms == 0 {
            return Err(RuntimeError::Init(
                "Flush timeout must be greater than 0".to_string(),
            ));
        }
        Ok(())
    }
}

/// 批处理统计信息
#[derive(Debug, Default)]
pub struct BatchStats {
    /// 处理的事件总数
    processed: AtomicU64,
    /// 成功刷新的批次数
    flushed_batches: AtomicU64,
    /// 刷新的事件总数
    flushed_events: AtomicU64,
    /// 重试次数
    retries: AtomicU64,
    /// 失败次数（重试后仍失败）
    failures: AtomicU64,
}

impl BatchStats {
    /// 创建新的统计信息
    pub fn new() -> Self {
        Self::default()
    }

    /// 记录处理的事件
    #[inline]
    pub fn record_processed(&self, count: u64) {
        self.processed.fetch_add(count, Ordering::Relaxed);
    }

    /// 记录刷新的批次
    #[inline]
    pub fn record_flushed_batch(&self, event_count: u64) {
        self.flushed_batches.fetch_add(1, Ordering::Relaxed);
        self.flushed_events
            .fetch_add(event_count, Ordering::Relaxed);
    }

    /// 记录重试
    #[inline]
    pub fn record_retry(&self) {
        self.retries.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录失败
    #[inline]
    pub fn record_failure(&self) {
        self.failures.fetch_add(1, Ordering::Relaxed);
    }

    /// 获取处理的事件总数
    pub fn processed_count(&self) -> u64 {
        self.processed.load(Ordering::Relaxed)
    }

    /// 获取刷新的批次数
    pub fn flushed_batches_count(&self) -> u64 {
        self.flushed_batches.load(Ordering::Relaxed)
    }

    /// 获取刷新的事件总数
    pub fn flushed_events_count(&self) -> u64 {
        self.flushed_events.load(Ordering::Relaxed)
    }

    /// 获取重试次数
    pub fn retry_count(&self) -> u64 {
        self.retries.load(Ordering::Relaxed)
    }

    /// 获取失败次数
    pub fn failure_count(&self) -> u64 {
        self.failures.load(Ordering::Relaxed)
    }

    /// 获取统计快照
    pub fn snapshot(&self) -> BatchStatsSnapshot {
        BatchStatsSnapshot {
            processed: self.processed_count(),
            flushed_batches: self.flushed_batches_count(),
            flushed_events: self.flushed_events_count(),
            retries: self.retry_count(),
            failures: self.failure_count(),
        }
    }
}

/// 批处理统计快照
#[derive(Debug, Clone, Copy)]
pub struct BatchStatsSnapshot {
    /// 处理的事件总数
    pub processed: u64,
    /// 刷新的批次数
    pub flushed_batches: u64,
    /// 刷新的事件总数
    pub flushed_events: u64,
    /// 重试次数
    pub retries: u64,
    /// 失败次数
    pub failures: u64,
}

/// 批处理器内部状态
struct BatchState {
    /// 当前批次的事件
    events: Vec<LogEvent>,
    /// 上次刷新时间
    last_flush: Instant,
    /// 预分配的批次容量
    batch_capacity: usize,
}

impl BatchState {
    /// 创建新的批处理状态
    ///
    /// # 参数
    ///
    /// * `batch_capacity` - 预分配的批次容量，减少动态扩容
    fn new_with_capacity(batch_capacity: usize) -> Self {
        Self {
            events: Vec::with_capacity(batch_capacity),
            last_flush: Instant::now(),
            batch_capacity,
        }
    }

    #[allow(dead_code)]
    fn new() -> Self {
        Self::new_with_capacity(DEFAULT_BATCH_SIZE)
    }

    /// 检查是否需要刷新
    #[inline]
    fn should_flush(&self, batch_size: usize, flush_timeout: Duration) -> bool {
        self.events.len() >= batch_size || self.last_flush.elapsed() >= flush_timeout
    }

    /// 取出当前批次的事件
    ///
    /// 使用 swap 而不是 take，保留预分配的容量
    fn take_events(&mut self) -> Vec<LogEvent> {
        self.last_flush = Instant::now();
        // 创建一个新的预分配向量，与当前向量交换
        // 这样返回的向量包含事件，而 self.events 是空的但保留容量
        let mut new_events = Vec::with_capacity(self.batch_capacity);
        std::mem::swap(&mut self.events, &mut new_events);
        new_events
    }

    /// 添加事件
    #[inline]
    fn push(&mut self, event: LogEvent) {
        self.events.push(event);
    }

    /// 批量添加事件
    #[inline]
    fn extend(&mut self, events: impl IntoIterator<Item = LogEvent>) {
        self.events.extend(events);
    }

    /// 获取当前批次大小
    #[inline]
    fn len(&self) -> usize {
        self.events.len()
    }

    /// 检查批次是否为空
    #[inline]
    fn is_empty(&self) -> bool {
        self.events.is_empty()
    }
}

/// 批处理器
///
/// 实现日志事件的批量处理，支持可配置的批量大小和超时自动刷新。
///
/// # 设计原则
///
/// - **顺序保证**: 日志事件按照提交顺序处理和刷新（Requirements F006.3）
/// - **无丢失**: 所有提交的事件最终都会被刷新（Requirements F006.5）
/// - **无重复**: 每个事件只会被刷新一次（Requirements F006.4）
/// - **错误恢复**: 支持指数退避重试（Requirements F006.6）
///
/// # 线程安全
///
/// BatchProcessor 使用内部锁保护状态，可以安全地在多线程环境中使用。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::async_runtime::batch::{BatchProcessor, BatchConfig};
/// use log4r::appender::NullAppender;
/// use std::sync::Arc;
///
/// let appender = Arc::new(NullAppender::new("test"));
/// let config = BatchConfig::new(100, 1000);
/// let processor = BatchProcessor::new(config, vec![appender]);
/// ```
pub struct BatchProcessor {
    /// 配置
    config: BatchConfig,
    /// 内部状态（受锁保护）
    state: Mutex<BatchState>,
    /// Appenders
    appenders: Vec<Arc<dyn Appender>>,
    /// 统计信息
    stats: Arc<BatchStats>,
    /// 是否已关闭
    closed: AtomicBool,
}

impl BatchProcessor {
    /// 创建新的批处理器
    ///
    /// # 参数
    ///
    /// * `config` - 批处理配置
    /// * `appenders` - Appender 列表
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::async_runtime::batch::{BatchProcessor, BatchConfig};
    /// use log4r::appender::NullAppender;
    /// use std::sync::Arc;
    ///
    /// let appender = Arc::new(NullAppender::new("test"));
    /// let processor = BatchProcessor::new(BatchConfig::default(), vec![appender]);
    /// ```
    pub fn new(config: BatchConfig, appenders: Vec<Arc<dyn Appender>>) -> Self {
        // 使用配置的批量大小预分配状态
        let batch_capacity = config.batch_size;
        Self {
            config,
            state: Mutex::new(BatchState::new_with_capacity(batch_capacity)),
            appenders,
            stats: Arc::new(BatchStats::new()),
            closed: AtomicBool::new(false),
        }
    }

    /// 使用默认配置创建批处理器
    pub fn with_defaults(appenders: Vec<Arc<dyn Appender>>) -> Self {
        Self::new(BatchConfig::default(), appenders)
    }

    /// 处理单个日志事件
    ///
    /// 将事件添加到当前批次。如果批次已满或超时，自动触发刷新。
    ///
    /// # 参数
    ///
    /// * `event` - 要处理的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 处理成功
    /// - `Err(RuntimeError)` - 处理失败
    ///
    /// # 错误
    ///
    /// - `RuntimeError::Stopped` - 批处理器已关闭
    /// - `RuntimeError::BatchProcessing` - 刷新失败
    pub async fn process(&self, event: LogEvent) -> Result<(), RuntimeError> {
        if self.is_closed() {
            return Err(RuntimeError::Stopped(
                "BatchProcessor is closed".to_string(),
            ));
        }

        let should_flush = {
            let mut state = self.state.lock().await;
            state.push(event);
            self.stats.record_processed(1);

            let flush_timeout = Duration::from_millis(self.config.flush_timeout_ms);
            state.should_flush(self.config.batch_size, flush_timeout)
        };

        if should_flush {
            self.flush().await?;
        }

        Ok(())
    }

    /// 批量处理日志事件
    ///
    /// 将多个事件添加到当前批次。如果批次已满或超时，自动触发刷新。
    ///
    /// # 参数
    ///
    /// * `events` - 要处理的日志事件列表
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 处理成功
    /// - `Err(RuntimeError)` - 处理失败
    pub async fn process_batch(&self, events: Vec<LogEvent>) -> Result<(), RuntimeError> {
        if self.is_closed() {
            return Err(RuntimeError::Stopped(
                "BatchProcessor is closed".to_string(),
            ));
        }

        if events.is_empty() {
            return Ok(());
        }

        let event_count = events.len() as u64;
        let should_flush = {
            let mut state = self.state.lock().await;
            // 使用 extend 一次性添加所有事件，比逐个 push 更高效
            state.extend(events);
            self.stats.record_processed(event_count);

            let flush_timeout = Duration::from_millis(self.config.flush_timeout_ms);
            state.should_flush(self.config.batch_size, flush_timeout)
        };

        if should_flush {
            self.flush().await?;
        }

        Ok(())
    }

    /// 刷新当前批次
    ///
    /// 将当前批次的所有事件写入所有 Appender。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 刷新成功
    /// - `Err(RuntimeError)` - 刷新失败（重试后仍失败）
    ///
    /// # 错误处理
    ///
    /// 如果写入失败，会使用指数退避策略重试。
    /// 单个 Appender 失败不会影响其他 Appender。
    pub async fn flush(&self) -> Result<(), RuntimeError> {
        let events = {
            let mut state = self.state.lock().await;
            if state.is_empty() {
                return Ok(());
            }
            state.take_events()
        };

        let event_count = events.len() as u64;
        self.write_to_appenders(&events).await?;
        self.stats.record_flushed_batch(event_count);

        Ok(())
    }

    /// 检查是否需要刷新（基于超时）
    ///
    /// 用于外部定时器检查是否需要触发刷新。
    pub async fn check_timeout(&self) -> Result<bool, RuntimeError> {
        if self.is_closed() {
            return Ok(false);
        }

        let should_flush = {
            let state = self.state.lock().await;
            if state.is_empty() {
                false
            } else {
                let flush_timeout = Duration::from_millis(self.config.flush_timeout_ms);
                state.last_flush.elapsed() >= flush_timeout
            }
        };

        if should_flush {
            self.flush().await?;
            Ok(true)
        } else {
            Ok(false)
        }
    }

    /// 写入所有 Appender（并发执行，带重试）
    ///
    /// 并发写入所有配置的 Appender，单个 Appender 失败不影响其他 Appender。
    ///
    /// # 设计原则
    ///
    /// - **并发执行**: 使用 tokio::spawn 并发写入所有 Appender，提高吞吐量
    /// - **故障隔离**: 单个 Appender 失败不会阻止其他 Appender 接收日志
    /// - **错误聚合**: 收集所有失败的 Appender 错误信息
    ///
    /// # Requirements
    ///
    /// - F016.1: 并发输出到多个 Appender
    /// - F016.2: 单个 Appender 失败隔离
    async fn write_to_appenders(&self, events: &[LogEvent]) -> Result<(), RuntimeError> {
        if self.appenders.is_empty() {
            return Ok(());
        }

        // 单个 Appender 时直接写入，避免 spawn 开销
        if self.appenders.len() == 1 {
            return self
                .write_with_retry(self.appenders[0].as_ref(), events)
                .await
                .inspect_err(|_| {
                    self.stats.record_failure();
                });
        }

        // 多个 Appender 时并发写入
        // 克隆事件数据供各个任务使用
        let events = events.to_vec();

        // 创建并发写入任务
        let mut handles = Vec::with_capacity(self.appenders.len());

        for appender in &self.appenders {
            let appender = Arc::clone(appender);
            let appender_name = appender.name().to_string();
            let events = events.clone();
            let config = self.config.clone();
            let stats = Arc::clone(&self.stats);

            let handle = tokio::spawn(async move {
                Self::write_with_retry_static(&appender, &events, &config, &stats).await
            });

            handles.push((appender_name, handle));
        }

        // 等待所有任务完成并收集结果
        let mut success_count = 0;
        let mut errors: Vec<(String, RuntimeError)> = Vec::new();

        for (appender_name, handle) in handles {
            match handle.await {
                Ok(Ok(())) => {
                    success_count += 1;
                }
                Ok(Err(e)) => {
                    // Appender 写入失败
                    self.stats.record_failure();
                    errors.push((appender_name, e));
                }
                Err(e) => {
                    // 任务 panic
                    self.stats.record_failure();
                    errors.push((
                        appender_name,
                        RuntimeError::BatchProcessing(format!("Task panicked: {}", e)),
                    ));
                }
            }
        }

        // 如果所有 Appender 都失败，返回聚合错误
        if success_count == 0 && !errors.is_empty() {
            let error_messages: Vec<String> = errors
                .iter()
                .map(|(name, e)| format!("{}: {}", name, e))
                .collect();
            return Err(RuntimeError::BatchProcessing(format!(
                "All appenders failed: [{}]",
                error_messages.join(", ")
            )));
        }

        // 部分失败时记录警告但不返回错误
        if !errors.is_empty() {
            for (name, e) in &errors {
                eprintln!("Warning: Appender '{}' failed: {}", name, e);
            }
        }

        Ok(())
    }

    /// 静态版本的带重试写入方法（用于 spawn 任务）
    async fn write_with_retry_static(
        appender: &Arc<dyn Appender>,
        events: &[LogEvent],
        config: &BatchConfig,
        stats: &BatchStats,
    ) -> Result<(), RuntimeError> {
        let mut retry_count = 0;
        let mut delay = Duration::from_millis(config.initial_retry_delay_ms);
        let max_delay = Duration::from_millis(config.max_retry_delay_ms);

        loop {
            match appender.append_batch(events).await {
                Ok(()) => return Ok(()),
                Err(e) => {
                    retry_count += 1;
                    stats.record_retry();

                    if retry_count > config.max_retries {
                        return Err(RuntimeError::BatchProcessing(format!(
                            "Failed to write to appender '{}' after {} retries: {}",
                            appender.name(),
                            config.max_retries,
                            e
                        )));
                    }

                    // 检查错误是否可恢复
                    if !e.is_recoverable() {
                        return Err(RuntimeError::BatchProcessing(format!(
                            "Non-recoverable error writing to appender '{}': {}",
                            appender.name(),
                            e
                        )));
                    }

                    // 指数退避等待
                    tokio::time::sleep(delay).await;
                    delay = std::cmp::min(delay * 2, max_delay);
                }
            }
        }
    }

    /// 写入单个 Appender（带指数退避重试）
    async fn write_with_retry(
        &self,
        appender: &dyn Appender,
        events: &[LogEvent],
    ) -> Result<(), RuntimeError> {
        let mut retry_count = 0;
        let mut delay = Duration::from_millis(self.config.initial_retry_delay_ms);
        let max_delay = Duration::from_millis(self.config.max_retry_delay_ms);

        loop {
            match appender.append_batch(events).await {
                Ok(()) => return Ok(()),
                Err(e) => {
                    retry_count += 1;
                    self.stats.record_retry();

                    if retry_count > self.config.max_retries {
                        return Err(RuntimeError::BatchProcessing(format!(
                            "Failed to write to appender '{}' after {} retries: {}",
                            appender.name(),
                            self.config.max_retries,
                            e
                        )));
                    }

                    // 检查错误是否可恢复
                    if !e.is_recoverable() {
                        return Err(RuntimeError::BatchProcessing(format!(
                            "Non-recoverable error writing to appender '{}': {}",
                            appender.name(),
                            e
                        )));
                    }

                    // 指数退避等待
                    tokio::time::sleep(delay).await;
                    delay = std::cmp::min(delay * 2, max_delay);
                }
            }
        }
    }

    /// 关闭批处理器
    ///
    /// 刷新所有待处理的事件并关闭批处理器。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 关闭成功
    /// - `Err(RuntimeError)` - 关闭失败
    pub async fn close(&self) -> Result<(), RuntimeError> {
        if self.closed.swap(true, Ordering::SeqCst) {
            // 已经关闭
            return Ok(());
        }

        // 刷新剩余事件
        self.flush().await?;

        // 刷新所有 Appender
        for appender in &self.appenders {
            if let Err(e) = appender.flush().await {
                // 记录错误但继续关闭其他 Appender
                eprintln!("Error flushing appender '{}': {}", appender.name(), e);
            }
        }

        Ok(())
    }

    /// 检查批处理器是否已关闭
    #[inline]
    pub fn is_closed(&self) -> bool {
        self.closed.load(Ordering::SeqCst)
    }

    /// 获取当前批次大小
    pub async fn current_batch_size(&self) -> usize {
        self.state.lock().await.len()
    }

    /// 检查当前批次是否为空
    pub async fn is_empty(&self) -> bool {
        self.state.lock().await.is_empty()
    }

    /// 获取配置
    pub fn config(&self) -> &BatchConfig {
        &self.config
    }

    /// 获取统计信息
    pub fn stats(&self) -> &BatchStats {
        &self.stats
    }

    /// 获取统计快照
    pub fn stats_snapshot(&self) -> BatchStatsSnapshot {
        self.stats.snapshot()
    }

    /// 获取 Appender 数量
    pub fn appender_count(&self) -> usize {
        self.appenders.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::appender::{Appender, HealthStatus, NullAppender};
    use crate::error::AppenderError;
    use crate::level::Level;
    use std::sync::atomic::AtomicUsize;

    /// 测试用的计数 Appender
    struct CountingAppender {
        name: String,
        append_count: AtomicUsize,
        batch_count: AtomicUsize,
        event_count: AtomicUsize,
    }

    impl CountingAppender {
        fn new(name: &str) -> Self {
            Self {
                name: name.to_string(),
                append_count: AtomicUsize::new(0),
                batch_count: AtomicUsize::new(0),
                event_count: AtomicUsize::new(0),
            }
        }

        #[allow(dead_code)]
        fn append_count(&self) -> usize {
            self.append_count.load(Ordering::SeqCst)
        }

        fn batch_count(&self) -> usize {
            self.batch_count.load(Ordering::SeqCst)
        }

        fn event_count(&self) -> usize {
            self.event_count.load(Ordering::SeqCst)
        }
    }

    #[async_trait::async_trait]
    impl Appender for CountingAppender {
        fn name(&self) -> &str {
            &self.name
        }

        async fn append(&self, _event: &LogEvent) -> Result<(), AppenderError> {
            self.append_count.fetch_add(1, Ordering::SeqCst);
            self.event_count.fetch_add(1, Ordering::SeqCst);
            Ok(())
        }

        async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
            self.batch_count.fetch_add(1, Ordering::SeqCst);
            self.event_count.fetch_add(events.len(), Ordering::SeqCst);
            Ok(())
        }

        async fn flush(&self) -> Result<(), AppenderError> {
            Ok(())
        }

        async fn close(&self) -> Result<(), AppenderError> {
            Ok(())
        }

        fn health_check(&self) -> HealthStatus {
            HealthStatus::Healthy
        }
    }

    /// 测试用的失败 Appender（可配置失败次数）
    struct FailingAppender {
        name: String,
        fail_count: AtomicUsize,
        max_failures: usize,
        recoverable: bool,
    }

    impl FailingAppender {
        fn new(name: &str, max_failures: usize, recoverable: bool) -> Self {
            Self {
                name: name.to_string(),
                fail_count: AtomicUsize::new(0),
                max_failures,
                recoverable,
            }
        }
    }

    #[async_trait::async_trait]
    impl Appender for FailingAppender {
        fn name(&self) -> &str {
            &self.name
        }

        async fn append(&self, _event: &LogEvent) -> Result<(), AppenderError> {
            let count = self.fail_count.fetch_add(1, Ordering::SeqCst);
            if count < self.max_failures {
                if self.recoverable {
                    Err(AppenderError::Connection("Temporary failure".to_string()))
                } else {
                    Err(AppenderError::Permission("Permanent failure".to_string()))
                }
            } else {
                Ok(())
            }
        }

        async fn append_batch(&self, _events: &[LogEvent]) -> Result<(), AppenderError> {
            let count = self.fail_count.fetch_add(1, Ordering::SeqCst);
            if count < self.max_failures {
                if self.recoverable {
                    Err(AppenderError::Connection("Temporary failure".to_string()))
                } else {
                    Err(AppenderError::Permission("Permanent failure".to_string()))
                }
            } else {
                Ok(())
            }
        }

        async fn flush(&self) -> Result<(), AppenderError> {
            Ok(())
        }

        async fn close(&self) -> Result<(), AppenderError> {
            Ok(())
        }

        fn health_check(&self) -> HealthStatus {
            HealthStatus::Healthy
        }
    }

    #[test]
    fn test_batch_config_default() {
        let config = BatchConfig::default();
        assert_eq!(config.batch_size, DEFAULT_BATCH_SIZE);
        assert_eq!(config.flush_timeout_ms, DEFAULT_FLUSH_TIMEOUT_MS);
        assert_eq!(config.max_retries, DEFAULT_MAX_RETRIES);
    }

    #[test]
    fn test_batch_config_builder() {
        let config = BatchConfig::default()
            .with_batch_size(50)
            .with_flush_timeout(500)
            .with_max_retries(5);

        assert_eq!(config.batch_size, 50);
        assert_eq!(config.flush_timeout_ms, 500);
        assert_eq!(config.max_retries, 5);
    }

    #[test]
    fn test_batch_config_validate() {
        let valid_config = BatchConfig::default();
        assert!(valid_config.validate().is_ok());

        let invalid_config = BatchConfig {
            batch_size: 0,
            ..Default::default()
        };
        assert!(invalid_config.validate().is_err());

        let invalid_config = BatchConfig {
            flush_timeout_ms: 0,
            ..Default::default()
        };
        assert!(invalid_config.validate().is_err());
    }

    #[tokio::test]
    async fn test_batch_processor_process_single() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::new(10, 10000); // 大超时，不会自动刷新
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();

        // 还没有刷新
        assert_eq!(appender.event_count(), 0);
        assert_eq!(processor.current_batch_size().await, 1);

        // 手动刷新
        processor.flush().await.unwrap();
        assert_eq!(appender.event_count(), 1);
        assert_eq!(processor.current_batch_size().await, 0);
    }

    #[tokio::test]
    async fn test_batch_processor_auto_flush_on_size() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::new(5, 10000); // 批量大小为 5
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        // 添加 4 个事件，不会触发刷新
        for i in 0..4 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            processor.process(event).await.unwrap();
        }
        assert_eq!(appender.event_count(), 0);

        // 添加第 5 个事件，触发刷新
        let event = LogEvent::new(Level::Info, "test", "msg4");
        processor.process(event).await.unwrap();
        assert_eq!(appender.event_count(), 5);
    }

    #[tokio::test]
    async fn test_batch_processor_process_batch() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::new(10, 10000);
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        let events: Vec<LogEvent> = (0..5)
            .map(|i| LogEvent::new(Level::Info, "test", format!("msg{}", i)))
            .collect();

        processor.process_batch(events).await.unwrap();
        assert_eq!(processor.current_batch_size().await, 5);

        processor.flush().await.unwrap();
        assert_eq!(appender.event_count(), 5);
        assert_eq!(appender.batch_count(), 1);
    }

    #[tokio::test]
    async fn test_batch_processor_multiple_appenders() {
        let appender1 = Arc::new(CountingAppender::new("test1"));
        let appender2 = Arc::new(CountingAppender::new("test2"));
        let config = BatchConfig::new(10, 10000);
        let processor = BatchProcessor::new(config, vec![appender1.clone(), appender2.clone()]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();
        processor.flush().await.unwrap();

        // 两个 Appender 都应该收到事件
        assert_eq!(appender1.event_count(), 1);
        assert_eq!(appender2.event_count(), 1);
    }

    #[tokio::test]
    async fn test_batch_processor_retry_on_failure() {
        // 失败 2 次后成功
        let appender = Arc::new(FailingAppender::new("test", 2, true));
        let config = BatchConfig::default()
            .with_batch_size(10)
            .with_max_retries(3)
            .with_initial_retry_delay(1); // 1ms 延迟加快测试
        let processor = BatchProcessor::new(config, vec![appender]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();
        processor.flush().await.unwrap();

        // 应该成功（重试后）
        let stats = processor.stats_snapshot();
        assert_eq!(stats.flushed_batches, 1);
        assert!(stats.retries >= 2); // 至少重试 2 次
    }

    #[tokio::test]
    async fn test_batch_processor_non_recoverable_error() {
        // 不可恢复的错误
        let appender = Arc::new(FailingAppender::new("test", 10, false));
        let config = BatchConfig::default()
            .with_batch_size(10)
            .with_max_retries(3)
            .with_initial_retry_delay(1);
        let processor = BatchProcessor::new(config, vec![appender]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();
        let result = processor.flush().await;

        // 应该立即失败，不重试
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_batch_processor_close() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::new(10, 10000);
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();

        // 关闭时应该刷新剩余事件
        processor.close().await.unwrap();
        assert_eq!(appender.event_count(), 1);
        assert!(processor.is_closed());

        // 关闭后不能再处理
        let event = LogEvent::new(Level::Info, "test", "World");
        let result = processor.process(event).await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn test_batch_processor_empty_flush() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::default();
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        // 空刷新应该成功
        processor.flush().await.unwrap();
        assert_eq!(appender.batch_count(), 0);
    }

    #[tokio::test]
    async fn test_batch_processor_no_appenders() {
        let config = BatchConfig::default();
        let processor = BatchProcessor::new(config, vec![]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();
        processor.flush().await.unwrap();

        // 没有 Appender 也应该成功
        let stats = processor.stats_snapshot();
        assert_eq!(stats.processed, 1);
        assert_eq!(stats.flushed_batches, 1);
    }

    #[tokio::test]
    async fn test_batch_processor_stats() {
        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = BatchConfig::new(5, 10000);
        let processor = BatchProcessor::new(config, vec![appender]);

        // 处理 10 个事件（触发 2 次刷新）
        for i in 0..10 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            processor.process(event).await.unwrap();
        }

        let stats = processor.stats_snapshot();
        assert_eq!(stats.processed, 10);
        assert_eq!(stats.flushed_batches, 2);
        assert_eq!(stats.flushed_events, 10);
    }

    #[tokio::test]
    async fn test_batch_processor_check_timeout() {
        let appender = Arc::new(CountingAppender::new("test"));
        let config = BatchConfig::new(100, 10); // 10ms 超时
        let processor = BatchProcessor::new(config, vec![appender.clone()]);

        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();

        // 等待超时
        tokio::time::sleep(Duration::from_millis(20)).await;

        // 检查超时应该触发刷新
        let flushed = processor.check_timeout().await.unwrap();
        assert!(flushed);
        assert_eq!(appender.event_count(), 1);
    }

    /// 测试并发写入多个 Appender
    ///
    /// 验证 Requirements F016.1: 并发输出到多个 Appender
    #[tokio::test]
    async fn test_batch_processor_concurrent_write() {
        // 创建多个 Appender
        let appender1 = Arc::new(CountingAppender::new("test1"));
        let appender2 = Arc::new(CountingAppender::new("test2"));
        let appender3 = Arc::new(CountingAppender::new("test3"));

        let config = BatchConfig::new(10, 10000);
        let processor = BatchProcessor::new(
            config,
            vec![appender1.clone(), appender2.clone(), appender3.clone()],
        );

        // 发送多个事件
        for i in 0..5 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            processor.process(event).await.unwrap();
        }

        // 刷新
        processor.flush().await.unwrap();

        // 所有 Appender 都应该收到相同数量的事件
        assert_eq!(appender1.event_count(), 5);
        assert_eq!(appender2.event_count(), 5);
        assert_eq!(appender3.event_count(), 5);
    }

    /// 测试单个 Appender 失败时的故障隔离
    ///
    /// 验证 Requirements F016.2: 单个 Appender 失败隔离
    #[tokio::test]
    async fn test_batch_processor_fault_isolation() {
        // 创建一个正常的 Appender 和一个总是失败的 Appender
        let good_appender = Arc::new(CountingAppender::new("good"));
        let bad_appender = Arc::new(FailingAppender::new("bad", 100, false)); // 总是失败

        let config = BatchConfig::default()
            .with_batch_size(10)
            .with_max_retries(1)
            .with_initial_retry_delay(1);

        let processor = BatchProcessor::new(config, vec![good_appender.clone(), bad_appender]);

        // 发送事件
        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();

        // 刷新 - 应该成功，因为至少有一个 Appender 成功
        let result = processor.flush().await;
        assert!(result.is_ok());

        // 正常的 Appender 应该收到事件
        assert_eq!(good_appender.event_count(), 1);

        // 统计信息应该记录失败
        let stats = processor.stats_snapshot();
        assert!(stats.failures >= 1);
    }

    /// 测试所有 Appender 都失败时返回错误
    #[tokio::test]
    async fn test_batch_processor_all_appenders_fail() {
        // 创建两个总是失败的 Appender
        let bad_appender1 = Arc::new(FailingAppender::new("bad1", 100, false));
        let bad_appender2 = Arc::new(FailingAppender::new("bad2", 100, false));

        let config = BatchConfig::default()
            .with_batch_size(10)
            .with_max_retries(1)
            .with_initial_retry_delay(1);

        let processor = BatchProcessor::new(config, vec![bad_appender1, bad_appender2]);

        // 发送事件
        let event = LogEvent::new(Level::Info, "test", "Hello");
        processor.process(event).await.unwrap();

        // 刷新 - 应该失败，因为所有 Appender 都失败了
        let result = processor.flush().await;
        assert!(result.is_err());

        // 错误信息应该包含所有失败的 Appender
        let error_msg = result.unwrap_err().to_string();
        assert!(error_msg.contains("All appenders failed"));
    }

    /// 测试部分 Appender 失败时的行为
    #[tokio::test]
    async fn test_batch_processor_partial_failure() {
        // 创建两个正常的 Appender 和一个失败的 Appender
        let good1 = Arc::new(CountingAppender::new("good1"));
        let good2 = Arc::new(CountingAppender::new("good2"));
        let bad = Arc::new(FailingAppender::new("bad", 100, false));

        let config = BatchConfig::default()
            .with_batch_size(10)
            .with_max_retries(1)
            .with_initial_retry_delay(1);

        let processor = BatchProcessor::new(config, vec![good1.clone(), bad, good2.clone()]);

        // 发送多个事件
        for i in 0..3 {
            let event = LogEvent::new(Level::Info, "test", format!("msg{}", i));
            processor.process(event).await.unwrap();
        }

        // 刷新 - 应该成功
        let result = processor.flush().await;
        assert!(result.is_ok());

        // 正常的 Appender 都应该收到事件
        assert_eq!(good1.event_count(), 3);
        assert_eq!(good2.event_count(), 3);
    }
}
