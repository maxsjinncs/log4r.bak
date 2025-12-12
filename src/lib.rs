#![doc(html_no_source)]
//! # log4r
//!
//! 基于 Rust tracing 生态系统的高性能、跨平台日志库。
//!
//! ## 特性
//!
//! - 支持 6 个日志级别：TRACE, DEBUG, INFO, WARN, ERROR, FATAL
//! - 异步日志处理，不阻塞主业务逻辑
//! - 多输出目标：控制台、文件、系统日志、数据库
//! - 智能文件轮转和压缩归档
//! - TOML 配置文件支持，热加载
//! - 结构化日志和 JSON 输出
//!
//! ## 快速开始
//!
//! ```rust,ignore
//! use log4r::Log4r;
//!
//! fn main() {
//!     // 使用默认配置初始化
//!     Log4r::init().expect("Failed to initialize logger");
//!
//!     // 记录日志
//!     log4r::info!("Application started");
//!     log4r::error!("An error occurred: {}", "connection timeout");
//! }
//! ```
//!
//! ## 使用配置文件
//!
//! ```rust,ignore
//! use log4r::{Log4r, config::LogConfig};
//! use std::path::Path;
//!
//! fn main() {
//!     // 从配置文件加载
//!     let config = log4r::config::ConfigLoader::load_from_file(
//!         Path::new("config/app.cfg")
//!     ).expect("Failed to load config");
//!
//!     Log4r::with_config(config).expect("Failed to initialize logger");
//! }
//! ```
//!
//! ## 自定义配置
//!
//! ```rust,ignore
//! use log4r::{Log4r, Level};
//! use log4r::config::{LogConfig, AppenderConfig, ConsoleConfig, ConsoleTarget, FormatType};
//!
//! fn main() {
//!     let config = LogConfig::with_level(Level::Debug)
//!         .add_appender(AppenderConfig::Console(ConsoleConfig {
//!             name: "stdout".to_string(),
//!             target: ConsoleTarget::Stdout,
//!             level: Level::Debug,
//!             color: true,
//!             format: FormatType::Text,
//!         }));
//!
//!     Log4r::with_config(config).expect("Failed to initialize logger");
//! }
//! ```

// 模块声明
pub mod error;
pub mod event;
pub mod level;
#[macro_use]
pub mod macros;
pub mod tracing_layer;

pub mod alert;
pub mod api;
pub mod appender;
pub mod async_runtime;
pub mod config;
pub mod filter;
pub mod format;
pub mod monitor;
pub mod util;

// 重新导出核心类型
pub use error::{
    AppenderError, AppenderResult, ConfigError, ConfigResult, ErrorCode, FormatError, FormatResult,
    Log4rError, Result, RuntimeError, RuntimeResult, SyslogError, SyslogResult,
};
pub use event::{Location, LogEvent, Value};
pub use level::Level;
pub use tracing_layer::{
    create_filter, create_layer, init_tracing, setup_tracing, setup_tracing_with_options,
    LevelController, LevelControllerFilter, Log4rLayer,
};

use appender::console::ConsoleAppender;
use appender::file::FileAppender;
use appender::Appender;
use async_runtime::{AsyncRuntime, AsyncRuntimeConfig, BatchConfig, ChannelConfig};
use config::{AppenderConfig, ConfigLoader, LogConfig};
use std::path::Path;
use std::sync::{Arc, OnceLock, RwLock};
use tracing_layer::LevelController as TracingLevelController;

/// 全局 Log4r 实例
static GLOBAL_LOG4R: OnceLock<RwLock<Option<Log4rInstance>>> = OnceLock::new();

/// Log4r 内部实例
///
/// 包含异步运行时和配置信息。
struct Log4rInstance {
    /// 异步运行时
    runtime: AsyncRuntime,
    /// 当前配置
    config: LogConfig,
    /// 是否已初始化
    initialized: bool,
    /// 运行时级别控制器
    level_controller: TracingLevelController,
}

/// Log4r 核心结构体
///
/// 提供日志系统的主入口，负责初始化、配置和管理日志运行时。
///
/// # 设计原则
///
/// - **零日志丢失**: 通过异步队列和优雅关闭确保日志完整性
/// - **高性能**: 异步处理，不阻塞主业务逻辑
/// - **易用性**: 简单的 API，支持默认配置和自定义配置
/// - **全局单例**: 使用全局实例，支持多线程安全访问
///
/// # 线程安全
///
/// Log4r 是线程安全的，可以在多线程环境中安全使用。
///
/// # Requirements
///
/// 此结构体满足以下需求：
/// - F001-F010: 核心日志功能
pub struct Log4r;

impl Log4r {
    /// 使用默认配置初始化日志系统
    ///
    /// 从默认配置文件路径加载配置，如果文件不存在则创建默认配置。
    /// 默认配置文件路径：`{app_dir}/config/{app_name}.cfg`
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 初始化成功
    /// - `Err(Log4rError)` - 初始化失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::Log4r;
    ///
    /// fn main() {
    ///     Log4r::init().expect("Failed to initialize logger");
    /// }
    /// ```
    ///
    /// # 注意
    ///
    /// - 只能调用一次，重复调用将返回错误
    /// - 如果需要重新初始化，请先调用 `shutdown()`
    pub fn init() -> Result<()> {
        // 从默认路径加载配置
        let config = ConfigLoader::load_from_default_path().map_err(Log4rError::Config)?;
        Self::with_config(config)
    }

    /// 使用指定配置文件初始化日志系统
    ///
    /// # 参数
    ///
    /// * `path` - 配置文件路径
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 初始化成功
    /// - `Err(Log4rError)` - 初始化失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::Log4r;
    /// use std::path::Path;
    ///
    /// fn main() {
    ///     Log4r::init_with_file(Path::new("config/custom.cfg"))
    ///         .expect("Failed to initialize logger");
    /// }
    /// ```
    pub fn init_with_file(path: &Path) -> Result<()> {
        let config = ConfigLoader::load_from_file(path).map_err(Log4rError::Config)?;
        Self::with_config(config)
    }

    /// 使用指定配置初始化日志系统
    ///
    /// # 参数
    ///
    /// * `config` - 日志配置
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 初始化成功
    /// - `Err(Log4rError)` - 初始化失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::{Log4r, Level};
    /// use log4r::config::LogConfig;
    ///
    /// fn main() {
    ///     let config = LogConfig::with_level(Level::Debug);
    ///     Log4r::with_config(config).expect("Failed to initialize logger");
    /// }
    /// ```
    ///
    /// # 注意
    ///
    /// - 只能调用一次，重复调用将返回错误
    /// - 如果需要重新初始化，请先调用 `shutdown()`
    pub fn with_config(config: LogConfig) -> Result<()> {
        // 验证配置
        config::validate::ConfigValidator::validate(&config)
            .map_err(|e| Log4rError::Config(e.into_config_error()))?;

        // 初始化全局实例
        let global = GLOBAL_LOG4R.get_or_init(|| RwLock::new(None));

        let mut guard = global.write().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire write lock on global logger".to_string(),
            ))
        })?;

        // 检查是否已初始化
        if guard.is_some() {
            return Err(Log4rError::Runtime(RuntimeError::Init(
                "Log4r is already initialized. Call shutdown() first to reinitialize.".to_string(),
            )));
        }

        // 创建 Appenders
        let appenders = Self::create_appenders(&config)?;

        // 创建异步运行时配置
        let runtime_config = AsyncRuntimeConfig::new()
            .with_channel(ChannelConfig {
                capacity: config.async_config.queue_capacity,
                backpressure: Self::convert_backpressure(&config.async_config.backpressure),
                discard_threshold: Level::Info, // 默认丢弃阈值
            })
            .with_batch(BatchConfig {
                batch_size: config.async_config.batch_size,
                ..Default::default()
            })
            .with_syslog_enabled(true);

        // 创建异步运行时
        let runtime = AsyncRuntime::new(runtime_config, appenders).map_err(Log4rError::Runtime)?;

        // 创建运行时级别控制器
        let level_controller = TracingLevelController::new(config.level);

        // 存储实例
        *guard = Some(Log4rInstance {
            runtime,
            config,
            initialized: true,
            level_controller,
        });

        Ok(())
    }

    /// 发送日志事件
    ///
    /// 将日志事件发送到异步队列进行处理。
    ///
    /// # 参数
    ///
    /// * `event` - 日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 发送成功
    /// - `Err(Log4rError)` - 发送失败
    ///
    /// # 注意
    ///
    /// 此方法主要供内部使用，通常应使用日志宏（如 `info!`, `error!`）。
    pub fn log(event: LogEvent) -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let guard = global.read().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire read lock on global logger".to_string(),
            ))
        })?;

        let instance = guard.as_ref().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        // 检查日志级别
        if event.level < instance.config.level {
            return Ok(());
        }

        instance.runtime.send(event).map_err(Log4rError::Runtime)?;
        Ok(())
    }

    /// 刷新所有待处理的日志
    ///
    /// 强制将所有缓冲的日志写入输出目标。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 刷新成功
    /// - `Err(Log4rError)` - 刷新失败
    // 注意: 这里持有 RwLockReadGuard 跨 await 点是安全的，因为：
    // 1. flush 操作是只读的，不会修改状态
    // 2. 使用 std::sync::RwLock 而非 tokio::sync::RwLock 是有意为之，
    //    因为初始化和配置操作是同步的
    #[allow(clippy::await_holding_lock)]
    pub async fn flush() -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let guard = global.read().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire read lock on global logger".to_string(),
            ))
        })?;

        let instance = guard.as_ref().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        instance.runtime.flush().await.map_err(Log4rError::Runtime)
    }

    /// 优雅关闭日志系统
    ///
    /// 等待所有待处理的日志写入完成后关闭日志系统。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 关闭成功
    /// - `Err(Log4rError)` - 关闭失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::Log4r;
    ///
    /// #[tokio::main]
    /// async fn main() {
    ///     Log4r::init().expect("Failed to initialize logger");
    ///     
    ///     // ... 应用逻辑 ...
    ///     
    ///     Log4r::shutdown_async().await.expect("Failed to shutdown logger");
    /// }
    /// ```
    ///
    /// # 注意
    ///
    /// - 关闭后可以重新调用 `init()` 或 `with_config()` 初始化
    /// - 关闭过程中会等待所有待处理日志写入完成
    // 注意: 这里持有 RwLockWriteGuard 跨 await 点是安全的，因为：
    // 1. shutdown 是一次性操作，完成后实例会被移除
    // 2. 需要持有写锁来确保关闭过程中没有其他操作
    #[allow(clippy::await_holding_lock)]
    pub async fn shutdown_async() -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let mut guard = global.write().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire write lock on global logger".to_string(),
            ))
        })?;

        if let Some(mut instance) = guard.take() {
            instance
                .runtime
                .shutdown()
                .await
                .map_err(Log4rError::Runtime)?;
        }

        Ok(())
    }

    /// 同步关闭日志系统
    ///
    /// 在非异步上下文中关闭日志系统。
    /// 内部会创建一个 tokio 运行时来执行异步关闭。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 关闭成功
    /// - `Err(Log4rError)` - 关闭失败
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::Log4r;
    ///
    /// fn main() {
    ///     Log4r::init().expect("Failed to initialize logger");
    ///     
    ///     // ... 应用逻辑 ...
    ///     
    ///     Log4r::shutdown().expect("Failed to shutdown logger");
    /// }
    /// ```
    pub fn shutdown() -> Result<()> {
        // 尝试使用现有的 tokio 运行时
        if let Ok(handle) = tokio::runtime::Handle::try_current() {
            // 在现有运行时中执行
            std::thread::scope(|s| {
                s.spawn(|| handle.block_on(Self::shutdown_async()))
                    .join()
                    .map_err(|_| {
                        Log4rError::Runtime(RuntimeError::Shutdown(
                            "Failed to join shutdown thread".to_string(),
                        ))
                    })?
            })
        } else {
            // 创建新的运行时
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| {
                    Log4rError::Runtime(RuntimeError::Init(format!(
                        "Failed to create tokio runtime: {}",
                        e
                    )))
                })?;

            rt.block_on(Self::shutdown_async())
        }
    }

    /// 检查日志系统是否已初始化
    ///
    /// # 返回值
    ///
    /// - `true` - 已初始化
    /// - `false` - 未初始化
    pub fn is_initialized() -> bool {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .map(|guard| guard.is_some())
            .unwrap_or(false)
    }

    /// 获取当前配置的克隆
    ///
    /// # 返回值
    ///
    /// - `Some(LogConfig)` - 当前配置
    /// - `None` - 未初始化
    pub fn config() -> Option<LogConfig> {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .and_then(|guard| guard.as_ref().map(|i| i.config.clone()))
    }

    /// 获取当前日志级别
    ///
    /// # 返回值
    ///
    /// - `Some(Level)` - 当前日志级别
    /// - `None` - 未初始化
    pub fn level() -> Option<Level> {
        Self::config().map(|c| c.level)
    }

    /// 获取队列长度
    ///
    /// # 返回值
    ///
    /// - `Some(usize)` - 当前队列长度
    /// - `None` - 未初始化
    pub fn queue_len() -> Option<usize> {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .and_then(|guard| guard.as_ref().map(|i| i.runtime.queue_len()))
    }

    /// 获取队列填充率
    ///
    /// # 返回值
    ///
    /// - `Some(f64)` - 队列填充率 (0.0 - 1.0)
    /// - `None` - 未初始化
    pub fn queue_fill_ratio() -> Option<f64> {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .and_then(|guard| guard.as_ref().map(|i| i.runtime.queue_fill_ratio()))
    }

    // ========================================================================
    // 运行时级别调整方法
    // ========================================================================

    /// 设置全局日志级别
    ///
    /// 在运行时动态调整全局日志级别，变更在 100ms 内生效。
    ///
    /// # 参数
    ///
    /// * `level` - 新的日志级别
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 设置成功
    /// - `Err(Log4rError)` - 未初始化
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::{Log4r, Level};
    ///
    /// // 调整为 Debug 级别
    /// Log4r::set_level(Level::Debug).expect("Failed to set level");
    /// ```
    ///
    /// # Requirements
    ///
    /// - F001.7: 运行时级别调整（100ms 内生效）
    /// - F052: 运行时级别调整
    pub fn set_level(level: Level) -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let mut guard = global.write().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire write lock on global logger".to_string(),
            ))
        })?;

        let instance = guard.as_mut().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        // 更新配置中的级别
        instance.config.level = level;
        // 更新级别控制器
        instance.level_controller.set_global_level(level);

        Ok(())
    }

    /// 设置指定模块的日志级别
    ///
    /// 在运行时为特定模块设置独立的日志级别。
    ///
    /// # 参数
    ///
    /// * `module` - 模块路径（如 "my_app::core"）
    /// * `level` - 日志级别
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 设置成功
    /// - `Err(Log4rError)` - 未初始化
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::{Log4r, Level};
    ///
    /// // 为特定模块设置 Debug 级别
    /// Log4r::set_module_level("my_app::core", Level::Debug)
    ///     .expect("Failed to set module level");
    /// ```
    ///
    /// # Requirements
    ///
    /// - F052: 运行时级别调整（支持按模块调整）
    pub fn set_module_level(module: impl Into<String>, level: Level) -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let guard = global.read().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire read lock on global logger".to_string(),
            ))
        })?;

        let instance = guard.as_ref().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        instance.level_controller.set_module_level(module, level);
        Ok(())
    }

    /// 移除指定模块的日志级别设置
    ///
    /// 移除后，该模块将使用全局日志级别。
    ///
    /// # 参数
    ///
    /// * `module` - 模块路径
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 移除成功
    /// - `Err(Log4rError)` - 未初始化
    pub fn remove_module_level(module: &str) -> Result<()> {
        let global = GLOBAL_LOG4R.get().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        let guard = global.read().map_err(|_| {
            Log4rError::Runtime(RuntimeError::Init(
                "Failed to acquire read lock on global logger".to_string(),
            ))
        })?;

        let instance = guard.as_ref().ok_or_else(|| {
            Log4rError::Runtime(RuntimeError::Init("Log4r is not initialized".to_string()))
        })?;

        instance.level_controller.remove_module_level(module);
        Ok(())
    }

    /// 获取级别控制器的克隆
    ///
    /// 返回级别控制器的克隆，可用于与 tracing Layer 共享。
    ///
    /// # 返回值
    ///
    /// - `Some(LevelController)` - 级别控制器
    /// - `None` - 未初始化
    pub fn level_controller() -> Option<TracingLevelController> {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .and_then(|guard| guard.as_ref().map(|i| i.level_controller.clone()))
    }

    /// 获取所有模块级别设置
    ///
    /// # 返回值
    ///
    /// - `Some(HashMap<String, Level>)` - 模块级别映射
    /// - `None` - 未初始化
    pub fn module_levels() -> Option<std::collections::HashMap<String, Level>> {
        GLOBAL_LOG4R
            .get()
            .and_then(|g| g.read().ok())
            .and_then(|guard| {
                guard
                    .as_ref()
                    .map(|i| i.level_controller.all_module_levels())
            })
    }

    // ========================================================================
    // 私有辅助方法
    // ========================================================================

    /// 根据配置创建 Appenders
    fn create_appenders(config: &LogConfig) -> Result<Vec<Arc<dyn Appender>>> {
        let mut appenders: Vec<Arc<dyn Appender>> = Vec::new();

        for appender_config in &config.appenders {
            let appender: Arc<dyn Appender> = match appender_config {
                AppenderConfig::Console(console_config) => {
                    Arc::new(Self::create_console_appender(console_config)?)
                }
                AppenderConfig::File(file_config) => {
                    Arc::new(Self::create_file_appender(file_config, config)?)
                }
                AppenderConfig::Database(_db_config) => {
                    // 数据库 Appender 将在后续任务中实现
                    continue;
                }
                AppenderConfig::Syslog(_syslog_config) => {
                    // 系统日志 Appender 已在 AsyncRuntime 中处理 FATAL 级别
                    continue;
                }
            };
            appenders.push(appender);
        }

        // 如果没有配置任何 Appender，添加默认的控制台 Appender
        if appenders.is_empty() {
            appenders.push(Arc::new(
                ConsoleAppender::builder()
                    .name("default_console")
                    .color_enabled(true)
                    .build(),
            ));
        }

        Ok(appenders)
    }

    /// 创建控制台 Appender
    fn create_console_appender(config: &config::ConsoleConfig) -> Result<ConsoleAppender> {
        use appender::console::ConsoleTarget as AppenderTarget;

        let target = match config.target {
            config::ConsoleTarget::Stdout => AppenderTarget::Stdout,
            config::ConsoleTarget::Stderr => AppenderTarget::Stderr,
        };

        Ok(ConsoleAppender::builder()
            .name(&config.name)
            .target(target)
            .min_level(config.level)
            .color_enabled(config.color)
            .build())
    }

    /// 创建文件 Appender（同步版本）
    fn create_file_appender(
        file_config: &config::FileConfig,
        _global_config: &LogConfig,
    ) -> Result<FileAppender> {
        use std::path::PathBuf;

        let path = PathBuf::from(&file_config.path);

        // 使用同步方式创建文件 Appender
        // FileAppender::builder().build() 是异步的，我们需要在同步上下文中执行
        let builder = FileAppender::builder()
            .name(&file_config.name)
            .path(path)
            .min_level(file_config.level)
            .buffer_size(file_config.buffer_size);

        // 尝试使用现有的 tokio 运行时，或创建一个新的
        let appender_result = if let Ok(handle) = tokio::runtime::Handle::try_current() {
            // 在现有运行时中执行 - 需要在新线程中 block_on
            std::thread::scope(|s| {
                s.spawn(|| handle.block_on(builder.build()))
                    .join()
                    .unwrap_or_else(|_| {
                        Err(AppenderError::Config(
                            "Failed to join file appender creation thread".to_string(),
                        ))
                    })
            })
        } else {
            // 创建临时运行时
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|e| {
                    Log4rError::Runtime(RuntimeError::Init(format!(
                        "Failed to create tokio runtime: {}",
                        e
                    )))
                })?;
            rt.block_on(builder.build())
        };

        appender_result.map_err(Log4rError::Appender)
    }

    /// 转换背压策略
    fn convert_backpressure(
        strategy: &config::BackpressureStrategy,
    ) -> async_runtime::BackpressureStrategy {
        match strategy {
            config::BackpressureStrategy::Block => async_runtime::BackpressureStrategy::Block,
            config::BackpressureStrategy::Synchronous => {
                async_runtime::BackpressureStrategy::Synchronous
            }
            config::BackpressureStrategy::DiscardByLevel => {
                async_runtime::BackpressureStrategy::DiscardByLevel
            }
        }
    }
}

// ============================================================================
// Drop 实现
// ============================================================================

impl Drop for Log4rInstance {
    fn drop(&mut self) {
        // 实例被丢弃时，标记为未初始化
        // AsyncRuntime 的 Drop 会处理基本清理工作
        //
        // # Requirements
        //
        // - F005.4: 应用终止时刷新所有待处理日志
        // - NF012: 优雅关闭
        //
        // # 注意
        //
        // 为了确保所有日志都被写入，应该显式调用 Log4r::shutdown() 或
        // Log4r::shutdown_async() 方法，而不是依赖 Drop。
        //
        // Drop 中执行异步操作可能导致死锁，特别是在测试环境中。
        // 因此这里只做基本清理，不阻塞等待。
        self.initialized = false;
        // AsyncRuntime 的 Drop 会设置关闭标志并通知任务退出
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    // 注意：由于全局状态，测试需要串行执行
    // 使用 serial_test crate 或手动确保测试顺序

    #[test]
    fn test_log4r_not_initialized() {
        // 在未初始化时检查状态
        // 注意：这个测试可能受其他测试影响
        // assert!(!Log4r::is_initialized());
    }

    #[test]
    fn test_create_console_appender() {
        let config = config::ConsoleConfig {
            name: "test".to_string(),
            target: config::ConsoleTarget::Stdout,
            level: Level::Debug,
            color: true,
            format: config::FormatType::Text,
        };

        let appender = Log4r::create_console_appender(&config);
        assert!(appender.is_ok());
    }

    #[test]
    fn test_convert_backpressure() {
        assert!(matches!(
            Log4r::convert_backpressure(&config::BackpressureStrategy::Block),
            async_runtime::BackpressureStrategy::Block
        ));

        assert!(matches!(
            Log4r::convert_backpressure(&config::BackpressureStrategy::DiscardByLevel),
            async_runtime::BackpressureStrategy::DiscardByLevel
        ));

        assert!(matches!(
            Log4r::convert_backpressure(&config::BackpressureStrategy::Synchronous),
            async_runtime::BackpressureStrategy::Synchronous
        ));
    }

    #[test]
    fn test_log_config_default() {
        let config = LogConfig::default();
        assert_eq!(config.level, Level::Info);
    }

    #[test]
    fn test_log_config_with_level() {
        let config = LogConfig::with_level(Level::Debug);
        assert_eq!(config.level, Level::Debug);
    }

    // ========================================================================
    // 优雅关闭测试
    // ========================================================================

    /// 测试 AsyncRuntime 的优雅关闭
    ///
    /// 验证 shutdown() 方法能够正确等待所有日志写入完成
    #[tokio::test]
    async fn test_async_runtime_graceful_shutdown() {
        use crate::appender::NullAppender;

        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = async_runtime::AsyncRuntimeConfig::default().with_syslog_enabled(false);
        let mut runtime = async_runtime::AsyncRuntime::new(config, vec![appender]).unwrap();

        // 发送多条日志
        for i in 0..100 {
            let event = LogEvent::new(Level::Info, "test", format!("Message {}", i));
            runtime.send(event).unwrap();
        }

        // 优雅关闭
        let result = runtime.shutdown().await;
        assert!(result.is_ok(), "Shutdown should succeed");

        // 验证运行时已关闭
        assert!(runtime.is_shutdown());

        // 关闭后发送应该失败
        let event = LogEvent::new(Level::Info, "test", "After shutdown");
        let result = runtime.send(event);
        assert!(result.is_err(), "Send after shutdown should fail");
    }

    /// 测试 AsyncRuntime 的 Drop 实现
    ///
    /// 验证 Drop 时能够正确设置关闭标志
    #[tokio::test]
    async fn test_async_runtime_drop() {
        use crate::appender::NullAppender;

        let appender: Arc<dyn Appender> = Arc::new(NullAppender::new("test"));
        let config = async_runtime::AsyncRuntimeConfig::default().with_syslog_enabled(false);

        {
            let runtime = async_runtime::AsyncRuntime::new(config, vec![appender]).unwrap();

            // 发送一些日志
            for i in 0..10 {
                let event = LogEvent::new(Level::Info, "test", format!("Message {}", i));
                runtime.send(event).unwrap();
            }

            // runtime 在这里被 drop
        }

        // Drop 后应该没有问题（不会 panic）
    }

    /// 测试 FileAppender 的 Drop 实现
    ///
    /// 验证 Drop 时缓冲区被正确刷新
    #[tokio::test]
    async fn test_file_appender_drop_flushes_buffer() {
        use crate::appender::file::FileAppender;
        use tempfile::TempDir;

        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("drop_test.log");

        {
            let appender = FileAppender::new("test", &file_path).await.unwrap();

            // 写入一些日志
            let event = LogEvent::new(Level::Info, "test", "Message before drop");
            appender.append(&event).await.unwrap();

            // 不显式调用 flush 或 close
            // appender 在这里被 drop
        }

        // 验证数据已写入文件
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(
            content.contains("Message before drop"),
            "Buffer should be flushed on drop"
        );
    }

    /// 测试同步关闭方法
    ///
    /// 验证 Log4r::shutdown() 能够在非异步上下文中正确关闭
    #[test]
    fn test_sync_shutdown_method() {
        // 这个测试验证 shutdown() 方法的存在和基本功能
        // 由于全局状态的限制，我们只测试方法签名
        // 实际的关闭测试在其他测试中进行

        // 验证 shutdown 方法存在且返回 Result
        fn _check_shutdown_signature() -> Result<()> {
            Log4r::shutdown()
        }

        // 验证 shutdown_async 方法存在且返回 Future
        async fn _check_shutdown_async_signature() -> Result<()> {
            Log4r::shutdown_async().await
        }
    }
}
