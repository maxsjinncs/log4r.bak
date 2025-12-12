//! 级别过滤器属性测试
//!
//! 验证级别过滤器的正确性属性。
//!
//! 包含以下属性测试：
//! - Property 3: Level Filter Correctness
//! - Property 12: Level Filter Accuracy

use log4r::event::LogEvent;
use log4r::filter::{Filter, FilterResult, LevelFilter};
use log4r::Level;
use proptest::prelude::*;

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

/// 生成任意日志消息的策略
fn arb_message() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-zA-Z0-9 ]{1,100}")
        .unwrap()
        .prop_filter("message should not be empty", |s| !s.is_empty())
}

/// 生成任意目标模块的策略
fn arb_target() -> impl Strategy<Value = String> {
    prop::string::string_regex("[a-z_][a-z0-9_]*(::)?[a-z_][a-z0-9_]*")
        .unwrap()
        .prop_filter("target should not be empty", |s| !s.is_empty())
}

/// 生成任意日志事件的策略
fn arb_log_event() -> impl Strategy<Value = LogEvent> {
    (arb_level(), arb_target(), arb_message())
        .prop_map(|(level, target, message)| LogEvent::new(level, target, message))
}

/// 生成任意级别过滤器的策略
fn arb_level_filter() -> impl Strategy<Value = LevelFilter> {
    arb_level().prop_map(LevelFilter::new)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 3: Level Filter Correctness**
    ///
    /// *For any* configured minimum log level M and any log event with level L,
    /// the event SHALL be filtered out if and only if L < M
    ///
    /// **Validates: Requirements 1.6**
    #[test]
    fn prop_level_filter_correctness(
        min_level in arb_level(),
        event_level in arb_level(),
        target in arb_target(),
        message in arb_message()
    ) {
        // 创建级别过滤器
        let filter = LevelFilter::new(min_level);

        // 创建日志事件
        let event = LogEvent::new(event_level, target, message);

        // 获取过滤结果
        let result = filter.filter(&event);

        // 验证过滤正确性：
        // - 事件级别 < 最小级别 => 应该被拒绝 (Reject)
        // - 事件级别 >= 最小级别 => 应该被接受 (Accept)
        if event_level < min_level {
            prop_assert_eq!(
                result,
                FilterResult::Reject,
                "Event with level {:?} should be REJECTED when min_level is {:?}",
                event_level,
                min_level
            );
        } else {
            prop_assert_eq!(
                result,
                FilterResult::Accept,
                "Event with level {:?} should be ACCEPTED when min_level is {:?}",
                event_level,
                min_level
            );
        }
    }

    /// **Feature: rust-logging-library, Property 12: Level Filter Accuracy**
    ///
    /// *For any* log event and level filter configuration, the filter SHALL accept
    /// events at or above the configured level and reject events below
    ///
    /// **Validates: Requirements 17.1**
    #[test]
    fn prop_level_filter_accuracy(
        filter in arb_level_filter(),
        event in arb_log_event()
    ) {
        let result = filter.filter(&event);
        let min_level = filter.min_level();
        let event_level = event.level;

        // 验证过滤准确性：
        // 1. 等于或高于配置级别的事件应该被接受
        // 2. 低于配置级别的事件应该被拒绝
        let should_accept = event_level >= min_level;

        if should_accept {
            prop_assert_eq!(
                result,
                FilterResult::Accept,
                "Filter with min_level={:?} should ACCEPT event with level {:?} (>= min_level)",
                min_level,
                event_level
            );
        } else {
            prop_assert_eq!(
                result,
                FilterResult::Reject,
                "Filter with min_level={:?} should REJECT event with level {:?} (< min_level)",
                min_level,
                event_level
            );
        }

        // 额外验证：is_enabled 方法应该与 filter 方法一致
        let is_enabled = filter.is_enabled(event_level);
        prop_assert_eq!(
            is_enabled,
            should_accept,
            "is_enabled({:?}) should return {} when min_level is {:?}",
            event_level,
            should_accept,
            min_level
        );
    }

    /// 额外属性：级别过滤器的单调性
    ///
    /// 如果一个事件被接受，那么所有更高级别的事件也应该被接受
    #[test]
    fn prop_level_filter_monotonicity(
        min_level in arb_level(),
        event_level in arb_level(),
        target in arb_target(),
        message in arb_message()
    ) {
        let filter = LevelFilter::new(min_level);
        let event = LogEvent::new(event_level, &target, &message);
        let result = filter.filter(&event);

        // 如果当前级别被接受，验证所有更高级别也被接受
        if result == FilterResult::Accept {
            for higher_level in Level::ALL {
                if higher_level >= event_level {
                    let higher_event = LogEvent::new(higher_level, &target, &message);
                    let higher_result = filter.filter(&higher_event);
                    prop_assert_eq!(
                        higher_result,
                        FilterResult::Accept,
                        "If level {:?} is accepted, then higher level {:?} should also be accepted",
                        event_level,
                        higher_level
                    );
                }
            }
        }
    }

    /// 额外属性：级别过滤器的一致性
    ///
    /// 对于相同的事件，多次调用 filter 应该返回相同的结果
    #[test]
    fn prop_level_filter_consistency(
        filter in arb_level_filter(),
        event in arb_log_event()
    ) {
        let result1 = filter.filter(&event);
        let result2 = filter.filter(&event);
        let result3 = filter.filter(&event);

        prop_assert_eq!(
            result1, result2,
            "Filter should return consistent results for the same event"
        );
        prop_assert_eq!(
            result2, result3,
            "Filter should return consistent results for the same event"
        );
    }
}

/// 验证所有级别组合的过滤正确性
#[test]
fn test_all_level_combinations() {
    for min_level in Level::ALL {
        let filter = LevelFilter::new(min_level);

        for event_level in Level::ALL {
            let event = LogEvent::new(event_level, "test::module", "test message");
            let result = filter.filter(&event);

            let expected = if event_level >= min_level {
                FilterResult::Accept
            } else {
                FilterResult::Reject
            };

            assert_eq!(
                result, expected,
                "Filter(min={:?}).filter(event_level={:?}) should be {:?}, got {:?}",
                min_level, event_level, expected, result
            );
        }
    }
}

/// 验证边界条件：TRACE 级别过滤器接受所有事件
#[test]
fn test_trace_filter_accepts_all() {
    let filter = LevelFilter::new(Level::Trace);

    for level in Level::ALL {
        let event = LogEvent::new(level, "test", "message");
        assert_eq!(
            filter.filter(&event),
            FilterResult::Accept,
            "TRACE filter should accept all levels, but rejected {:?}",
            level
        );
    }
}

/// 验证边界条件：FATAL 级别过滤器只接受 FATAL 事件
#[test]
fn test_fatal_filter_accepts_only_fatal() {
    let filter = LevelFilter::new(Level::Fatal);

    for level in Level::ALL {
        let event = LogEvent::new(level, "test", "message");
        let expected = if level == Level::Fatal {
            FilterResult::Accept
        } else {
            FilterResult::Reject
        };

        assert_eq!(
            filter.filter(&event),
            expected,
            "FATAL filter should only accept FATAL, but got wrong result for {:?}",
            level
        );
    }
}
