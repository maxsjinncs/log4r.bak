//! tracing 集成模块
//!
//! 实现自定义 tracing Subscriber 和 Layer，将 tracing 事件转换为 log4r 日志事件。
//!
//! # 功能
//!
//! - 自定义 tracing Layer，将 tracing 事件转发到 log4r
//! - 运行时日志级别调整（100ms 内生效）
//! - 支持结构化字段
//! - 支持 span 上下文
//! - 支持全局和模块级别的日志级别控制
//!
//! # 架构
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                    Application Code                          │
//! │              (tracing::info!, tracing::error!, etc.)        │
//! └─────────────────────────────────────────────────────────────┘
//!                               │
//!                               ▼
//! ┌─────────────────────────────────────────────────────────────┐
//! │                    tracing Subscriber                        │
//! │  ┌─────────────────────────────────────────────────────┐    │
//! │  │                   Log4rLayer                         │    │
//! │  │  ┌─────────────┐  ┌─────────────┐  ┌─────────────┐  │    │
//! │  │  │ Level       │  │ Field       │  │ Event       │  │    │
//! │  │  │ Controller  │  │ Visitor     │  │ Converter   │  │    │
//! │  │  └─────────────┘  └─────────────┘  └─────────────┘  │    │
//! │  └─────────────────────────────────────────────────────┘    │
//! └─────────────────────────────────────────────────────────────┘
//!                               │
//!                               ▼
//! ┌─────────────────────────────────────────────────────────────┐
//! │                      Log4r Core                              │
//! │                  (AsyncRuntime, Appenders)                   │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! # 示例
//!
//! ## 基本用法
//!
//! ```rust,ignore
//! use log4r::tracing_layer::Log4rLayer;
//! use tracing_subscriber::prelude::*;
//!
//! // 创建 log4r layer
//! let log4r_layer = Log4rLayer::new();
//!
//! // 注册到 tracing subscriber
//! tracing_subscriber::registry()
//!     .with(log4r_layer)
//!     .init();
//!
//! // 使用 tracing 宏记录日志
//! tracing::info!("Hello from tracing!");
//! ```
//!
//! ## 运行时级别调整
//!
//! ```rust,ignore
//! use log4r::tracing_layer::{Log4rLayer, LevelController};
//! use log4r::Level;
//! use tracing_subscriber::prelude::*;
//!
//! // 创建带级别控制器的 layer
//! let (layer, controller) = Log4rLayer::with_controller(Level::Info);
//!
//! tracing_subscriber::registry()
//!     .with(layer)
//!     .init();
//!
//! // 运行时调整全局级别
//! controller.set_global_level(Level::Debug);
//!
//! // 为特定模块设置级别
//! controller.set_module_level("my_app::core", Level::Trace);
//! ```
//!
//! ## 与 Log4r 核心集成
//!
//! ```rust,ignore
//! use log4r::{Log4r, Level};
//! use log4r::tracing_layer::setup_tracing;
//!
//! // 初始化 Log4r
//! Log4r::init().expect("Failed to initialize Log4r");
//!
//! // 设置 tracing 集成
//! let controller = setup_tracing(Level::Info);
//!
//! // 现在可以使用 tracing 宏
//! tracing::info!("This will be processed by Log4r");
//!
//! // 运行时调整级别
//! controller.set_global_level(Level::Debug);
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F001.7: 运行时级别调整（100ms 内生效）
//! - F052: 运行时级别调整（支持全局和模块级别）
//! - C002: 基于 tracing 生态系统

use crate::event::{Location, LogEvent, Value};
use crate::level::Level;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::Arc;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Record};
use tracing::{Event, Id, Metadata, Subscriber};
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::LookupSpan;
use tracing_subscriber::Layer;

// ============================================================================
// 运行时级别控制
// ============================================================================

/// 运行时级别控制器
///
/// 支持在运行时动态调整日志级别，级别变更在 100ms 内生效。
///
/// # 线程安全
///
/// 使用原子操作实现，可以在多线程环境中安全使用。
///
/// # Requirements
///
/// - F001.7: 运行时级别调整（100ms 内生效）
/// - F052: 运行时级别调整
#[derive(Debug, Clone)]
pub struct LevelController {
    /// 全局日志级别（原子存储）
    global_level: Arc<AtomicU8>,
    /// 模块级别映射（使用 RwLock 保护）
    module_levels: Arc<std::sync::RwLock<HashMap<String, Level>>>,
}

impl Default for LevelController {
    fn default() -> Self {
        Self::new(Level::Info)
    }
}

impl LevelController {
    /// 创建新的级别控制器
    ///
    /// # 参数
    ///
    /// * `initial_level` - 初始全局日志级别
    pub fn new(initial_level: Level) -> Self {
        Self {
            global_level: Arc::new(AtomicU8::new(initial_level.as_u8())),
            module_levels: Arc::new(std::sync::RwLock::new(HashMap::new())),
        }
    }

    /// 获取当前全局日志级别
    #[inline]
    pub fn global_level(&self) -> Level {
        Level::from_u8(self.global_level.load(Ordering::Relaxed)).unwrap_or(Level::Info)
    }

    /// 设置全局日志级别
    ///
    /// 级别变更立即生效（原子操作）。
    ///
    /// # 参数
    ///
    /// * `level` - 新的日志级别
    #[inline]
    pub fn set_global_level(&self, level: Level) {
        self.global_level.store(level.as_u8(), Ordering::Relaxed);
    }

    /// 获取指定模块的日志级别
    ///
    /// 如果模块没有单独设置级别，返回 None。
    pub fn module_level(&self, module: &str) -> Option<Level> {
        let levels = self.module_levels.read().ok()?;

        // 精确匹配
        if let Some(&level) = levels.get(module) {
            return Some(level);
        }

        // 前缀匹配（查找最长匹配的父模块）
        let mut best_match: Option<(&str, Level)> = None;
        for (prefix, &level) in levels.iter() {
            if module.starts_with(prefix)
                && (module.len() == prefix.len()
                    || module.as_bytes().get(prefix.len()) == Some(&b':'))
            {
                if best_match.map_or(true, |(best, _)| prefix.len() > best.len()) {
                    best_match = Some((prefix, level));
                }
            }
        }

        best_match.map(|(_, level)| level)
    }

    /// 设置指定模块的日志级别
    ///
    /// # 参数
    ///
    /// * `module` - 模块路径
    /// * `level` - 日志级别
    pub fn set_module_level(&self, module: impl Into<String>, level: Level) {
        if let Ok(mut levels) = self.module_levels.write() {
            levels.insert(module.into(), level);
        }
    }

    /// 移除指定模块的日志级别设置
    ///
    /// 移除后，该模块将使用全局日志级别。
    pub fn remove_module_level(&self, module: &str) {
        if let Ok(mut levels) = self.module_levels.write() {
            levels.remove(module);
        }
    }

    /// 清除所有模块级别设置
    pub fn clear_module_levels(&self) {
        if let Ok(mut levels) = self.module_levels.write() {
            levels.clear();
        }
    }

    /// 获取所有模块级别设置
    pub fn all_module_levels(&self) -> HashMap<String, Level> {
        self.module_levels
            .read()
            .map(|levels| levels.clone())
            .unwrap_or_default()
    }

    /// 检查指定模块和级别是否应该记录日志
    ///
    /// # 参数
    ///
    /// * `module` - 模块路径
    /// * `level` - 日志级别
    ///
    /// # 返回值
    ///
    /// 如果应该记录日志返回 true，否则返回 false。
    #[inline]
    pub fn is_enabled(&self, module: &str, level: Level) -> bool {
        // 首先检查模块级别
        if let Some(module_level) = self.module_level(module) {
            return level >= module_level;
        }
        // 使用全局级别
        level >= self.global_level()
    }
}

// ============================================================================
// 字段访问器
// ============================================================================

/// tracing 字段访问器
///
/// 用于收集 tracing 事件中的结构化字段。
#[derive(Debug, Default)]
struct FieldVisitor {
    /// 收集的字段
    fields: HashMap<String, Value>,
    /// 消息字段（特殊处理）
    message: Option<String>,
}

impl FieldVisitor {
    fn new() -> Self {
        Self::default()
    }
}

impl Visit for FieldVisitor {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        let name = field.name();
        if name == "message" {
            self.message = Some(format!("{:?}", value));
        } else {
            self.fields
                .insert(name.to_string(), Value::String(format!("{:?}", value)));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        let name = field.name();
        if name == "message" {
            self.message = Some(value.to_string());
        } else {
            self.fields
                .insert(name.to_string(), Value::String(value.to_string()));
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.fields
            .insert(field.name().to_string(), Value::Int(value));
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        // 转换为 i64，可能会溢出但对于日志来说通常可以接受
        self.fields
            .insert(field.name().to_string(), Value::Int(value as i64));
    }

    fn record_i128(&mut self, field: &Field, value: i128) {
        // 转换为 i64，可能会溢出
        self.fields
            .insert(field.name().to_string(), Value::Int(value as i64));
    }

    fn record_u128(&mut self, field: &Field, value: u128) {
        // 转换为 i64，可能会溢出
        self.fields
            .insert(field.name().to_string(), Value::Int(value as i64));
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.fields
            .insert(field.name().to_string(), Value::Float(value));
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.fields
            .insert(field.name().to_string(), Value::Bool(value));
    }

    fn record_error(&mut self, field: &Field, value: &(dyn std::error::Error + 'static)) {
        self.fields
            .insert(field.name().to_string(), Value::String(value.to_string()));
    }
}

// ============================================================================
// Log4r Layer
// ============================================================================

/// Log4r tracing Layer
///
/// 将 tracing 事件转换为 log4r 日志事件并发送到 log4r 运行时。
///
/// # 功能
///
/// - 将 tracing 事件转换为 LogEvent
/// - 支持运行时级别调整
/// - 支持结构化字段
/// - 支持 span 上下文
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::tracing_layer::Log4rLayer;
/// use tracing_subscriber::prelude::*;
///
/// let layer = Log4rLayer::new();
/// tracing_subscriber::registry()
///     .with(layer)
///     .init();
/// ```
///
/// # Requirements
///
/// - F001.7: 运行时级别调整
/// - F052: 运行时级别调整
/// - C002: 基于 tracing 生态系统
pub struct Log4rLayer {
    /// 级别控制器
    level_controller: LevelController,
    /// 是否包含源码位置
    include_location: bool,
    /// 是否包含 span 上下文
    include_span_context: bool,
}

impl Default for Log4rLayer {
    fn default() -> Self {
        Self::new()
    }
}

impl Log4rLayer {
    /// 创建新的 Log4r Layer
    pub fn new() -> Self {
        Self {
            level_controller: LevelController::default(),
            include_location: true,
            include_span_context: true,
        }
    }

    /// 使用指定的级别控制器创建 Layer
    pub fn with_level_controller(level_controller: LevelController) -> Self {
        Self {
            level_controller,
            include_location: true,
            include_span_context: true,
        }
    }

    /// 创建 Layer 并返回级别控制器
    ///
    /// 这是一个便捷方法，同时创建 Layer 和 LevelController。
    ///
    /// # 参数
    ///
    /// * `level` - 初始日志级别
    ///
    /// # 返回值
    ///
    /// 返回 (Log4rLayer, LevelController) 元组。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::tracing_layer::Log4rLayer;
    /// use log4r::Level;
    /// use tracing_subscriber::prelude::*;
    ///
    /// let (layer, controller) = Log4rLayer::with_controller(Level::Info);
    ///
    /// tracing_subscriber::registry()
    ///     .with(layer)
    ///     .init();
    ///
    /// // 运行时调整级别
    /// controller.set_global_level(Level::Debug);
    /// ```
    pub fn with_controller(level: Level) -> (Self, LevelController) {
        let level_controller = LevelController::new(level);
        let layer = Self::with_level_controller(level_controller.clone());
        (layer, level_controller)
    }

    /// 设置是否包含源码位置
    pub fn with_location(mut self, include: bool) -> Self {
        self.include_location = include;
        self
    }

    /// 设置是否包含 span 上下文
    pub fn with_span_context(mut self, include: bool) -> Self {
        self.include_span_context = include;
        self
    }

    /// 获取级别控制器的引用
    pub fn level_controller(&self) -> &LevelController {
        &self.level_controller
    }

    /// 获取级别控制器的克隆
    pub fn level_controller_clone(&self) -> LevelController {
        self.level_controller.clone()
    }

    /// 将 tracing Level 转换为 log4r Level
    ///
    /// # 参数
    ///
    /// * `level` - tracing 日志级别
    ///
    /// # 返回值
    ///
    /// 对应的 log4r 日志级别
    ///
    /// # 注意
    ///
    /// tracing 没有 FATAL 级别，所以 ERROR 映射到 log4r 的 ERROR。
    /// 如果需要记录 FATAL 级别日志，请直接使用 Log4r::log() 方法。
    pub fn convert_level(level: &tracing::Level) -> Level {
        match *level {
            tracing::Level::TRACE => Level::Trace,
            tracing::Level::DEBUG => Level::Debug,
            tracing::Level::INFO => Level::Info,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::ERROR => Level::Error,
        }
    }

    /// 从 Metadata 创建 Location
    fn create_location(metadata: &Metadata<'_>) -> Option<Location> {
        let file = metadata.file()?;
        let line = metadata.line()?;
        let module_path = metadata.module_path().unwrap_or("");
        Some(Location::new_owned(
            file.to_string(),
            line,
            module_path.to_string(),
        ))
    }
}

impl<S> Layer<S> for Log4rLayer
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: Context<'_, S>) -> bool {
        let level = Self::convert_level(metadata.level());
        let target = metadata.target();
        self.level_controller.is_enabled(target, level)
    }

    fn on_event(&self, event: &Event<'_>, ctx: Context<'_, S>) {
        let metadata = event.metadata();
        let level = Self::convert_level(metadata.level());
        let target = metadata.target();

        // 检查是否应该记录
        if !self.level_controller.is_enabled(target, level) {
            return;
        }

        // 收集字段
        let mut visitor = FieldVisitor::new();
        event.record(&mut visitor);

        // 构建消息
        let message = visitor.message.unwrap_or_default();

        // 收集 span 上下文字段
        let mut fields = visitor.fields;
        if self.include_span_context {
            if let Some(scope) = ctx.event_scope(event) {
                for span in scope {
                    let extensions = span.extensions();
                    if let Some(span_fields) = extensions.get::<HashMap<String, Value>>() {
                        for (key, value) in span_fields {
                            // 使用 span.field_name 格式避免冲突
                            let prefixed_key = format!("{}.{}", span.name(), key);
                            fields.insert(prefixed_key, value.clone());
                        }
                    }
                }
            }
        }

        // 创建 Location
        let location = if self.include_location {
            Self::create_location(metadata)
        } else {
            None
        };

        // 创建 LogEvent
        let log_event = LogEvent::builder()
            .level(level)
            .target(target)
            .message(message)
            .fields(fields)
            .build();

        // 添加 location
        let log_event = if let Some(loc) = location {
            log_event.with_location(loc)
        } else {
            log_event
        };

        // 发送到 log4r
        // 注意：这里我们直接调用 Log4r::log，如果 Log4r 未初始化会返回错误
        // 在实际使用中，应该确保 Log4r 已初始化
        let _ = crate::Log4r::log(log_event);
    }

    fn on_new_span(&self, attrs: &Attributes<'_>, id: &Id, ctx: Context<'_, S>) {
        // 收集 span 的字段
        let mut visitor = FieldVisitor::new();
        attrs.record(&mut visitor);

        // 存储字段到 span 扩展中
        if let Some(span) = ctx.span(id) {
            let mut extensions = span.extensions_mut();
            extensions.insert(visitor.fields);
        }
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, ctx: Context<'_, S>) {
        // 更新 span 的字段
        if let Some(span) = ctx.span(id) {
            let mut visitor = FieldVisitor::new();
            values.record(&mut visitor);

            let mut extensions = span.extensions_mut();
            if let Some(fields) = extensions.get_mut::<HashMap<String, Value>>() {
                fields.extend(visitor.fields);
            } else {
                extensions.insert(visitor.fields);
            }
        }
    }
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 初始化 tracing 集成
///
/// 创建并注册 Log4rLayer 到 tracing subscriber。
///
/// # 参数
///
/// * `level` - 初始日志级别
///
/// # 返回值
///
/// 返回 LevelController，可用于运行时调整日志级别。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::tracing_layer::init_tracing;
/// use log4r::Level;
///
/// let level_controller = init_tracing(Level::Info);
///
/// // 运行时调整级别
/// level_controller.set_global_level(Level::Debug);
/// ```
pub fn init_tracing(level: Level) -> LevelController {
    use tracing_subscriber::prelude::*;

    let level_controller = LevelController::new(level);
    let layer = Log4rLayer::with_level_controller(level_controller.clone());

    tracing_subscriber::registry().with(layer).init();

    level_controller
}

/// 创建 Log4rLayer 但不初始化
///
/// 用于需要自定义 subscriber 配置的场景。
///
/// # 参数
///
/// * `level` - 初始日志级别
///
/// # 返回值
///
/// 返回 (Log4rLayer, LevelController) 元组。
pub fn create_layer(level: Level) -> (Log4rLayer, LevelController) {
    let level_controller = LevelController::new(level);
    let layer = Log4rLayer::with_level_controller(level_controller.clone());
    (layer, level_controller)
}

/// 设置 tracing 集成
///
/// 创建并注册 Log4rLayer 到 tracing subscriber，与 Log4r 核心集成。
/// 此函数应在 Log4r::init() 或 Log4r::with_config() 之后调用。
///
/// # 参数
///
/// * `level` - 初始日志级别
///
/// # 返回值
///
/// 返回 LevelController，可用于运行时调整日志级别。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::{Log4r, Level};
/// use log4r::tracing_layer::setup_tracing;
///
/// // 先初始化 Log4r
/// Log4r::init().expect("Failed to initialize Log4r");
///
/// // 然后设置 tracing 集成
/// let controller = setup_tracing(Level::Info);
///
/// // 使用 tracing 宏
/// tracing::info!("Hello from tracing!");
///
/// // 运行时调整级别
/// controller.set_global_level(Level::Debug);
/// ```
///
/// # Requirements
///
/// - F001.7: 运行时级别调整
/// - F052: 运行时级别调整
/// - C002: 基于 tracing 生态系统
pub fn setup_tracing(level: Level) -> LevelController {
    use tracing_subscriber::prelude::*;

    let level_controller = LevelController::new(level);
    let layer = Log4rLayer::with_level_controller(level_controller.clone());

    // 使用 try_init 避免重复初始化错误
    let _ = tracing_subscriber::registry().with(layer).try_init();

    level_controller
}

/// 设置 tracing 集成（带自定义配置）
///
/// 创建并注册 Log4rLayer 到 tracing subscriber，支持自定义配置。
///
/// # 参数
///
/// * `level` - 初始日志级别
/// * `include_location` - 是否包含源码位置
/// * `include_span_context` - 是否包含 span 上下文
///
/// # 返回值
///
/// 返回 LevelController，可用于运行时调整日志级别。
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::{Log4r, Level};
/// use log4r::tracing_layer::setup_tracing_with_options;
///
/// Log4r::init().expect("Failed to initialize Log4r");
///
/// // 设置 tracing，不包含源码位置
/// let controller = setup_tracing_with_options(Level::Info, false, true);
/// ```
pub fn setup_tracing_with_options(
    level: Level,
    include_location: bool,
    include_span_context: bool,
) -> LevelController {
    use tracing_subscriber::prelude::*;

    let level_controller = LevelController::new(level);
    let layer = Log4rLayer::with_level_controller(level_controller.clone())
        .with_location(include_location)
        .with_span_context(include_span_context);

    let _ = tracing_subscriber::registry().with(layer).try_init();

    level_controller
}

/// 创建 tracing 过滤器
///
/// 根据 LevelController 创建一个 tracing 过滤器，用于与其他 Layer 组合。
///
/// # 参数
///
/// * `controller` - 级别控制器
///
/// # 返回值
///
/// 返回一个实现了 tracing_subscriber::layer::Filter 的过滤器。
pub fn create_filter(controller: LevelController) -> LevelControllerFilter {
    LevelControllerFilter { controller }
}

/// 基于 LevelController 的 tracing 过滤器
///
/// 实现 tracing_subscriber::layer::Filter trait，
/// 可以与其他 Layer 组合使用。
#[derive(Debug, Clone)]
pub struct LevelControllerFilter {
    controller: LevelController,
}

impl LevelControllerFilter {
    /// 创建新的过滤器
    pub fn new(controller: LevelController) -> Self {
        Self { controller }
    }

    /// 获取级别控制器的引用
    pub fn controller(&self) -> &LevelController {
        &self.controller
    }
}

impl<S> tracing_subscriber::layer::Filter<S> for LevelControllerFilter
where
    S: Subscriber + for<'a> LookupSpan<'a>,
{
    fn enabled(&self, metadata: &Metadata<'_>, _ctx: &Context<'_, S>) -> bool {
        let level = Log4rLayer::convert_level(metadata.level());
        let target = metadata.target();
        self.controller.is_enabled(target, level)
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_level_controller_new() {
        let controller = LevelController::new(Level::Debug);
        assert_eq!(controller.global_level(), Level::Debug);
    }

    #[test]
    fn test_level_controller_set_global_level() {
        let controller = LevelController::new(Level::Info);
        assert_eq!(controller.global_level(), Level::Info);

        controller.set_global_level(Level::Debug);
        assert_eq!(controller.global_level(), Level::Debug);

        controller.set_global_level(Level::Error);
        assert_eq!(controller.global_level(), Level::Error);
    }

    #[test]
    fn test_level_controller_module_level() {
        let controller = LevelController::new(Level::Info);

        // 设置模块级别
        controller.set_module_level("my_app::core", Level::Debug);
        controller.set_module_level("my_app::api", Level::Warn);

        // 精确匹配
        assert_eq!(controller.module_level("my_app::core"), Some(Level::Debug));
        assert_eq!(controller.module_level("my_app::api"), Some(Level::Warn));

        // 前缀匹配
        assert_eq!(
            controller.module_level("my_app::core::auth"),
            Some(Level::Debug)
        );

        // 无匹配
        assert_eq!(controller.module_level("other_app"), None);
    }

    #[test]
    fn test_level_controller_is_enabled() {
        let controller = LevelController::new(Level::Info);
        controller.set_module_level("debug_module", Level::Debug);

        // 全局级别测试
        assert!(controller.is_enabled("some_module", Level::Info));
        assert!(controller.is_enabled("some_module", Level::Error));
        assert!(!controller.is_enabled("some_module", Level::Debug));

        // 模块级别测试
        assert!(controller.is_enabled("debug_module", Level::Debug));
        assert!(controller.is_enabled("debug_module", Level::Trace) == false);
    }

    #[test]
    fn test_level_controller_remove_module_level() {
        let controller = LevelController::new(Level::Info);
        controller.set_module_level("my_module", Level::Debug);

        assert_eq!(controller.module_level("my_module"), Some(Level::Debug));

        controller.remove_module_level("my_module");
        assert_eq!(controller.module_level("my_module"), None);
    }

    #[test]
    fn test_level_controller_clear_module_levels() {
        let controller = LevelController::new(Level::Info);
        controller.set_module_level("module1", Level::Debug);
        controller.set_module_level("module2", Level::Warn);

        assert_eq!(controller.all_module_levels().len(), 2);

        controller.clear_module_levels();
        assert_eq!(controller.all_module_levels().len(), 0);
    }

    #[test]
    fn test_level_controller_clone() {
        let controller1 = LevelController::new(Level::Info);
        let controller2 = controller1.clone();

        // 修改 controller1 应该影响 controller2（共享状态）
        controller1.set_global_level(Level::Debug);
        assert_eq!(controller2.global_level(), Level::Debug);
    }

    #[test]
    fn test_convert_level() {
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::TRACE),
            Level::Trace
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::DEBUG),
            Level::Debug
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::INFO),
            Level::Info
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::WARN),
            Level::Warn
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::ERROR),
            Level::Error
        );
    }

    #[test]
    fn test_field_visitor_new() {
        // 测试 FieldVisitor 的创建
        let visitor = FieldVisitor::new();
        assert!(visitor.fields.is_empty());
        assert!(visitor.message.is_none());
    }

    #[test]
    fn test_log4r_layer_new() {
        let layer = Log4rLayer::new();
        assert!(layer.include_location);
        assert!(layer.include_span_context);
    }

    #[test]
    fn test_log4r_layer_builder() {
        let layer = Log4rLayer::new()
            .with_location(false)
            .with_span_context(false);

        assert!(!layer.include_location);
        assert!(!layer.include_span_context);
    }

    #[test]
    fn test_create_layer() {
        let (layer, controller) = create_layer(Level::Debug);
        assert_eq!(controller.global_level(), Level::Debug);
        assert_eq!(layer.level_controller().global_level(), Level::Debug);
    }

    #[test]
    fn test_level_controller_thread_safety() {
        use std::thread;

        let controller = LevelController::new(Level::Info);
        let controller_clone = controller.clone();

        let handle = thread::spawn(move || {
            controller_clone.set_global_level(Level::Debug);
            controller_clone.global_level()
        });

        let result = handle.join().unwrap();
        assert_eq!(result, Level::Debug);
        assert_eq!(controller.global_level(), Level::Debug);
    }

    #[test]
    fn test_log4r_layer_with_controller() {
        let (layer, controller) = Log4rLayer::with_controller(Level::Info);
        assert_eq!(controller.global_level(), Level::Info);
        assert_eq!(layer.level_controller().global_level(), Level::Info);

        // 修改控制器应该影响 layer
        controller.set_global_level(Level::Debug);
        assert_eq!(layer.level_controller().global_level(), Level::Debug);
    }

    #[test]
    fn test_level_controller_filter() {
        let controller = LevelController::new(Level::Info);
        let filter = LevelControllerFilter::new(controller.clone());

        assert_eq!(filter.controller().global_level(), Level::Info);

        // 修改控制器应该影响过滤器
        controller.set_global_level(Level::Debug);
        assert_eq!(filter.controller().global_level(), Level::Debug);
    }

    #[test]
    fn test_create_layer_function() {
        let (layer, controller) = create_layer(Level::Warn);
        assert_eq!(controller.global_level(), Level::Warn);
        assert_eq!(layer.level_controller().global_level(), Level::Warn);
    }

    #[test]
    fn test_create_filter_function() {
        let controller = LevelController::new(Level::Error);
        let filter = create_filter(controller.clone());
        assert_eq!(filter.controller().global_level(), Level::Error);
    }

    #[test]
    fn test_level_controller_module_prefix_matching() {
        let controller = LevelController::new(Level::Info);

        // 设置父模块级别
        controller.set_module_level("my_app", Level::Debug);
        controller.set_module_level("my_app::core", Level::Trace);

        // 子模块应该匹配最长前缀
        assert_eq!(
            controller.module_level("my_app::core::auth"),
            Some(Level::Trace)
        );
        assert_eq!(controller.module_level("my_app::api"), Some(Level::Debug));
        assert_eq!(controller.module_level("other_app"), None);
    }

    #[test]
    fn test_level_controller_is_enabled_with_modules() {
        let controller = LevelController::new(Level::Warn);
        controller.set_module_level("debug_module", Level::Debug);
        controller.set_module_level("trace_module", Level::Trace);

        // 全局级别是 Warn
        assert!(!controller.is_enabled("some_module", Level::Info));
        assert!(controller.is_enabled("some_module", Level::Warn));
        assert!(controller.is_enabled("some_module", Level::Error));

        // debug_module 级别是 Debug
        assert!(controller.is_enabled("debug_module", Level::Debug));
        assert!(controller.is_enabled("debug_module", Level::Info));
        assert!(!controller.is_enabled("debug_module", Level::Trace));

        // trace_module 级别是 Trace
        assert!(controller.is_enabled("trace_module", Level::Trace));
        assert!(controller.is_enabled("trace_module", Level::Debug));
    }

    #[test]
    fn test_level_controller_rapid_changes() {
        // 测试快速级别变更（模拟 100ms 内生效的需求）
        let controller = LevelController::new(Level::Info);

        for _ in 0..100 {
            controller.set_global_level(Level::Debug);
            assert_eq!(controller.global_level(), Level::Debug);

            controller.set_global_level(Level::Error);
            assert_eq!(controller.global_level(), Level::Error);

            controller.set_global_level(Level::Info);
            assert_eq!(controller.global_level(), Level::Info);
        }
    }

    #[test]
    fn test_convert_level_all_levels() {
        // 测试所有 tracing 级别的转换
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::TRACE),
            Level::Trace
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::DEBUG),
            Level::Debug
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::INFO),
            Level::Info
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::WARN),
            Level::Warn
        );
        assert_eq!(
            Log4rLayer::convert_level(&tracing::Level::ERROR),
            Level::Error
        );
    }
}
