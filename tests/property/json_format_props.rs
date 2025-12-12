//! JSON 格式化属性测试
//!
//! 验证 JSON 格式化器的往返正确性属性。

use log4r::event::{Location, LogEvent, Value};
use log4r::format::json::JsonFormatter;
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
fn arb_thread_name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{0,15}".prop_map(|s| s.to_string())
}

/// 生成有效的目标模块名称
fn arb_target() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]*(::([a-z][a-z0-9_]*)){0,3}".prop_map(|s| s.to_string())
}

/// 生成有效的日志消息（JSON 安全字符串）
fn arb_message() -> impl Strategy<Value = String> {
    // 使用 ASCII 可打印字符，JSON 会正确转义特殊字符
    "[a-zA-Z0-9 .,!?:;'\\-_+=]{0,100}".prop_map(|s| s.to_string())
}

/// 生成有效的字段键名
fn arb_field_key() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]{0,15}".prop_map(|s| s.to_string())
}

/// 生成有效的 Value
fn arb_value() -> impl Strategy<Value = Value> {
    prop_oneof![
        "[a-zA-Z0-9 ]{0,50}".prop_map(Value::String),
        any::<i64>().prop_map(Value::Int),
        // 使用有限范围的浮点数，避免 NaN 和 Infinity
        (-1e10f64..1e10f64).prop_map(Value::Float),
        any::<bool>().prop_map(Value::Bool),
        Just(Value::Null),
    ]
}

/// 生成有效的结构化字段
fn arb_fields() -> impl Strategy<Value = HashMap<String, Value>> {
    prop::collection::hash_map(arb_field_key(), arb_value(), 0..5)
}

/// 生成有效的文件路径（用于位置信息）
fn arb_file_path() -> impl Strategy<Value = String> {
    "src/[a-z][a-z0-9_]*/[a-z][a-z0-9_]*\\.rs".prop_map(|s| s.to_string())
}

/// 生成有效的行号
fn arb_line() -> impl Strategy<Value = u32> {
    1u32..10000u32
}

/// 生成有效的模块路径
fn arb_module_path() -> impl Strategy<Value = String> {
    "[a-z][a-z0-9_]*(::([a-z][a-z0-9_]*)){0,2}".prop_map(|s| s.to_string())
}

/// 生成可选的位置信息
fn arb_location() -> impl Strategy<Value = Option<Location>> {
    prop_oneof![
        Just(None),
        (arb_file_path(), arb_line(), arb_module_path()).prop_map(|(file, line, module_path)| {
            Some(Location::new_owned(file, line, module_path))
        })
    ]
}

/// 生成有效的日志事件（不含结构化字段和位置信息）
fn arb_log_event_basic() -> impl Strategy<Value = LogEvent> {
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

/// 生成有效的日志事件（含结构化字段）
fn arb_log_event_with_fields() -> impl Strategy<Value = LogEvent> {
    (
        arb_timestamp(),
        arb_level(),
        arb_thread_name(),
        arb_target(),
        arb_message(),
        arb_fields(),
    )
        .prop_map(
            |(timestamp, level, thread_name, target, message, fields)| LogEvent {
                timestamp,
                level,
                thread_id: std::thread::current().id(),
                thread_name: Some(thread_name),
                target,
                message,
                fields,
                location: None,
            },
        )
}

/// 生成完整的日志事件（含结构化字段和位置信息）
fn arb_log_event_full() -> impl Strategy<Value = LogEvent> {
    (
        arb_timestamp(),
        arb_level(),
        arb_thread_name(),
        arb_target(),
        arb_message(),
        arb_fields(),
        arb_location(),
    )
        .prop_map(
            |(timestamp, level, thread_name, target, message, fields, location)| LogEvent {
                timestamp,
                level,
                thread_id: std::thread::current().id(),
                thread_name: Some(thread_name),
                target,
                message,
                fields,
                location,
            },
        )
}

/// 比较两个 Value，浮点数使用近似比较
/// JSON 序列化/反序列化过程中浮点数会有精度损失，使用相对误差比较
fn values_equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Float(fa), Value::Float(fb)) => {
            // 使用相对误差比较，容差为 1e-6
            let diff = (fa - fb).abs();
            let max_val = fa.abs().max(fb.abs());
            if max_val == 0.0 {
                diff < 1e-10
            } else {
                diff / max_val < 1e-6
            }
        }
        _ => a == b,
    }
}

/// 比较两个字段映射
fn fields_equal(a: &HashMap<String, Value>, b: &HashMap<String, Value>) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for (key, val_a) in a {
        match b.get(key) {
            Some(val_b) => {
                if !values_equal(val_a, val_b) {
                    return false;
                }
            }
            None => return false,
        }
    }
    true
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 10: JSON Structured Log Round-Trip**
    ///
    /// *For any* valid structured log event, serializing to JSON and parsing back
    /// SHALL produce an equivalent log event
    ///
    /// **Validates: Requirements 6.5**
    #[test]
    fn prop_json_format_roundtrip_basic(event in arb_log_event_basic()) {
        let formatter = JsonFormatter::new();

        // 格式化日志事件
        let formatted = formatter.format(&event)
            .expect("Formatting should succeed");

        // 验证输出是有效的 JSON
        let _: serde_json::Value = serde_json::from_str(&formatted)
            .expect("Output should be valid JSON");

        // 解析回日志事件
        let parsed = formatter.parse(&formatted)
            .expect("Parsing should succeed");

        // 验证日志级别
        prop_assert_eq!(
            parsed.level, event.level,
            "Level mismatch: formatted='{}'", formatted
        );

        // 验证目标模块
        prop_assert_eq!(
            &parsed.target, &event.target,
            "Target mismatch: formatted='{}'", formatted
        );

        // 验证消息
        prop_assert_eq!(
            &parsed.message, &event.message,
            "Message mismatch: formatted='{}'", formatted
        );

        // 验证线程标识符
        prop_assert_eq!(
            &parsed.thread_name, &event.thread_name,
            "Thread name mismatch: formatted='{}'", formatted
        );

        // 验证时间戳（精确到秒，RFC3339 可能有微小差异）
        prop_assert_eq!(
            parsed.timestamp.year(), event.timestamp.year(),
            "Year mismatch"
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
    }

    /// **Feature: rust-logging-library, Property 10: JSON Structured Log Round-Trip**
    ///
    /// 验证带结构化字段的日志事件往返
    ///
    /// **Validates: Requirements 6.5**
    #[test]
    fn prop_json_format_roundtrip_with_fields(event in arb_log_event_with_fields()) {
        let formatter = JsonFormatter::new();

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

        // 验证结构化字段
        prop_assert!(
            fields_equal(&parsed.fields, &event.fields),
            "Fields mismatch: original={:?}, parsed={:?}",
            event.fields, parsed.fields
        );
    }

    /// **Feature: rust-logging-library, Property 10: JSON Structured Log Round-Trip**
    ///
    /// 验证完整日志事件（含位置信息）的往返
    ///
    /// **Validates: Requirements 6.5**
    #[test]
    fn prop_json_format_roundtrip_full(event in arb_log_event_full()) {
        let formatter = JsonFormatter::new();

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

        // 验证结构化字段
        prop_assert!(
            fields_equal(&parsed.fields, &event.fields),
            "Fields mismatch"
        );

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
                prop_assert_eq!(
                    parsed_loc.module_path.as_ref(), orig.module_path.as_ref(),
                    "Location module_path mismatch"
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

    /// 验证美化输出的 JSON 也能正确往返
    #[test]
    fn prop_json_format_roundtrip_pretty(event in arb_log_event_with_fields()) {
        let formatter = JsonFormatter::pretty();

        // 格式化日志事件
        let formatted = formatter.format(&event)
            .expect("Formatting should succeed");

        // 美化输出应该包含换行符
        prop_assert!(formatted.contains('\n'), "Pretty output should contain newlines");

        // 解析回日志事件
        let parsed = formatter.parse(&formatted)
            .expect("Parsing should succeed");

        // 验证核心字段
        prop_assert_eq!(parsed.level, event.level, "Level mismatch");
        prop_assert_eq!(parsed.target, event.target, "Target mismatch");
        prop_assert_eq!(parsed.message, event.message, "Message mismatch");
    }
}

/// 验证所有日志级别的 JSON 往返一致性
#[test]
fn test_all_levels_json_roundtrip() {
    let formatter = JsonFormatter::new();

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

/// 验证各种 Value 类型的往返
#[test]
fn test_value_types_roundtrip() {
    let formatter = JsonFormatter::new();

    let mut fields = HashMap::new();
    fields.insert("string".to_string(), Value::String("hello".to_string()));
    fields.insert("int".to_string(), Value::Int(42));
    fields.insert("float".to_string(), Value::Float(3.125));
    fields.insert("bool".to_string(), Value::Bool(true));
    fields.insert("null".to_string(), Value::Null);

    let event = LogEvent {
        timestamp: OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        ),
        level: Level::Info,
        thread_id: std::thread::current().id(),
        thread_name: Some("main".to_string()),
        target: "test".to_string(),
        message: "test".to_string(),
        fields,
        location: None,
    };

    let formatted = formatter.format(&event).unwrap();
    let parsed = formatter.parse(&formatted).unwrap();

    assert_eq!(
        parsed.fields.get("string"),
        Some(&Value::String("hello".to_string()))
    );
    assert_eq!(parsed.fields.get("int"), Some(&Value::Int(42)));
    assert_eq!(parsed.fields.get("bool"), Some(&Value::Bool(true)));
    assert_eq!(parsed.fields.get("null"), Some(&Value::Null));

    // 浮点数近似比较
    if let Some(Value::Float(f)) = parsed.fields.get("float") {
        assert!((f - 3.125).abs() < 0.001);
    } else {
        panic!("Expected float value");
    }
}

/// 验证特殊字符的 JSON 往返
#[test]
fn test_special_characters_roundtrip() {
    let formatter = JsonFormatter::new();

    let event = LogEvent {
        timestamp: OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        ),
        level: Level::Info,
        thread_id: std::thread::current().id(),
        thread_name: Some("main".to_string()),
        target: "test".to_string(),
        message: "Message with \"quotes\" and \\ backslash".to_string(),
        fields: HashMap::new(),
        location: None,
    };

    let formatted = formatter.format(&event).unwrap();
    let parsed = formatter.parse(&formatted).unwrap();

    assert_eq!(parsed.message, event.message);
}

/// 验证 Unicode 字符的 JSON 往返
#[test]
fn test_unicode_roundtrip() {
    let formatter = JsonFormatter::new();

    let event = LogEvent {
        timestamp: OffsetDateTime::new_utc(
            Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        ),
        level: Level::Info,
        thread_id: std::thread::current().id(),
        thread_name: Some("main".to_string()),
        target: "test".to_string(),
        message: "消息包含中文和 emoji 🎉".to_string(),
        fields: HashMap::new(),
        location: None,
    };

    let formatted = formatter.format(&event).unwrap();
    let parsed = formatter.parse(&formatted).unwrap();

    assert_eq!(parsed.message, event.message);
}
