//! 应用名属性测试
//!
//! 验证应用名清理功能的正确性属性。

use log4r::util::app_name::AppNameResolver;
use proptest::prelude::*;

/// 生成包含空格的字符串策略
fn arb_string_with_spaces() -> impl Strategy<Value = String> {
    // 生成包含至少一个空格的字符串
    prop::collection::vec(
        prop_oneof![
            Just(' '),                   // 空格
            prop::char::range('a', 'z'), // 小写字母
            prop::char::range('A', 'Z'), // 大写字母
            prop::char::range('0', '9'), // 数字
            Just('-'),                   // 连字符
            Just('_'),                   // 下划线
        ],
        1..50,
    )
    .prop_filter("must contain at least one space", |chars| {
        chars.contains(&' ')
    })
    .prop_map(|chars| chars.into_iter().collect::<String>())
}

/// 生成任意字符串策略（用于测试不安全字符）
fn arb_any_string() -> impl Strategy<Value = String> {
    prop::collection::vec(prop::char::any(), 0..50)
        .prop_map(|chars| chars.into_iter().collect::<String>())
}

/// 定义安全字符集合
fn is_safe_char(c: char) -> bool {
    c.is_alphanumeric() || c == '-' || c == '_'
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 5: Application Name Sanitization - Spaces**
    ///
    /// *For any* application name containing spaces, the sanitized name SHALL have
    /// all spaces replaced with hyphens
    ///
    /// **Validates: Requirements 3.3**
    #[test]
    fn prop_app_name_spaces_to_hyphens(name in arb_string_with_spaces()) {
        let sanitized = AppNameResolver::sanitize(&name);

        // 验证：清理后的字符串不包含空格
        prop_assert!(
            !sanitized.contains(' '),
            "Sanitized name '{}' should not contain spaces (original: '{}')",
            sanitized, name
        );

        // 验证：原始字符串中的每个空格都被替换为连字符
        // 通过检查空格数量等于新增连字符数量来验证
        let original_spaces = name.chars().filter(|&c| c == ' ').count();
        let original_hyphens = name.chars().filter(|&c| c == '-').count();
        let sanitized_hyphens = sanitized.chars().filter(|&c| c == '-').count();

        prop_assert_eq!(
            sanitized_hyphens,
            original_hyphens + original_spaces,
            "Number of hyphens in sanitized name should equal original hyphens plus spaces. \
             Original: '{}', Sanitized: '{}', Original spaces: {}, Original hyphens: {}, Sanitized hyphens: {}",
            name, sanitized, original_spaces, original_hyphens, sanitized_hyphens
        );
    }


    /// **Feature: rust-logging-library, Property 6: Application Name Sanitization - Unsafe Characters**
    ///
    /// *For any* application name, the sanitized result SHALL contain only alphanumeric
    /// characters, hyphens, and underscores
    ///
    /// **Validates: Requirements 3.4**
    #[test]
    fn prop_app_name_only_safe_chars(name in arb_any_string()) {
        let sanitized = AppNameResolver::sanitize(&name);

        // 验证：清理后的字符串只包含安全字符
        for (i, c) in sanitized.chars().enumerate() {
            prop_assert!(
                is_safe_char(c),
                "Sanitized name '{}' contains unsafe character '{}' at position {} (original: '{}')",
                sanitized, c, i, name
            );
        }

        // 验证：清理后的字符串长度等于原始字符串长度（字符一一对应）
        prop_assert_eq!(
            sanitized.chars().count(),
            name.chars().count(),
            "Sanitized name length should equal original name length. \
             Original: '{}' (len={}), Sanitized: '{}' (len={})",
            name, name.chars().count(), sanitized, sanitized.chars().count()
        );
    }

    /// 额外验证：安全字符保持不变
    #[test]
    fn prop_safe_chars_preserved(name in "[a-zA-Z0-9_-]{0,50}") {
        let sanitized = AppNameResolver::sanitize(&name);

        // 如果原始字符串只包含安全字符，清理后应该完全相同
        prop_assert_eq!(
            &sanitized, &name,
            "Safe-only string should remain unchanged. Original: '{}', Sanitized: '{}'",
            &name, &sanitized
        );
    }
}

/// 验证空字符串处理
#[test]
fn test_sanitize_empty_string() {
    let sanitized = AppNameResolver::sanitize("");
    assert_eq!(sanitized, "", "Empty string should remain empty");
}

/// 验证纯空格字符串
#[test]
fn test_sanitize_only_spaces() {
    let sanitized = AppNameResolver::sanitize("   ");
    assert_eq!(sanitized, "---", "Spaces should be converted to hyphens");
    assert!(!sanitized.contains(' '), "Should not contain spaces");
}

/// 验证常见不安全字符
#[test]
fn test_sanitize_common_unsafe_chars() {
    let unsafe_chars = [
        '@', '.', '/', '\\', ':', '*', '?', '<', '>', '|', '"', '\'', '!', '#', '$', '%', '^', '&',
        '(', ')', '+', '=', '[', ']', '{', '}', ';', ',', '`', '~',
    ];

    for c in unsafe_chars {
        let input = format!("app{}name", c);
        let sanitized = AppNameResolver::sanitize(&input);

        // 验证不安全字符被替换为下划线
        assert!(
            sanitized.chars().all(is_safe_char),
            "Sanitized '{}' should only contain safe chars, got '{}'",
            input,
            sanitized
        );
    }
}

/// 验证 Unicode 字母数字字符保留
#[test]
fn test_sanitize_unicode_alphanumeric() {
    // Unicode 字母数字应该保留
    let sanitized = AppNameResolver::sanitize("应用程序");
    assert_eq!(
        sanitized, "应用程序",
        "Unicode alphanumeric should be preserved"
    );

    let sanitized = AppNameResolver::sanitize("app日志123");
    assert_eq!(
        sanitized, "app日志123",
        "Mixed Unicode alphanumeric should be preserved"
    );
}
