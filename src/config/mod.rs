//! 配置模块
//!
//! 定义日志配置数据结构和加载器。
//!
//! # 配置结构
//!
//! - `LogConfig`: 主配置结构，包含所有日志配置选项
//! - `AppenderConfig`: Appender 配置枚举
//! - `FilterConfig`: 过滤器配置枚举
//! - `AsyncConfig`: 异步处理配置
//! - `RollingConfig`: 文件轮转配置
//! - `AlertConfig`: 告警配置
//!
//! # 示例
//!
//! ```rust
//! use log4r::config::{LogConfig, AppenderConfig, ConsoleConfig, ConsoleTarget, FormatType};
//! use log4r::level::Level;
//!
//! let config = LogConfig {
//!     level: Level::Info,
//!     appenders: vec![
//!         AppenderConfig::Console(ConsoleConfig {
//!             name: "stdout".to_string(),
//!             target: ConsoleTarget::Stdout,
//!             level: Level::Debug,
//!             color: true,
//!             format: FormatType::Text,
//!         }),
//!     ],
//!     ..Default::default()
//! };
//! ```

pub mod env;
pub mod hot_reload;
pub mod toml_parser;
pub mod validate;

use crate::level::Level;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

// ============================================================================
// 主配置结构
// ============================================================================

/// 日志配置
///
/// 这是 log4r 的主配置结构，包含所有日志相关的配置选项。
/// 支持通过 TOML 文件加载和序列化。
///
/// # 字段
///
/// - `level`: 全局最小日志级别
/// - `appenders`: Appender 配置列表
/// - `filters`: 过滤器配置列表
/// - `async_config`: 异步处理配置
/// - `rolling`: 文件轮转配置
/// - `alerts`: 告警配置（可选）
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct LogConfig {
    /// 全局最小日志级别
    #[serde(default)]
    pub level: Level,
    /// Appender 配置列表
    #[serde(default)]
    pub appenders: Vec<AppenderConfig>,
    /// 过滤器配置
    #[serde(default)]
    pub filters: Vec<FilterConfig>,
    /// 异步配置
    #[serde(default)]
    pub async_config: AsyncConfig,
    /// 文件轮转配置
    #[serde(default)]
    pub rolling: RollingConfig,
    /// 告警配置
    #[serde(default)]
    pub alerts: Option<AlertConfig>,
}

impl LogConfig {
    /// 创建一个新的默认配置
    pub fn new() -> Self {
        Self::default()
    }

    /// 使用指定的日志级别创建配置
    pub fn with_level(level: Level) -> Self {
        Self {
            level,
            ..Default::default()
        }
    }

    /// 添加一个 Appender 配置
    pub fn add_appender(mut self, appender: AppenderConfig) -> Self {
        self.appenders.push(appender);
        self
    }

    /// 添加一个过滤器配置
    pub fn add_filter(mut self, filter: FilterConfig) -> Self {
        self.filters.push(filter);
        self
    }
}

// ============================================================================
// Appender 配置
// ============================================================================

/// Appender 配置枚举
///
/// 定义不同类型的日志输出目标配置。
/// 使用 `#[serde(tag = "type")]` 实现基于类型字段的多态序列化。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum AppenderConfig {
    /// 控制台输出
    Console(ConsoleConfig),
    /// 文件输出
    File(FileConfig),
    /// 数据库输出
    Database(DatabaseConfig),
    /// 系统日志
    Syslog(SyslogConfig),
}

/// 控制台配置
///
/// 配置控制台日志输出的行为。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ConsoleConfig {
    /// Appender 名称
    pub name: String,
    /// 输出目标 (stdout/stderr)
    #[serde(default)]
    pub target: ConsoleTarget,
    /// 最小日志级别
    #[serde(default)]
    pub level: Level,
    /// 是否启用彩色输出
    #[serde(default = "default_true")]
    pub color: bool,
    /// 输出格式
    #[serde(default)]
    pub format: FormatType,
}

impl Default for ConsoleConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            target: ConsoleTarget::default(),
            level: Level::default(),
            color: true,
            format: FormatType::default(),
        }
    }
}

/// 控制台输出目标
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ConsoleTarget {
    /// 标准输出
    #[default]
    Stdout,
    /// 标准错误
    Stderr,
}

/// 文件配置
///
/// 配置文件日志输出的行为。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct FileConfig {
    /// Appender 名称
    pub name: String,
    /// 文件路径
    pub path: String,
    /// 最小日志级别
    #[serde(default)]
    pub level: Level,
    /// 输出格式
    #[serde(default)]
    pub format: FormatType,
    /// 缓冲区大小（字节）
    #[serde(default = "default_buffer_size")]
    pub buffer_size: usize,
    /// 文件轮转配置（可选，覆盖全局配置）
    #[serde(default)]
    pub rolling: Option<RollingConfig>,
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            name: String::new(),
            path: String::new(),
            level: Level::default(),
            format: FormatType::default(),
            buffer_size: default_buffer_size(),
            rolling: None,
        }
    }
}

/// 数据库配置
///
/// 配置数据库日志输出的行为。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct DatabaseConfig {
    /// Appender 名称
    pub name: String,
    /// 数据库连接字符串
    pub connection_string: String,
    /// 日志表名
    pub table_name: String,
    /// 批量插入大小
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    /// 连接池大小
    #[serde(default = "default_pool_size")]
    pub pool_size: usize,
}

/// 系统日志配置
///
/// 配置系统日志（Windows Event Log / macOS Console / Linux journal）输出。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SyslogConfig {
    /// Appender 名称
    pub name: String,
    /// 应用标识（可选，默认使用自动检测的应用名）
    #[serde(default)]
    pub app_identifier: Option<String>,
}

// ============================================================================
// 过滤器配置
// ============================================================================

/// 过滤器配置枚举
///
/// 定义不同类型的日志过滤器配置。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum FilterConfig {
    /// 级别过滤器
    Level {
        /// 最小日志级别
        level: Level,
    },
    /// 模块过滤器
    Module {
        /// 模块路径前缀列表
        modules: Vec<String>,
        /// 该模块的日志级别
        level: Level,
    },
    /// 正则表达式过滤器
    Regex {
        /// 正则表达式模式
        pattern: String,
        /// 是否接受匹配的日志（true=接受，false=拒绝）
        #[serde(default = "default_true")]
        accept: bool,
    },
}

// ============================================================================
// 异步配置
// ============================================================================

/// 异步处理配置
///
/// 配置异步日志处理的行为，包括队列容量、批处理和背压策略。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct AsyncConfig {
    /// 消息队列容量
    #[serde(default = "default_queue_capacity")]
    pub queue_capacity: usize,
    /// 批量处理大小
    #[serde(default = "default_batch_size")]
    pub batch_size: usize,
    /// 刷新超时（毫秒）
    #[serde(default = "default_flush_timeout")]
    pub flush_timeout_ms: u64,
    /// 背压策略
    #[serde(default)]
    pub backpressure: BackpressureStrategy,
}

impl Default for AsyncConfig {
    fn default() -> Self {
        Self {
            queue_capacity: default_queue_capacity(),
            batch_size: default_batch_size(),
            flush_timeout_ms: default_flush_timeout(),
            backpressure: BackpressureStrategy::default(),
        }
    }
}

/// 背压策略
///
/// 当日志队列满时的处理策略。遵循"日志零丢失"原则。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum BackpressureStrategy {
    /// 阻塞等待队列有空间（默认）
    ///
    /// 保证日志顺序和完整性，但可能影响应用性能。
    #[default]
    Block,
    /// 队列满时同步写入
    ///
    /// 不丢失日志，但可能导致日志乱序（同步写入的日志可能先于队列中的日志）。
    Synchronous,
    /// 按日志级别丢弃
    ///
    /// 当队列满时，只丢弃低于阈值级别的日志，高优先级日志会阻塞等待。
    /// 阈值默认为 INFO，即 TRACE 和 DEBUG 级别的日志会被丢弃。
    DiscardByLevel,
}

// ============================================================================
// 轮转配置
// ============================================================================

/// 文件轮转配置
///
/// 配置日志文件的轮转策略，包括时间、大小和保留期限。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RollingConfig {
    /// 轮转策略
    #[serde(default)]
    pub policy: RollingPolicy,
    /// 时间间隔（天）
    #[serde(default = "default_time_interval")]
    pub time_interval_days: u32,
    /// 最大文件大小（字节）
    #[serde(default = "default_max_size")]
    pub max_size: u64,
    /// 最大保留天数（最小 30 天）
    #[serde(default = "default_max_history")]
    pub max_history_days: u32,
    /// 压缩格式
    #[serde(default)]
    pub compression: CompressionFormat,
}

impl Default for RollingConfig {
    fn default() -> Self {
        Self {
            policy: RollingPolicy::default(),
            time_interval_days: default_time_interval(),
            max_size: default_max_size(),
            max_history_days: default_max_history(),
            compression: CompressionFormat::default(),
        }
    }
}

/// 轮转策略
///
/// 定义何时触发日志文件轮转。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum RollingPolicy {
    /// 基于时间轮转
    Time,
    /// 基于文件大小轮转
    Size,
    /// 时间和大小混合策略（任一条件满足即轮转）
    #[default]
    TimeAndSize,
}

/// 压缩格式
///
/// 归档日志文件的压缩格式。
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum CompressionFormat {
    /// 不压缩
    #[default]
    None,
    /// Gzip 压缩
    Gzip,
    /// Zstd 压缩
    Zstd,
}

// ============================================================================
// 格式配置
// ============================================================================

/// 输出格式类型
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum FormatType {
    /// 文本格式
    #[default]
    Text,
    /// JSON 格式
    Json,
    /// 自定义模式格式
    Pattern,
}

/// 模式格式配置
///
/// 用于自定义日志输出格式的模式配置。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct PatternConfig {
    /// 格式模式字符串
    /// 支持的占位符：%d(时间), %t(线程), %l(级别), %c(目标), %m(消息)
    pub pattern: String,
}

// ============================================================================
// 告警配置
// ============================================================================

/// 告警配置
///
/// 配置日志告警功能，包括邮件、短信等通知方式。
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AlertConfig {
    /// 是否启用告警
    #[serde(default)]
    pub enabled: bool,
    /// 邮件告警配置
    #[serde(default)]
    pub email: Option<EmailConfig>,
    /// 短信告警配置
    #[serde(default)]
    pub sms: Option<SmsConfig>,
    /// 微信告警配置
    #[serde(default)]
    pub wechat: Option<WechatConfig>,
    /// 告警规则
    #[serde(default)]
    pub rules: Vec<AlertRule>,
}

/// 邮件告警配置
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct EmailConfig {
    /// SMTP 服务器地址
    pub smtp_host: String,
    /// SMTP 服务器端口
    #[serde(default = "default_smtp_port")]
    pub smtp_port: u16,
    /// 发件人地址
    pub from: String,
    /// 收件人地址列表
    pub to: Vec<String>,
    /// SMTP 用户名（可选）
    #[serde(default)]
    pub username: Option<String>,
    /// SMTP 密码（可选）
    #[serde(default)]
    pub password: Option<String>,
    /// 是否使用 TLS
    #[serde(default = "default_true")]
    pub use_tls: bool,
}

/// 短信告警配置
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct SmsConfig {
    /// 服务提供商
    pub provider: String,
    /// API 密钥
    pub api_key: String,
    /// 接收手机号列表
    pub phone_numbers: Vec<String>,
    /// 短信模板 ID
    #[serde(default)]
    pub template_id: Option<String>,
}

/// 微信告警配置
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct WechatConfig {
    /// 企业微信 Webhook URL
    pub webhook_url: String,
    /// 消息类型 (text/markdown)
    #[serde(default = "default_wechat_msg_type")]
    pub msg_type: String,
    /// 是否 @ 所有人
    #[serde(default)]
    pub mention_all: bool,
    /// @ 指定用户列表
    #[serde(default)]
    pub mention_users: Vec<String>,
}

/// 告警规则
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct AlertRule {
    /// 规则名称
    pub name: String,
    /// 触发条件表达式
    pub condition: String,
    /// 告警级别
    #[serde(default)]
    pub severity: AlertSeverity,
    /// 告警通道（email/sms/wechat）
    #[serde(default)]
    pub channels: Vec<String>,
    /// 冷却时间（秒），防止告警风暴
    #[serde(default = "default_cooldown")]
    pub cooldown_seconds: u64,
}

/// 告警严重程度
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AlertSeverity {
    /// 信息
    #[default]
    Info,
    /// 警告
    Warning,
    /// 严重
    Critical,
}

// ============================================================================
// 监控配置
// ============================================================================

/// 监控配置
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct MonitorConfig {
    /// 是否启用监控
    #[serde(default)]
    pub enabled: bool,
    /// 指标收集间隔（秒）
    #[serde(default = "default_metrics_interval")]
    pub metrics_interval_seconds: u64,
    /// 磁盘空间警告阈值（百分比）
    #[serde(default = "default_disk_threshold")]
    pub disk_warning_threshold_percent: u8,
}

// ============================================================================
// HTTP API 配置
// ============================================================================

/// HTTP API 配置
#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct HttpApiConfig {
    /// 是否启用 HTTP API
    #[serde(default)]
    pub enabled: bool,
    /// 监听地址
    #[serde(default = "default_api_host")]
    pub host: String,
    /// 监听端口
    #[serde(default = "default_api_port")]
    pub port: u16,
    /// 是否启用认证
    #[serde(default)]
    pub auth_enabled: bool,
    /// API Token（启用认证时必需）
    #[serde(default)]
    pub api_token: Option<String>,
}

// ============================================================================
// 默认值函数
// ============================================================================

fn default_true() -> bool {
    true
}

fn default_buffer_size() -> usize {
    8192 // 8KB
}

fn default_queue_capacity() -> usize {
    10000
}

fn default_batch_size() -> usize {
    100
}

fn default_flush_timeout() -> u64 {
    1000 // 1 秒
}

fn default_time_interval() -> u32 {
    1 // 1 天
}

fn default_max_size() -> u64 {
    104857600 // 100MB
}

fn default_max_history() -> u32 {
    30 // 30 天
}

fn default_pool_size() -> usize {
    5
}

fn default_smtp_port() -> u16 {
    587
}

fn default_wechat_msg_type() -> String {
    "text".to_string()
}

fn default_cooldown() -> u64 {
    300 // 5 分钟
}

fn default_metrics_interval() -> u64 {
    60 // 1 分钟
}

fn default_disk_threshold() -> u8 {
    80 // 80%
}

fn default_api_host() -> String {
    "127.0.0.1".to_string()
}

fn default_api_port() -> u16 {
    9090
}

// ============================================================================
// 配置加载器（将在后续任务中完整实现）
// ============================================================================

/// 配置加载器
///
/// 负责从文件加载配置、应用环境变量覆盖、验证配置和热加载。
pub struct ConfigLoader {
    /// 配置文件路径
    pub path: PathBuf,
    /// 当前配置
    pub current: std::sync::Arc<std::sync::RwLock<LogConfig>>,
}

impl ConfigLoader {
    /// 创建新的配置加载器
    pub fn new(path: PathBuf) -> Self {
        Self {
            path,
            current: std::sync::Arc::new(std::sync::RwLock::new(LogConfig::default())),
        }
    }

    /// 获取当前配置的克隆
    pub fn get_config(&self) -> LogConfig {
        self.current.read().unwrap().clone()
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_config_default() {
        let config = LogConfig::default();
        assert_eq!(config.level, Level::Info);
        assert!(config.appenders.is_empty());
        assert!(config.filters.is_empty());
        assert!(config.alerts.is_none());
    }

    #[test]
    fn test_log_config_with_level() {
        let config = LogConfig::with_level(Level::Debug);
        assert_eq!(config.level, Level::Debug);
    }

    #[test]
    fn test_log_config_builder() {
        let config = LogConfig::new()
            .add_appender(AppenderConfig::Console(ConsoleConfig {
                name: "stdout".to_string(),
                target: ConsoleTarget::Stdout,
                level: Level::Debug,
                color: true,
                format: FormatType::Text,
            }))
            .add_filter(FilterConfig::Level { level: Level::Info });

        assert_eq!(config.appenders.len(), 1);
        assert_eq!(config.filters.len(), 1);
    }

    #[test]
    fn test_console_config_default() {
        let config = ConsoleConfig::default();
        assert_eq!(config.target, ConsoleTarget::Stdout);
        assert!(config.color);
        assert_eq!(config.format, FormatType::Text);
    }

    #[test]
    fn test_async_config_default() {
        let config = AsyncConfig::default();
        assert_eq!(config.queue_capacity, 10000);
        assert_eq!(config.batch_size, 100);
        assert_eq!(config.flush_timeout_ms, 1000);
        assert_eq!(config.backpressure, BackpressureStrategy::Block);
    }

    #[test]
    fn test_rolling_config_default() {
        let config = RollingConfig::default();
        assert_eq!(config.policy, RollingPolicy::TimeAndSize);
        assert_eq!(config.time_interval_days, 1);
        assert_eq!(config.max_size, 104857600);
        assert_eq!(config.max_history_days, 30);
        assert_eq!(config.compression, CompressionFormat::None);
    }

    #[test]
    fn test_appender_config_serialize() {
        let config = AppenderConfig::Console(ConsoleConfig {
            name: "test".to_string(),
            target: ConsoleTarget::Stdout,
            level: Level::Info,
            color: true,
            format: FormatType::Text,
        });

        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("\"type\":\"console\""));
        assert!(json.contains("\"name\":\"test\""));
    }

    #[test]
    fn test_appender_config_deserialize() {
        let json = r#"{"type":"console","name":"test","target":"stdout","level":"Info","color":true,"format":"text"}"#;
        let config: AppenderConfig = serde_json::from_str(json).unwrap();

        match config {
            AppenderConfig::Console(c) => {
                assert_eq!(c.name, "test");
                assert_eq!(c.target, ConsoleTarget::Stdout);
                assert!(c.color);
            }
            _ => panic!("Expected Console config"),
        }
    }

    #[test]
    fn test_filter_config_serialize() {
        let config = FilterConfig::Level { level: Level::Warn };
        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("\"type\":\"level\""));
        // Level 序列化为小写格式
        assert!(json.contains("\"level\":\"warn\""));
    }

    #[test]
    fn test_filter_config_module() {
        let config = FilterConfig::Module {
            modules: vec!["my_app::core".to_string()],
            level: Level::Debug,
        };
        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("\"type\":\"module\""));
        assert!(json.contains("my_app::core"));
    }

    #[test]
    fn test_filter_config_regex() {
        let config = FilterConfig::Regex {
            pattern: "error.*".to_string(),
            accept: false,
        };
        let json = serde_json::to_string(&config).unwrap();
        assert!(json.contains("\"type\":\"regex\""));
        assert!(json.contains("error.*"));
    }

    #[test]
    fn test_backpressure_strategy_serialize() {
        assert_eq!(
            serde_json::to_string(&BackpressureStrategy::Block).unwrap(),
            "\"block\""
        );
        assert_eq!(
            serde_json::to_string(&BackpressureStrategy::Synchronous).unwrap(),
            "\"synchronous\""
        );
        assert_eq!(
            serde_json::to_string(&BackpressureStrategy::DiscardByLevel).unwrap(),
            "\"discard_by_level\""
        );
    }

    #[test]
    fn test_rolling_policy_serialize() {
        assert_eq!(
            serde_json::to_string(&RollingPolicy::Time).unwrap(),
            "\"time\""
        );
        assert_eq!(
            serde_json::to_string(&RollingPolicy::Size).unwrap(),
            "\"size\""
        );
        assert_eq!(
            serde_json::to_string(&RollingPolicy::TimeAndSize).unwrap(),
            "\"time_and_size\""
        );
    }

    #[test]
    fn test_compression_format_serialize() {
        assert_eq!(
            serde_json::to_string(&CompressionFormat::None).unwrap(),
            "\"none\""
        );
        assert_eq!(
            serde_json::to_string(&CompressionFormat::Gzip).unwrap(),
            "\"gzip\""
        );
        assert_eq!(
            serde_json::to_string(&CompressionFormat::Zstd).unwrap(),
            "\"zstd\""
        );
    }

    #[test]
    fn test_log_config_equality() {
        let config1 = LogConfig::with_level(Level::Debug);
        let config2 = LogConfig::with_level(Level::Debug);
        let config3 = LogConfig::with_level(Level::Info);

        assert_eq!(config1, config2);
        assert_ne!(config1, config3);
    }

    #[test]
    fn test_full_config_serialize_deserialize() {
        let config = LogConfig {
            level: Level::Debug,
            appenders: vec![AppenderConfig::Console(ConsoleConfig {
                name: "stdout".to_string(),
                target: ConsoleTarget::Stdout,
                level: Level::Debug,
                color: true,
                format: FormatType::Text,
            })],
            filters: vec![FilterConfig::Level { level: Level::Info }],
            async_config: AsyncConfig::default(),
            rolling: RollingConfig::default(),
            alerts: None,
        };

        let json = serde_json::to_string(&config).unwrap();
        let parsed: LogConfig = serde_json::from_str(&json).unwrap();

        assert_eq!(config, parsed);
    }
}
