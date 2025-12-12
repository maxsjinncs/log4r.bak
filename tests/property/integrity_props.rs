//! 数据完整性属性测试
//!
//! 验证异步运行时的数据完整性属性：
//! - Property 15: Log Entry Completeness (No Loss) - 日志条目完整性（无丢失）
//! - Property 16: Log Entry Uniqueness (No Duplicates) - 日志条目唯一性（无重复）

use async_trait::async_trait;
use log4r::appender::{Appender, HealthStatus};
use log4r::async_runtime::{AsyncRuntime, AsyncRuntimeConfig, BatchConfig, ChannelConfig};
use log4r::error::AppenderError;
use log4r::event::LogEvent;
use log4r::level::Level;
use proptest::prelude::*;
use std::collections::HashSet;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// 从消息中提取 ID
fn extract_id(message: &str) -> Option<usize> {
    if let Some(start) = message.find("[ID:") {
        if let Some(end) = message[start..].find(']') {
            let id_str = &message[start + 4..start + end];
            return id_str.parse().ok();
        }
    }
    None
}

/// 记录 Appender - 记录所有接收到的事件
struct RecordingAppender {
    name: String,
    /// 记录接收到的事件消息（按顺序）
    events: Arc<Mutex<Vec<String>>>,
    /// 记录接收到的事件数量
    event_count: AtomicUsize,
}

impl RecordingAppender {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            events: Arc::new(Mutex::new(Vec::new())),
            event_count: AtomicUsize::new(0),
        }
    }

    /// 获取记录的事件消息列表
    fn get_events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }

    /// 获取记录的事件数量
    fn get_event_count(&self) -> usize {
        self.event_count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Appender for RecordingAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError> {
        let mut events = self.events.lock().unwrap();
        events.push(event.message.clone());
        self.event_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
        let mut recorded = self.events.lock().unwrap();
        for event in events {
            recorded.push(event.message.clone());
        }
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

/// 测试日志条目完整性（无丢失）的辅助函数
///
/// 验证所有发送到异步运行时的日志事件最终都会被写入到 Appender
async fn test_log_entry_completeness(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建异步运行时配置
    // 使用较小的批量大小和较短的超时以加快测试
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(1000))
        .with_batch(BatchConfig::new(10, 100))
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>])
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    // 生成带唯一 ID 的事件并发送
    for i in 0..event_count {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] test message", i));
        runtime
            .send(event)
            .map_err(|e| format!("Failed to send event {}: {}", i, e))?;
    }

    // 优雅关闭，确保所有日志都被处理
    runtime
        .shutdown()
        .await
        .map_err(|e| format!("Failed to shutdown: {}", e))?;

    // 验证所有事件都被记录
    let recorded_count = appender.get_event_count();
    if recorded_count != event_count {
        return Err(format!(
            "Event loss detected: sent={}, recorded={}",
            event_count, recorded_count
        ));
    }

    // 验证所有 ID 都存在
    let recorded = appender.get_events();
    let recorded_ids: HashSet<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();
    let expected_ids: HashSet<usize> = (0..event_count).collect();

    if recorded_ids != expected_ids {
        let missing: Vec<_> = expected_ids.difference(&recorded_ids).collect();
        return Err(format!("Missing event IDs: {:?}", missing));
    }

    Ok(())
}

/// 测试日志条目唯一性（无重复）的辅助函数
///
/// 验证每个发送到异步运行时的日志事件只出现一次
async fn test_log_entry_uniqueness(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建异步运行时配置
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(1000))
        .with_batch(BatchConfig::new(10, 100))
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>])
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    // 生成带唯一 ID 的事件并发送
    for i in 0..event_count {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] test message", i));
        runtime
            .send(event)
            .map_err(|e| format!("Failed to send event {}: {}", i, e))?;
    }

    // 优雅关闭
    runtime
        .shutdown()
        .await
        .map_err(|e| format!("Failed to shutdown: {}", e))?;

    // 获取记录的事件
    let recorded = appender.get_events();

    // 提取所有 ID
    let recorded_ids: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();

    // 检查是否有重复
    let unique_ids: HashSet<usize> = recorded_ids.iter().cloned().collect();

    if recorded_ids.len() != unique_ids.len() {
        // 找出重复的 ID
        let mut seen = HashSet::new();
        let duplicates: Vec<_> = recorded_ids
            .iter()
            .filter(|id| !seen.insert(**id))
            .collect();
        return Err(format!(
            "Duplicate events detected: {:?}, total={}, unique={}",
            duplicates,
            recorded_ids.len(),
            unique_ids.len()
        ));
    }

    Ok(())
}

/// 测试并发发送时的数据完整性
async fn test_concurrent_completeness(
    sender_count: usize,
    events_per_sender: usize,
) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建异步运行时配置
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(10000))
        .with_batch(BatchConfig::new(50, 100))
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>])
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    let total_events = sender_count * events_per_sender;

    // 使用多个发送端并发发送
    let mut handles = Vec::new();
    for sender_id in 0..sender_count {
        let sender = runtime.sender();
        let handle = tokio::spawn(async move {
            for event_id in 0..events_per_sender {
                let global_id = sender_id * events_per_sender + event_id;
                let event = LogEvent::new(
                    Level::Info,
                    "test",
                    format!("[ID:{}] sender={} event={}", global_id, sender_id, event_id),
                );
                if let Err(e) = sender.send(event) {
                    return Err(format!("Sender {} failed: {}", sender_id, e));
                }
            }
            Ok::<(), String>(())
        });
        handles.push(handle);
    }

    // 等待所有发送完成
    for handle in handles {
        handle
            .await
            .map_err(|e| format!("Task join error: {}", e))??;
    }

    // 优雅关闭
    runtime
        .shutdown()
        .await
        .map_err(|e| format!("Failed to shutdown: {}", e))?;

    // 验证所有事件都被记录
    let recorded_count = appender.get_event_count();
    if recorded_count != total_events {
        return Err(format!(
            "Event loss in concurrent test: sent={}, recorded={}",
            total_events, recorded_count
        ));
    }

    // 验证所有 ID 都存在且无重复
    let recorded = appender.get_events();
    let recorded_ids: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();
    let unique_ids: HashSet<usize> = recorded_ids.iter().cloned().collect();

    if recorded_ids.len() != unique_ids.len() {
        return Err(format!(
            "Duplicates in concurrent test: total={}, unique={}",
            recorded_ids.len(),
            unique_ids.len()
        ));
    }

    let expected_ids: HashSet<usize> = (0..total_events).collect();
    if unique_ids != expected_ids {
        let missing: Vec<_> = expected_ids.difference(&unique_ids).collect();
        let extra: Vec<_> = unique_ids.difference(&expected_ids).collect();
        return Err(format!(
            "ID mismatch in concurrent test: missing={:?}, extra={:?}",
            missing, extra
        ));
    }

    Ok(())
}

/// 测试不同批量大小下的数据完整性
async fn test_completeness_with_batch_size(
    event_count: usize,
    batch_size: usize,
) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建异步运行时配置
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(1000))
        .with_batch(BatchConfig::new(batch_size, 100))
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>])
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    // 发送事件
    for i in 0..event_count {
        let event = LogEvent::new(
            Level::Info,
            "test",
            format!("[ID:{}] batch_size={}", i, batch_size),
        );
        runtime
            .send(event)
            .map_err(|e| format!("Failed to send event {}: {}", i, e))?;
    }

    // 优雅关闭
    runtime
        .shutdown()
        .await
        .map_err(|e| format!("Failed to shutdown: {}", e))?;

    // 验证
    let recorded_count = appender.get_event_count();
    if recorded_count != event_count {
        return Err(format!(
            "Event loss with batch_size={}: sent={}, recorded={}",
            batch_size, event_count, recorded_count
        ));
    }

    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 15: Log Entry Completeness (No Loss)**
    ///
    /// *For any* sequence of log events sent through the async runtime,
    /// all events SHALL eventually be written to configured Appenders
    ///
    /// **Validates: Requirements 59.1**
    #[test]
    fn prop_log_entry_completeness(event_count in 1usize..100usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_log_entry_completeness(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// **Feature: rust-logging-library, Property 16: Log Entry Uniqueness (No Duplicates)**
    ///
    /// *For any* sequence of log events sent through the async runtime,
    /// each event SHALL appear exactly once in the output
    ///
    /// **Validates: Requirements 59.2**
    #[test]
    fn prop_log_entry_uniqueness(event_count in 1usize..100usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_log_entry_uniqueness(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：并发发送时的数据完整性
    #[test]
    fn prop_concurrent_completeness(
        sender_count in 2usize..5usize,
        events_per_sender in 5usize..20usize
    ) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(4)
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_concurrent_completeness(sender_count, events_per_sender));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：不同批量大小下的数据完整性
    #[test]
    fn prop_completeness_various_batch_sizes(
        event_count in 10usize..50usize,
        batch_size in 1usize..20usize
    ) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_completeness_with_batch_size(event_count, batch_size));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }
}

/// 验证空事件序列的处理
#[tokio::test]
async fn test_empty_event_sequence() {
    let appender = Arc::new(RecordingAppender::new("test"));
    let config = AsyncRuntimeConfig::default().with_syslog_enabled(false);
    let mut runtime =
        AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>]).unwrap();

    // 不发送任何事件，直接关闭
    runtime.shutdown().await.unwrap();

    // 应该没有记录任何事件
    assert_eq!(appender.get_event_count(), 0);
}

/// 验证单个事件的完整性
#[tokio::test]
async fn test_single_event_completeness() {
    let appender = Arc::new(RecordingAppender::new("test"));
    let config = AsyncRuntimeConfig::default()
        .with_batch(BatchConfig::new(100, 100))
        .with_syslog_enabled(false);
    let mut runtime =
        AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>]).unwrap();

    let event = LogEvent::new(Level::Info, "test", "[ID:0] single event");
    runtime.send(event).unwrap();

    runtime.shutdown().await.unwrap();

    assert_eq!(appender.get_event_count(), 1);
    let events = appender.get_events();
    assert!(events[0].contains("[ID:0]"));
}

/// 验证大量事件的完整性
#[tokio::test]
async fn test_large_event_sequence_completeness() {
    let appender = Arc::new(RecordingAppender::new("test"));
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(10000))
        .with_batch(BatchConfig::new(100, 50))
        .with_syslog_enabled(false);
    let mut runtime =
        AsyncRuntime::new(config, vec![appender.clone() as Arc<dyn Appender>]).unwrap();

    let event_count = 1000;
    for i in 0..event_count {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] large test", i));
        runtime.send(event).unwrap();
    }

    runtime.shutdown().await.unwrap();

    // 验证所有事件都被记录
    assert_eq!(appender.get_event_count(), event_count);

    // 验证无重复
    let events = appender.get_events();
    let ids: Vec<usize> = events.iter().filter_map(|msg| extract_id(msg)).collect();
    let unique_ids: HashSet<usize> = ids.iter().cloned().collect();
    assert_eq!(ids.len(), unique_ids.len());
}

/// 验证多个 Appender 都收到完整的事件
#[tokio::test]
async fn test_multiple_appenders_completeness() {
    let appender1 = Arc::new(RecordingAppender::new("test1"));
    let appender2 = Arc::new(RecordingAppender::new("test2"));
    let config = AsyncRuntimeConfig::default()
        .with_batch(BatchConfig::new(10, 100))
        .with_syslog_enabled(false);
    let mut runtime = AsyncRuntime::new(
        config,
        vec![
            appender1.clone() as Arc<dyn Appender>,
            appender2.clone() as Arc<dyn Appender>,
        ],
    )
    .unwrap();

    let event_count = 50;
    for i in 0..event_count {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] multi appender", i));
        runtime.send(event).unwrap();
    }

    runtime.shutdown().await.unwrap();

    // 两个 Appender 都应该收到所有事件
    assert_eq!(appender1.get_event_count(), event_count);
    assert_eq!(appender2.get_event_count(), event_count);

    // 验证内容一致
    let events1 = appender1.get_events();
    let events2 = appender2.get_events();
    assert_eq!(events1, events2);
}
