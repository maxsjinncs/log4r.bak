//! 文本格式化属性测试
//!
//! 验证文本格式化器的往返正确性属性。

use log4r::event::{Location, LogEvent};
use log4r::format::text::TextFormatter;
use log4r::format::Formatter;
use log4r::level::Level;
use proptest::prelude::*;
use std::collections::HashMap;
use time::{Date, Month, OffsetDateTime, Time};

/// 生成任意日志级别的策略
fn arb_level() -> impl Strategy<Value = Level> {
    prop_oneof![
        Just(Level::Trace),
        Just(Level::Debug),
        Just(Level::Info),
        Just(Level::Warn),
        Just(Level::Error),
        Just(Level::Fatal),
    ]
}

/// 生成有效的年份（2000-2099）
fn arb_year() -> impl Strategy<Value = i32> {
    2000i32..2100i32
}

/// 生成有效的月份
fn arb_month() -> impl Strategy<Value = Month> {
    prop_oneof![
        Just(Month::January),
        Just(Month::February),
        Just(Month::March),
        Just(Month::April),
        Just(Month::May),
        Just(Month::June),
        Just(Month::July),
        Just(Month::August),
        Just(Month::September),
        Just(Month::October),
        Just(Month::November),
        Just(Month::December),
    ]
}

/// 生成有效的日期（1-28，避免月份边界问题）
fn arb_day() -> impl Strategy<Value = u8> {
    1u8..=28u8
}

/// 生成有效的小时（0-23）
fn arb_hour() -> impl Strategy<Value = u8> {
    0u8..24u8
}

/// 生成有效的分钟/秒（0-59）
fn arb_minute_second() -> impl Strategy<Value = u8> {
    0u8..60u8
}

/// 生成有效的毫秒（0-999）
fn arb_millisecond() -> impl Strategy<Value = u16> {
    0u16..1000u16
}

/// 生成有效的时间戳
fn arb_timestamp() -> impl Strategy<Value = OffsetDateTime> {
    (
        arb_year(),
        arb_month(),
        arb_day(),
        arb_hour(),
        arb_minute_second(),
        arb_minute_second(),
        arb_millisecond(),
    )
        .prop_map(|(year, month, day, hour, minute, second, milli)| {
            let date = Date::from_calendar_date(year, month, day).unwrap();
            let time = Time::from_hms_milli(hour, minute, second, milli).unwrap();
            OffsetDateTime::new_utc(date, time)
        })
}

/// 生成有效的线程名称
/// 线程名称不能包含 '@', '[', ']', ' - ' 等分隔符，以避免解析歧义
fn arb_thread_name() -> impl Strategy<Value = String> {
    // 使用字母数字和连字符，避免特殊字符
    "[a-zA-Z][a-zA-Z0-9_-]{0,15}".prop_map(|s| s.to_string())
}

/// 生成有效的目标模块名称
/// 目标名称不能包含 ' - ' 分隔符
fn arb_target() -> impl Strategy<Value = String> {
    // 使用类似 Rust 模块路径的格式
    "[a-z][a-z0-9_]*(::([a-z][a-z0-9_]*)){0,3}".prop_map(|s| s.to_string())
}

/// 生成有效的日志消息
/// 消息不能包含 " (at " 后缀模式，以避免与位置信息解析冲突
fn arb_message() -> impl Strategy<Value = String> {
    // 使用基本的 ASCII 字符，避免特殊模式
    "[a-zA-Z0-9 .,!?:;'\"\\-_+=]{0,100}"
        .prop_filter("message should not contain location pattern", |s| {
            !s.contains(" (at ")
        })
}

/// 生成有效的文件路径（用于位置信息）
fn arb_file_path() -> impl Strategy<Value = String> {
    // 简单的文件路径格式
    "src/[a-z][a-z0-9_]*/[a-z][a-z0-9_]*\\.rs".prop_map(|s| s.to_string())
}

/// 生成有效的行号
fn arb_line() -> impl Strategy<Value = u32> {
    1u32..10000u32
}

/// 生成可选的位置信息
fn arb_location() -> impl Strategy<Value = Option<Location>> {
    prop_oneof![
        Just(None),
        (arb_file_path(), arb_line())
            .prop_map(|(file, line)| { Some(Location::new_owned(file, line, String::new())) })
    ]
}

/// 生成有效的日志事件（不含位置信息）
fn arb_log_event() -> impl Strategy<Value = LogEvent> {
    (
        arb_timestamp(),
        arb_level(),
        arb_thread_name(),
        arb_target(),
        arb_message(),
    )
        .prop_map(
            |(timestamp, level, thread_name, target, message)| LogEvent {
                timestamp,
                level,
                thread_id: std::thread::current().id(),
                thread_name: Some(thread_name),
                target,
                message,
                fields: HashMap::new(),
                location: None,
            },
        )
}

/// 生成有效的日志事件（含位置信息）
fn arb_log_event_with_location() -> impl Strategy<Value = LogEvent> {
    (
        arb_timestamp(),
        arb_level(),
        arb_thread_name(),
        arb_target(),
        arb_message(),
        arb_location(),
    )
        .prop_map(
            |(timestamp, level, thread_name, target, message, location)| LogEvent {
                timestamp,
                level,
                thread_id: std::thread::current().id(),
                thread_name: Some(thread_name),
                target,
                message,
                fields: HashMap::new(),
                location,
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 4: Log Entry Text Round-Trip**
    ///
    /// *For any* valid log event, serializing to text format and parsing back
    /// SHALL preserve timestamp, thread ID, level, and message
    ///
    /// **Validates: Requirements 2.6**
    #[test]
    fn prop_text_format_roundtrip(event in arb_log_event()) {
        let formatter = TextFormatter::new();

        // 格式化日志事件
        let formatted = formatter.format(&event)
            .expect("Formatting should succeed");

        // 解析回日志事件
        let parsed = formatter.parse(&formatted)
            .expect("Parsing should succeed");

        // 验证时间戳（精确到毫秒）
        prop_assert_eq!(
            parsed.timestamp.year(), event.timestamp.year(),
            "Year mismatch: formatted='{}', original={:?}, parsed={:?}",
            formatted, event.timestamp, parsed.timestamp
        );
        prop_assert_eq!(
            parsed.timestamp.month(), event.timestamp.month(),
            "Month mismatch"
        );
        prop_assert_eq!(
            parsed.timestamp.day(), event.timestamp.day(),
            "Day mismatch"
        );
        prop_assert_eq!(
            parsed.timestamp.hour(), event.timestamp.hour(),
            "Hour mismatch"
        );
        prop_assert_eq!(
            parsed.timestamp.minute(), event.timestamp.minute(),
            "Minute mismatch"
        );
        prop_assert_eq!(
            parsed.timestamp.second(), event.timestamp.second(),
            "Second mismatch"
        );
        prop_assert_eq!(
            parsed.timestamp.millisecond(), event.timestamp.millisecond(),
            "Millisecond mismatch"
        );

        // 验证线程标识符
        // 注意：解析后的 thread_name 应该与原始的 thread_name 匹配
        prop_assert_eq!(
            &parsed.thread_name, &event.thread_name,
            "Thread name mismatch: formatted='{}'", formatted
        );

        // 验证日志级别
        prop_assert_eq!(
            parsed.level, event.level,
            "Level mismatch: formatted='{}'", formatted
        );

        // 验证消息
        prop_assert_eq!(
            &parsed.message, &event.message,
            "Message mismatch: formatted='{}'", formatted
        );

        // 验证目标模块
        prop_assert_eq!(
            &parsed.target, &event.target,
            "Target mismatch: formatted='{}'", formatted
        );
    }

    /// 验证带位置信息的日志事件往返
    #[test]
    fn prop_text_format_roundtrip_with_location(event in arb_log_event_with_location()) {
        let formatter = TextFormatter::with_location();

        // 格式化日志事件
        let formatted = formatter.format(&event)
            .expect("Formatting should succeed");

        // 解析回日志事件
        let parsed = formatter.parse(&formatted)
            .expect("Parsing should succeed");

        // 验证核心字段
        prop_assert_eq!(parsed.level, event.level, "Level mismatch");
        prop_assert_eq!(parsed.target, event.target, "Target mismatch");
        prop_assert_eq!(parsed.message, event.message, "Message mismatch");

        // 验证位置信息
        match (&event.location, &parsed.location) {
            (Some(orig), Some(parsed_loc)) => {
                prop_assert_eq!(
                    parsed_loc.file.as_ref(), orig.file.as_ref(),
                    "Location file mismatch"
                );
                prop_assert_eq!(
                    parsed_loc.line, orig.line,
                    "Location line mismatch"
                );
            }
            (None, None) => {
                // 两者都没有位置信息，正确
            }
            _ => {
                prop_assert!(false, "Location presence mismatch: original={:?}, parsed={:?}",
                    event.location, parsed.location);
            }
        }
    }
}

/// 验证所有日志级别的往返一致性
#[test]
fn test_all_levels_text_roundtrip() {
    let formatter = TextFormatter::new();

    for level in Level::ALL {
        let event = LogEvent {
            timestamp: OffsetDateTime::new_utc(
                Date::from_calendar_date(2025, Month::December, 11).unwrap(),
                Time::from_hms_milli(14, 30, 45, 123).unwrap(),
            ),
            level,
            thread_id: std::thread::current().id(),
            thread_name: Some("test-thread".to_string()),
            target: "test::module".to_string(),
            message: "Test message".to_string(),
            fields: HashMap::new(),
            location: None,
        };

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();

        assert_eq!(parsed.level, level, "Level mismatch for {:?}", level);
        assert_eq!(parsed.message, event.message);
        assert_eq!(parsed.target, event.target);
    }
}

/// 验证边界时间戳的往返
#[test]
fn test_edge_timestamps_roundtrip() {
    let formatter = TextFormatter::new();

    let edge_cases = vec![
        // 午夜
        OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::January, 1).unwrap(),
            Time::from_hms_milli(0, 0, 0, 0).unwrap(),
        ),
        // 一天结束前
        OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::December, 31).unwrap(),
            Time::from_hms_milli(23, 59, 59, 999).unwrap(),
        ),
        // 单位数值
        OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::January, 5).unwrap(),
            Time::from_hms_milli(3, 7, 9, 1).unwrap(),
        ),
    ];

    for timestamp in edge_cases {
        let event = LogEvent {
            timestamp,
            level: Level::Info,
            thread_id: std::thread::current().id(),
            thread_name: Some("main".to_string()),
            target: "test".to_string(),
            message: "test".to_string(),
            fields: HashMap::new(),
            location: None,
        };

        let formatted = formatter.format(&event).unwrap();
        let parsed = formatter.parse(&formatted).unwrap();

        assert_eq!(parsed.timestamp.year(), timestamp.year());
        assert_eq!(parsed.timestamp.month(), timestamp.month());
        assert_eq!(parsed.timestamp.day(), timestamp.day());
        assert_eq!(parsed.timestamp.hour(), timestamp.hour());
        assert_eq!(parsed.timestamp.minute(), timestamp.minute());
        assert_eq!(parsed.timestamp.second(), timestamp.second());
        assert_eq!(parsed.timestamp.millisecond(), timestamp.millisecond());
    }
}
