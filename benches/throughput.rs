//! 吞吐量基准测试
//!
//! 测试 log4r 日志系统的性能，包括：
//! - 单线程吞吐量
//! - 多线程并发性能
//! - 格式化性能
//! - 批处理性能
//!
//! # Requirements
//!
//! - NF001: 并发性能（500-1000 并发任务）
//! - NF002: 吞吐量性能
//! - NF003: 响应时间
//! - NF004: 内存使用
//! - NF005: 性能扩展性
//! - F010: 性能优化

use criterion::{criterion_group, criterion_main, BenchmarkId, Criterion, Throughput};
use log4r::event::{LogEvent, Value};
use log4r::format::json::JsonFormatter;
use log4r::format::text::TextFormatter;
use log4r::format::Formatter;
use log4r::level::Level;
use std::collections::HashMap;
use std::hint::black_box;

// ============================================================================
// 辅助函数
// ============================================================================

/// 创建一个简单的日志事件
fn create_simple_event() -> LogEvent {
    LogEvent::new(Level::Info, "bench::module", "This is a benchmark message")
}

/// 创建一个带结构化字段的日志事件
fn create_structured_event() -> LogEvent {
    let mut fields = HashMap::new();
    fields.insert("user_id".to_string(), Value::Int(12345));
    fields.insert(
        "request_id".to_string(),
        Value::String("req-abc-123".to_string()),
    );
    fields.insert("duration_ms".to_string(), Value::Float(42.5));
    fields.insert("success".to_string(), Value::Bool(true));

    LogEvent::builder()
        .level(Level::Info)
        .target("bench::api")
        .message("Request processed successfully")
        .fields(fields)
        .build()
}

/// 创建一个带位置信息的日志事件
fn create_event_with_location() -> LogEvent {
    let mut event = create_simple_event();
    event.location = Some(log4r::event::Location::new(
        "src/bench.rs",
        42,
        "bench::module",
    ));
    event
}

// ============================================================================
// 日志级别基准测试
// ============================================================================

/// 测试日志级别比较性能
fn bench_level_comparison(c: &mut Criterion) {
    let mut group = c.benchmark_group("level_comparison");

    group.bench_function("level_ordering", |b| {
        let level1 = Level::Info;
        let level2 = Level::Error;
        b.iter(|| black_box(black_box(level1) < black_box(level2)))
    });

    group.bench_function("level_from_str", |b| {
        b.iter(|| black_box(Level::from_str_ignore_case(black_box("INFO"))))
    });

    group.bench_function("level_to_str", |b| {
        let level = Level::Info;
        b.iter(|| black_box(black_box(level).as_str()))
    });

    group.finish();
}

// ============================================================================
// 日志事件创建基准测试
// ============================================================================

/// 测试日志事件创建性能
fn bench_event_creation(c: &mut Criterion) {
    let mut group = c.benchmark_group("event_creation");

    group.bench_function("simple_event", |b| {
        b.iter(|| {
            black_box(LogEvent::new(
                Level::Info,
                "bench::module",
                "Benchmark message",
            ))
        })
    });

    group.bench_function("event_with_fields", |b| {
        b.iter(|| black_box(create_structured_event()))
    });

    group.bench_function("event_builder", |b| {
        b.iter(|| {
            black_box(
                LogEvent::builder()
                    .level(Level::Info)
                    .target("bench::module")
                    .message("Benchmark message")
                    .build(),
            )
        })
    });

    group.finish();
}

// ============================================================================
// 文本格式化基准测试
// ============================================================================

/// 测试文本格式化性能
fn bench_text_formatting(c: &mut Criterion) {
    let mut group = c.benchmark_group("text_formatting");
    let formatter = TextFormatter::new();

    // 简单事件格式化
    group.bench_function("format_simple", |b| {
        let event = create_simple_event();
        b.iter(|| black_box(formatter.format(black_box(&event))))
    });

    // 带位置信息的事件格式化
    let formatter_with_loc = TextFormatter::with_location();
    group.bench_function("format_with_location", |b| {
        let event = create_event_with_location();
        b.iter(|| black_box(formatter_with_loc.format(black_box(&event))))
    });

    // 解析性能
    group.bench_function("parse_simple", |b| {
        let event = create_simple_event();
        let formatted = formatter.format(&event).unwrap();
        b.iter(|| black_box(formatter.parse(black_box(&formatted))))
    });

    // 往返性能
    group.bench_function("roundtrip", |b| {
        let event = create_simple_event();
        b.iter(|| {
            let formatted = formatter.format(&event).unwrap();
            black_box(formatter.parse(&formatted))
        })
    });

    group.finish();
}

// ============================================================================
// JSON 格式化基准测试
// ============================================================================

/// 测试 JSON 格式化性能
fn bench_json_formatting(c: &mut Criterion) {
    let mut group = c.benchmark_group("json_formatting");
    let formatter = JsonFormatter::new();
    let formatter_pretty = JsonFormatter::pretty();

    // 简单事件格式化（紧凑）
    group.bench_function("format_compact", |b| {
        let event = create_simple_event();
        b.iter(|| black_box(formatter.format(black_box(&event))))
    });

    // 简单事件格式化（美化）
    group.bench_function("format_pretty", |b| {
        let event = create_simple_event();
        b.iter(|| black_box(formatter_pretty.format(black_box(&event))))
    });

    // 带结构化字段的事件格式化
    group.bench_function("format_structured", |b| {
        let event = create_structured_event();
        b.iter(|| black_box(formatter.format(black_box(&event))))
    });

    // 解析性能
    group.bench_function("parse_simple", |b| {
        let event = create_simple_event();
        let formatted = formatter.format(&event).unwrap();
        b.iter(|| black_box(formatter.parse(black_box(&formatted))))
    });

    // 解析带字段的 JSON
    group.bench_function("parse_structured", |b| {
        let event = create_structured_event();
        let formatted = formatter.format(&event).unwrap();
        b.iter(|| black_box(formatter.parse(black_box(&formatted))))
    });

    // 往返性能
    group.bench_function("roundtrip", |b| {
        let event = create_simple_event();
        b.iter(|| {
            let formatted = formatter.format(&event).unwrap();
            black_box(formatter.parse(&formatted))
        })
    });

    group.finish();
}

// ============================================================================
// 吞吐量基准测试
// ============================================================================

/// 测试单线程吞吐量
fn bench_single_thread_throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("single_thread_throughput");
    let formatter = TextFormatter::new();

    // 测试不同批量大小的吞吐量
    for batch_size in [10, 100, 1000].iter() {
        group.throughput(Throughput::Elements(*batch_size as u64));
        group.bench_with_input(
            BenchmarkId::new("text_format", batch_size),
            batch_size,
            |b, &size| {
                let events: Vec<LogEvent> = (0..size)
                    .map(|i| LogEvent::new(Level::Info, "bench", format!("Message {}", i)))
                    .collect();
                b.iter(|| {
                    for event in &events {
                        black_box(formatter.format(event).unwrap());
                    }
                })
            },
        );
    }

    let json_formatter = JsonFormatter::new();
    for batch_size in [10, 100, 1000].iter() {
        group.throughput(Throughput::Elements(*batch_size as u64));
        group.bench_with_input(
            BenchmarkId::new("json_format", batch_size),
            batch_size,
            |b, &size| {
                let events: Vec<LogEvent> = (0..size)
                    .map(|i| LogEvent::new(Level::Info, "bench", format!("Message {}", i)))
                    .collect();
                b.iter(|| {
                    for event in &events {
                        black_box(json_formatter.format(event).unwrap());
                    }
                })
            },
        );
    }

    group.finish();
}

/// 测试多线程并发性能
fn bench_multi_thread_throughput(c: &mut Criterion) {
    let mut group = c.benchmark_group("multi_thread_throughput");
    group.sample_size(50); // 减少样本数以加快测试

    // 测试不同线程数的并发性能
    for thread_count in [2, 4, 8].iter() {
        let events_per_thread = 100;
        group.throughput(Throughput::Elements(
            (*thread_count * events_per_thread) as u64,
        ));

        group.bench_with_input(
            BenchmarkId::new("concurrent_format", thread_count),
            thread_count,
            |b, &threads| {
                b.iter(|| {
                    let handles: Vec<_> = (0..threads)
                        .map(|t| {
                            std::thread::spawn(move || {
                                let formatter = TextFormatter::new();
                                for i in 0..events_per_thread {
                                    let event = LogEvent::new(
                                        Level::Info,
                                        format!("thread-{}", t),
                                        format!("Message {}", i),
                                    );
                                    black_box(formatter.format(&event).unwrap());
                                }
                            })
                        })
                        .collect();

                    for handle in handles {
                        handle.join().unwrap();
                    }
                })
            },
        );
    }

    group.finish();
}

// ============================================================================
// 消息大小基准测试
// ============================================================================

/// 测试不同消息大小的性能
fn bench_message_sizes(c: &mut Criterion) {
    let mut group = c.benchmark_group("message_sizes");
    let formatter = TextFormatter::new();

    // 测试不同消息大小
    for size in [64, 256, 1024, 4096].iter() {
        let message: String = "x".repeat(*size);
        group.throughput(Throughput::Bytes(*size as u64));

        group.bench_with_input(BenchmarkId::new("text_format", size), &message, |b, msg| {
            let event = LogEvent::new(Level::Info, "bench", msg.clone());
            b.iter(|| black_box(formatter.format(black_box(&event))))
        });
    }

    let json_formatter = JsonFormatter::new();
    for size in [64, 256, 1024, 4096].iter() {
        let message: String = "x".repeat(*size);
        group.throughput(Throughput::Bytes(*size as u64));

        group.bench_with_input(BenchmarkId::new("json_format", size), &message, |b, msg| {
            let event = LogEvent::new(Level::Info, "bench", msg.clone());
            b.iter(|| black_box(json_formatter.format(black_box(&event))))
        });
    }

    group.finish();
}

// ============================================================================
// 结构化字段基准测试
// ============================================================================

/// 测试不同字段数量的性能
fn bench_field_counts(c: &mut Criterion) {
    let mut group = c.benchmark_group("field_counts");
    let formatter = JsonFormatter::new();

    // 测试不同字段数量
    for field_count in [0, 5, 10, 20].iter() {
        group.bench_with_input(
            BenchmarkId::new("json_format", field_count),
            field_count,
            |b, &count| {
                let mut fields = HashMap::new();
                for i in 0..count {
                    fields.insert(format!("field_{}", i), Value::Int(i as i64));
                }
                let event = LogEvent::builder()
                    .level(Level::Info)
                    .target("bench")
                    .message("Message with fields")
                    .fields(fields)
                    .build();

                b.iter(|| black_box(formatter.format(black_box(&event))))
            },
        );
    }

    group.finish();
}

// ============================================================================
// 级别过滤基准测试
// ============================================================================

/// 测试级别过滤性能
fn bench_level_filtering(c: &mut Criterion) {
    use log4r::filter::level::LevelFilter;
    use log4r::filter::Filter;

    let mut group = c.benchmark_group("level_filtering");

    let filter = LevelFilter::new(Level::Info);

    // 测试通过过滤的事件
    group.bench_function("filter_pass", |b| {
        let event = LogEvent::new(Level::Error, "bench", "Error message");
        b.iter(|| black_box(filter.filter(black_box(&event))))
    });

    // 测试被过滤的事件
    group.bench_function("filter_reject", |b| {
        let event = LogEvent::new(Level::Debug, "bench", "Debug message");
        b.iter(|| black_box(filter.filter(black_box(&event))))
    });

    group.finish();
}

// ============================================================================
// 内存分配基准测试
// ============================================================================

/// 测试内存分配性能
fn bench_memory_allocation(c: &mut Criterion) {
    let mut group = c.benchmark_group("memory_allocation");

    // 测试事件克隆性能
    group.bench_function("event_clone", |b| {
        let event = create_structured_event();
        b.iter(|| black_box(black_box(&event).clone()))
    });

    // 测试字符串分配
    group.bench_function("string_allocation", |b| {
        b.iter(|| {
            let s = format!(
                "{} {} {} {}",
                "2025-12-11 14:30:45.123", "INFO", "bench::module", "This is a benchmark message"
            );
            black_box(s)
        })
    });

    // 测试 HashMap 分配
    group.bench_function("hashmap_allocation", |b| {
        b.iter(|| {
            let mut fields = HashMap::new();
            fields.insert("key1".to_string(), Value::Int(1));
            fields.insert("key2".to_string(), Value::String("value".to_string()));
            fields.insert("key3".to_string(), Value::Bool(true));
            black_box(fields)
        })
    });

    group.finish();
}

// ============================================================================
// 基准测试组定义
// ============================================================================

criterion_group!(
    benches,
    bench_level_comparison,
    bench_event_creation,
    bench_text_formatting,
    bench_json_formatting,
    bench_single_thread_throughput,
    bench_multi_thread_throughput,
    bench_message_sizes,
    bench_field_counts,
    bench_level_filtering,
    bench_memory_allocation,
);

criterion_main!(benches);
