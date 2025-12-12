//! 模块过滤器
//!
//! 根据模块路径过滤日志事件，支持按模块路径前缀过滤和每个模块独立的日志级别。
//!
//! # 概述
//!
//! `ModuleFilter` 允许为不同的模块路径配置不同的日志级别。
//! 支持模块路径前缀匹配，例如 `my_app::core` 可以匹配 `my_app::core::auth`。
//!
//! # 示例
//!
//! ```rust
//! use log4r::filter::{Filter, FilterResult};
//! use log4r::filter::module::ModuleFilter;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建模块过滤器
//! let filter = ModuleFilter::new()
//!     .with_module("my_app::core", Level::Debug)  // core 模块使用 DEBUG 级别
//!     .with_module("my_app::api", Level::Info)    // api 模块使用 INFO 级别
//!     .with_default_level(Level::Warn);           // 其他模块使用 WARN 级别
//!
//! // my_app::core::auth 模块的 DEBUG 日志会被接受
//! let event = LogEvent::new(Level::Debug, "my_app::core::auth", "debug message");
//! assert_eq!(filter.filter(&event), FilterResult::Accept);
//!
//! // my_app::api 模块的 DEBUG 日志会被拒绝（低于 INFO）
//! let event = LogEvent::new(Level::Debug, "my_app::api", "debug message");
//! assert_eq!(filter.filter(&event), FilterResult::Reject);
//! ```

use std::collections::HashMap;

use crate::event::LogEvent;
use crate::filter::{Filter, FilterResult};
use crate::level::Level;

/// 模块过滤器
///
/// 根据模块路径前缀过滤日志事件，支持为每个模块配置独立的日志级别。
///
/// # 匹配规则
///
/// 1. 精确匹配优先：如果模块路径完全匹配某个配置，使用该配置的级别
/// 2. 前缀匹配：如果模块路径以某个配置的前缀开头（后跟 `::`），使用该配置的级别
/// 3. 最长前缀优先：如果多个前缀匹配，使用最长的前缀
/// 4. 默认级别：如果没有匹配的配置，使用默认级别
///
/// # 线程安全
///
/// `ModuleFilter` 是 `Send + Sync` 的，可以安全地在多线程环境中使用。
#[derive(Debug, Clone)]
pub struct ModuleFilter {
    /// 模块级别配置：模块路径前缀 -> 最小日志级别
    modules: HashMap<String, Level>,
    /// 默认日志级别（当没有匹配的模块配置时使用）
    default_level: Level,
    /// 过滤器名称
    name: String,
}

impl ModuleFilter {
    /// 创建一个新的模块过滤器
    ///
    /// 默认级别为 INFO。
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::filter::module::ModuleFilter;
    ///
    /// let filter = ModuleFilter::new();
    /// ```
    pub fn new() -> Self {
        Self {
            modules: HashMap::new(),
            default_level: Level::Info,
            name: "module_filter".to_string(),
        }
    }

    /// 创建一个带默认级别的模块过滤器
    ///
    /// # 参数
    ///
    /// * `default_level` - 默认日志级别
    pub fn with_default_level(mut self, default_level: Level) -> Self {
        self.default_level = default_level;
        self
    }

    /// 添加一个模块级别配置（链式调用）
    ///
    /// # 参数
    ///
    /// * `module_path` - 模块路径前缀
    /// * `level` - 该模块的最小日志级别
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::filter::module::ModuleFilter;
    /// use log4r::level::Level;
    ///
    /// let filter = ModuleFilter::new()
    ///     .with_module("my_app::core", Level::Debug)
    ///     .with_module("my_app::api", Level::Info);
    /// ```
    pub fn with_module(mut self, module_path: impl Into<String>, level: Level) -> Self {
        self.modules.insert(module_path.into(), level);
        self
    }

    /// 添加一个模块级别配置
    ///
    /// # 参数
    ///
    /// * `module_path` - 模块路径前缀
    /// * `level` - 该模块的最小日志级别
    pub fn add_module(&mut self, module_path: impl Into<String>, level: Level) {
        self.modules.insert(module_path.into(), level);
    }

    /// 移除一个模块级别配置
    ///
    /// # 参数
    ///
    /// * `module_path` - 要移除的模块路径前缀
    ///
    /// # 返回值
    ///
    /// 如果存在该配置，返回被移除的级别；否则返回 None。
    pub fn remove_module(&mut self, module_path: &str) -> Option<Level> {
        self.modules.remove(module_path)
    }

    /// 设置过滤器名称（链式调用）
    pub fn with_name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 获取默认日志级别
    #[inline]
    pub fn default_level(&self) -> Level {
        self.default_level
    }

    /// 设置默认日志级别
    pub fn set_default_level(&mut self, level: Level) {
        self.default_level = level;
    }

    /// 获取模块配置数量
    #[inline]
    pub fn len(&self) -> usize {
        self.modules.len()
    }

    /// 检查是否没有模块配置
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.modules.is_empty()
    }

    /// 清空所有模块配置
    pub fn clear(&mut self) {
        self.modules.clear();
    }

    /// 获取指定模块的配置级别
    ///
    /// # 参数
    ///
    /// * `module_path` - 模块路径
    ///
    /// # 返回值
    ///
    /// 返回匹配的最小日志级别。如果没有匹配的配置，返回默认级别。
    pub fn get_level_for_module(&self, module_path: &str) -> Level {
        // 1. 精确匹配
        if let Some(&level) = self.modules.get(module_path) {
            return level;
        }

        // 2. 前缀匹配（最长前缀优先）
        let mut best_match: Option<(&str, Level)> = None;

        for (prefix, &level) in &self.modules {
            // 检查是否为前缀匹配
            // module_path 必须以 prefix 开头，且后面紧跟 "::" 或者完全相等
            if module_path.starts_with(prefix.as_str()) {
                let remaining = &module_path[prefix.len()..];
                // 必须是完全匹配或者后面紧跟 "::"
                if remaining.is_empty() || remaining.starts_with("::") {
                    // 选择最长的前缀
                    match best_match {
                        None => best_match = Some((prefix.as_str(), level)),
                        Some((best_prefix, _)) if prefix.len() > best_prefix.len() => {
                            best_match = Some((prefix.as_str(), level));
                        }
                        _ => {}
                    }
                }
            }
        }

        best_match
            .map(|(_, level)| level)
            .unwrap_or(self.default_level)
    }

    /// 检查给定模块和级别是否会被接受
    ///
    /// # 参数
    ///
    /// * `module_path` - 模块路径
    /// * `level` - 日志级别
    ///
    /// # 返回值
    ///
    /// 如果级别大于等于该模块的最小级别，返回 `true`；否则返回 `false`。
    #[inline]
    pub fn is_enabled(&self, module_path: &str, level: Level) -> bool {
        let min_level = self.get_level_for_module(module_path);
        level >= min_level
    }

    /// 获取所有模块配置的迭代器
    pub fn modules(&self) -> impl Iterator<Item = (&String, &Level)> {
        self.modules.iter()
    }
}

impl Filter for ModuleFilter {
    /// 根据模块路径和日志级别过滤事件
    ///
    /// # 过滤规则
    ///
    /// 1. 查找匹配的模块配置（精确匹配或最长前缀匹配）
    /// 2. 如果事件级别 >= 匹配的最小级别，返回 `Accept`
    /// 3. 如果事件级别 < 匹配的最小级别，返回 `Reject`
    fn filter(&self, event: &LogEvent) -> FilterResult {
        if self.is_enabled(&event.target, event.level) {
            FilterResult::Accept
        } else {
            FilterResult::Reject
        }
    }

    fn name(&self) -> &str {
        &self.name
    }
}

impl Default for ModuleFilter {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Display for ModuleFilter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "ModuleFilter(modules={}, default={})",
            self.modules.len(),
            self.default_level
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // 辅助函数：创建指定模块和级别的测试事件
    fn create_event(target: &str, level: Level) -> LogEvent {
        LogEvent::new(level, target, "test message")
    }

    #[test]
    fn test_module_filter_new() {
        let filter = ModuleFilter::new();
        assert_eq!(filter.default_level(), Level::Info);
        assert!(filter.is_empty());
        assert_eq!(filter.name(), "module_filter");
    }

    #[test]
    fn test_module_filter_with_default_level() {
        let filter = ModuleFilter::new().with_default_level(Level::Warn);
        assert_eq!(filter.default_level(), Level::Warn);
    }

    #[test]
    fn test_module_filter_with_module() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_module("my_app::api", Level::Info);

        assert_eq!(filter.len(), 2);
        assert!(!filter.is_empty());
    }

    #[test]
    fn test_module_filter_add_remove_module() {
        let mut filter = ModuleFilter::new();

        filter.add_module("my_app::core", Level::Debug);
        assert_eq!(filter.len(), 1);

        let removed = filter.remove_module("my_app::core");
        assert_eq!(removed, Some(Level::Debug));
        assert!(filter.is_empty());

        let removed = filter.remove_module("nonexistent");
        assert_eq!(removed, None);
    }

    #[test]
    fn test_module_filter_set_default_level() {
        let mut filter = ModuleFilter::new();
        assert_eq!(filter.default_level(), Level::Info);

        filter.set_default_level(Level::Error);
        assert_eq!(filter.default_level(), Level::Error);
    }

    #[test]
    fn test_module_filter_clear() {
        let mut filter = ModuleFilter::new()
            .with_module("a", Level::Debug)
            .with_module("b", Level::Info);

        assert_eq!(filter.len(), 2);
        filter.clear();
        assert!(filter.is_empty());
    }

    #[test]
    fn test_module_filter_exact_match() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_default_level(Level::Warn);

        // 精确匹配
        assert_eq!(filter.get_level_for_module("my_app::core"), Level::Debug);
    }

    #[test]
    fn test_module_filter_prefix_match() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_default_level(Level::Warn);

        // 前缀匹配
        assert_eq!(
            filter.get_level_for_module("my_app::core::auth"),
            Level::Debug
        );
        assert_eq!(
            filter.get_level_for_module("my_app::core::db::pool"),
            Level::Debug
        );
    }

    #[test]
    fn test_module_filter_no_match() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_default_level(Level::Warn);

        // 不匹配，使用默认级别
        assert_eq!(filter.get_level_for_module("my_app::api"), Level::Warn);
        assert_eq!(filter.get_level_for_module("other_app"), Level::Warn);
    }

    #[test]
    fn test_module_filter_longest_prefix_match() {
        let filter = ModuleFilter::new()
            .with_module("my_app", Level::Warn)
            .with_module("my_app::core", Level::Info)
            .with_module("my_app::core::auth", Level::Debug)
            .with_default_level(Level::Error);

        // 最长前缀匹配
        assert_eq!(
            filter.get_level_for_module("my_app::core::auth::login"),
            Level::Debug
        );
        assert_eq!(filter.get_level_for_module("my_app::core::db"), Level::Info);
        assert_eq!(filter.get_level_for_module("my_app::api"), Level::Warn);
        assert_eq!(filter.get_level_for_module("other"), Level::Error);
    }

    #[test]
    fn test_module_filter_partial_name_no_match() {
        let filter = ModuleFilter::new()
            .with_module("my_app", Level::Debug)
            .with_default_level(Level::Warn);

        // "my_app_extra" 不应该匹配 "my_app"（不是以 "::" 分隔）
        assert_eq!(filter.get_level_for_module("my_app_extra"), Level::Warn);
        assert_eq!(filter.get_level_for_module("my_application"), Level::Warn);
    }

    #[test]
    fn test_module_filter_is_enabled() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_default_level(Level::Warn);

        // my_app::core 模块使用 DEBUG 级别
        assert!(filter.is_enabled("my_app::core", Level::Debug));
        assert!(filter.is_enabled("my_app::core", Level::Info));
        assert!(filter.is_enabled("my_app::core", Level::Fatal));

        // 其他模块使用 WARN 级别
        assert!(!filter.is_enabled("my_app::api", Level::Debug));
        assert!(!filter.is_enabled("my_app::api", Level::Info));
        assert!(filter.is_enabled("my_app::api", Level::Warn));
        assert!(filter.is_enabled("my_app::api", Level::Error));
    }

    #[test]
    fn test_module_filter_filter_accept() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Debug)
            .with_default_level(Level::Warn);

        // my_app::core 模块的 DEBUG 日志应该被接受
        let event = create_event("my_app::core", Level::Debug);
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // my_app::core::auth 子模块的 INFO 日志应该被接受
        let event = create_event("my_app::core::auth", Level::Info);
        assert_eq!(filter.filter(&event), FilterResult::Accept);

        // 其他模块的 WARN 日志应该被接受
        let event = create_event("my_app::api", Level::Warn);
        assert_eq!(filter.filter(&event), FilterResult::Accept);
    }

    #[test]
    fn test_module_filter_filter_reject() {
        let filter = ModuleFilter::new()
            .with_module("my_app::core", Level::Info)
            .with_default_level(Level::Warn);

        // my_app::core 模块的 DEBUG 日志应该被拒绝
        let event = create_event("my_app::core", Level::Debug);
        assert_eq!(filter.filter(&event), FilterResult::Reject);

        // 其他模块的 INFO 日志应该被拒绝
        let event = create_event("my_app::api", Level::Info);
        assert_eq!(filter.filter(&event), FilterResult::Reject);
    }

    #[test]
    fn test_module_filter_with_name() {
        let filter = ModuleFilter::new().with_name("my_module_filter");
        assert_eq!(filter.name(), "my_module_filter");
    }

    #[test]
    fn test_module_filter_display() {
        let filter = ModuleFilter::new()
            .with_module("a", Level::Debug)
            .with_module("b", Level::Info)
            .with_default_level(Level::Warn);

        let display = format!("{}", filter);
        assert!(display.contains("ModuleFilter"));
        assert!(display.contains("modules=2"));
        assert!(display.contains("WARN"));
    }

    #[test]
    fn test_module_filter_default() {
        let filter = ModuleFilter::default();
        assert_eq!(filter.default_level(), Level::Info);
        assert!(filter.is_empty());
    }

    #[test]
    fn test_module_filter_modules_iterator() {
        let filter = ModuleFilter::new()
            .with_module("a", Level::Debug)
            .with_module("b", Level::Info);

        let modules: Vec<_> = filter.modules().collect();
        assert_eq!(modules.len(), 2);
    }

    #[test]
    fn test_module_filter_empty_target() {
        let filter = ModuleFilter::new()
            .with_module("my_app", Level::Debug)
            .with_default_level(Level::Warn);

        // 空目标使用默认级别
        assert_eq!(filter.get_level_for_module(""), Level::Warn);
    }

    #[test]
    fn test_module_filter_root_module() {
        let filter = ModuleFilter::new()
            .with_module("", Level::Debug) // 根模块
            .with_default_level(Level::Warn);

        // 空字符串前缀匹配所有模块
        // 但由于我们检查 "::" 分隔符，空字符串只能精确匹配空字符串
        assert_eq!(filter.get_level_for_module(""), Level::Debug);
        // 其他模块不匹配空字符串前缀（因为不是以 "::" 开头）
        assert_eq!(filter.get_level_for_module("my_app"), Level::Warn);
    }

    #[test]
    fn test_module_filter_complex_scenario() {
        // 模拟真实场景
        let filter = ModuleFilter::new()
            .with_module("log4r", Level::Warn) // 库本身使用 WARN
            .with_module("my_app", Level::Info) // 应用使用 INFO
            .with_module("my_app::core", Level::Debug) // 核心模块使用 DEBUG
            .with_module("my_app::api", Level::Info) // API 模块使用 INFO
            .with_module("tokio", Level::Warn) // tokio 使用 WARN
            .with_default_level(Level::Error); // 其他使用 ERROR

        // 测试各种模块
        assert_eq!(filter.get_level_for_module("log4r::filter"), Level::Warn);
        assert_eq!(
            filter.get_level_for_module("my_app::core::auth"),
            Level::Debug
        );
        assert_eq!(filter.get_level_for_module("my_app::api::v1"), Level::Info);
        assert_eq!(filter.get_level_for_module("my_app::util"), Level::Info);
        assert_eq!(filter.get_level_for_module("tokio::runtime"), Level::Warn);
        assert_eq!(filter.get_level_for_module("hyper::client"), Level::Error);
    }

    #[test]
    fn test_module_filter_all_levels() {
        // 测试所有级别组合
        for min_level in Level::ALL {
            let filter = ModuleFilter::new()
                .with_module("test", min_level)
                .with_default_level(Level::Fatal);

            for event_level in Level::ALL {
                let event = create_event("test", event_level);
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
}
