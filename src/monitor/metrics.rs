//! 性能指标收集模块
//!
//! 实现日志系统性能指标收集，包括写入速度、队列长度、延迟统计和错误率统计。
//!
//! # 功能特性
//!
//! - **写入速度监控**: 跟踪每秒写入的日志事件数和字节数
//! - **队列长度监控**: 实时监控异步队列的填充状态
//! - **延迟统计**: 记录日志从创建到写入的延迟分布
//! - **错误率统计**: 跟踪写入失败率和重试次数
//!
//! # 示例
//!
//! ```rust
//! use log4r::monitor::metrics::{MetricsCollector, MetricsConfig};
//!
//! // 创建指标收集器
//! let collector = MetricsCollector::new(MetricsConfig::default());
//!
//! // 记录写入事件
//! collector.record_write(1024); // 写入 1024 字节
//!
//! // 记录延迟
//! collector.record_latency_us(500); // 500 微秒延迟
//!
//! // 获取快照
//! let snapshot = collector.snapshot();
//! println!("写入速度: {} events/s", snapshot.write_rate.events_per_second);
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F041: 性能监控（写入速度、队列长度、延迟统计、错误率统计）

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

/// 默认滑动窗口大小（秒）
const DEFAULT_WINDOW_SIZE_SECS: u64 = 60;

/// 默认延迟直方图桶数量
const DEFAULT_LATENCY_BUCKETS: usize = 10;

/// 延迟桶边界（微秒）
/// [0-100us, 100-500us, 500us-1ms, 1-5ms, 5-10ms, 10-50ms, 50-100ms, 100-500ms, 500ms-1s, >1s]
const LATENCY_BUCKET_BOUNDARIES_US: [u64; 10] = [
    100,       // 0-100us
    500,       // 100-500us
    1_000,     // 500us-1ms
    5_000,     // 1-5ms
    10_000,    // 5-10ms
    50_000,    // 10-50ms
    100_000,   // 50-100ms
    500_000,   // 100-500ms
    1_000_000, // 500ms-1s
    u64::MAX,  // >1s
];

/// 指标收集配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MetricsConfig {
    /// 滑动窗口大小（秒）
    #[serde(default = "default_window_size_secs")]
    pub window_size_secs: u64,

    /// 是否启用延迟统计
    #[serde(default = "default_enabled")]
    pub latency_enabled: bool,

    /// 是否启用写入速度统计
    #[serde(default = "default_enabled")]
    pub write_rate_enabled: bool,

    /// 是否启用错误率统计
    #[serde(default = "default_enabled")]
    pub error_rate_enabled: bool,
}

fn default_window_size_secs() -> u64 {
    DEFAULT_WINDOW_SIZE_SECS
}

fn default_enabled() -> bool {
    true
}

impl Default for MetricsConfig {
    fn default() -> Self {
        Self {
            window_size_secs: DEFAULT_WINDOW_SIZE_SECS,
            latency_enabled: true,
            write_rate_enabled: true,
            error_rate_enabled: true,
        }
    }
}

impl MetricsConfig {
    /// 创建新的配置
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置滑动窗口大小
    pub fn with_window_size(mut self, secs: u64) -> Self {
        self.window_size_secs = secs;
        self
    }

    /// 设置是否启用延迟统计
    pub fn with_latency_enabled(mut self, enabled: bool) -> Self {
        self.latency_enabled = enabled;
        self
    }

    /// 设置是否启用写入速度统计
    pub fn with_write_rate_enabled(mut self, enabled: bool) -> Self {
        self.write_rate_enabled = enabled;
        self
    }

    /// 设置是否启用错误率统计
    pub fn with_error_rate_enabled(mut self, enabled: bool) -> Self {
        self.error_rate_enabled = enabled;
        self
    }
}

// ============================================================================
// 写入速度统计
// ============================================================================

/// 写入速度统计
///
/// 使用滑动窗口计算每秒写入的事件数和字节数。
#[derive(Debug)]
pub struct WriteRateStats {
    /// 总写入事件数
    total_events: AtomicU64,
    /// 总写入字节数
    total_bytes: AtomicU64,
    /// 窗口内写入事件数
    window_events: AtomicU64,
    /// 窗口内写入字节数
    window_bytes: AtomicU64,
    /// 窗口开始时间
    window_start: RwLock<Instant>,
    /// 窗口大小
    window_size: Duration,
}

impl WriteRateStats {
    /// 创建新的写入速度统计
    pub fn new(window_size_secs: u64) -> Self {
        Self {
            total_events: AtomicU64::new(0),
            total_bytes: AtomicU64::new(0),
            window_events: AtomicU64::new(0),
            window_bytes: AtomicU64::new(0),
            window_start: RwLock::new(Instant::now()),
            window_size: Duration::from_secs(window_size_secs),
        }
    }

    /// 记录写入事件
    #[inline]
    pub fn record(&self, bytes: u64) {
        self.total_events.fetch_add(1, Ordering::Relaxed);
        self.total_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.window_events.fetch_add(1, Ordering::Relaxed);
        self.window_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// 记录批量写入事件
    #[inline]
    pub fn record_batch(&self, count: u64, bytes: u64) {
        self.total_events.fetch_add(count, Ordering::Relaxed);
        self.total_bytes.fetch_add(bytes, Ordering::Relaxed);
        self.window_events.fetch_add(count, Ordering::Relaxed);
        self.window_bytes.fetch_add(bytes, Ordering::Relaxed);
    }

    /// 获取总写入事件数
    pub fn total_events(&self) -> u64 {
        self.total_events.load(Ordering::Relaxed)
    }

    /// 获取总写入字节数
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes.load(Ordering::Relaxed)
    }

    /// 重置窗口（如果需要）并返回当前速率
    pub async fn get_rate(&self) -> WriteRateSnapshot {
        let mut window_start = self.window_start.write().await;
        let elapsed = window_start.elapsed();

        // 计算速率
        let window_events = self.window_events.load(Ordering::Relaxed);
        let window_bytes = self.window_bytes.load(Ordering::Relaxed);

        let elapsed_secs = elapsed.as_secs_f64().max(0.001); // 避免除零
        let events_per_second = window_events as f64 / elapsed_secs;
        let bytes_per_second = window_bytes as f64 / elapsed_secs;

        // 如果窗口已过期，重置
        if elapsed >= self.window_size {
            *window_start = Instant::now();
            self.window_events.store(0, Ordering::Relaxed);
            self.window_bytes.store(0, Ordering::Relaxed);
        }

        WriteRateSnapshot {
            total_events: self.total_events.load(Ordering::Relaxed),
            total_bytes: self.total_bytes.load(Ordering::Relaxed),
            events_per_second,
            bytes_per_second,
            window_duration_secs: elapsed_secs,
        }
    }

    /// 同步获取速率（不重置窗口）
    pub fn get_rate_sync(&self) -> WriteRateSnapshot {
        // 使用 try_read 避免阻塞，如果无法获取锁则使用估算值
        let elapsed_secs = DEFAULT_WINDOW_SIZE_SECS as f64;

        let window_events = self.window_events.load(Ordering::Relaxed);
        let window_bytes = self.window_bytes.load(Ordering::Relaxed);

        let events_per_second = window_events as f64 / elapsed_secs;
        let bytes_per_second = window_bytes as f64 / elapsed_secs;

        WriteRateSnapshot {
            total_events: self.total_events.load(Ordering::Relaxed),
            total_bytes: self.total_bytes.load(Ordering::Relaxed),
            events_per_second,
            bytes_per_second,
            window_duration_secs: elapsed_secs,
        }
    }
}

/// 写入速度快照
#[derive(Debug, Clone, Copy)]
pub struct WriteRateSnapshot {
    /// 总写入事件数
    pub total_events: u64,
    /// 总写入字节数
    pub total_bytes: u64,
    /// 每秒写入事件数
    pub events_per_second: f64,
    /// 每秒写入字节数
    pub bytes_per_second: f64,
    /// 窗口持续时间（秒）
    pub window_duration_secs: f64,
}

impl Default for WriteRateSnapshot {
    fn default() -> Self {
        Self {
            total_events: 0,
            total_bytes: 0,
            events_per_second: 0.0,
            bytes_per_second: 0.0,
            window_duration_secs: 0.0,
        }
    }
}

// ============================================================================
// 队列长度统计
// ============================================================================

/// 队列长度统计
///
/// 跟踪队列的当前长度、最大长度和平均长度。
#[derive(Debug)]
pub struct QueueStats {
    /// 当前队列长度
    current_length: AtomicU64,
    /// 队列容量
    capacity: AtomicU64,
    /// 历史最大长度
    max_length: AtomicU64,
    /// 累计长度（用于计算平均值）
    cumulative_length: AtomicU64,
    /// 采样次数
    sample_count: AtomicU64,
    /// 队列满次数
    full_count: AtomicU64,
    /// 队列空次数
    empty_count: AtomicU64,
}

impl QueueStats {
    /// 创建新的队列统计
    pub fn new(capacity: u64) -> Self {
        Self {
            current_length: AtomicU64::new(0),
            capacity: AtomicU64::new(capacity),
            max_length: AtomicU64::new(0),
            cumulative_length: AtomicU64::new(0),
            sample_count: AtomicU64::new(0),
            full_count: AtomicU64::new(0),
            empty_count: AtomicU64::new(0),
        }
    }

    /// 更新队列长度
    #[inline]
    pub fn update(&self, length: u64) {
        self.current_length.store(length, Ordering::Relaxed);

        // 更新最大长度
        let mut current_max = self.max_length.load(Ordering::Relaxed);
        while length > current_max {
            match self.max_length.compare_exchange_weak(
                current_max,
                length,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => current_max = actual,
            }
        }

        // 更新累计值
        self.cumulative_length.fetch_add(length, Ordering::Relaxed);
        self.sample_count.fetch_add(1, Ordering::Relaxed);

        // 检查队列状态
        let capacity = self.capacity.load(Ordering::Relaxed);
        if length >= capacity && capacity > 0 {
            self.full_count.fetch_add(1, Ordering::Relaxed);
        }
        if length == 0 {
            self.empty_count.fetch_add(1, Ordering::Relaxed);
        }
    }

    /// 设置队列容量
    pub fn set_capacity(&self, capacity: u64) {
        self.capacity.store(capacity, Ordering::Relaxed);
    }

    /// 获取当前队列长度
    pub fn current_length(&self) -> u64 {
        self.current_length.load(Ordering::Relaxed)
    }

    /// 获取队列容量
    pub fn capacity(&self) -> u64 {
        self.capacity.load(Ordering::Relaxed)
    }

    /// 获取填充率
    pub fn fill_ratio(&self) -> f64 {
        let capacity = self.capacity.load(Ordering::Relaxed);
        if capacity == 0 {
            return 0.0;
        }
        self.current_length.load(Ordering::Relaxed) as f64 / capacity as f64
    }

    /// 获取快照
    pub fn snapshot(&self) -> QueueStatsSnapshot {
        let sample_count = self.sample_count.load(Ordering::Relaxed);
        let cumulative = self.cumulative_length.load(Ordering::Relaxed);
        let avg_length = if sample_count > 0 {
            cumulative as f64 / sample_count as f64
        } else {
            0.0
        };

        let capacity = self.capacity.load(Ordering::Relaxed);
        let current = self.current_length.load(Ordering::Relaxed);

        QueueStatsSnapshot {
            current_length: current,
            capacity,
            max_length: self.max_length.load(Ordering::Relaxed),
            avg_length,
            fill_ratio: if capacity > 0 {
                current as f64 / capacity as f64
            } else {
                0.0
            },
            full_count: self.full_count.load(Ordering::Relaxed),
            empty_count: self.empty_count.load(Ordering::Relaxed),
            sample_count,
        }
    }

    /// 重置统计
    pub fn reset(&self) {
        self.max_length.store(0, Ordering::Relaxed);
        self.cumulative_length.store(0, Ordering::Relaxed);
        self.sample_count.store(0, Ordering::Relaxed);
        self.full_count.store(0, Ordering::Relaxed);
        self.empty_count.store(0, Ordering::Relaxed);
    }
}

/// 队列统计快照
#[derive(Debug, Clone, Copy)]
pub struct QueueStatsSnapshot {
    /// 当前队列长度
    pub current_length: u64,
    /// 队列容量
    pub capacity: u64,
    /// 历史最大长度
    pub max_length: u64,
    /// 平均长度
    pub avg_length: f64,
    /// 当前填充率
    pub fill_ratio: f64,
    /// 队列满次数
    pub full_count: u64,
    /// 队列空次数
    pub empty_count: u64,
    /// 采样次数
    pub sample_count: u64,
}

impl Default for QueueStatsSnapshot {
    fn default() -> Self {
        Self {
            current_length: 0,
            capacity: 0,
            max_length: 0,
            avg_length: 0.0,
            fill_ratio: 0.0,
            full_count: 0,
            empty_count: 0,
            sample_count: 0,
        }
    }
}

// ============================================================================
// 延迟统计
// ============================================================================

/// 延迟统计
///
/// 使用直方图记录延迟分布，支持计算百分位数。
#[derive(Debug)]
pub struct LatencyStats {
    /// 延迟桶计数
    buckets: [AtomicU64; DEFAULT_LATENCY_BUCKETS],
    /// 总延迟（微秒）
    total_latency_us: AtomicU64,
    /// 总样本数
    total_count: AtomicU64,
    /// 最小延迟（微秒）
    min_latency_us: AtomicU64,
    /// 最大延迟（微秒）
    max_latency_us: AtomicU64,
}

impl LatencyStats {
    /// 创建新的延迟统计
    pub fn new() -> Self {
        Self {
            buckets: Default::default(),
            total_latency_us: AtomicU64::new(0),
            total_count: AtomicU64::new(0),
            min_latency_us: AtomicU64::new(u64::MAX),
            max_latency_us: AtomicU64::new(0),
        }
    }

    /// 记录延迟（微秒）
    #[inline]
    pub fn record(&self, latency_us: u64) {
        // 更新总计
        self.total_latency_us
            .fetch_add(latency_us, Ordering::Relaxed);
        self.total_count.fetch_add(1, Ordering::Relaxed);

        // 更新最小值
        let mut current_min = self.min_latency_us.load(Ordering::Relaxed);
        while latency_us < current_min {
            match self.min_latency_us.compare_exchange_weak(
                current_min,
                latency_us,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => current_min = actual,
            }
        }

        // 更新最大值
        let mut current_max = self.max_latency_us.load(Ordering::Relaxed);
        while latency_us > current_max {
            match self.max_latency_us.compare_exchange_weak(
                current_max,
                latency_us,
                Ordering::Relaxed,
                Ordering::Relaxed,
            ) {
                Ok(_) => break,
                Err(actual) => current_max = actual,
            }
        }

        // 更新桶计数
        let bucket_idx = self.get_bucket_index(latency_us);
        self.buckets[bucket_idx].fetch_add(1, Ordering::Relaxed);
    }

    /// 记录延迟（Duration）
    #[inline]
    pub fn record_duration(&self, latency: Duration) {
        self.record(latency.as_micros() as u64);
    }

    /// 获取桶索引
    fn get_bucket_index(&self, latency_us: u64) -> usize {
        for (i, &boundary) in LATENCY_BUCKET_BOUNDARIES_US.iter().enumerate() {
            if latency_us <= boundary {
                return i;
            }
        }
        DEFAULT_LATENCY_BUCKETS - 1
    }

    /// 获取快照
    pub fn snapshot(&self) -> LatencyStatsSnapshot {
        let total_count = self.total_count.load(Ordering::Relaxed);
        let total_latency = self.total_latency_us.load(Ordering::Relaxed);

        let avg_latency_us = if total_count > 0 {
            total_latency as f64 / total_count as f64
        } else {
            0.0
        };

        let min = self.min_latency_us.load(Ordering::Relaxed);
        let max = self.max_latency_us.load(Ordering::Relaxed);

        // 收集桶数据
        let mut bucket_counts = [0u64; DEFAULT_LATENCY_BUCKETS];
        for (i, bucket) in self.buckets.iter().enumerate() {
            bucket_counts[i] = bucket.load(Ordering::Relaxed);
        }

        // 计算百分位数
        let p50 = self.calculate_percentile(&bucket_counts, total_count, 0.50);
        let p90 = self.calculate_percentile(&bucket_counts, total_count, 0.90);
        let p95 = self.calculate_percentile(&bucket_counts, total_count, 0.95);
        let p99 = self.calculate_percentile(&bucket_counts, total_count, 0.99);

        LatencyStatsSnapshot {
            total_count,
            avg_latency_us,
            min_latency_us: if min == u64::MAX { 0 } else { min },
            max_latency_us: max,
            p50_latency_us: p50,
            p90_latency_us: p90,
            p95_latency_us: p95,
            p99_latency_us: p99,
            bucket_counts,
        }
    }

    /// 计算百分位数
    fn calculate_percentile(
        &self,
        bucket_counts: &[u64; DEFAULT_LATENCY_BUCKETS],
        total_count: u64,
        percentile: f64,
    ) -> u64 {
        if total_count == 0 {
            return 0;
        }

        let target = (total_count as f64 * percentile).ceil() as u64;
        let mut cumulative = 0u64;

        for (i, &count) in bucket_counts.iter().enumerate() {
            cumulative += count;
            if cumulative >= target {
                // 返回桶的上边界作为估算值
                return LATENCY_BUCKET_BOUNDARIES_US[i];
            }
        }

        // 如果没找到，返回最大桶边界
        LATENCY_BUCKET_BOUNDARIES_US[DEFAULT_LATENCY_BUCKETS - 2]
    }

    /// 重置统计
    pub fn reset(&self) {
        self.total_latency_us.store(0, Ordering::Relaxed);
        self.total_count.store(0, Ordering::Relaxed);
        self.min_latency_us.store(u64::MAX, Ordering::Relaxed);
        self.max_latency_us.store(0, Ordering::Relaxed);
        for bucket in &self.buckets {
            bucket.store(0, Ordering::Relaxed);
        }
    }
}

impl Default for LatencyStats {
    fn default() -> Self {
        Self::new()
    }
}

/// 延迟统计快照
#[derive(Debug, Clone, Copy)]
pub struct LatencyStatsSnapshot {
    /// 总样本数
    pub total_count: u64,
    /// 平均延迟（微秒）
    pub avg_latency_us: f64,
    /// 最小延迟（微秒）
    pub min_latency_us: u64,
    /// 最大延迟（微秒）
    pub max_latency_us: u64,
    /// P50 延迟（微秒）
    pub p50_latency_us: u64,
    /// P90 延迟（微秒）
    pub p90_latency_us: u64,
    /// P95 延迟（微秒）
    pub p95_latency_us: u64,
    /// P99 延迟（微秒）
    pub p99_latency_us: u64,
    /// 桶计数
    pub bucket_counts: [u64; DEFAULT_LATENCY_BUCKETS],
}

impl Default for LatencyStatsSnapshot {
    fn default() -> Self {
        Self {
            total_count: 0,
            avg_latency_us: 0.0,
            min_latency_us: 0,
            max_latency_us: 0,
            p50_latency_us: 0,
            p90_latency_us: 0,
            p95_latency_us: 0,
            p99_latency_us: 0,
            bucket_counts: [0; DEFAULT_LATENCY_BUCKETS],
        }
    }
}

impl LatencyStatsSnapshot {
    /// 获取平均延迟（毫秒）
    pub fn avg_latency_ms(&self) -> f64 {
        self.avg_latency_us / 1000.0
    }

    /// 获取 P99 延迟（毫秒）
    pub fn p99_latency_ms(&self) -> f64 {
        self.p99_latency_us as f64 / 1000.0
    }
}

// ============================================================================
// 错误率统计
// ============================================================================

/// 错误率统计
///
/// 跟踪写入失败率和重试次数。
#[derive(Debug)]
pub struct ErrorStats {
    /// 总操作数
    total_operations: AtomicU64,
    /// 成功操作数
    success_count: AtomicU64,
    /// 失败操作数
    failure_count: AtomicU64,
    /// 重试次数
    retry_count: AtomicU64,
    /// 丢弃的日志数（因背压）
    dropped_count: AtomicU64,
    /// 最后一次错误时间戳（Unix 毫秒）
    last_error_timestamp_ms: AtomicU64,
}

impl ErrorStats {
    /// 创建新的错误统计
    pub fn new() -> Self {
        Self {
            total_operations: AtomicU64::new(0),
            success_count: AtomicU64::new(0),
            failure_count: AtomicU64::new(0),
            retry_count: AtomicU64::new(0),
            dropped_count: AtomicU64::new(0),
            last_error_timestamp_ms: AtomicU64::new(0),
        }
    }

    /// 记录成功操作
    #[inline]
    pub fn record_success(&self) {
        self.total_operations.fetch_add(1, Ordering::Relaxed);
        self.success_count.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录批量成功操作
    #[inline]
    pub fn record_success_batch(&self, count: u64) {
        self.total_operations.fetch_add(count, Ordering::Relaxed);
        self.success_count.fetch_add(count, Ordering::Relaxed);
    }

    /// 记录失败操作
    #[inline]
    pub fn record_failure(&self) {
        self.total_operations.fetch_add(1, Ordering::Relaxed);
        self.failure_count.fetch_add(1, Ordering::Relaxed);
        self.update_last_error_timestamp();
    }

    /// 记录重试
    #[inline]
    pub fn record_retry(&self) {
        self.retry_count.fetch_add(1, Ordering::Relaxed);
    }

    /// 记录丢弃的日志
    #[inline]
    pub fn record_dropped(&self, count: u64) {
        self.dropped_count.fetch_add(count, Ordering::Relaxed);
    }

    /// 更新最后错误时间戳
    fn update_last_error_timestamp(&self) {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_millis() as u64)
            .unwrap_or(0);
        self.last_error_timestamp_ms.store(now, Ordering::Relaxed);
    }

    /// 获取错误率
    pub fn error_rate(&self) -> f64 {
        let total = self.total_operations.load(Ordering::Relaxed);
        if total == 0 {
            return 0.0;
        }
        let failures = self.failure_count.load(Ordering::Relaxed);
        failures as f64 / total as f64
    }

    /// 获取成功率
    pub fn success_rate(&self) -> f64 {
        1.0 - self.error_rate()
    }

    /// 获取快照
    pub fn snapshot(&self) -> ErrorStatsSnapshot {
        let total = self.total_operations.load(Ordering::Relaxed);
        let success = self.success_count.load(Ordering::Relaxed);
        let failure = self.failure_count.load(Ordering::Relaxed);

        ErrorStatsSnapshot {
            total_operations: total,
            success_count: success,
            failure_count: failure,
            retry_count: self.retry_count.load(Ordering::Relaxed),
            dropped_count: self.dropped_count.load(Ordering::Relaxed),
            error_rate: if total > 0 {
                failure as f64 / total as f64
            } else {
                0.0
            },
            success_rate: if total > 0 {
                success as f64 / total as f64
            } else {
                1.0
            },
            last_error_timestamp_ms: self.last_error_timestamp_ms.load(Ordering::Relaxed),
        }
    }

    /// 重置统计
    pub fn reset(&self) {
        self.total_operations.store(0, Ordering::Relaxed);
        self.success_count.store(0, Ordering::Relaxed);
        self.failure_count.store(0, Ordering::Relaxed);
        self.retry_count.store(0, Ordering::Relaxed);
        self.dropped_count.store(0, Ordering::Relaxed);
        self.last_error_timestamp_ms.store(0, Ordering::Relaxed);
    }
}

impl Default for ErrorStats {
    fn default() -> Self {
        Self::new()
    }
}

/// 错误统计快照
#[derive(Debug, Clone, Copy)]
pub struct ErrorStatsSnapshot {
    /// 总操作数
    pub total_operations: u64,
    /// 成功操作数
    pub success_count: u64,
    /// 失败操作数
    pub failure_count: u64,
    /// 重试次数
    pub retry_count: u64,
    /// 丢弃的日志数
    pub dropped_count: u64,
    /// 错误率 (0.0 - 1.0)
    pub error_rate: f64,
    /// 成功率 (0.0 - 1.0)
    pub success_rate: f64,
    /// 最后一次错误时间戳（Unix 毫秒）
    pub last_error_timestamp_ms: u64,
}

impl Default for ErrorStatsSnapshot {
    fn default() -> Self {
        Self {
            total_operations: 0,
            success_count: 0,
            failure_count: 0,
            retry_count: 0,
            dropped_count: 0,
            error_rate: 0.0,
            success_rate: 1.0,
            last_error_timestamp_ms: 0,
        }
    }
}

// ============================================================================
// 指标收集器
// ============================================================================

/// 指标收集器
///
/// 聚合所有性能指标，提供统一的访问接口。
///
/// # 线程安全
///
/// MetricsCollector 是线程安全的，可以在多线程环境中共享使用。
///
/// # 示例
///
/// ```rust
/// use log4r::monitor::metrics::{MetricsCollector, MetricsConfig};
///
/// let collector = MetricsCollector::new(MetricsConfig::default());
///
/// // 记录写入
/// collector.record_write(1024);
///
/// // 记录延迟
/// collector.record_latency_us(500);
///
/// // 记录成功
/// collector.record_success();
///
/// // 获取快照
/// let snapshot = collector.snapshot();
/// ```
pub struct MetricsCollector {
    /// 配置
    config: MetricsConfig,
    /// 写入速度统计
    write_rate: WriteRateStats,
    /// 队列统计
    queue: QueueStats,
    /// 延迟统计
    latency: LatencyStats,
    /// 错误统计
    errors: ErrorStats,
    /// 创建时间
    created_at: Instant,
}

impl MetricsCollector {
    /// 创建新的指标收集器
    pub fn new(config: MetricsConfig) -> Self {
        Self {
            write_rate: WriteRateStats::new(config.window_size_secs),
            queue: QueueStats::new(0),
            latency: LatencyStats::new(),
            errors: ErrorStats::new(),
            config,
            created_at: Instant::now(),
        }
    }

    /// 使用默认配置创建
    pub fn with_defaults() -> Self {
        Self::new(MetricsConfig::default())
    }

    /// 设置队列容量
    pub fn set_queue_capacity(&self, capacity: u64) {
        self.queue.set_capacity(capacity);
    }

    // ========================================================================
    // 写入速度相关方法
    // ========================================================================

    /// 记录写入事件
    #[inline]
    pub fn record_write(&self, bytes: u64) {
        if self.config.write_rate_enabled {
            self.write_rate.record(bytes);
        }
    }

    /// 记录批量写入事件
    #[inline]
    pub fn record_write_batch(&self, count: u64, bytes: u64) {
        if self.config.write_rate_enabled {
            self.write_rate.record_batch(count, bytes);
        }
    }

    /// 获取写入速度快照
    pub async fn write_rate_snapshot(&self) -> WriteRateSnapshot {
        self.write_rate.get_rate().await
    }

    /// 同步获取写入速度快照
    pub fn write_rate_snapshot_sync(&self) -> WriteRateSnapshot {
        self.write_rate.get_rate_sync()
    }

    // ========================================================================
    // 队列相关方法
    // ========================================================================

    /// 更新队列长度
    #[inline]
    pub fn update_queue_length(&self, length: u64) {
        self.queue.update(length);
    }

    /// 获取当前队列长度
    pub fn queue_length(&self) -> u64 {
        self.queue.current_length()
    }

    /// 获取队列填充率
    pub fn queue_fill_ratio(&self) -> f64 {
        self.queue.fill_ratio()
    }

    /// 获取队列统计快照
    pub fn queue_snapshot(&self) -> QueueStatsSnapshot {
        self.queue.snapshot()
    }

    // ========================================================================
    // 延迟相关方法
    // ========================================================================

    /// 记录延迟（微秒）
    #[inline]
    pub fn record_latency_us(&self, latency_us: u64) {
        if self.config.latency_enabled {
            self.latency.record(latency_us);
        }
    }

    /// 记录延迟（Duration）
    #[inline]
    pub fn record_latency(&self, latency: Duration) {
        if self.config.latency_enabled {
            self.latency.record_duration(latency);
        }
    }

    /// 获取延迟统计快照
    pub fn latency_snapshot(&self) -> LatencyStatsSnapshot {
        self.latency.snapshot()
    }

    // ========================================================================
    // 错误相关方法
    // ========================================================================

    /// 记录成功操作
    #[inline]
    pub fn record_success(&self) {
        if self.config.error_rate_enabled {
            self.errors.record_success();
        }
    }

    /// 记录批量成功操作
    #[inline]
    pub fn record_success_batch(&self, count: u64) {
        if self.config.error_rate_enabled {
            self.errors.record_success_batch(count);
        }
    }

    /// 记录失败操作
    #[inline]
    pub fn record_failure(&self) {
        if self.config.error_rate_enabled {
            self.errors.record_failure();
        }
    }

    /// 记录重试
    #[inline]
    pub fn record_retry(&self) {
        if self.config.error_rate_enabled {
            self.errors.record_retry();
        }
    }

    /// 记录丢弃的日志
    #[inline]
    pub fn record_dropped(&self, count: u64) {
        if self.config.error_rate_enabled {
            self.errors.record_dropped(count);
        }
    }

    /// 获取错误率
    pub fn error_rate(&self) -> f64 {
        self.errors.error_rate()
    }

    /// 获取错误统计快照
    pub fn error_snapshot(&self) -> ErrorStatsSnapshot {
        self.errors.snapshot()
    }

    // ========================================================================
    // 综合方法
    // ========================================================================

    /// 获取运行时间
    pub fn uptime(&self) -> Duration {
        self.created_at.elapsed()
    }

    /// 获取配置
    pub fn config(&self) -> &MetricsConfig {
        &self.config
    }

    /// 获取综合快照（同步版本）
    pub fn snapshot(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            write_rate: self.write_rate.get_rate_sync(),
            queue: self.queue.snapshot(),
            latency: self.latency.snapshot(),
            errors: self.errors.snapshot(),
            uptime_secs: self.created_at.elapsed().as_secs_f64(),
        }
    }

    /// 获取综合快照（异步版本）
    pub async fn snapshot_async(&self) -> MetricsSnapshot {
        MetricsSnapshot {
            write_rate: self.write_rate.get_rate().await,
            queue: self.queue.snapshot(),
            latency: self.latency.snapshot(),
            errors: self.errors.snapshot(),
            uptime_secs: self.created_at.elapsed().as_secs_f64(),
        }
    }

    /// 重置所有统计
    pub fn reset(&self) {
        self.queue.reset();
        self.latency.reset();
        self.errors.reset();
    }
}

impl Default for MetricsCollector {
    fn default() -> Self {
        Self::with_defaults()
    }
}

/// 综合指标快照
#[derive(Debug, Clone)]
pub struct MetricsSnapshot {
    /// 写入速度统计
    pub write_rate: WriteRateSnapshot,
    /// 队列统计
    pub queue: QueueStatsSnapshot,
    /// 延迟统计
    pub latency: LatencyStatsSnapshot,
    /// 错误统计
    pub errors: ErrorStatsSnapshot,
    /// 运行时间（秒）
    pub uptime_secs: f64,
}

impl Default for MetricsSnapshot {
    fn default() -> Self {
        Self {
            write_rate: WriteRateSnapshot::default(),
            queue: QueueStatsSnapshot::default(),
            latency: LatencyStatsSnapshot::default(),
            errors: ErrorStatsSnapshot::default(),
            uptime_secs: 0.0,
        }
    }
}

// ============================================================================
// 全局指标收集器
// ============================================================================

/// 全局指标收集器
///
/// 提供全局访问的指标收集器实例。
static GLOBAL_METRICS: std::sync::OnceLock<Arc<MetricsCollector>> = std::sync::OnceLock::new();

/// 初始化全局指标收集器
pub fn init_global_metrics(config: MetricsConfig) -> Arc<MetricsCollector> {
    let collector = Arc::new(MetricsCollector::new(config));
    let _ = GLOBAL_METRICS.set(Arc::clone(&collector));
    collector
}

/// 获取全局指标收集器
///
/// 如果未初始化，返回默认配置的收集器。
pub fn global_metrics() -> Arc<MetricsCollector> {
    GLOBAL_METRICS
        .get_or_init(|| Arc::new(MetricsCollector::with_defaults()))
        .clone()
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_metrics_config_default() {
        let config = MetricsConfig::default();
        assert_eq!(config.window_size_secs, DEFAULT_WINDOW_SIZE_SECS);
        assert!(config.latency_enabled);
        assert!(config.write_rate_enabled);
        assert!(config.error_rate_enabled);
    }

    #[test]
    fn test_metrics_config_builder() {
        let config = MetricsConfig::new()
            .with_window_size(30)
            .with_latency_enabled(false)
            .with_write_rate_enabled(true)
            .with_error_rate_enabled(false);

        assert_eq!(config.window_size_secs, 30);
        assert!(!config.latency_enabled);
        assert!(config.write_rate_enabled);
        assert!(!config.error_rate_enabled);
    }

    #[test]
    fn test_write_rate_stats() {
        let stats = WriteRateStats::new(60);

        // 记录写入
        stats.record(1024);
        stats.record(2048);

        assert_eq!(stats.total_events(), 2);
        assert_eq!(stats.total_bytes(), 3072);
    }

    #[test]
    fn test_write_rate_batch() {
        let stats = WriteRateStats::new(60);

        stats.record_batch(10, 10240);

        assert_eq!(stats.total_events(), 10);
        assert_eq!(stats.total_bytes(), 10240);
    }

    #[test]
    fn test_queue_stats() {
        let stats = QueueStats::new(100);

        // 更新队列长度
        stats.update(50);
        assert_eq!(stats.current_length(), 50);
        assert_eq!(stats.fill_ratio(), 0.5);

        stats.update(100);
        assert_eq!(stats.current_length(), 100);
        assert_eq!(stats.fill_ratio(), 1.0);

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.max_length, 100);
        assert!(snapshot.full_count >= 1);
    }

    #[test]
    fn test_queue_stats_empty() {
        let stats = QueueStats::new(100);

        stats.update(0);
        let snapshot = stats.snapshot();
        assert!(snapshot.empty_count >= 1);
    }

    #[test]
    fn test_latency_stats() {
        let stats = LatencyStats::new();

        // 记录延迟
        stats.record(100); // 100us
        stats.record(500); // 500us
        stats.record(1000); // 1ms

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.total_count, 3);
        assert_eq!(snapshot.min_latency_us, 100);
        assert_eq!(snapshot.max_latency_us, 1000);
    }

    #[test]
    fn test_latency_stats_duration() {
        let stats = LatencyStats::new();

        stats.record_duration(Duration::from_micros(500));
        stats.record_duration(Duration::from_millis(1));

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.total_count, 2);
    }

    #[test]
    fn test_latency_percentiles() {
        let stats = LatencyStats::new();

        // 记录 100 个延迟样本
        for i in 0..100 {
            stats.record(i * 10); // 0us, 10us, 20us, ..., 990us
        }

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.total_count, 100);
        // P50 应该在 500us 左右
        assert!(snapshot.p50_latency_us <= 1000);
    }

    #[test]
    fn test_error_stats() {
        let stats = ErrorStats::new();

        // 记录操作
        stats.record_success();
        stats.record_success();
        stats.record_failure();

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.total_operations, 3);
        assert_eq!(snapshot.success_count, 2);
        assert_eq!(snapshot.failure_count, 1);
        assert!((snapshot.error_rate - 0.333).abs() < 0.01);
    }

    #[test]
    fn test_error_stats_batch() {
        let stats = ErrorStats::new();

        stats.record_success_batch(10);
        stats.record_dropped(5);

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.success_count, 10);
        assert_eq!(snapshot.dropped_count, 5);
    }

    #[test]
    fn test_error_stats_retry() {
        let stats = ErrorStats::new();

        stats.record_retry();
        stats.record_retry();
        stats.record_retry();

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.retry_count, 3);
    }

    #[test]
    fn test_metrics_collector() {
        let collector = MetricsCollector::with_defaults();

        // 记录各种指标
        collector.record_write(1024);
        collector.update_queue_length(50);
        collector.record_latency_us(500);
        collector.record_success();

        // 获取快照
        let snapshot = collector.snapshot();
        assert!(snapshot.write_rate.total_events >= 1);
        assert_eq!(snapshot.queue.current_length, 50);
        assert_eq!(snapshot.latency.total_count, 1);
        assert_eq!(snapshot.errors.success_count, 1);
    }

    #[test]
    fn test_metrics_collector_disabled() {
        let config = MetricsConfig::new()
            .with_latency_enabled(false)
            .with_error_rate_enabled(false);
        let collector = MetricsCollector::new(config);

        // 这些调用应该被忽略
        collector.record_latency_us(500);
        collector.record_success();

        let snapshot = collector.snapshot();
        assert_eq!(snapshot.latency.total_count, 0);
        assert_eq!(snapshot.errors.total_operations, 0);
    }

    #[test]
    fn test_metrics_collector_reset() {
        let collector = MetricsCollector::with_defaults();

        collector.record_latency_us(500);
        collector.record_success();
        collector.update_queue_length(50);

        collector.reset();

        let snapshot = collector.snapshot();
        assert_eq!(snapshot.latency.total_count, 0);
        assert_eq!(snapshot.errors.total_operations, 0);
        assert_eq!(snapshot.queue.sample_count, 0);
    }

    #[test]
    fn test_global_metrics() {
        let metrics = global_metrics();
        metrics.record_write(100);

        let snapshot = metrics.snapshot();
        assert!(snapshot.write_rate.total_events >= 1);
    }

    #[tokio::test]
    async fn test_write_rate_async() {
        let stats = WriteRateStats::new(60);

        stats.record(1024);
        stats.record(2048);

        let snapshot = stats.get_rate().await;
        assert_eq!(snapshot.total_events, 2);
        assert_eq!(snapshot.total_bytes, 3072);
        assert!(snapshot.events_per_second > 0.0);
    }

    #[tokio::test]
    async fn test_metrics_collector_async() {
        let collector = MetricsCollector::with_defaults();

        collector.record_write(1024);
        collector.record_latency_us(500);

        let snapshot = collector.snapshot_async().await;
        assert!(snapshot.write_rate.total_events >= 1);
        assert_eq!(snapshot.latency.total_count, 1);
    }

    #[test]
    fn test_latency_bucket_boundaries() {
        let stats = LatencyStats::new();

        // 测试各个桶边界
        stats.record(50); // 桶 0: 0-100us
        stats.record(200); // 桶 1: 100-500us
        stats.record(800); // 桶 2: 500us-1ms
        stats.record(3000); // 桶 3: 1-5ms
        stats.record(8000); // 桶 4: 5-10ms
        stats.record(30000); // 桶 5: 10-50ms
        stats.record(80000); // 桶 6: 50-100ms
        stats.record(300000); // 桶 7: 100-500ms
        stats.record(800000); // 桶 8: 500ms-1s
        stats.record(2000000); // 桶 9: >1s

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.total_count, 10);

        // 验证桶分布
        for count in &snapshot.bucket_counts {
            assert_eq!(*count, 1);
        }
    }

    #[test]
    fn test_queue_stats_max_length() {
        let stats = QueueStats::new(100);

        stats.update(30);
        stats.update(80);
        stats.update(50);

        let snapshot = stats.snapshot();
        assert_eq!(snapshot.max_length, 80);
    }

    #[test]
    fn test_error_stats_last_error_timestamp() {
        let stats = ErrorStats::new();

        stats.record_failure();

        let snapshot = stats.snapshot();
        assert!(snapshot.last_error_timestamp_ms > 0);
    }

    #[test]
    fn test_latency_snapshot_helpers() {
        let snapshot = LatencyStatsSnapshot {
            avg_latency_us: 1500.0,
            p99_latency_us: 5000,
            ..Default::default()
        };

        assert!((snapshot.avg_latency_ms() - 1.5).abs() < 0.001);
        assert!((snapshot.p99_latency_ms() - 5.0).abs() < 0.001);
    }
}
