//! 时间处理模块
//!
//! 使用 time crate 处理时间，提供本地时间获取和格式化功能。
//!
//! # 功能
//!
//! - 获取当前本地时间，失败时回退到 UTC
//! - 格式化时间为 `YYYY-MM-DD HH:mm:ss.SSS` 格式
//! - 解析格式化后的时间字符串
//!
//! # 示例
//!
//! ```rust
//! use log4r::util::time::{now, format_timestamp, parse_timestamp};
//!
//! // 获取当前时间
//! let timestamp = now();
//!
//! // 格式化时间
//! let formatted = format_timestamp(&timestamp);
//! println!("Current time: {}", formatted);
//!
//! // 解析时间字符串
//! if let Ok(parsed) = parse_timestamp(&formatted) {
//!     println!("Parsed: {:?}", parsed);
//! }
//! ```

use time::{
    format_description::FormatItem, macros::format_description, OffsetDateTime, PrimitiveDateTime,
    UtcOffset,
};

/// 时间格式：YYYY-MM-DD HH:mm:ss.SSS
///
/// 例如：2025-12-11 14:30:45.123
const TIMESTAMP_FORMAT: &[FormatItem<'static>] =
    format_description!("[year]-[month]-[day] [hour]:[minute]:[second].[subsecond digits:3]");

/// 获取当前时间
///
/// 优先获取本地时间，如果获取本地时区失败则回退到 UTC。
///
/// # 返回值
///
/// 返回当前时间的 `OffsetDateTime`。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::now;
///
/// let current = now();
/// println!("Current time: {:?}", current);
/// ```
#[inline]
pub fn now() -> OffsetDateTime {
    OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc())
}

/// 获取当前本地时区偏移
///
/// 如果获取本地时区失败，返回 UTC 偏移（+00:00）。
///
/// # 返回值
///
/// 返回当前时区的 `UtcOffset`。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::local_offset;
///
/// let offset = local_offset();
/// println!("Local offset: {:?}", offset);
/// ```
#[inline]
pub fn local_offset() -> UtcOffset {
    UtcOffset::current_local_offset().unwrap_or(UtcOffset::UTC)
}

/// 格式化时间戳为字符串
///
/// 格式：`YYYY-MM-DD HH:mm:ss.SSS`
///
/// # 参数
///
/// * `timestamp` - 要格式化的时间戳
///
/// # 返回值
///
/// 返回格式化后的时间字符串。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::{now, format_timestamp};
///
/// let timestamp = now();
/// let formatted = format_timestamp(&timestamp);
/// // 输出类似：2025-12-11 14:30:45.123
/// ```
pub fn format_timestamp(timestamp: &OffsetDateTime) -> String {
    timestamp
        .format(TIMESTAMP_FORMAT)
        .unwrap_or_else(|_| format!("{:?}", timestamp))
}

/// 解析时间字符串为 PrimitiveDateTime
///
/// 解析格式：`YYYY-MM-DD HH:mm:ss.SSS`
///
/// 注意：解析结果为 `PrimitiveDateTime`，不包含时区信息。
/// 如需带时区的时间，请使用 `parse_timestamp_with_offset`。
///
/// # 参数
///
/// * `s` - 要解析的时间字符串
///
/// # 返回值
///
/// 成功返回 `Ok(PrimitiveDateTime)`，失败返回 `Err(time::error::Parse)`。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::parse_timestamp;
///
/// let parsed = parse_timestamp("2025-12-11 14:30:45.123").unwrap();
/// assert_eq!(parsed.year(), 2025);
/// assert_eq!(parsed.month() as u8, 12);
/// assert_eq!(parsed.day(), 11);
/// ```
pub fn parse_timestamp(s: &str) -> Result<PrimitiveDateTime, time::error::Parse> {
    PrimitiveDateTime::parse(s, TIMESTAMP_FORMAT)
}

/// 解析时间字符串并附加指定的时区偏移
///
/// # 参数
///
/// * `s` - 要解析的时间字符串
/// * `offset` - 时区偏移
///
/// # 返回值
///
/// 成功返回 `Ok(OffsetDateTime)`，失败返回 `Err(time::error::Parse)`。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::parse_timestamp_with_offset;
/// use time::UtcOffset;
///
/// let offset = UtcOffset::from_hms(8, 0, 0).unwrap();
/// let parsed = parse_timestamp_with_offset("2025-12-11 14:30:45.123", offset).unwrap();
/// assert_eq!(parsed.offset(), offset);
/// ```
pub fn parse_timestamp_with_offset(
    s: &str,
    offset: UtcOffset,
) -> Result<OffsetDateTime, time::error::Parse> {
    let primitive = parse_timestamp(s)?;
    Ok(primitive.assume_offset(offset))
}

/// 格式化时间戳为带线程 ID 的格式
///
/// 格式：`YYYY-MM-DD HH:mm:ss.SSS@ThreadID`
///
/// # 参数
///
/// * `timestamp` - 要格式化的时间戳
/// * `thread_id` - 线程标识符字符串
///
/// # 返回值
///
/// 返回格式化后的字符串。
///
/// # 示例
///
/// ```rust
/// use log4r::util::time::{now, format_timestamp_with_thread};
///
/// let timestamp = now();
/// let formatted = format_timestamp_with_thread(&timestamp, "main");
/// // 输出类似：2025-12-11 14:30:45.123@main
/// ```
pub fn format_timestamp_with_thread(timestamp: &OffsetDateTime, thread_id: &str) -> String {
    format!("{}@{}", format_timestamp(timestamp), thread_id)
}

/// 检查时区是否为 UTC
///
/// # 参数
///
/// * `offset` - 时区偏移
///
/// # 返回值
///
/// 如果时区偏移为 UTC（+00:00），返回 `true`。
#[inline]
pub fn is_utc(offset: UtcOffset) -> bool {
    offset == UtcOffset::UTC
}

#[cfg(test)]
mod tests {
    use super::*;
    use time::Month;

    #[test]
    fn test_now() {
        let timestamp = now();
        // 验证时间戳是合理的（在 2020 年之后）
        assert!(timestamp.year() >= 2020);
    }

    #[test]
    fn test_local_offset() {
        let offset = local_offset();
        // 验证偏移在合理范围内（-12 到 +14 小时）
        let hours = offset.whole_hours();
        assert!((-12..=14).contains(&hours));
    }

    #[test]
    fn test_format_timestamp() {
        // 创建一个已知的时间戳
        let timestamp = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            time::Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        );

        let formatted = format_timestamp(&timestamp);
        assert_eq!(formatted, "2025-12-11 14:30:45.123");
    }

    #[test]
    fn test_format_timestamp_with_thread() {
        let timestamp = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::December, 11).unwrap(),
            time::Time::from_hms_milli(14, 30, 45, 123).unwrap(),
        );

        let formatted = format_timestamp_with_thread(&timestamp, "main");
        assert_eq!(formatted, "2025-12-11 14:30:45.123@main");

        let formatted2 = format_timestamp_with_thread(&timestamp, "worker-1");
        assert_eq!(formatted2, "2025-12-11 14:30:45.123@worker-1");
    }

    #[test]
    fn test_parse_timestamp() {
        let parsed = parse_timestamp("2025-12-11 14:30:45.123").unwrap();

        assert_eq!(parsed.year(), 2025);
        assert_eq!(parsed.month(), Month::December);
        assert_eq!(parsed.day(), 11);
        assert_eq!(parsed.hour(), 14);
        assert_eq!(parsed.minute(), 30);
        assert_eq!(parsed.second(), 45);
        assert_eq!(parsed.millisecond(), 123);
    }

    #[test]
    fn test_parse_timestamp_invalid() {
        // 无效格式
        assert!(parse_timestamp("invalid").is_err());
        assert!(parse_timestamp("2025-13-01 00:00:00.000").is_err()); // 无效月份
        assert!(parse_timestamp("2025-12-32 00:00:00.000").is_err()); // 无效日期
    }

    #[test]
    fn test_parse_timestamp_with_offset() {
        let offset = UtcOffset::from_hms(8, 0, 0).unwrap();
        let parsed = parse_timestamp_with_offset("2025-12-11 14:30:45.123", offset).unwrap();

        assert_eq!(parsed.year(), 2025);
        assert_eq!(parsed.month(), Month::December);
        assert_eq!(parsed.day(), 11);
        assert_eq!(parsed.hour(), 14);
        assert_eq!(parsed.offset(), offset);
    }

    #[test]
    fn test_format_parse_roundtrip() {
        // 创建一个时间戳
        let original = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::June, 15).unwrap(),
            time::Time::from_hms_milli(9, 5, 3, 7).unwrap(),
        );

        // 格式化
        let formatted = format_timestamp(&original);

        // 解析
        let parsed = parse_timestamp(&formatted).unwrap();

        // 验证往返一致性（注意：解析结果是 PrimitiveDateTime，不含时区）
        assert_eq!(parsed.year(), original.year());
        assert_eq!(parsed.month(), original.month());
        assert_eq!(parsed.day(), original.day());
        assert_eq!(parsed.hour(), original.hour());
        assert_eq!(parsed.minute(), original.minute());
        assert_eq!(parsed.second(), original.second());
        assert_eq!(parsed.millisecond(), original.millisecond());
    }

    #[test]
    fn test_is_utc() {
        assert!(is_utc(UtcOffset::UTC));
        assert!(!is_utc(UtcOffset::from_hms(8, 0, 0).unwrap()));
        assert!(!is_utc(UtcOffset::from_hms(-5, 0, 0).unwrap()));
    }

    #[test]
    fn test_format_edge_cases() {
        // 午夜
        let midnight = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::January, 1).unwrap(),
            time::Time::from_hms_milli(0, 0, 0, 0).unwrap(),
        );
        assert_eq!(format_timestamp(&midnight), "2025-01-01 00:00:00.000");

        // 一天结束前
        let end_of_day = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::December, 31).unwrap(),
            time::Time::from_hms_milli(23, 59, 59, 999).unwrap(),
        );
        assert_eq!(format_timestamp(&end_of_day), "2025-12-31 23:59:59.999");
    }

    #[test]
    fn test_format_single_digit_values() {
        // 测试单位数的月、日、时、分、秒
        let timestamp = OffsetDateTime::new_utc(
            time::Date::from_calendar_date(2025, Month::January, 5).unwrap(),
            time::Time::from_hms_milli(3, 7, 9, 1).unwrap(),
        );

        let formatted = format_timestamp(&timestamp);
        // 验证格式正确（带前导零）
        assert_eq!(formatted, "2025-01-05 03:07:09.001");
    }
}
