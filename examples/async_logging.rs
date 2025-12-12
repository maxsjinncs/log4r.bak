//! 异步日志示例
//!
//! 演示 log4r 的异步日志处理功能，包括：
//! - 异步日志写入（不阻塞主线程）
//! - 批量处理机制
//! - 多线程日志记录
//! - 队列监控
//! - 优雅关闭
//!
//! # 运行方式
//!
//! ```bash
//! cargo run --example async_logging
//! ```

use log4r::config::{
    AppenderConfig, AsyncConfig, BackpressureStrategy, ConsoleConfig, ConsoleTarget, FormatType,
    LogConfig,
};
use log4r::{debug, error, info, trace, warn, Level, Log4r};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[tokio::main]
async fn main() {
    println!("=== log4r 异步日志示例 ===\n");

    // ========================================================================
    // 配置异步日志系统
    // ========================================================================
    println!("--- 配置异步日志系统 ---");

    let config = LogConfig {
        level: Level::Trace,
        appenders: vec![AppenderConfig::Console(ConsoleConfig {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            level: Level::Debug,
            color: true,
            format: FormatType::Text,
        })],
        filters: vec![],
        async_config: AsyncConfig {
            // 队列容量：可以缓存的最大日志数量
            queue_capacity: 10000,
            // 批量大小：每次批量写入的日志数量
            batch_size: 50,
            // 刷新超时：即使批量未满，也会在此时间后刷新（毫秒）
            flush_timeout_ms: 500,
            // 背压策略：队列满时的处理方式
            // - Block: 阻塞等待（保证不丢失）
            // - Synchronous: 同步写入（不丢失但可能乱序）
            // - DiscardByLevel: 按级别丢弃低优先级日志
            backpressure: BackpressureStrategy::Block,
        },
        rolling: Default::default(),
        alerts: None,
    };

    Log4r::with_config(config).expect("初始化日志系统失败");

    info!("异步日志系统已初始化");
    info!("队列容量: 10000, 批量大小: 50, 刷新超时: 500ms");

    // ========================================================================
    // 演示异步写入（不阻塞主线程）
    // ========================================================================
    println!("\n--- 异步写入演示 ---");

    let start = std::time::Instant::now();

    // 快速发送多条日志
    for i in 0..100 {
        trace!("异步日志消息 #{}", i);
    }

    let elapsed = start.elapsed();
    info!("发送 100 条日志耗时: {:?}（异步，不等待写入完成）", elapsed);

    // 等待一下让日志处理完成
    tokio::time::sleep(Duration::from_millis(100)).await;

    // ========================================================================
    // 多线程日志记录
    // ========================================================================
    println!("\n--- 多线程日志记录 ---");

    let counter = Arc::new(AtomicUsize::new(0));
    let mut handles = vec![];

    // 启动多个线程同时记录日志
    for thread_id in 0..4 {
        let counter_clone = Arc::clone(&counter);
        let handle = thread::spawn(move || {
            for i in 0..25 {
                debug!("[线程 {}] 日志消息 #{}", thread_id, i);
                counter_clone.fetch_add(1, Ordering::SeqCst);
            }
        });
        handles.push(handle);
    }

    // 等待所有线程完成
    for handle in handles {
        handle.join().expect("线程执行失败");
    }

    let total = counter.load(Ordering::SeqCst);
    info!("多线程日志记录完成，共发送 {} 条日志", total);

    // ========================================================================
    // 队列监控
    // ========================================================================
    println!("\n--- 队列监控 ---");

    // 快速发送大量日志以填充队列
    for i in 0..500 {
        trace!("队列测试消息 #{}", i);
    }

    // 检查队列状态
    if let Some(queue_len) = Log4r::queue_len() {
        info!("当前队列长度: {}", queue_len);
    }

    if let Some(fill_ratio) = Log4r::queue_fill_ratio() {
        info!("队列填充率: {:.2}%", fill_ratio * 100.0);
    }

    // 等待队列处理
    tokio::time::sleep(Duration::from_millis(200)).await;

    if let Some(queue_len) = Log4r::queue_len() {
        info!("处理后队列长度: {}", queue_len);
    }

    // ========================================================================
    // 模拟高负载场景
    // ========================================================================
    println!("\n--- 高负载场景模拟 ---");

    let start = std::time::Instant::now();
    let log_count = 1000;

    for i in 0..log_count {
        match i % 5 {
            0 => trace!("高负载测试 - TRACE #{}", i),
            1 => debug!("高负载测试 - DEBUG #{}", i),
            2 => info!("高负载测试 - INFO #{}", i),
            3 => warn!("高负载测试 - WARN #{}", i),
            _ => error!("高负载测试 - ERROR #{}", i),
        }
    }

    let elapsed = start.elapsed();
    info!(
        "发送 {} 条日志耗时: {:?}，平均 {:.2} 微秒/条",
        log_count,
        elapsed,
        elapsed.as_micros() as f64 / log_count as f64
    );

    // ========================================================================
    // 背压策略演示
    // ========================================================================
    println!("\n--- 背压策略说明 ---");

    info!("当前背压策略: Block（阻塞等待）");
    info!("可选策略:");
    info!("  - Block: 队列满时阻塞，保证日志不丢失");
    info!("  - Synchronous: 队列满时同步写入，不丢失但可能乱序");
    info!("  - DiscardByLevel: 队列满时丢弃低优先级日志");

    // ========================================================================
    // 优雅关闭
    // ========================================================================
    println!("\n--- 优雅关闭 ---");

    // 发送一些最后的日志
    for i in 0..10 {
        info!("关闭前的日志 #{}", i);
    }

    info!("开始优雅关闭...");

    // 优雅关闭会等待所有缓冲的日志写入完成
    let start = std::time::Instant::now();
    Log4r::shutdown_async().await.expect("关闭日志系统失败");
    let elapsed = start.elapsed();

    println!("优雅关闭完成，耗时: {:?}", elapsed);
    println!("\n=== 示例结束 ===");
}
