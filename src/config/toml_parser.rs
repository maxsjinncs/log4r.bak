//! TOML 配置解析器
//!
//! 实现 TOML 格式配置文件的加载、解析和保存。
//!
//! # 配置文件格式
//!
//! 配置文件使用 `.cfg` 扩展名，内容为 TOML 格式。
//! 所有日志配置位于 `[logging]` 标签下。
//!
//! # 示例配置
//!
//! ```toml
//! [logging]
//! level = "info"
//!
//! [logging.async_config]
//! queue_capacity = 10000
//! batch_size = 100
//!
//! [[logging.appenders]]
//! type = "console"
//! name = "stdout"
//! target = "stdout"
//! ```
//!
//! # 默认路径
//!
//! 默认配置文件路径：`{app_dir}/config/{app_name}.cfg`

use std::path::Path;

use crate::config::LogConfig;
use crate::error::ConfigError;
use crate::util::app_name::AppNameResolver;
use crate::util::path::PathResolver;

/// TOML 配置文件的根结构
///
/// 配置文件的顶层结构，包含 `[logging]` 标签。
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, Default)]
struct TomlRoot {
    /// 日志配置（位于 [logging] 标签下）
    #[serde(default)]
    logging: LogConfig,
}

/// 配置加载器扩展方法
///
/// 提供 TOML 配置文件的加载和保存功能。
impl super::ConfigLoader {
    /// 从文件加载配置
    ///
    /// 从指定路径加载 TOML 配置文件，解析 `[logging]` 标签下的配置。
    /// 如果文件不存在，将创建默认配置文件。
    ///
    /// # 参数
    ///
    /// * `path` - 配置文件路径
    ///
    /// # 返回值
    ///
    /// 成功返回 `LogConfig`，失败返回 `ConfigError`
    ///
    /// # 示例
    ///
    /// ```rust,no_run
    /// use log4r::config::ConfigLoader;
    /// use std::path::Path;
    ///
    /// let config = ConfigLoader::load_from_file(Path::new("config/app.cfg"))?;
    /// # Ok::<(), log4r::error::ConfigError>(())
    /// ```
    pub fn load_from_file(path: &Path) -> Result<LogConfig, ConfigError> {
        // 验证路径
        PathResolver::validate(path)?;

        // 如果文件不存在，创建默认配置
        if !path.exists() {
            Self::create_default_config_file(path)?;
        }

        // 读取文件内容
        let content = std::fs::read_to_string(path).map_err(|e| {
            if e.kind() == std::io::ErrorKind::NotFound {
                ConfigError::FileNotFound(path.to_path_buf())
            } else {
                ConfigError::Io(e)
            }
        })?;

        // 解析 TOML
        Self::parse_toml(&content)
    }

    /// 从字符串解析 TOML 配置
    ///
    /// 解析 TOML 格式的配置字符串，提取 `[logging]` 标签下的配置。
    ///
    /// # 参数
    ///
    /// * `content` - TOML 格式的配置字符串
    ///
    /// # 返回值
    ///
    /// 成功返回 `LogConfig`，失败返回 `ConfigError`
    pub fn parse_toml(content: &str) -> Result<LogConfig, ConfigError> {
        // 尝试解析为带 [logging] 标签的格式
        let root: TomlRoot = toml::from_str(content)
            .map_err(|e| ConfigError::Parse(format!("Failed to parse TOML: {}", e)))?;

        Ok(root.logging)
    }

    /// 将配置序列化为 TOML 字符串
    ///
    /// 将 `LogConfig` 序列化为 TOML 格式字符串，包含 `[logging]` 标签。
    ///
    /// # 参数
    ///
    /// * `config` - 要序列化的配置
    ///
    /// # 返回值
    ///
    /// 成功返回 TOML 字符串，失败返回 `ConfigError`
    pub fn to_toml(config: &LogConfig) -> Result<String, ConfigError> {
        let root = TomlRoot {
            logging: config.clone(),
        };

        toml::to_string_pretty(&root)
            .map_err(|e| ConfigError::Parse(format!("Failed to serialize to TOML: {}", e)))
    }

    /// 保存配置到文件
    ///
    /// 将配置序列化为 TOML 格式并保存到指定路径。
    /// 如果父目录不存在，将自动创建。
    ///
    /// # 参数
    ///
    /// * `config` - 要保存的配置
    /// * `path` - 目标文件路径
    ///
    /// # 返回值
    ///
    /// 成功返回 `()`，失败返回 `ConfigError`
    pub fn save_to_file(config: &LogConfig, path: &Path) -> Result<(), ConfigError> {
        // 确保父目录存在
        PathResolver::ensure_parent_dir(path)?;

        // 序列化配置
        let content = Self::to_toml(config)?;

        // 写入文件
        std::fs::write(path, content)?;

        Ok(())
    }

    /// 创建默认配置文件
    ///
    /// 在指定路径创建包含默认配置的文件。
    /// 如果父目录不存在，将自动创建。
    ///
    /// # 参数
    ///
    /// * `path` - 配置文件路径
    ///
    /// # 返回值
    ///
    /// 成功返回 `()`，失败返回 `ConfigError`
    fn create_default_config_file(path: &Path) -> Result<(), ConfigError> {
        // 确保父目录存在
        PathResolver::ensure_parent_dir(path)?;

        // 创建默认配置
        let default_config = Self::create_default_config();

        // 生成带注释的配置内容
        let content = Self::generate_default_config_content(&default_config)?;

        // 写入文件
        std::fs::write(path, content)?;

        Ok(())
    }

    /// 创建默认配置
    ///
    /// 创建一个包含合理默认值的配置。
    fn create_default_config() -> LogConfig {
        use crate::config::{
            AppenderConfig, AsyncConfig, ConsoleConfig, ConsoleTarget, FormatType, RollingConfig,
        };
        use crate::level::Level;

        let app_name = AppNameResolver::resolve();
        let log_path = PathResolver::default_log_path(&app_name);

        LogConfig {
            level: Level::Info,
            appenders: vec![
                AppenderConfig::Console(ConsoleConfig {
                    name: "stdout".to_string(),
                    target: ConsoleTarget::Stdout,
                    level: Level::Debug,
                    color: true,
                    format: FormatType::Text,
                }),
                AppenderConfig::File(crate::config::FileConfig {
                    name: "file".to_string(),
                    path: log_path.to_string_lossy().to_string(),
                    level: Level::Info,
                    format: FormatType::Text,
                    buffer_size: 8192,
                    rolling: None,
                }),
            ],
            filters: vec![],
            async_config: AsyncConfig::default(),
            rolling: RollingConfig::default(),
            alerts: None,
        }
    }

    /// 生成带注释的默认配置内容
    ///
    /// 生成包含中文注释的默认配置文件内容。
    fn generate_default_config_content(config: &LogConfig) -> Result<String, ConfigError> {
        let app_name = AppNameResolver::resolve();
        let log_path = PathResolver::default_log_path(&app_name);

        // 生成带注释的配置文件
        let content = format!(
            r#"# log4r 配置文件
# 文件路径: {{app_dir}}/config/{{app_name}}.cfg
# 
# 此配置文件由 log4r 自动生成
# 更多配置选项请参考文档

[logging]
# 全局日志级别
# 可选值: trace, debug, info, warn, error, fatal
level = "{level}"

# 异步处理配置
[logging.async_config]
# 消息队列容量
queue_capacity = {queue_capacity}
# 批量处理大小
batch_size = {batch_size}
# 刷新超时（毫秒）
flush_timeout_ms = {flush_timeout_ms}
# 背压策略: block, synchronous, discard_by_level
backpressure = "{backpressure}"

# 文件轮转配置
[logging.rolling]
# 轮转策略: time, size, time_and_size
policy = "{rolling_policy}"
# 时间间隔（天）
time_interval_days = {time_interval_days}
# 最大文件大小（字节）
max_size = {max_size}
# 最大保留天数（最小 30 天）
max_history_days = {max_history_days}
# 压缩格式: none, gzip, zstd
compression = "{compression}"

# 控制台输出配置
[[logging.appenders]]
type = "console"
name = "stdout"
# 输出目标: stdout, stderr
target = "stdout"
# 最小日志级别
level = "debug"
# 是否启用彩色输出
color = true
# 输出格式: text, json
format = "text"

# 文件输出配置
[[logging.appenders]]
type = "file"
name = "file"
# 日志文件路径
path = "{log_path}"
# 最小日志级别
level = "info"
# 输出格式: text, json
format = "text"
# 缓冲区大小（字节）
buffer_size = 8192

# 过滤器配置示例（取消注释以启用）
# [[logging.filters]]
# type = "level"
# level = "info"

# [[logging.filters]]
# type = "module"
# modules = ["my_app::core", "my_app::api"]
# level = "debug"

# [[logging.filters]]
# type = "regex"
# pattern = "error.*"
# accept = false
"#,
            level = format!("{:?}", config.level).to_lowercase(),
            queue_capacity = config.async_config.queue_capacity,
            batch_size = config.async_config.batch_size,
            flush_timeout_ms = config.async_config.flush_timeout_ms,
            backpressure = format!("{:?}", config.async_config.backpressure).to_lowercase(),
            rolling_policy = match config.rolling.policy {
                crate::config::RollingPolicy::Time => "time",
                crate::config::RollingPolicy::Size => "size",
                crate::config::RollingPolicy::TimeAndSize => "time_and_size",
            },
            time_interval_days = config.rolling.time_interval_days,
            max_size = config.rolling.max_size,
            max_history_days = config.rolling.max_history_days,
            compression = match config.rolling.compression {
                crate::config::CompressionFormat::None => "none",
                crate::config::CompressionFormat::Gzip => "gzip",
                crate::config::CompressionFormat::Zstd => "zstd",
            },
            log_path = log_path.to_string_lossy().replace('\\', "/"),
        );

        Ok(content)
    }

    /// 获取默认配置文件路径
    ///
    /// 返回默认的配置文件路径：`{app_dir}/config/{app_name}.cfg`
    pub fn default_config_path() -> std::path::PathBuf {
        let app_name = AppNameResolver::resolve();
        PathResolver::default_config_path(&app_name)
    }

    /// 从默认路径加载配置
    ///
    /// 从默认配置文件路径加载配置。
    /// 如果文件不存在，将创建默认配置文件。
    ///
    /// # 返回值
    ///
    /// 成功返回 `LogConfig`，失败返回 `ConfigError`
    pub fn load_from_default_path() -> Result<LogConfig, ConfigError> {
        let path = Self::default_config_path();
        Self::load_from_file(&path)
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use crate::config::{
        AppenderConfig, AsyncConfig, BackpressureStrategy, CompressionFormat, ConsoleConfig,
        ConsoleTarget, FilterConfig, FormatType, LogConfig, RollingConfig, RollingPolicy,
    };
    use crate::level::Level;
    use tempfile::TempDir;

    #[test]
    fn test_parse_minimal_config() {
        let toml = r#"
[logging]
level = "info"
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();
        assert_eq!(config.level, Level::Info);
    }

    #[test]
    fn test_parse_full_config() {
        let toml = r#"
[logging]
level = "debug"

[logging.async_config]
queue_capacity = 5000
batch_size = 50
flush_timeout_ms = 500
backpressure = "discard_by_level"

[logging.rolling]
policy = "time_and_size"
time_interval_days = 1
max_size = 104857600
max_history_days = 30
compression = "gzip"

[[logging.appenders]]
type = "console"
name = "stdout"
target = "stdout"
level = "debug"
color = true
format = "text"

[[logging.appenders]]
type = "file"
name = "file"
path = "logs/app.log"
level = "info"
format = "json"
buffer_size = 4096

[[logging.filters]]
type = "level"
level = "info"

[[logging.filters]]
type = "module"
modules = ["my_app::core"]
level = "debug"
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();

        assert_eq!(config.level, Level::Debug);
        assert_eq!(config.async_config.queue_capacity, 5000);
        assert_eq!(config.async_config.batch_size, 50);
        assert_eq!(config.async_config.flush_timeout_ms, 500);
        assert_eq!(
            config.async_config.backpressure,
            BackpressureStrategy::DiscardByLevel
        );

        assert_eq!(config.rolling.policy, RollingPolicy::TimeAndSize);
        assert_eq!(config.rolling.compression, CompressionFormat::Gzip);

        assert_eq!(config.appenders.len(), 2);
        assert_eq!(config.filters.len(), 2);
    }

    #[test]
    fn test_parse_empty_config_uses_defaults() {
        let toml = r#"
[logging]
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();

        // 验证默认值
        assert_eq!(config.level, Level::Info);
        assert_eq!(config.async_config.queue_capacity, 10000);
        assert_eq!(config.async_config.batch_size, 100);
        assert_eq!(config.async_config.flush_timeout_ms, 1000);
        assert_eq!(
            config.async_config.backpressure,
            BackpressureStrategy::Block
        );
    }

    #[test]
    fn test_parse_invalid_toml() {
        let toml = "invalid toml content [[[";
        let result = super::super::ConfigLoader::parse_toml(toml);
        assert!(result.is_err());
    }

    #[test]
    fn test_config_roundtrip() {
        let config = LogConfig {
            level: Level::Debug,
            appenders: vec![AppenderConfig::Console(ConsoleConfig {
                name: "test".to_string(),
                target: ConsoleTarget::Stderr,
                level: Level::Warn,
                color: false,
                format: FormatType::Json,
            })],
            filters: vec![FilterConfig::Level { level: Level::Info }],
            async_config: AsyncConfig {
                queue_capacity: 5000,
                batch_size: 50,
                flush_timeout_ms: 500,
                backpressure: BackpressureStrategy::Synchronous,
            },
            rolling: RollingConfig {
                policy: RollingPolicy::Size,
                time_interval_days: 7,
                max_size: 52428800,
                max_history_days: 60,
                compression: CompressionFormat::Zstd,
            },
            alerts: None,
        };

        // 序列化
        let toml_str = super::super::ConfigLoader::to_toml(&config).unwrap();

        // 反序列化
        let parsed = super::super::ConfigLoader::parse_toml(&toml_str).unwrap();

        // 验证往返一致性
        assert_eq!(config, parsed);
    }

    #[test]
    fn test_load_and_save_file() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config").join("test.cfg");

        let config = LogConfig {
            level: Level::Warn,
            appenders: vec![AppenderConfig::Console(ConsoleConfig {
                name: "console".to_string(),
                target: ConsoleTarget::Stdout,
                level: Level::Debug,
                color: true,
                format: FormatType::Text,
            })],
            filters: vec![],
            async_config: AsyncConfig::default(),
            rolling: RollingConfig::default(),
            alerts: None,
        };

        // 保存配置
        super::super::ConfigLoader::save_to_file(&config, &config_path).unwrap();

        // 验证文件存在
        assert!(config_path.exists());

        // 加载配置
        let loaded = super::super::ConfigLoader::load_from_file(&config_path).unwrap();

        // 验证配置一致
        assert_eq!(config, loaded);
    }

    #[test]
    fn test_create_default_config_file() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config").join("app.cfg");

        // 加载不存在的配置文件（应该创建默认配置）
        let config = super::super::ConfigLoader::load_from_file(&config_path).unwrap();

        // 验证文件被创建
        assert!(config_path.exists());

        // 验证配置有合理的默认值
        assert_eq!(config.level, Level::Info);
        assert!(!config.appenders.is_empty());
    }

    #[test]
    fn test_parse_console_appender() {
        let toml = r#"
[logging]
[[logging.appenders]]
type = "console"
name = "stderr"
target = "stderr"
level = "error"
color = false
format = "json"
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();

        assert_eq!(config.appenders.len(), 1);
        match &config.appenders[0] {
            AppenderConfig::Console(c) => {
                assert_eq!(c.name, "stderr");
                assert_eq!(c.target, ConsoleTarget::Stderr);
                assert_eq!(c.level, Level::Error);
                assert!(!c.color);
                assert_eq!(c.format, FormatType::Json);
            }
            _ => panic!("Expected Console appender"),
        }
    }

    #[test]
    fn test_parse_file_appender() {
        let toml = r#"
[logging]
[[logging.appenders]]
type = "file"
name = "logfile"
path = "/var/log/app.log"
level = "info"
format = "text"
buffer_size = 16384
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();

        assert_eq!(config.appenders.len(), 1);
        match &config.appenders[0] {
            AppenderConfig::File(f) => {
                assert_eq!(f.name, "logfile");
                assert_eq!(f.path, "/var/log/app.log");
                assert_eq!(f.level, Level::Info);
                assert_eq!(f.format, FormatType::Text);
                assert_eq!(f.buffer_size, 16384);
            }
            _ => panic!("Expected File appender"),
        }
    }

    #[test]
    fn test_parse_regex_filter() {
        let toml = r#"
[logging]
[[logging.filters]]
type = "regex"
pattern = "password.*"
accept = false
"#;
        let config = super::super::ConfigLoader::parse_toml(toml).unwrap();

        assert_eq!(config.filters.len(), 1);
        match &config.filters[0] {
            FilterConfig::Regex { pattern, accept } => {
                assert_eq!(pattern, "password.*");
                assert!(!accept);
            }
            _ => panic!("Expected Regex filter"),
        }
    }

    #[test]
    fn test_parse_all_log_levels() {
        for (level_str, expected) in [
            ("trace", Level::Trace),
            ("debug", Level::Debug),
            ("info", Level::Info),
            ("warn", Level::Warn),
            ("error", Level::Error),
            ("fatal", Level::Fatal),
        ] {
            let toml = format!(
                r#"
[logging]
level = "{}"
"#,
                level_str
            );
            let config = super::super::ConfigLoader::parse_toml(&toml).unwrap();
            assert_eq!(config.level, expected, "Failed for level: {}", level_str);
        }
    }

    #[test]
    fn test_parse_all_backpressure_strategies() {
        for (strategy_str, expected) in [
            ("block", BackpressureStrategy::Block),
            ("synchronous", BackpressureStrategy::Synchronous),
            ("discard_by_level", BackpressureStrategy::DiscardByLevel),
        ] {
            let toml = format!(
                r#"
[logging]
[logging.async_config]
backpressure = "{}"
"#,
                strategy_str
            );
            let config = super::super::ConfigLoader::parse_toml(&toml).unwrap();
            assert_eq!(
                config.async_config.backpressure, expected,
                "Failed for strategy: {}",
                strategy_str
            );
        }
    }

    #[test]
    fn test_parse_all_rolling_policies() {
        for (policy_str, expected) in [
            ("time", RollingPolicy::Time),
            ("size", RollingPolicy::Size),
            ("time_and_size", RollingPolicy::TimeAndSize),
        ] {
            let toml = format!(
                r#"
[logging]
[logging.rolling]
policy = "{}"
"#,
                policy_str
            );
            let config = super::super::ConfigLoader::parse_toml(&toml).unwrap();
            assert_eq!(
                config.rolling.policy, expected,
                "Failed for policy: {}",
                policy_str
            );
        }
    }

    #[test]
    fn test_parse_all_compression_formats() {
        for (format_str, expected) in [
            ("none", CompressionFormat::None),
            ("gzip", CompressionFormat::Gzip),
            ("zstd", CompressionFormat::Zstd),
        ] {
            let toml = format!(
                r#"
[logging]
[logging.rolling]
compression = "{}"
"#,
                format_str
            );
            let config = super::super::ConfigLoader::parse_toml(&toml).unwrap();
            assert_eq!(
                config.rolling.compression, expected,
                "Failed for format: {}",
                format_str
            );
        }
    }
}

// ============================================================================
// 配置模板验证测试
// ============================================================================

#[cfg(test)]
mod template_tests {

    /// 验证开发环境配置模板可以被正确解析
    #[test]
    fn test_development_template_parsing() {
        let template_content = include_str!("../../config-templates/development.cfg");
        let result = super::super::ConfigLoader::parse_toml(template_content);
        assert!(
            result.is_ok(),
            "Failed to parse development template: {:?}",
            result.err()
        );

        let config = result.unwrap();
        // 验证开发环境配置的关键特性
        assert_eq!(config.level, crate::level::Level::Debug);
        assert_eq!(config.async_config.queue_capacity, 1000);
        assert_eq!(config.async_config.batch_size, 10);
        assert_eq!(config.async_config.flush_timeout_ms, 100);
        assert_eq!(
            config.rolling.compression,
            crate::config::CompressionFormat::None
        );
    }

    /// 验证生产环境配置模板可以被正确解析
    #[test]
    fn test_production_template_parsing() {
        let template_content = include_str!("../../config-templates/production.cfg");
        let result = super::super::ConfigLoader::parse_toml(template_content);
        assert!(
            result.is_ok(),
            "Failed to parse production template: {:?}",
            result.err()
        );

        let config = result.unwrap();
        // 验证生产环境配置的关键特性
        assert_eq!(config.level, crate::level::Level::Info);
        assert_eq!(config.async_config.queue_capacity, 10000);
        assert_eq!(config.async_config.batch_size, 100);
        assert_eq!(config.rolling.max_history_days, 90);
        assert_eq!(
            config.rolling.compression,
            crate::config::CompressionFormat::Gzip
        );
    }

    /// 验证高性能配置模板可以被正确解析
    #[test]
    fn test_high_performance_template_parsing() {
        let template_content = include_str!("../../config-templates/high-performance.cfg");
        let result = super::super::ConfigLoader::parse_toml(template_content);
        assert!(
            result.is_ok(),
            "Failed to parse high-performance template: {:?}",
            result.err()
        );

        let config = result.unwrap();
        // 验证高性能配置的关键特性
        assert_eq!(config.level, crate::level::Level::Warn);
        assert_eq!(config.async_config.queue_capacity, 50000);
        assert_eq!(config.async_config.batch_size, 500);
        assert_eq!(config.async_config.flush_timeout_ms, 5000);
        assert_eq!(
            config.async_config.backpressure,
            crate::config::BackpressureStrategy::DiscardByLevel
        );
        assert_eq!(config.rolling.policy, crate::config::RollingPolicy::Size);
        assert_eq!(
            config.rolling.compression,
            crate::config::CompressionFormat::Zstd
        );
    }
}
