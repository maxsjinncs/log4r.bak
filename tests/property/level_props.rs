//! 日志级别属性测试
//!
//! 验证日志级别的正确性属性。

use log4r::Level;
use proptest::prelude::*;
use std::str::FromStr;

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

/// 生成两个不同日志级别的策略
fn arb_two_distinct_levels() -> impl Strategy<Value = (Level, Level)> {
    arb_level().prop_flat_map(|level1| {
        arb_level()
            .prop_filter("levels must be distinct", move |level2| *level2 != level1)
            .prop_map(move |level2| (level1, level2))
    })
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 1: Log Level Ordering Consistency**
    ///
    /// *For any* two distinct log levels A and B, the comparison result SHALL be
    /// consistent with the defined ordering: TRACE < DEBUG < INFO < WARN < ERROR < FATAL
    ///
    /// **Validates: Requirements 1.2**
    #[test]
    fn prop_level_ordering_consistency((level_a, level_b) in arb_two_distinct_levels()) {
        // 获取级别的数值表示
        let a_value = level_a.as_u8();
        let b_value = level_b.as_u8();

        // 验证比较结果与数值顺序一致
        if a_value < b_value {
            prop_assert!(level_a < level_b,
                "Expected {:?} < {:?} based on ordering TRACE < DEBUG < INFO < WARN < ERROR < FATAL",
                level_a, level_b);
        } else {
            prop_assert!(level_a > level_b,
                "Expected {:?} > {:?} based on ordering TRACE < DEBUG < INFO < WARN < ERROR < FATAL",
                level_a, level_b);
        }

        // 验证传递性：如果 A < B，则 A 的数值应该小于 B 的数值
        let ordering = level_a.cmp(&level_b);
        let expected_ordering = a_value.cmp(&b_value);
        prop_assert_eq!(ordering, expected_ordering,
            "Ordering of {:?} vs {:?} should match their numeric values", level_a, level_b);
    }

    /// **Feature: rust-logging-library, Property 2: Log Level Round-Trip**
    ///
    /// *For any* valid log level, formatting the level to a string and parsing it back
    /// SHALL produce the same level
    ///
    /// **Validates: Requirements 1.8**
    #[test]
    fn prop_level_roundtrip(level in arb_level()) {
        // 格式化为字符串
        let formatted = level.as_str();

        // 解析回日志级别
        let parsed = Level::from_str(formatted);

        // 验证往返一致性
        prop_assert!(parsed.is_ok(),
            "Failed to parse level string '{}' back to Level", formatted);
        let parsed_level = parsed.unwrap();
        prop_assert_eq!(level, parsed_level,
            "Round-trip failed: {:?} -> '{}' -> {:?}", level, formatted, parsed_level);
    }

    /// 额外验证：Display trait 的往返一致性
    #[test]
    fn prop_level_display_roundtrip(level in arb_level()) {
        // 使用 Display trait 格式化
        let displayed = format!("{}", level);

        // 解析回日志级别
        let parsed = Level::from_str(&displayed);

        // 验证往返一致性
        prop_assert!(parsed.is_ok(),
            "Failed to parse displayed level '{}' back to Level", displayed);
        let parsed_level = parsed.unwrap();
        prop_assert_eq!(level, parsed_level,
            "Display round-trip failed: {:?} -> '{}' -> {:?}", level, displayed, parsed_level);
    }
}

/// 验证完整的级别顺序链
#[test]
fn test_complete_level_ordering_chain() {
    // 验证完整的顺序链：TRACE < DEBUG < INFO < WARN < ERROR < FATAL
    let levels = [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
        Level::Fatal,
    ];

    for i in 0..levels.len() {
        for j in 0..levels.len() {
            if i < j {
                assert!(
                    levels[i] < levels[j],
                    "Expected {:?} < {:?}",
                    levels[i],
                    levels[j]
                );
            } else if i > j {
                assert!(
                    levels[i] > levels[j],
                    "Expected {:?} > {:?}",
                    levels[i],
                    levels[j]
                );
            } else {
                assert!(
                    levels[i] == levels[j],
                    "Expected {:?} == {:?}",
                    levels[i],
                    levels[j]
                );
            }
        }
    }
}

/// 验证所有级别的往返一致性
#[test]
fn test_all_levels_roundtrip() {
    for level in Level::ALL {
        let formatted = level.as_str();
        let parsed = Level::from_str(formatted).expect("Should parse successfully");
        assert_eq!(level, parsed, "Round-trip failed for {:?}", level);
    }
}
