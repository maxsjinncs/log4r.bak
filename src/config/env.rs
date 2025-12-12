//! 环境变量覆盖
//!
//! 实现环境变量对配置的覆盖功能。
//!
//! # 环境变量命名约定
//!
//! 所有环境变量使用 `LOG4R_` 前缀，使用大写字母和下划线分隔：
//!
//! - `LOG4R_LEVEL`: 全局日志级别 (trace/debug/info/warn/error/fatal)
//! - `LOG4R_FILE_PATH`: 日志文件路径
//! - `LOG4R_FILE_LEVEL`: 文件日志级别
//! - `LOG4R_CONSOLE_LEVEL`: 控制台日志级别
//! - `LOG4R_CONSOLE_COLOR`: 是否启用彩色输出 (true/false)
//! - `LOG4R_ASYNC_QUEUE_CAPACITY`: 异步队列容量
//! - `LOG4R_ASYNC_BATCH_SIZE`: 批处理大小
//! - `LOG4R_ASYNC_FLUSH_TIMEOUT_MS`: 刷新超时（毫秒）
//! - `LOG4R_ROLLING_MAX_SIZE`: 最大文件大小（字节）
//! - `LOG4R_ROLLING_MAX_HISTORY_DAYS`: 最大保留天数
//! - `LOG4R_ROLLING_COMPRESSION`: 压缩格式 (none/gzip/zstd)
//!
//! # 优先级
//!
//! 环境变量 > 配置文件 > 默认值
//!
//! # 示例
//!
//! ```bash
//! export LOG4R_LEVEL=debug
//! export LOG4R_FILE_PATH=/var/log/myapp.log
//! export LOG4R_CONSOLE_COLOR=false
//! ```

use crate::config::{
    AppenderConfig, AsyncConfig, BackpressureStrategy, CompressionFormat, ConsoleConfig,
    FileConfig, LogConfig, RollingConfig, RollingPolicy,
};
use crate::error::ConfigError;
use crate::level::Level;
use std::collections::HashSet;
use std::env;
use std::str::FromStr;

/// 环境变量前缀
pub const ENV_PREFIX: &str = "LOG4R_";

/// 支持的环境变量名称
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EnvVar {
    /// 全局日志级别
    Level,
    /// 日志文件路径
    FilePath,
    /// 文件日志级别
    FileLevel,
    /// 控制台日志级别
    ConsoleLevel,
    /// 是否启用彩色输出
    ConsoleColor,
    /// 异步队列容量
    AsyncQueueCapacity,
    /// 批处理大小
    AsyncBatchSize,
    /// 刷新超时（毫秒）
    AsyncFlushTimeoutMs,
    /// 背压策略
    AsyncBackpressure,
    /// 轮转策略
    RollingPolicy,
    /// 最大文件大小
    RollingMaxSize,
    /// 最大保留天数
    RollingMaxHistoryDays,
    /// 压缩格式
    RollingCompression,
    /// 时间间隔（天）
    RollingTimeIntervalDays,
}

impl EnvVar {
    /// 获取环境变量名称
    pub fn name(&self) -> &'static str {
        match self {
            EnvVar::Level => "LOG4R_LEVEL",
            EnvVar::FilePath => "LOG4R_FILE_PATH",
            EnvVar::FileLevel => "LOG4R_FILE_LEVEL",
            EnvVar::ConsoleLevel => "LOG4R_CONSOLE_LEVEL",
            EnvVar::ConsoleColor => "LOG4R_CONSOLE_COLOR",
            EnvVar::AsyncQueueCapacity => "LOG4R_ASYNC_QUEUE_CAPACITY",
            EnvVar::AsyncBatchSize => "LOG4R_ASYNC_BATCH_SIZE",
            EnvVar::AsyncFlushTimeoutMs => "LOG4R_ASYNC_FLUSH_TIMEOUT_MS",
            EnvVar::AsyncBackpressure => "LOG4R_ASYNC_BACKPRESSURE",
            EnvVar::RollingPolicy => "LOG4R_ROLLING_POLICY",
            EnvVar::RollingMaxSize => "LOG4R_ROLLING_MAX_SIZE",
            EnvVar::RollingMaxHistoryDays => "LOG4R_ROLLING_MAX_HISTORY_DAYS",
            EnvVar::RollingCompression => "LOG4R_ROLLING_COMPRESSION",
            EnvVar::RollingTimeIntervalDays => "LOG4R_ROLLING_TIME_INTERVAL_DAYS",
        }
    }

    /// 获取所有环境变量
    pub fn all() -> &'static [EnvVar] {
        &[
            EnvVar::Level,
            EnvVar::FilePath,
            EnvVar::FileLevel,
            EnvVar::ConsoleLevel,
            EnvVar::ConsoleColor,
            EnvVar::AsyncQueueCapacity,
            EnvVar::AsyncBatchSize,
            EnvVar::AsyncFlushTimeoutMs,
            EnvVar::AsyncBackpressure,
            EnvVar::RollingPolicy,
            EnvVar::RollingMaxSize,
            EnvVar::RollingMaxHistoryDays,
            EnvVar::RollingCompression,
            EnvVar::RollingTimeIntervalDays,
        ]
    }
}

/// 环境变量覆盖器
///
/// 负责从环境变量读取配置并覆盖现有配置。
/// 支持控制哪些设置可以被覆盖。
#[derive(Debug, Clone)]
pub struct EnvOverride {
    /// 允许覆盖的环境变量集合
    /// 如果为空，则允许所有环境变量覆盖
    allowed_overrides: HashSet<EnvVar>,
    /// 是否允许所有覆盖（当 allowed_overrides 为空时）
    allow_all: bool,
}

impl Default for EnvOverride {
    fn default() -> Self {
        Self {
            allowed_overrides: HashSet::new(),
            allow_all: true,
        }
    }
}

impl EnvOverride {
    /// 创建新的环境变量覆盖器，允许所有覆盖
    pub fn new() -> Self {
        Self::default()
    }

    /// 创建只允许指定环境变量覆盖的覆盖器
    pub fn with_allowed(allowed: &[EnvVar]) -> Self {
        Self {
            allowed_overrides: allowed.iter().copied().collect(),
            allow_all: false,
        }
    }

    /// 创建不允许任何覆盖的覆盖器
    pub fn none() -> Self {
        Self {
            allowed_overrides: HashSet::new(),
            allow_all: false,
        }
    }

    /// 添加允许覆盖的环境变量
    pub fn allow(mut self, var: EnvVar) -> Self {
        self.allowed_overrides.insert(var);
        self.allow_all = false;
        self
    }

    /// 检查是否允许覆盖指定的环境变量
    pub fn is_allowed(&self, var: EnvVar) -> bool {
        self.allow_all || self.allowed_overrides.contains(&var)
    }

    /// 应用环境变量覆盖到配置
    ///
    /// 读取所有支持的环境变量，并将其值覆盖到配置中。
    /// 只有在 `is_allowed` 返回 true 的环境变量才会被应用。
    ///
    /// # 参数
    ///
    /// - `config`: 要覆盖的配置
    ///
    /// # 返回
    ///
    /// 返回覆盖后的配置，如果有类型转换错误则返回错误。
    pub fn apply(&self, mut config: LogConfig) -> Result<LogConfig, ConfigError> {
        // 覆盖全局日志级别
        if self.is_allowed(EnvVar::Level) {
            if let Some(level) = self.get_level(EnvVar::Level)? {
                config.level = level;
            }
        }

        // 覆盖异步配置
        self.apply_async_config(&mut config.async_config)?;

        // 覆盖轮转配置
        self.apply_rolling_config(&mut config.rolling)?;

        // 覆盖 Appender 配置
        self.apply_appender_configs(&mut config.appenders)?;

        Ok(config)
    }

    /// 应用异步配置覆盖
    fn apply_async_config(&self, config: &mut AsyncConfig) -> Result<(), ConfigError> {
        if self.is_allowed(EnvVar::AsyncQueueCapacity) {
            if let Some(value) = self.get_usize(EnvVar::AsyncQueueCapacity)? {
                config.queue_capacity = value;
            }
        }

        if self.is_allowed(EnvVar::AsyncBatchSize) {
            if let Some(value) = self.get_usize(EnvVar::AsyncBatchSize)? {
                config.batch_size = value;
            }
        }

        if self.is_allowed(EnvVar::AsyncFlushTimeoutMs) {
            if let Some(value) = self.get_u64(EnvVar::AsyncFlushTimeoutMs)? {
                config.flush_timeout_ms = value;
            }
        }

        if self.is_allowed(EnvVar::AsyncBackpressure) {
            if let Some(value) = self.get_backpressure(EnvVar::AsyncBackpressure)? {
                config.backpressure = value;
            }
        }

        Ok(())
    }

    /// 应用轮转配置覆盖
    fn apply_rolling_config(&self, config: &mut RollingConfig) -> Result<(), ConfigError> {
        if self.is_allowed(EnvVar::RollingPolicy) {
            if let Some(value) = self.get_rolling_policy(EnvVar::RollingPolicy)? {
                config.policy = value;
            }
        }

        if self.is_allowed(EnvVar::RollingMaxSize) {
            if let Some(value) = self.get_u64(EnvVar::RollingMaxSize)? {
                config.max_size = value;
            }
        }

        if self.is_allowed(EnvVar::RollingMaxHistoryDays) {
            if let Some(value) = self.get_u32(EnvVar::RollingMaxHistoryDays)? {
                config.max_history_days = value;
            }
        }

        if self.is_allowed(EnvVar::RollingCompression) {
            if let Some(value) = self.get_compression(EnvVar::RollingCompression)? {
                config.compression = value;
            }
        }

        if self.is_allowed(EnvVar::RollingTimeIntervalDays) {
            if let Some(value) = self.get_u32(EnvVar::RollingTimeIntervalDays)? {
                config.time_interval_days = value;
            }
        }

        Ok(())
    }

    /// 应用 Appender 配置覆盖
    fn apply_appender_configs(&self, appenders: &mut [AppenderConfig]) -> Result<(), ConfigError> {
        for appender in appenders.iter_mut() {
            match appender {
                AppenderConfig::Console(config) => {
                    self.apply_console_config(config)?;
                }
                AppenderConfig::File(config) => {
                    self.apply_file_config(config)?;
                }
                _ => {}
            }
        }
        Ok(())
    }

    /// 应用控制台配置覆盖
    fn apply_console_config(&self, config: &mut ConsoleConfig) -> Result<(), ConfigError> {
        if self.is_allowed(EnvVar::ConsoleLevel) {
            if let Some(level) = self.get_level(EnvVar::ConsoleLevel)? {
                config.level = level;
            }
        }

        if self.is_allowed(EnvVar::ConsoleColor) {
            if let Some(color) = self.get_bool(EnvVar::ConsoleColor)? {
                config.color = color;
            }
        }

        Ok(())
    }

    /// 应用文件配置覆盖
    fn apply_file_config(&self, config: &mut FileConfig) -> Result<(), ConfigError> {
        if self.is_allowed(EnvVar::FilePath) {
            if let Some(path) = self.get_string(EnvVar::FilePath) {
                config.path = path;
            }
        }

        if self.is_allowed(EnvVar::FileLevel) {
            if let Some(level) = self.get_level(EnvVar::FileLevel)? {
                config.level = level;
            }
        }

        Ok(())
    }

    // ========================================================================
    // 类型转换辅助方法
    // ========================================================================

    /// 获取字符串类型的环境变量值
    fn get_string(&self, var: EnvVar) -> Option<String> {
        env::var(var.name()).ok().filter(|s| !s.is_empty())
    }

    /// 获取日志级别类型的环境变量值
    fn get_level(&self, var: EnvVar) -> Result<Option<Level>, ConfigError> {
        match self.get_string(var) {
            Some(s) => Level::from_str(&s)
                .map(Some)
                .map_err(|_| ConfigError::EnvParse {
                    var: var.name().to_string(),
                    value: s,
                    expected: "log level (trace/debug/info/warn/error/fatal)".to_string(),
                }),
            None => Ok(None),
        }
    }

    /// 获取布尔类型的环境变量值
    fn get_bool(&self, var: EnvVar) -> Result<Option<bool>, ConfigError> {
        match self.get_string(var) {
            Some(s) => parse_bool(&s)
                .map(Some)
                .ok_or_else(|| ConfigError::EnvParse {
                    var: var.name().to_string(),
                    value: s,
                    expected: "boolean (true/false/1/0/yes/no)".to_string(),
                }),
            None => Ok(None),
        }
    }

    /// 获取 usize 类型的环境变量值
    fn get_usize(&self, var: EnvVar) -> Result<Option<usize>, ConfigError> {
        match self.get_string(var) {
            Some(s) => s.parse().map(Some).map_err(|_| ConfigError::EnvParse {
                var: var.name().to_string(),
                value: s,
                expected: "positive integer".to_string(),
            }),
            None => Ok(None),
        }
    }

    /// 获取 u32 类型的环境变量值
    fn get_u32(&self, var: EnvVar) -> Result<Option<u32>, ConfigError> {
        match self.get_string(var) {
            Some(s) => s.parse().map(Some).map_err(|_| ConfigError::EnvParse {
                var: var.name().to_string(),
                value: s,
                expected: "positive integer (u32)".to_string(),
            }),
            None => Ok(None),
        }
    }

    /// 获取 u64 类型的环境变量值
    fn get_u64(&self, var: EnvVar) -> Result<Option<u64>, ConfigError> {
        match self.get_string(var) {
            Some(s) => s.parse().map(Some).map_err(|_| ConfigError::EnvParse {
                var: var.name().to_string(),
                value: s,
                expected: "positive integer (u64)".to_string(),
            }),
            None => Ok(None),
        }
    }

    /// 获取背压策略类型的环境变量值
    fn get_backpressure(&self, var: EnvVar) -> Result<Option<BackpressureStrategy>, ConfigError> {
        match self.get_string(var) {
            Some(s) => parse_backpressure(&s)
                .map(Some)
                .ok_or_else(|| ConfigError::EnvParse {
                    var: var.name().to_string(),
                    value: s,
                    expected: "backpressure strategy (block/synchronous/discard_by_level)"
                        .to_string(),
                }),
            None => Ok(None),
        }
    }

    /// 获取轮转策略类型的环境变量值
    fn get_rolling_policy(&self, var: EnvVar) -> Result<Option<RollingPolicy>, ConfigError> {
        match self.get_string(var) {
            Some(s) => parse_rolling_policy(&s)
                .map(Some)
                .ok_or_else(|| ConfigError::EnvParse {
                    var: var.name().to_string(),
                    value: s,
                    expected: "rolling policy (time/size/time_and_size)".to_string(),
                }),
            None => Ok(None),
        }
    }

    /// 获取压缩格式类型的环境变量值
    fn get_compression(&self, var: EnvVar) -> Result<Option<CompressionFormat>, ConfigError> {
        match self.get_string(var) {
            Some(s) => parse_compression(&s)
                .map(Some)
                .ok_or_else(|| ConfigError::EnvParse {
                    var: var.name().to_string(),
                    value: s,
                    expected: "compression format (none/gzip/zstd)".to_string(),
                }),
            None => Ok(None),
        }
    }
}

// ============================================================================
// 解析辅助函数
// ============================================================================

/// 解析布尔值
///
/// 支持多种格式：true/false, 1/0, yes/no, on/off
fn parse_bool(s: &str) -> Option<bool> {
    match s.to_lowercase().as_str() {
        "true" | "1" | "yes" | "on" => Some(true),
        "false" | "0" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// 解析背压策略
fn parse_backpressure(s: &str) -> Option<BackpressureStrategy> {
    match s.to_lowercase().as_str() {
        "block" => Some(BackpressureStrategy::Block),
        "synchronous" | "sync" => Some(BackpressureStrategy::Synchronous),
        "discard_by_level" | "discardbylevel" => Some(BackpressureStrategy::DiscardByLevel),
        _ => None,
    }
}

/// 解析轮转策略
fn parse_rolling_policy(s: &str) -> Option<RollingPolicy> {
    match s.to_lowercase().as_str() {
        "time" => Some(RollingPolicy::Time),
        "size" => Some(RollingPolicy::Size),
        "time_and_size" | "timeandsize" => Some(RollingPolicy::TimeAndSize),
        _ => None,
    }
}

/// 解析压缩格式
fn parse_compression(s: &str) -> Option<CompressionFormat> {
    match s.to_lowercase().as_str() {
        "none" => Some(CompressionFormat::None),
        "gzip" | "gz" => Some(CompressionFormat::Gzip),
        "zstd" | "zstandard" => Some(CompressionFormat::Zstd),
        _ => None,
    }
}

// ============================================================================
// 便捷函数
// ============================================================================

/// 应用环境变量覆盖到配置（便捷函数）
///
/// 使用默认的 EnvOverride（允许所有覆盖）应用环境变量。
///
/// # 示例
///
/// ```rust
/// use log4r::config::{LogConfig, env::apply_env_overrides};
///
/// let config = LogConfig::default();
/// let config = apply_env_overrides(config).unwrap();
/// ```
pub fn apply_env_overrides(config: LogConfig) -> Result<LogConfig, ConfigError> {
    EnvOverride::new().apply(config)
}

/// 获取所有已设置的 LOG4R_ 环境变量
///
/// 返回一个包含所有已设置的 LOG4R_ 前缀环境变量的列表。
pub fn get_set_env_vars() -> Vec<(String, String)> {
    env::vars()
        .filter(|(key, _)| key.starts_with(ENV_PREFIX))
        .collect()
}

/// 检查是否有任何 LOG4R_ 环境变量被设置
pub fn has_env_overrides() -> bool {
    env::vars().any(|(key, _)| key.starts_with(ENV_PREFIX))
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::sync::Mutex;

    // 全局锁，确保环境变量测试串行执行
    static ENV_LOCK: Mutex<()> = Mutex::new(());

    // 测试辅助函数：设置环境变量并在测试结束后清理
    struct EnvGuard {
        vars: Vec<String>,
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl EnvGuard {
        fn new() -> Self {
            // 获取锁，确保测试串行执行
            let lock = ENV_LOCK.lock().unwrap();

            // 先清理所有 LOG4R_ 环境变量，确保测试隔离
            // SAFETY: 我们持有锁，不会有并发访问环境变量的问题
            for var in EnvVar::all() {
                unsafe { env::remove_var(var.name()) };
            }
            Self {
                vars: Vec::new(),
                _lock: lock,
            }
        }

        fn set(&mut self, key: &str, value: &str) {
            // SAFETY: 我们持有锁，不会有并发访问环境变量的问题
            unsafe { env::set_var(key, value) };
            self.vars.push(key.to_string());
        }
    }

    impl Drop for EnvGuard {
        fn drop(&mut self) {
            for var in &self.vars {
                // SAFETY: 我们持有锁，不会有并发访问环境变量的问题
                unsafe { env::remove_var(var) };
            }
            // 锁会在这里自动释放
        }
    }

    #[test]
    fn test_env_var_names() {
        assert_eq!(EnvVar::Level.name(), "LOG4R_LEVEL");
        assert_eq!(EnvVar::FilePath.name(), "LOG4R_FILE_PATH");
        assert_eq!(EnvVar::ConsoleColor.name(), "LOG4R_CONSOLE_COLOR");
        assert_eq!(
            EnvVar::AsyncQueueCapacity.name(),
            "LOG4R_ASYNC_QUEUE_CAPACITY"
        );
    }

    #[test]
    fn test_env_var_all() {
        let all = EnvVar::all();
        assert!(all.len() >= 14);
        assert!(all.contains(&EnvVar::Level));
        assert!(all.contains(&EnvVar::FilePath));
    }

    #[test]
    fn test_env_override_default() {
        let override_config = EnvOverride::new();
        assert!(override_config.is_allowed(EnvVar::Level));
        assert!(override_config.is_allowed(EnvVar::FilePath));
    }

    #[test]
    fn test_env_override_none() {
        let override_config = EnvOverride::none();
        assert!(!override_config.is_allowed(EnvVar::Level));
        assert!(!override_config.is_allowed(EnvVar::FilePath));
    }

    #[test]
    fn test_env_override_with_allowed() {
        let override_config = EnvOverride::with_allowed(&[EnvVar::Level, EnvVar::FilePath]);
        assert!(override_config.is_allowed(EnvVar::Level));
        assert!(override_config.is_allowed(EnvVar::FilePath));
        assert!(!override_config.is_allowed(EnvVar::ConsoleColor));
    }

    #[test]
    fn test_env_override_allow_chain() {
        let override_config = EnvOverride::none()
            .allow(EnvVar::Level)
            .allow(EnvVar::ConsoleColor);
        assert!(override_config.is_allowed(EnvVar::Level));
        assert!(override_config.is_allowed(EnvVar::ConsoleColor));
        assert!(!override_config.is_allowed(EnvVar::FilePath));
    }

    #[test]
    fn test_parse_bool() {
        assert_eq!(parse_bool("true"), Some(true));
        assert_eq!(parse_bool("TRUE"), Some(true));
        assert_eq!(parse_bool("1"), Some(true));
        assert_eq!(parse_bool("yes"), Some(true));
        assert_eq!(parse_bool("on"), Some(true));

        assert_eq!(parse_bool("false"), Some(false));
        assert_eq!(parse_bool("FALSE"), Some(false));
        assert_eq!(parse_bool("0"), Some(false));
        assert_eq!(parse_bool("no"), Some(false));
        assert_eq!(parse_bool("off"), Some(false));

        assert_eq!(parse_bool("invalid"), None);
    }

    #[test]
    fn test_parse_backpressure() {
        assert_eq!(
            parse_backpressure("block"),
            Some(BackpressureStrategy::Block)
        );
        assert_eq!(
            parse_backpressure("BLOCK"),
            Some(BackpressureStrategy::Block)
        );
        assert_eq!(
            parse_backpressure("synchronous"),
            Some(BackpressureStrategy::Synchronous)
        );
        assert_eq!(
            parse_backpressure("sync"),
            Some(BackpressureStrategy::Synchronous)
        );
        assert_eq!(
            parse_backpressure("discard_by_level"),
            Some(BackpressureStrategy::DiscardByLevel)
        );
        assert_eq!(
            parse_backpressure("discardbylevel"),
            Some(BackpressureStrategy::DiscardByLevel)
        );
        assert_eq!(parse_backpressure("invalid"), None);
    }

    #[test]
    fn test_parse_rolling_policy() {
        assert_eq!(parse_rolling_policy("time"), Some(RollingPolicy::Time));
        assert_eq!(parse_rolling_policy("size"), Some(RollingPolicy::Size));
        assert_eq!(
            parse_rolling_policy("time_and_size"),
            Some(RollingPolicy::TimeAndSize)
        );
        assert_eq!(
            parse_rolling_policy("timeandsize"),
            Some(RollingPolicy::TimeAndSize)
        );
        assert_eq!(parse_rolling_policy("invalid"), None);
    }

    #[test]
    fn test_parse_compression() {
        assert_eq!(parse_compression("none"), Some(CompressionFormat::None));
        assert_eq!(parse_compression("gzip"), Some(CompressionFormat::Gzip));
        assert_eq!(parse_compression("gz"), Some(CompressionFormat::Gzip));
        assert_eq!(parse_compression("zstd"), Some(CompressionFormat::Zstd));
        assert_eq!(
            parse_compression("zstandard"),
            Some(CompressionFormat::Zstd)
        );
        assert_eq!(parse_compression("invalid"), None);
    }

    #[test]
    fn test_apply_level_override() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_LEVEL", "debug");

        let config = LogConfig::default();
        let result = EnvOverride::new().apply(config).unwrap();

        assert_eq!(result.level, Level::Debug);
    }

    #[test]
    fn test_apply_async_config_override() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_ASYNC_QUEUE_CAPACITY", "5000");
        guard.set("LOG4R_ASYNC_BATCH_SIZE", "50");
        guard.set("LOG4R_ASYNC_FLUSH_TIMEOUT_MS", "2000");
        guard.set("LOG4R_ASYNC_BACKPRESSURE", "discard_by_level");

        let config = LogConfig::default();
        let result = EnvOverride::new().apply(config).unwrap();

        assert_eq!(result.async_config.queue_capacity, 5000);
        assert_eq!(result.async_config.batch_size, 50);
        assert_eq!(result.async_config.flush_timeout_ms, 2000);
        assert_eq!(
            result.async_config.backpressure,
            BackpressureStrategy::DiscardByLevel
        );
    }

    #[test]
    fn test_apply_rolling_config_override() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_ROLLING_POLICY", "size");
        guard.set("LOG4R_ROLLING_MAX_SIZE", "52428800");
        guard.set("LOG4R_ROLLING_MAX_HISTORY_DAYS", "60");
        guard.set("LOG4R_ROLLING_COMPRESSION", "zstd");

        let config = LogConfig::default();
        let result = EnvOverride::new().apply(config).unwrap();

        assert_eq!(result.rolling.policy, RollingPolicy::Size);
        assert_eq!(result.rolling.max_size, 52428800);
        assert_eq!(result.rolling.max_history_days, 60);
        assert_eq!(result.rolling.compression, CompressionFormat::Zstd);
    }

    #[test]
    fn test_apply_console_config_override() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_CONSOLE_LEVEL", "warn");
        guard.set("LOG4R_CONSOLE_COLOR", "false");

        let mut config = LogConfig::default();
        config
            .appenders
            .push(AppenderConfig::Console(ConsoleConfig::default()));

        let result = EnvOverride::new().apply(config).unwrap();

        if let AppenderConfig::Console(console) = &result.appenders[0] {
            assert_eq!(console.level, Level::Warn);
            assert!(!console.color);
        } else {
            panic!("Expected Console appender");
        }
    }

    #[test]
    fn test_apply_file_config_override() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_FILE_PATH", "/var/log/test.log");
        guard.set("LOG4R_FILE_LEVEL", "error");

        let mut config = LogConfig::default();
        config
            .appenders
            .push(AppenderConfig::File(FileConfig::default()));

        let result = EnvOverride::new().apply(config).unwrap();

        if let AppenderConfig::File(file) = &result.appenders[0] {
            assert_eq!(file.path, "/var/log/test.log");
            assert_eq!(file.level, Level::Error);
        } else {
            panic!("Expected File appender");
        }
    }

    #[test]
    fn test_apply_with_restricted_overrides() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_LEVEL", "debug");
        guard.set("LOG4R_ASYNC_BATCH_SIZE", "50");

        let config = LogConfig::default();
        // 只允许 Level 覆盖
        let result = EnvOverride::with_allowed(&[EnvVar::Level])
            .apply(config)
            .unwrap();

        // Level 应该被覆盖
        assert_eq!(result.level, Level::Debug);
        // BatchSize 不应该被覆盖（保持默认值）
        assert_eq!(result.async_config.batch_size, 100);
    }

    #[test]
    fn test_invalid_level_error() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_LEVEL", "invalid_level");

        let config = LogConfig::default();
        let result = EnvOverride::new().apply(config);

        assert!(result.is_err());
        if let Err(ConfigError::EnvParse { var, value, .. }) = result {
            assert_eq!(var, "LOG4R_LEVEL");
            assert_eq!(value, "invalid_level");
        } else {
            panic!("Expected EnvParse error");
        }
    }

    #[test]
    fn test_invalid_number_error() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_ASYNC_BATCH_SIZE", "not_a_number");

        let config = LogConfig::default();
        let result = EnvOverride::new().apply(config);

        assert!(result.is_err());
    }

    #[test]
    fn test_empty_env_var_ignored() {
        let mut guard = EnvGuard::new();
        guard.set("LOG4R_LEVEL", "");

        let config = LogConfig::with_level(Level::Warn);
        let result = EnvOverride::new().apply(config).unwrap();

        // 空值应该被忽略，保持原值
        assert_eq!(result.level, Level::Warn);
    }
}
