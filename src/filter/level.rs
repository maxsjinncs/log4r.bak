//! 级别过滤器
//!
//! 根据日志级别过滤日志事件。
//!
//! # 概述
//!
//! `LevelFilter` 根据配置的最小级别过滤日志事件。
//! 只有级别大于等于最小级别的事件才会被接受。
//!
//! # 示例
//!
//! ```rust
//! use log4r::filter::{Filter, FilterResult};
//! use log4r::filter::level::LevelFilter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建一个最小级别为 INFO 的过滤器
//! let filter = LevelFilter::new(Level::Info);
//!
//! // DEBUG 级别低于 INFO，会被拒绝
//! let debug_event = LogEvent::new(Level::Debug, "test", "debug message");
//! assert_eq!(filter.filter(&debug_event), FilterResult::Reject);
//!
//! // INFO 级别等于最小级别，会被接受
//! let info_event = LogEvent::new(Level::Info, "test", "info message");
//! assert_eq!(filter.filter(&info_event), FilterResult::Accept);
//!
//! // ERROR 级别高于 INFO，会被接受
//! let error_event = LogEvent::new(Level::Error, "test", "error message");
//! assert_eq!(filter.filter(&error_event), FilterResult::Accept);
//! ```

use crate::event::LogEvent;
use crate::filter::{Filter, FilterResult};
use crate::level::Level;

/// 级别过滤器
///
/// 根据配置的最小级别过滤日志事件。
/// 只有级别大于等于最小级别的事件才会被接受。
///
/// # 过滤规则
///
/// - 事件级别 >= 最小级别: 返回 `Accept`
/// - 事件级别 < 最小级别: 返回 `Reject`
///
/// # 线程安全
///
/// `LevelFilter` 是 `Send + Sync` 的，可以安全地在多线程环境中使用。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LevelFilter {
    /// 最小日志级别
    min_level: Level,
    /// 过滤器名称
    name: &'static str,
}

impl LevelFilter {
    /// 创建一个新的级别过滤器
    ///
    /// # 参数
    ///
    /// * `min_level` - 最小日志级别，低于此级别的事件将被拒绝
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::filter::level::LevelFilter;
    /// use log4r::level::Level;
    ///
    /// // 只接受 WARN 及以上级别的日志
    /// let filter = LevelFilter::new(Level::Warn);
    /// ```
    #[inline]
    pub const fn new(min_level: Level) -> Self {
        Self {
            min_level,
            name: "level_filter",
        }
    }

    /// 创建一个带自定义名称的级别过滤器
    ///
    /// # 参数
    ///
    /// * `min_level` - 最小日志级别
    /// * `name` - 过滤器名称
    #[inline]
    pub const fn with_name(min_level: Level, name: &'static str) -> Self {
        Self { min_level, name }
    }

    /// 获取最小日志级别
    #[inline]
    pub const fn min_level(&self) -> Level {
        self.min_level
    }

    /// 设置最小日志级别
    #[inline]
    pub fn set_min_level(&mut self, level: Level) {
        self.min_level = level;
    }

    /// 检查给定级别是否会被接受
    ///
    /// # 参数
    ///
    /// * `level` - 要检查的日志级别
    ///
    /// # 返回值
    ///
    /// 如果级别大于等于最小级别，返回 `true`；否则返回 `false`。
    #[inline]
    pub const fn is_enabled(&self, level: Level) -> bool {
        level.as_u8() >= self.min_level.as_u8()
    }

    /// 创建一个接受所有级别的过滤器（最小级别为 TRACE）
    #[inline]
    pub const fn all() -> Self {
        Self::new(Level::Trace)
    }

    /// 创建一个只接受 DEBUG 及以上级别的过滤器
    #[inline]
    pub const fn debug() -> Self {
        Self::new(Level::Debug)
    }

    /// 创建一个只接受 INFO 及以上级别的过滤器
    #[inline]
    pub const fn info() -> Self {
        Self::new(Level::Info)
    }

    /// 创建一个只接受 WARN 及以上级别的过滤器
    #[inline]
    pub const fn warn() -> Self {
        Self::new(Level::Warn)
    }

    /// 创建一个只接受 ERROR 及以上级别的过滤器
    #[inline]
    pub const fn error() -> Self {
        Self::new(Level::Error)
    }

    /// 创建一个只接受 FATAL 级别的过滤器
    #[inline]
    pub const fn fatal() -> Self {
        Self::new(Level::Fatal)
    }
}

impl Filter for LevelFilter {
    /// 根据日志级别过滤事件
    ///
    /// # 过滤规则
    ///
    /// - 事件级别 >= 最小级别: 返回 `Accept`
    /// - 事件级别 < 最小级别: 返回 `Reject`
    #[inline]
    fn filter(&self, event: &LogEvent) -> FilterResult {
        if self.is_enabled(event.level) {
            FilterResult::Accept
        } else {
            FilterResult::Reject
        }
    }

    fn name(&self) -> &str {
        self.name
    }
}

impl Default for LevelFilter {
    /// 默认最小级别为 INFO
    fn default() -> Self {
        Self::new(Level::Info)
    }
}

impl std::fmt::Display for LevelFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "LevelFilter(min_level={})", self.min_level)
    }
}

impl From<Level> for LevelFilter {
    fn from(level: Level) -> Self {
        Self::new(level)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 辅助函数：创建指定级别的测试事件
    fn create_event(level: Level) -> LogEvent {
        LogEvent::new(level, "test::module", "test message")
    }

    #[test]
    fn test_level_filter_new() {
        let filter = LevelFilter::new(Level::Warn);
        assert_eq!(filter.min_level(), Level::Warn);
        assert_eq!(filter.name(), "level_filter");
    }

    #[test]
    fn test_level_filter_with_name() {
        let filter = LevelFilter::with_name(Level::Info, "my_filter");
        assert_eq!(filter.min_level(), Level::Info);
        assert_eq!(filter.name(), "my_filter");
    }

    #[test]
    fn test_level_filter_set_min_level() {
        let mut filter = LevelFilter::new(Level::Info);
        assert_eq!(filter.min_level(), Level::Info);

        filter.set_min_level(Level::Debug);
        assert_eq!(filter.min_level(), Level::Debug);
    }

    #[test]
    fn test_level_filter_is_enabled() {
        let filter = LevelFilter::new(Level::Info);

        // 低于 INFO 的级别不启用
        assert!(!filter.is_enabled(Level::Trace));
        assert!(!filter.is_enabled(Level::Debug));

        // INFO 及以上级别启用
        assert!(filter.is_enabled(Level::Info));
        assert!(filter.is_enabled(Level::Warn));
        assert!(filter.is_enabled(Level::Error));
        assert!(filter.is_enabled(Level::Fatal));
    }

    #[test]
    fn test_level_filter_filter_accept() {
        let filter = LevelFilter::new(Level::Info);

        // INFO 及以上级别应该被接受
        assert_eq!(
            filter.filter(&create_event(Level::Info)),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event(Level::Warn)),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event(Level::Error)),
            FilterResult::Accept
        );
        assert_eq!(
            filter.filter(&create_event(Level::Fatal)),
            FilterResult::Accept
        );
    }

    #[test]
    fn test_level_filter_filter_reject() {
        let filter = LevelFilter::new(Level::Info);

        // 低于 INFO 的级别应该被拒绝
        assert_eq!(
            filter.filter(&create_event(Level::Trace)),
            FilterResult::Reject
        );
        assert_eq!(
            filter.filter(&create_event(Level::Debug)),
            FilterResult::Reject
        );
    }

    #[test]
    fn test_level_filter_all_levels() {
        // 测试所有级别组合
        for min_level in Level::ALL {
            let filter = LevelFilter::new(min_level);

            for event_level in Level::ALL {
                let event = create_event(event_level);
                let result = filter.filter(&event);

                if event_level >= min_level {
                    assert_eq!(
                        result,
                        FilterResult::Accept,
                        "Expected Accept for event_level={:?} with min_level={:?}",
                        event_level,
                        min_level
                    );
                } else {
                    assert_eq!(
                        result,
                        FilterResult::Reject,
                        "Expected Reject for event_level={:?} with min_level={:?}",
                        event_level,
                        min_level
                    );
                }
            }
        }
    }

    #[test]
    fn test_level_filter_convenience_constructors() {
        assert_eq!(LevelFilter::all().min_level(), Level::Trace);
        assert_eq!(LevelFilter::debug().min_level(), Level::Debug);
        assert_eq!(LevelFilter::info().min_level(), Level::Info);
        assert_eq!(LevelFilter::warn().min_level(), Level::Warn);
        assert_eq!(LevelFilter::error().min_level(), Level::Error);
        assert_eq!(LevelFilter::fatal().min_level(), Level::Fatal);
    }

    #[test]
    fn test_level_filter_default() {
        let filter = LevelFilter::default();
        assert_eq!(filter.min_level(), Level::Info);
    }

    #[test]
    fn test_level_filter_display() {
        let filter = LevelFilter::new(Level::Warn);
        assert_eq!(format!("{}", filter), "LevelFilter(min_level=WARN)");
    }

    #[test]
    fn test_level_filter_from_level() {
        let filter: LevelFilter = Level::Error.into();
        assert_eq!(filter.min_level(), Level::Error);
    }

    #[test]
    fn test_level_filter_clone() {
        let filter1 = LevelFilter::new(Level::Debug);
        let filter2 = filter1;
        assert_eq!(filter1, filter2);
    }

    #[test]
    fn test_level_filter_debug() {
        let filter = LevelFilter::new(Level::Info);
        let debug_str = format!("{:?}", filter);
        assert!(debug_str.contains("LevelFilter"));
        assert!(debug_str.contains("Info"));
    }

    #[test]
    fn test_level_filter_boundary_conditions() {
        // 测试边界条件：最小级别为 TRACE（接受所有）
        let filter = LevelFilter::all();
        for level in Level::ALL {
            assert_eq!(filter.filter(&create_event(level)), FilterResult::Accept);
        }

        // 测试边界条件：最小级别为 FATAL（只接受 FATAL）
        let filter = LevelFilter::fatal();
        for level in Level::ALL {
            let expected = if level == Level::Fatal {
                FilterResult::Accept
            } else {
                FilterResult::Reject
            };
            assert_eq!(filter.filter(&create_event(level)), expected);
        }
    }
}
