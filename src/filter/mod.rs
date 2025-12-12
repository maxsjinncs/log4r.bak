//! 过滤器模块
//!
//! 定义日志过滤器 trait 和实现。
//!
//! # 概述
//!
//! 过滤器用于决定是否处理特定的日志事件。支持三种过滤结果：
//! - `Accept`: 接受事件，继续处理
//! - `Reject`: 拒绝事件，跳过处理
//! - `Neutral`: 中立，由下一个过滤器决定
//!
//! # 示例
//!
//! ```rust
//! use log4r::filter::{Filter, FilterResult, CompositeFilter, FilterLogic};
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建一个简单的自定义过滤器
//! struct KeywordFilter {
//!     keyword: String,
//! }
//!
//! impl Filter for KeywordFilter {
//!     fn filter(&self, event: &LogEvent) -> FilterResult {
//!         if event.message.contains(&self.keyword) {
//!             FilterResult::Accept
//!         } else {
//!             FilterResult::Neutral
//!         }
//!     }
//! }
//!
//! // 使用组合过滤器
//! let filter1 = KeywordFilter { keyword: "error".to_string() };
//! let filter2 = KeywordFilter { keyword: "warning".to_string() };
//!
//! let composite = CompositeFilter::new(FilterLogic::Or)
//!     .with_filter(Box::new(filter1))
//!     .with_filter(Box::new(filter2));
//! ```

pub mod level;
pub mod module;
pub mod regex;

// 导出 LevelFilter
pub use level::LevelFilter;

// 导出 ModuleFilter
pub use module::ModuleFilter;

// 导出 RegexFilter
pub use regex::{MatchMode, MatchTarget, RegexFilter, RegexFilterError};

use crate::event::LogEvent;

/// 过滤器 trait
///
/// 所有日志过滤器必须实现此 trait。过滤器用于决定是否处理特定的日志事件。
///
/// # 线程安全
///
/// 过滤器必须是 `Send + Sync`，以支持多线程环境下的日志处理。
pub trait Filter: Send + Sync {
    /// 判断是否应该处理该日志事件
    ///
    /// # 参数
    ///
    /// * `event` - 要过滤的日志事件
    ///
    /// # 返回值
    ///
    /// 返回 `FilterResult` 表示过滤决策：
    /// - `Accept`: 接受事件
    /// - `Reject`: 拒绝事件
    /// - `Neutral`: 中立，交由下一个过滤器决定
    fn filter(&self, event: &LogEvent) -> FilterResult;

    /// 获取过滤器名称（用于调试和日志）
    fn name(&self) -> &str {
        "unnamed_filter"
    }
}

/// 过滤结果
///
/// 表示过滤器对日志事件的处理决策。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterResult {
    /// 接受，继续处理
    ///
    /// 表示过滤器明确接受该事件，事件将被处理。
    Accept,
    /// 拒绝，跳过处理
    ///
    /// 表示过滤器明确拒绝该事件，事件将被丢弃。
    Reject,
    /// 中立，由下一个过滤器决定
    ///
    /// 表示过滤器不做决定，将决策权交给下一个过滤器。
    /// 如果没有更多过滤器，默认行为取决于组合逻辑。
    #[default]
    Neutral,
}

impl FilterResult {
    /// 检查是否为接受
    #[inline]
    pub fn is_accept(&self) -> bool {
        matches!(self, FilterResult::Accept)
    }

    /// 检查是否为拒绝
    #[inline]
    pub fn is_reject(&self) -> bool {
        matches!(self, FilterResult::Reject)
    }

    /// 检查是否为中立
    #[inline]
    pub fn is_neutral(&self) -> bool {
        matches!(self, FilterResult::Neutral)
    }

    /// 将中立结果转换为指定的默认结果
    ///
    /// 如果当前结果是 `Neutral`，则返回 `default`；否则返回当前结果。
    #[inline]
    pub fn or_default(self, default: FilterResult) -> FilterResult {
        match self {
            FilterResult::Neutral => default,
            other => other,
        }
    }
}

impl std::fmt::Display for FilterResult {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FilterResult::Accept => write!(f, "Accept"),
            FilterResult::Reject => write!(f, "Reject"),
            FilterResult::Neutral => write!(f, "Neutral"),
        }
    }
}

/// 过滤逻辑
///
/// 定义组合过滤器如何组合多个过滤器的结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum FilterLogic {
    /// 所有过滤器都必须接受（AND 逻辑）
    ///
    /// - 任一过滤器返回 `Reject`，最终结果为 `Reject`
    /// - 所有过滤器返回 `Accept` 或 `Neutral`，且至少一个返回 `Accept`，最终结果为 `Accept`
    /// - 所有过滤器返回 `Neutral`，最终结果为 `Neutral`
    #[default]
    And,
    /// 任一过滤器接受即可（OR 逻辑）
    ///
    /// - 任一过滤器返回 `Accept`，最终结果为 `Accept`
    /// - 所有过滤器返回 `Reject` 或 `Neutral`，且至少一个返回 `Reject`，最终结果为 `Reject`
    /// - 所有过滤器返回 `Neutral`，最终结果为 `Neutral`
    Or,
}

impl std::fmt::Display for FilterLogic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FilterLogic::And => write!(f, "AND"),
            FilterLogic::Or => write!(f, "OR"),
        }
    }
}

/// 组合过滤器
///
/// 将多个过滤器组合在一起，根据指定的逻辑（AND/OR）计算最终结果。
///
/// # 示例
///
/// ```rust
/// use log4r::filter::{CompositeFilter, FilterLogic, Filter, FilterResult};
/// use log4r::event::LogEvent;
/// use log4r::level::Level;
///
/// // 创建一个 AND 组合过滤器
/// let and_filter = CompositeFilter::new(FilterLogic::And);
///
/// // 创建一个 OR 组合过滤器
/// let or_filter = CompositeFilter::new(FilterLogic::Or);
/// ```
pub struct CompositeFilter {
    /// 过滤器列表
    filters: Vec<Box<dyn Filter>>,
    /// 组合逻辑
    logic: FilterLogic,
    /// 过滤器名称
    name: String,
}

impl CompositeFilter {
    /// 创建一个新的组合过滤器
    ///
    /// # 参数
    ///
    /// * `logic` - 组合逻辑（AND 或 OR）
    pub fn new(logic: FilterLogic) -> Self {
        Self {
            filters: Vec::new(),
            logic,
            name: format!("composite_{}", logic),
        }
    }

    /// 创建一个 AND 逻辑的组合过滤器
    pub fn and() -> Self {
        Self::new(FilterLogic::And)
    }

    /// 创建一个 OR 逻辑的组合过滤器
    pub fn or() -> Self {
        Self::new(FilterLogic::Or)
    }

    /// 添加一个过滤器（链式调用）
    ///
    /// # 参数
    ///
    /// * `filter` - 要添加的过滤器
    pub fn with_filter(mut self, filter: Box<dyn Filter>) -> Self {
        self.filters.push(filter);
        self
    }

    /// 添加一个过滤器
    ///
    /// # 参数
    ///
    /// * `filter` - 要添加的过滤器
    pub fn add_filter(&mut self, filter: Box<dyn Filter>) {
        self.filters.push(filter);
    }

    /// 设置过滤器名称（链式调用）
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 获取过滤器数量
    pub fn len(&self) -> usize {
        self.filters.len()
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.filters.is_empty()
    }

    /// 获取组合逻辑
    pub fn logic(&self) -> FilterLogic {
        self.logic
    }

    /// 清空所有过滤器
    pub fn clear(&mut self) {
        self.filters.clear();
    }
}

impl Filter for CompositeFilter {
    fn filter(&self, event: &LogEvent) -> FilterResult {
        // 空过滤器列表返回中立
        if self.filters.is_empty() {
            return FilterResult::Neutral;
        }

        match self.logic {
            FilterLogic::And => self.filter_and(event),
            FilterLogic::Or => self.filter_or(event),
        }
    }

    fn name(&self) -> &str {
        &self.name
    }
}

impl CompositeFilter {
    /// AND 逻辑过滤
    ///
    /// - 任一过滤器返回 Reject，立即返回 Reject
    /// - 所有过滤器都返回 Accept 或 Neutral，且至少一个 Accept，返回 Accept
    /// - 所有过滤器都返回 Neutral，返回 Neutral
    fn filter_and(&self, event: &LogEvent) -> FilterResult {
        let mut has_accept = false;

        for filter in &self.filters {
            match filter.filter(event) {
                FilterResult::Reject => return FilterResult::Reject,
                FilterResult::Accept => has_accept = true,
                FilterResult::Neutral => {}
            }
        }

        if has_accept {
            FilterResult::Accept
        } else {
            FilterResult::Neutral
        }
    }

    /// OR 逻辑过滤
    ///
    /// - 任一过滤器返回 Accept，立即返回 Accept
    /// - 所有过滤器都返回 Reject 或 Neutral，且至少一个 Reject，返回 Reject
    /// - 所有过滤器都返回 Neutral，返回 Neutral
    fn filter_or(&self, event: &LogEvent) -> FilterResult {
        let mut has_reject = false;

        for filter in &self.filters {
            match filter.filter(event) {
                FilterResult::Accept => return FilterResult::Accept,
                FilterResult::Reject => has_reject = true,
                FilterResult::Neutral => {}
            }
        }

        if has_reject {
            FilterResult::Reject
        } else {
            FilterResult::Neutral
        }
    }
}

impl Default for CompositeFilter {
    fn default() -> Self {
        Self::new(FilterLogic::And)
    }
}

impl std::fmt::Debug for CompositeFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("CompositeFilter")
            .field("logic", &self.logic)
            .field("filter_count", &self.filters.len())
            .field("name", &self.name)
            .finish()
    }
}

/// 始终接受的过滤器
///
/// 用于测试或作为默认过滤器。
#[derive(Debug, Clone, Copy, Default)]
pub struct AcceptAllFilter;

impl Filter for AcceptAllFilter {
    fn filter(&self, _event: &LogEvent) -> FilterResult {
        FilterResult::Accept
    }

    fn name(&self) -> &str {
        "accept_all"
    }
}

/// 始终拒绝的过滤器
///
/// 用于测试或禁用日志输出。
#[derive(Debug, Clone, Copy, Default)]
pub struct RejectAllFilter;

impl Filter for RejectAllFilter {
    fn filter(&self, _event: &LogEvent) -> FilterResult {
        FilterResult::Reject
    }

    fn name(&self) -> &str {
        "reject_all"
    }
}

/// 始终返回中立的过滤器
///
/// 用于测试。
#[derive(Debug, Clone, Copy, Default)]
pub struct NeutralFilter;

impl Filter for NeutralFilter {
    fn filter(&self, _event: &LogEvent) -> FilterResult {
        FilterResult::Neutral
    }

    fn name(&self) -> &str {
        "neutral"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    // 创建测试用的日志事件
    fn create_test_event(level: Level, message: &str) -> LogEvent {
        LogEvent::new(level, "test::module", message)
    }

    #[test]
    fn test_filter_result_is_methods() {
        assert!(FilterResult::Accept.is_accept());
        assert!(!FilterResult::Accept.is_reject());
        assert!(!FilterResult::Accept.is_neutral());

        assert!(!FilterResult::Reject.is_accept());
        assert!(FilterResult::Reject.is_reject());
        assert!(!FilterResult::Reject.is_neutral());

        assert!(!FilterResult::Neutral.is_accept());
        assert!(!FilterResult::Neutral.is_reject());
        assert!(FilterResult::Neutral.is_neutral());
    }

    #[test]
    fn test_filter_result_or_default() {
        assert_eq!(
            FilterResult::Accept.or_default(FilterResult::Reject),
            FilterResult::Accept
        );
        assert_eq!(
            FilterResult::Reject.or_default(FilterResult::Accept),
            FilterResult::Reject
        );
        assert_eq!(
            FilterResult::Neutral.or_default(FilterResult::Accept),
            FilterResult::Accept
        );
        assert_eq!(
            FilterResult::Neutral.or_default(FilterResult::Reject),
            FilterResult::Reject
        );
    }

    #[test]
    fn test_filter_result_display() {
        assert_eq!(format!("{}", FilterResult::Accept), "Accept");
        assert_eq!(format!("{}", FilterResult::Reject), "Reject");
        assert_eq!(format!("{}", FilterResult::Neutral), "Neutral");
    }

    #[test]
    fn test_filter_logic_display() {
        assert_eq!(format!("{}", FilterLogic::And), "AND");
        assert_eq!(format!("{}", FilterLogic::Or), "OR");
    }

    #[test]
    fn test_accept_all_filter() {
        let filter = AcceptAllFilter;
        let event = create_test_event(Level::Info, "test");

        assert_eq!(filter.filter(&event), FilterResult::Accept);
        assert_eq!(filter.name(), "accept_all");
    }

    #[test]
    fn test_reject_all_filter() {
        let filter = RejectAllFilter;
        let event = create_test_event(Level::Info, "test");

        assert_eq!(filter.filter(&event), FilterResult::Reject);
        assert_eq!(filter.name(), "reject_all");
    }

    #[test]
    fn test_neutral_filter() {
        let filter = NeutralFilter;
        let event = create_test_event(Level::Info, "test");

        assert_eq!(filter.filter(&event), FilterResult::Neutral);
        assert_eq!(filter.name(), "neutral");
    }

    #[test]
    fn test_composite_filter_empty() {
        let filter = CompositeFilter::new(FilterLogic::And);
        let event = create_test_event(Level::Info, "test");

        // 空过滤器返回中立
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
        assert!(filter.is_empty());
        assert_eq!(filter.len(), 0);
    }

    #[test]
    fn test_composite_filter_and_all_accept() {
        let filter = CompositeFilter::and()
            .with_filter(Box::new(AcceptAllFilter))
            .with_filter(Box::new(AcceptAllFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_composite_filter_and_one_reject() {
        let filter = CompositeFilter::and()
            .with_filter(Box::new(AcceptAllFilter))
            .with_filter(Box::new(RejectAllFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Reject);
    }

    #[test]
    fn test_composite_filter_and_all_neutral() {
        let filter = CompositeFilter::and()
            .with_filter(Box::new(NeutralFilter))
            .with_filter(Box::new(NeutralFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_composite_filter_and_accept_and_neutral() {
        let filter = CompositeFilter::and()
            .with_filter(Box::new(AcceptAllFilter))
            .with_filter(Box::new(NeutralFilter));

        let event = create_test_event(Level::Info, "test");
        // 有 Accept 且没有 Reject，结果为 Accept
        assert_eq!(filter.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_composite_filter_or_one_accept() {
        let filter = CompositeFilter::or()
            .with_filter(Box::new(RejectAllFilter))
            .with_filter(Box::new(AcceptAllFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_composite_filter_or_all_reject() {
        let filter = CompositeFilter::or()
            .with_filter(Box::new(RejectAllFilter))
            .with_filter(Box::new(RejectAllFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Reject);
    }

    #[test]
    fn test_composite_filter_or_all_neutral() {
        let filter = CompositeFilter::or()
            .with_filter(Box::new(NeutralFilter))
            .with_filter(Box::new(NeutralFilter));

        let event = create_test_event(Level::Info, "test");
        assert_eq!(filter.filter(&event), FilterResult::Neutral);
    }

    #[test]
    fn test_composite_filter_or_reject_and_neutral() {
        let filter = CompositeFilter::or()
            .with_filter(Box::new(RejectAllFilter))
            .with_filter(Box::new(NeutralFilter));

        let event = create_test_event(Level::Info, "test");
        // 有 Reject 且没有 Accept，结果为 Reject
        assert_eq!(filter.filter(&event), FilterResult::Reject);
    }

    #[test]
    fn test_composite_filter_add_filter() {
        let mut filter = CompositeFilter::new(FilterLogic::And);
        assert_eq!(filter.len(), 0);

        filter.add_filter(Box::new(AcceptAllFilter));
        assert_eq!(filter.len(), 1);

        filter.add_filter(Box::new(RejectAllFilter));
        assert_eq!(filter.len(), 2);
    }

    #[test]
    fn test_composite_filter_clear() {
        let mut filter = CompositeFilter::and()
            .with_filter(Box::new(AcceptAllFilter))
            .with_filter(Box::new(RejectAllFilter));

        assert_eq!(filter.len(), 2);
        filter.clear();
        assert_eq!(filter.len(), 0);
        assert!(filter.is_empty());
    }

    #[test]
    fn test_composite_filter_logic() {
        let and_filter = CompositeFilter::and();
        assert_eq!(and_filter.logic(), FilterLogic::And);

        let or_filter = CompositeFilter::or();
        assert_eq!(or_filter.logic(), FilterLogic::Or);
    }

    #[test]
    fn test_composite_filter_with_name() {
        let filter = CompositeFilter::and().with_name("my_filter");
        assert_eq!(filter.name(), "my_filter");
    }

    #[test]
    fn test_composite_filter_debug() {
        let filter = CompositeFilter::and()
            .with_name("test_filter")
            .with_filter(Box::new(AcceptAllFilter));

        let debug_str = format!("{:?}", filter);
        assert!(debug_str.contains("CompositeFilter"));
        assert!(debug_str.contains("And"));
        assert!(debug_str.contains("test_filter"));
    }

    #[test]
    fn test_composite_filter_nested() {
        // 创建嵌套的组合过滤器
        let inner = CompositeFilter::or()
            .with_filter(Box::new(RejectAllFilter))
            .with_filter(Box::new(AcceptAllFilter)); // OR: Accept

        let outer = CompositeFilter::and()
            .with_filter(Box::new(inner))
            .with_filter(Box::new(AcceptAllFilter)); // AND: Accept

        let event = create_test_event(Level::Info, "test");
        assert_eq!(outer.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_composite_filter_nested_reject() {
        // 创建嵌套的组合过滤器
        let inner = CompositeFilter::and()
            .with_filter(Box::new(AcceptAllFilter))
            .with_filter(Box::new(RejectAllFilter)); // AND: Reject

        let outer = CompositeFilter::or()
            .with_filter(Box::new(inner))
            .with_filter(Box::new(RejectAllFilter)); // OR: Reject

        let event = create_test_event(Level::Info, "test");
        assert_eq!(outer.filter(&event), FilterResult::Reject);
    }
}
