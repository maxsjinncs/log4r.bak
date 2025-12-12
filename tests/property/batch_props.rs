//! 批处理属性测试
//!
//! 验证批处理器的正确性属性：
//! - Property 7: 批处理顺序保持
//! - Property 8: 批处理无重复
//! - Property 9: 批处理无丢失

use async_trait::async_trait;
use log4r::appender::{Appender, HealthStatus};
use log4r::async_runtime::batch::{BatchConfig, BatchProcessor};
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
    /// 记录接收到的事件（按顺序）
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

/// 测试批处理顺序保持的辅助函数
async fn test_batch_order_preserved(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建批处理器，使用较大的批量大小以避免自动刷新
    let config = BatchConfig::new(100, 10000);
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 生成带唯一 ID 的事件
    let events: Vec<LogEvent> = (0..event_count)
        .map(|i| LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i)))
        .collect();

    // 记录原始顺序
    let original_order: Vec<usize> = (0..event_count).collect();

    // 提交所有事件
    for event in events {
        processor.process(event).await.map_err(|e| e.to_string())?;
    }

    // 刷新
    processor.flush().await.map_err(|e| e.to_string())?;

    // 获取记录的事件
    let recorded = appender.get_events();

    // 提取 ID 并验证顺序
    let recorded_order: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();

    if original_order != recorded_order {
        return Err(format!(
            "Order mismatch: original={:?}, recorded={:?}",
            original_order, recorded_order
        ));
    }

    Ok(())
}

/// 测试批处理无重复的辅助函数
async fn test_batch_no_duplicates(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建批处理器
    let config = BatchConfig::new(100, 10000);
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 生成带唯一 ID 的事件
    let events: Vec<LogEvent> = (0..event_count)
        .map(|i| LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i)))
        .collect();

    // 提交所有事件
    for event in events {
        processor.process(event).await.map_err(|e| e.to_string())?;
    }

    // 刷新
    processor.flush().await.map_err(|e| e.to_string())?;

    // 获取记录的事件
    let recorded = appender.get_events();

    // 提取 ID
    let recorded_ids: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();

    // 检查是否有重复
    let unique_ids: HashSet<usize> = recorded_ids.iter().cloned().collect();

    if recorded_ids.len() != unique_ids.len() {
        return Err(format!(
            "Duplicates found: recorded_ids={:?}, unique_count={}",
            recorded_ids,
            unique_ids.len()
        ));
    }

    Ok(())
}

/// 测试批处理无丢失的辅助函数
async fn test_batch_no_loss(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建批处理器
    let config = BatchConfig::new(100, 10000);
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 生成带唯一 ID 的事件
    let events: Vec<LogEvent> = (0..event_count)
        .map(|i| LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i)))
        .collect();

    let submitted_count = events.len();

    // 提交所有事件
    for event in events {
        processor.process(event).await.map_err(|e| e.to_string())?;
    }

    // 刷新
    processor.flush().await.map_err(|e| e.to_string())?;

    // 获取记录的事件数量
    let recorded_count = appender.get_event_count();

    if submitted_count != recorded_count {
        return Err(format!(
            "Event loss detected: submitted={}, recorded={}",
            submitted_count, recorded_count
        ));
    }

    Ok(())
}

/// 测试批量提交顺序保持的辅助函数
async fn test_batch_submit_order_preserved(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建批处理器
    let config = BatchConfig::new(100, 10000);
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 生成带唯一 ID 的事件
    let events: Vec<LogEvent> = (0..event_count)
        .map(|i| LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i)))
        .collect();

    // 记录原始顺序
    let original_order: Vec<usize> = (0..event_count).collect();

    // 使用 process_batch 批量提交
    processor
        .process_batch(events)
        .await
        .map_err(|e| e.to_string())?;

    // 刷新
    processor.flush().await.map_err(|e| e.to_string())?;

    // 获取记录的事件
    let recorded = appender.get_events();

    // 提取 ID 并验证顺序
    let recorded_order: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();

    if original_order != recorded_order {
        return Err(format!(
            "Order mismatch in batch submit: original={:?}, recorded={:?}",
            original_order, recorded_order
        ));
    }

    Ok(())
}

/// 测试自动刷新时顺序和完整性的辅助函数
async fn test_batch_auto_flush_preserves_order(event_count: usize) -> Result<(), String> {
    // 创建记录 Appender
    let appender = Arc::new(RecordingAppender::new("test"));

    // 创建批处理器，使用较小的批量大小以触发自动刷新
    let batch_size = 5;
    let config = BatchConfig::new(batch_size, 10000);
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 生成带唯一 ID 的事件
    let events: Vec<LogEvent> = (0..event_count)
        .map(|i| LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i)))
        .collect();

    // 记录原始顺序
    let original_order: Vec<usize> = (0..event_count).collect();
    let submitted_count = events.len();

    // 提交所有事件（会触发多次自动刷新）
    for event in events {
        processor.process(event).await.map_err(|e| e.to_string())?;
    }

    // 最终刷新
    processor.flush().await.map_err(|e| e.to_string())?;

    // 获取记录的事件
    let recorded = appender.get_events();

    // 提取 ID 并验证顺序
    let recorded_order: Vec<usize> = recorded.iter().filter_map(|msg| extract_id(msg)).collect();

    // 验证顺序
    if original_order != recorded_order {
        return Err(format!(
            "Order mismatch with auto-flush: original={:?}, recorded={:?}",
            original_order, recorded_order
        ));
    }

    // 验证无丢失
    if submitted_count != recorded.len() {
        return Err(format!(
            "Event loss with auto-flush: submitted={}, recorded={}",
            submitted_count,
            recorded.len()
        ));
    }

    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 7: Batch Processing Order Preservation**
    ///
    /// *For any* sequence of log events submitted to the batch processor,
    /// the flushed output SHALL maintain the same chronological order
    ///
    /// **Validates: Requirements 5.3**
    #[test]
    fn prop_batch_order_preserved(event_count in 1usize..50usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_batch_order_preserved(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// **Feature: rust-logging-library, Property 8: Batch Processing No Duplicates**
    ///
    /// *For any* sequence of unique log events submitted to the batch processor,
    /// the flushed output SHALL contain no duplicates
    ///
    /// **Validates: Requirements 5.4**
    #[test]
    fn prop_batch_no_duplicates(event_count in 1usize..50usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_batch_no_duplicates(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// **Feature: rust-logging-library, Property 9: Batch Processing No Loss**
    ///
    /// *For any* sequence of log events submitted to the batch processor,
    /// the count of flushed events SHALL equal the count of submitted events
    ///
    /// **Validates: Requirements 5.5**
    #[test]
    fn prop_batch_no_loss(event_count in 1usize..50usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_batch_no_loss(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：批量提交也保持顺序
    #[test]
    fn prop_batch_submit_order_preserved(event_count in 1usize..50usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_batch_submit_order_preserved(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：自动刷新时也保持顺序和完整性
    #[test]
    fn prop_batch_auto_flush_preserves_order(event_count in 10usize..30usize) {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_batch_auto_flush_preserves_order(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }
}

/// 验证关闭时刷新所有待处理事件
#[tokio::test]
async fn test_close_flushes_pending_events() {
    let appender = Arc::new(RecordingAppender::new("test"));
    let config = BatchConfig::new(100, 10000); // 大批量大小，不会自动刷新
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 提交一些事件
    for i in 0..10 {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i));
        processor.process(event).await.unwrap();
    }

    // 关闭处理器（应该刷新所有待处理事件）
    processor.close().await.unwrap();

    // 验证所有事件都被记录
    assert_eq!(appender.get_event_count(), 10);
}

/// 验证空批次刷新不会出错
#[tokio::test]
async fn test_empty_flush() {
    let appender = Arc::new(RecordingAppender::new("test"));
    let config = BatchConfig::default();
    let processor = BatchProcessor::new(config, vec![appender.clone()]);

    // 空刷新应该成功
    processor.flush().await.unwrap();
    assert_eq!(appender.get_event_count(), 0);
}

/// 验证多个 Appender 都收到相同的事件
#[tokio::test]
async fn test_multiple_appenders_receive_all_events() {
    let appender1 = Arc::new(RecordingAppender::new("test1"));
    let appender2 = Arc::new(RecordingAppender::new("test2"));
    let config = BatchConfig::new(100, 10000);
    let processor = BatchProcessor::new(config, vec![appender1.clone(), appender2.clone()]);

    // 提交事件
    for i in 0..10 {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] message", i));
        processor.process(event).await.unwrap();
    }

    processor.flush().await.unwrap();

    // 两个 Appender 都应该收到所有事件
    assert_eq!(appender1.get_event_count(), 10);
    assert_eq!(appender2.get_event_count(), 10);

    // 验证顺序一致
    let events1 = appender1.get_events();
    let events2 = appender2.get_events();
    assert_eq!(events1, events2);
}
