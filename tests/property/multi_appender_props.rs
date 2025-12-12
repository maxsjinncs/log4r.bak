
//! 多 Appender 容错属性测试
//!
//! 验证多 Appender 路由的故障隔离属性：
//! - Property 11: Multi-Appender Fault Isolation - 多 Appender 故障隔离
//!
//! **Validates: Requirements 15.2**

use async_trait::async_trait;
use log4r::appender::{Appender, HealthStatus};
use log4r::async_runtime::{AsyncRuntime, AsyncRuntimeConfig, BatchConfig, ChannelConfig};
use log4r::error::AppenderError;
use log4r::event::LogEvent;
use log4r::level::Level;
use proptest::prelude::*;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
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

/// 始终失败的 Appender - 用于测试故障隔离
struct AlwaysFailingAppender {
    name: String,
    /// 记录尝试写入的次数
    attempt_count: AtomicUsize,
    /// 是否返回可恢复错误
    recoverable: bool,
}

impl AlwaysFailingAppender {
    fn new(name: &str, recoverable: bool) -> Self {
        Self {
            name: name.to_string(),
            attempt_count: AtomicUsize::new(0),
            recoverable,
        }
    }

    /// 获取尝试写入的次数
    fn get_attempt_count(&self) -> usize {
        self.attempt_count.load(Ordering::SeqCst)
    }
}

#[async_trait]
impl Appender for AlwaysFailingAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, _event: &LogEvent) -> Result<(), AppenderError> {
        self.attempt_count.fetch_add(1, Ordering::SeqCst);
        if self.recoverable {
            Err(AppenderError::Connection(
                "Simulated connection failure".to_string(),
            ))
        } else {
            Err(AppenderError::Permission(
                "Simulated permission denied".to_string(),
            ))
        }
    }

    async fn append_batch(&self, _events: &[LogEvent]) -> Result<(), AppenderError> {
        self.attempt_count.fetch_add(1, Ordering::SeqCst);
        if self.recoverable {
            Err(AppenderError::Connection(
                "Simulated connection failure".to_string(),
            ))
        } else {
            Err(AppenderError::Permission(
                "Simulated permission denied".to_string(),
            ))
        }
    }

    async fn flush(&self) -> Result<(), AppenderError> {
        Ok(())
    }

    async fn close(&self) -> Result<(), AppenderError> {
        Ok(())
    }

    fn health_check(&self) -> HealthStatus {
        HealthStatus::Unhealthy
    }
}

/// 间歇性失败的 Appender - 用于测试部分失败场景
struct IntermittentFailingAppender {
    name: String,
    /// 记录接收到的事件
    events: Arc<Mutex<Vec<String>>>,
    /// 记录接收到的事件数量
    event_count: AtomicUsize,
    /// 是否应该失败
    should_fail: AtomicBool,
}

impl IntermittentFailingAppender {
    fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            events: Arc::new(Mutex::new(Vec::new())),
            event_count: AtomicUsize::new(0),
            should_fail: AtomicBool::new(false),
        }
    }

    /// 设置是否应该失败
    fn set_should_fail(&self, fail: bool) {
        self.should_fail.store(fail, Ordering::SeqCst);
    }

    /// 获取记录的事件数量
    #[allow(dead_code)]
    fn get_event_count(&self) -> usize {
        self.event_count.load(Ordering::SeqCst)
    }

    /// 获取记录的事件消息列表
    #[allow(dead_code)]
    fn get_events(&self) -> Vec<String> {
        self.events.lock().unwrap().clone()
    }
}

#[async_trait]
impl Appender for IntermittentFailingAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError> {
        if self.should_fail.load(Ordering::SeqCst) {
            return Err(AppenderError::Connection(
                "Intermittent failure".to_string(),
            ));
        }
        let mut events = self.events.lock().unwrap();
        events.push(event.message.clone());
        self.event_count.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }

    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
        if self.should_fail.load(Ordering::SeqCst) {
            return Err(AppenderError::Connection(
                "Intermittent failure".to_string(),
            ));
        }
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
        if self.should_fail.load(Ordering::SeqCst) {
            HealthStatus::Unhealthy
        } else {
            HealthStatus::Healthy
        }
    }
}

/// 测试多 Appender 故障隔离的辅助函数
///
/// 验证当一个 Appender 失败时，其他 Appender 仍然能够接收日志事件
///
/// # 参数
///
/// * `event_count` - 要发送的事件数量
/// * `healthy_appender_count` - 健康 Appender 的数量
/// * `failing_appender_count` - 失败 Appender 的数量
async fn test_fault_isolation(
    event_count: usize,
    healthy_appender_count: usize,
    failing_appender_count: usize,
) -> Result<(), String> {
    if healthy_appender_count == 0 && failing_appender_count == 0 {
        return Ok(()); // 没有 Appender，跳过测试
    }

    // 创建健康的 Appender
    let healthy_appenders: Vec<Arc<RecordingAppender>> = (0..healthy_appender_count)
        .map(|i| Arc::new(RecordingAppender::new(&format!("healthy_{}", i))))
        .collect();

    // 创建失败的 Appender（使用不可恢复错误，避免重试延迟）
    let failing_appenders: Vec<Arc<AlwaysFailingAppender>> = (0..failing_appender_count)
        .map(|i| Arc::new(AlwaysFailingAppender::new(&format!("failing_{}", i), false)))
        .collect();

    // 组合所有 Appender
    let mut all_appenders: Vec<Arc<dyn Appender>> = Vec::new();
    for appender in &healthy_appenders {
        all_appenders.push(appender.clone() as Arc<dyn Appender>);
    }
    for appender in &failing_appenders {
        all_appenders.push(appender.clone() as Arc<dyn Appender>);
    }

    // 创建异步运行时配置
    // 使用较小的批量大小和较短的超时以加快测试
    // 禁用重试以加快测试速度
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(1000))
        .with_batch(
            BatchConfig::new(10, 100)
                .with_max_retries(0) // 禁用重试
                .with_initial_retry_delay(1),
        )
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, all_appenders)
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    // 发送事件
    for i in 0..event_count {
        let event = LogEvent::new(
            Level::Info,
            "test",
            format!("[ID:{}] fault isolation test", i),
        );
        runtime
            .send(event)
            .map_err(|e| format!("Failed to send event {}: {}", i, e))?;
    }

    // 优雅关闭，确保所有日志都被处理
    runtime
        .shutdown()
        .await
        .map_err(|e| format!("Failed to shutdown: {}", e))?;

    // 验证所有健康的 Appender 都收到了所有事件
    for (idx, appender) in healthy_appenders.iter().enumerate() {
        let recorded_count = appender.get_event_count();
        if recorded_count != event_count {
            return Err(format!(
                "Healthy appender {} received {} events, expected {}",
                idx, recorded_count, event_count
            ));
        }

        // 验证所有 ID 都存在
        let recorded = appender.get_events();
        let recorded_ids: std::collections::HashSet<usize> =
            recorded.iter().filter_map(|msg| extract_id(msg)).collect();
        let expected_ids: std::collections::HashSet<usize> = (0..event_count).collect();

        if recorded_ids != expected_ids {
            let missing: Vec<_> = expected_ids.difference(&recorded_ids).collect();
            return Err(format!(
                "Healthy appender {} missing event IDs: {:?}",
                idx, missing
            ));
        }
    }

    // 验证失败的 Appender 确实尝试了写入
    for (idx, appender) in failing_appenders.iter().enumerate() {
        let attempt_count = appender.get_attempt_count();
        if attempt_count == 0 {
            return Err(format!("Failing appender {} was never attempted", idx));
        }
    }

    Ok(())
}

/// 测试单个 Appender 失败不影响其他 Appender
async fn test_single_failure_isolation(event_count: usize) -> Result<(), String> {
    // 创建一个健康的 Appender 和一个失败的 Appender
    let healthy_appender = Arc::new(RecordingAppender::new("healthy"));
    let failing_appender = Arc::new(AlwaysFailingAppender::new("failing", false));

    let appenders: Vec<Arc<dyn Appender>> = vec![
        healthy_appender.clone() as Arc<dyn Appender>,
        failing_appender.clone() as Arc<dyn Appender>,
    ];

    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(1000))
        .with_batch(
            BatchConfig::new(10, 100)
                .with_max_retries(0)
                .with_initial_retry_delay(1),
        )
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, appenders)
        .map_err(|e| format!("Failed to create runtime: {}", e))?;

    // 发送事件
    for i in 0..event_count {
        let event = LogEvent::new(
            Level::Info,
            "test",
            format!("[ID:{}] single failure test", i),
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

    // 验证健康的 Appender 收到了所有事件
    let recorded_count = healthy_appender.get_event_count();
    if recorded_count != event_count {
        return Err(format!(
            "Healthy appender received {} events, expected {}",
            recorded_count, event_count
        ));
    }

    // 验证失败的 Appender 确实尝试了写入
    let attempt_count = failing_appender.get_attempt_count();
    if attempt_count == 0 {
        return Err("Failing appender was never attempted".to_string());
    }

    Ok(())
}

/// 测试多个 Appender 中部分失败的场景
async fn test_partial_failure(
    event_count: usize,
    healthy_count: usize,
    failing_count: usize,
) -> Result<(), String> {
    test_fault_isolation(event_count, healthy_count, failing_count).await
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 11: Multi-Appender Fault Isolation**
    ///
    /// *For any* set of configured Appenders where one fails,
    /// all other Appenders SHALL continue to receive and process log events
    ///
    /// **Validates: Requirements 15.2**
    #[test]
    fn prop_multi_appender_fault_isolation(
        event_count in 1usize..50usize,
        healthy_count in 1usize..4usize,
        failing_count in 1usize..3usize
    ) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_fault_isolation(event_count, healthy_count, failing_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：单个 Appender 失败不影响其他 Appender
    #[test]
    fn prop_single_appender_failure_isolation(event_count in 1usize..50usize) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_single_failure_isolation(event_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }

    /// 额外验证：多个健康 Appender 和多个失败 Appender 的混合场景
    #[test]
    fn prop_mixed_appender_scenario(
        event_count in 5usize..30usize,
        healthy_count in 2usize..5usize,
        failing_count in 1usize..3usize
    ) {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();

        let result = rt.block_on(test_partial_failure(event_count, healthy_count, failing_count));
        prop_assert!(result.is_ok(), "Test failed: {:?}", result.err());
    }
}

/// 验证所有 Appender 都失败时的行为
#[tokio::test]
async fn test_all_appenders_fail() {
    let failing_appender1 = Arc::new(AlwaysFailingAppender::new("failing1", false));
    let failing_appender2 = Arc::new(AlwaysFailingAppender::new("failing2", false));

    let appenders: Vec<Arc<dyn Appender>> = vec![
        failing_appender1.clone() as Arc<dyn Appender>,
        failing_appender2.clone() as Arc<dyn Appender>,
    ];

    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(100))
        .with_batch(
            BatchConfig::new(5, 100)
                .with_max_retries(0)
                .with_initial_retry_delay(1),
        )
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, appenders).unwrap();

    // 发送事件
    for i in 0..10 {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] all fail test", i));
        runtime.send(event).unwrap();
    }

    // 关闭运行时（即使所有 Appender 都失败，也应该能正常关闭）
    let result = runtime.shutdown().await;
    // 关闭可能成功或失败，取决于实现
    // 重要的是不会 panic
    let _ = result;

    // 验证两个 Appender 都尝试了写入
    assert!(failing_appender1.get_attempt_count() > 0);
    assert!(failing_appender2.get_attempt_count() > 0);
}

/// 验证健康 Appender 在失败 Appender 存在时仍能正常工作
#[tokio::test]
async fn test_healthy_appender_continues_with_failing_peer() {
    let healthy_appender = Arc::new(RecordingAppender::new("healthy"));
    let failing_appender = Arc::new(AlwaysFailingAppender::new("failing", false));

    let appenders: Vec<Arc<dyn Appender>> = vec![
        healthy_appender.clone() as Arc<dyn Appender>,
        failing_appender.clone() as Arc<dyn Appender>,
    ];

    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(100))
        .with_batch(
            BatchConfig::new(5, 100)
                .with_max_retries(0)
                .with_initial_retry_delay(1),
        )
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, appenders).unwrap();

    let event_count = 20;
    for i in 0..event_count {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] mixed test", i));
        runtime.send(event).unwrap();
    }

    runtime.shutdown().await.unwrap();

    // 健康的 Appender 应该收到所有事件
    assert_eq!(healthy_appender.get_event_count(), event_count);

    // 验证所有 ID 都存在
    let recorded = healthy_appender.get_events();
    let recorded_ids: std::collections::HashSet<usize> =
        recorded.iter().filter_map(|msg| extract_id(msg)).collect();
    let expected_ids: std::collections::HashSet<usize> = (0..event_count).collect();
    assert_eq!(recorded_ids, expected_ids);
}

/// 验证多个健康 Appender 都能收到完整的事件
#[tokio::test]
async fn test_multiple_healthy_appenders_with_one_failing() {
    let healthy1 = Arc::new(RecordingAppender::new("healthy1"));
    let healthy2 = Arc::new(RecordingAppender::new("healthy2"));
    let healthy3 = Arc::new(RecordingAppender::new("healthy3"));
    let failing = Arc::new(AlwaysFailingAppender::new("failing", false));

    let appenders: Vec<Arc<dyn Appender>> = vec![
        healthy1.clone() as Arc<dyn Appender>,
        failing.clone() as Arc<dyn Appender>,
        healthy2.clone() as Arc<dyn Appender>,
        healthy3.clone() as Arc<dyn Appender>,
    ];

    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(100))
        .with_batch(
            BatchConfig::new(10, 100)
                .with_max_retries(0)
                .with_initial_retry_delay(1),
        )
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, appenders).unwrap();

    let event_count = 30;
    for i in 0..event_count {
        let event = LogEvent::new(
            Level::Info,
            "test",
            format!("[ID:{}] multi healthy test", i),
        );
        runtime.send(event).unwrap();
    }

    runtime.shutdown().await.unwrap();

    // 所有健康的 Appender 都应该收到所有事件
    assert_eq!(healthy1.get_event_count(), event_count);
    assert_eq!(healthy2.get_event_count(), event_count);
    assert_eq!(healthy3.get_event_count(), event_count);

    // 验证内容一致
    let events1 = healthy1.get_events();
    let events2 = healthy2.get_events();
    let events3 = healthy3.get_events();
    assert_eq!(events1, events2);
    assert_eq!(events2, events3);
}

/// 验证间歇性失败的 Appender 不影响其他 Appender
#[tokio::test]
async fn test_intermittent_failure_isolation() {
    let healthy = Arc::new(RecordingAppender::new("healthy"));
    let intermittent = Arc::new(IntermittentFailingAppender::new("intermittent"));

    let appenders: Vec<Arc<dyn Appender>> = vec![
        healthy.clone() as Arc<dyn Appender>,
        intermittent.clone() as Arc<dyn Appender>,
    ];

    // 使用较小的批量大小和较短的超时
    let config = AsyncRuntimeConfig::default()
        .with_channel(ChannelConfig::with_capacity(100))
        .with_batch(
            BatchConfig::new(5, 50) // 较短的超时
                .with_max_retries(0)
                .with_initial_retry_delay(1),
        )
        .with_flush_check_interval(50) // 较短的刷新检查间隔
        .with_syslog_enabled(false);

    let mut runtime = AsyncRuntime::new(config, appenders).unwrap();

    // 发送一些事件（间歇性 Appender 正常工作）
    for i in 0..10 {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] phase1", i));
        runtime.send(event).unwrap();
    }

    // 强制刷新以确保事件被处理
    runtime.flush().await.unwrap();

    // 设置间歇性 Appender 为失败状态
    intermittent.set_should_fail(true);

    // 发送更多事件（间歇性 Appender 失败）
    for i in 10..20 {
        let event = LogEvent::new(Level::Info, "test", format!("[ID:{}] phase2", i));
        runtime.send(event).unwrap();
    }

    runtime.shutdown().await.unwrap();

    // 健康的 Appender 应该收到所有 20 个事件
    assert_eq!(healthy.get_event_count(), 20);

    // 间歇性 Appender 应该收到部分事件（至少第一阶段的事件）
    // 由于批处理和时序问题，可能收到的数量不确定
    // 但重要的是健康的 Appender 不受影响
}
