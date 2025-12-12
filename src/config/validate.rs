//! 配置验证模块
//!
//! 实现配置参数验证，包括：
//! - 参数范围检查
//! - 依赖关系验证
//! - 冲突检测
//! - 友好错误信息
//!
//! # 示例
//!
//! ```rust
//! use log4r::config::{LogConfig, validate::ConfigValidator};
//!
//! let config = LogConfig::default();
//! let result = ConfigValidator::validate(&config);
//! assert!(result.is_ok());
//! ```

use crate::config::{
    AlertConfig, AppenderConfig, AsyncConfig, ConsoleConfig, DatabaseConfig, EmailConfig,
    FileConfig, FilterConfig, LogConfig, RollingConfig, SyslogConfig,
};
use crate::error::ConfigError;
use std::collections::HashSet;

/// 验证结果类型
pub type ValidationResult<T> = Result<T, ValidationErrors>;

/// 验证错误集合
///
/// 包含所有验证过程中发现的错误，支持一次性报告多个问题。
#[derive(Debug, Clone, Default)]
pub struct ValidationErrors {
    /// 错误列表
    pub errors: Vec<ValidationError>,
}

impl ValidationErrors {
    /// 创建空的验证错误集合
    pub fn new() -> Self {
        Self { errors: Vec::new() }
    }

    /// 添加一个验证错误
    pub fn add(&mut self, error: ValidationError) {
        self.errors.push(error);
    }

    /// 检查是否有错误
    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    /// 获取错误数量
    pub fn len(&self) -> usize {
        self.errors.len()
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.errors.is_empty()
    }

    /// 合并另一个验证错误集合
    pub fn merge(&mut self, other: ValidationErrors) {
        self.errors.extend(other.errors);
    }

    /// 转换为 ConfigError
    pub fn into_config_error(self) -> ConfigError {
        let messages: Vec<String> = self.errors.iter().map(|e| e.to_string()).collect();
        ConfigError::Validation(messages.join("; "))
    }
}

impl std::fmt::Display for ValidationErrors {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.errors.is_empty() {
            write!(f, "No validation errors")
        } else {
            writeln!(
                f,
                "Configuration validation failed with {} error(s):",
                self.errors.len()
            )?;
            for (i, error) in self.errors.iter().enumerate() {
                writeln!(f, "  {}. {}", i + 1, error)?;
            }
            Ok(())
        }
    }
}

impl std::error::Error for ValidationErrors {}

/// 单个验证错误
///
/// 描述配置中的一个具体问题，包括错误类型、位置和详细信息。
#[derive(Debug, Clone)]
pub struct ValidationError {
    /// 错误类型
    pub kind: ValidationErrorKind,
    /// 配置路径（如 `appenders\[0\].name`）
    pub path: String,
    /// 错误消息
    pub message: String,
}

impl ValidationError {
    /// 创建新的验证错误
    pub fn new(
        kind: ValidationErrorKind,
        path: impl Into<String>,
        message: impl Into<String>,
    ) -> Self {
        Self {
            kind,
            path: path.into(),
            message: message.into(),
        }
    }

    /// 创建范围错误
    pub fn out_of_range(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::OutOfRange, path, message)
    }

    /// 创建缺失必需字段错误
    pub fn missing_required(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::MissingRequired, path, message)
    }

    /// 创建冲突错误
    pub fn conflict(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::Conflict, path, message)
    }

    /// 创建依赖错误
    pub fn dependency(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::Dependency, path, message)
    }

    /// 创建无效值错误
    pub fn invalid_value(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::InvalidValue, path, message)
    }

    /// 创建重复错误
    pub fn duplicate(path: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(ValidationErrorKind::Duplicate, path, message)
    }
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{}] {}: {}", self.kind, self.path, self.message)
    }
}

/// 验证错误类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ValidationErrorKind {
    /// 值超出有效范围
    OutOfRange,
    /// 缺少必需的配置项
    MissingRequired,
    /// 配置项之间存在冲突
    Conflict,
    /// 依赖的配置项缺失或无效
    Dependency,
    /// 无效的配置值
    InvalidValue,
    /// 重复的配置项
    Duplicate,
}

impl std::fmt::Display for ValidationErrorKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ValidationErrorKind::OutOfRange => write!(f, "OUT_OF_RANGE"),
            ValidationErrorKind::MissingRequired => write!(f, "MISSING_REQUIRED"),
            ValidationErrorKind::Conflict => write!(f, "CONFLICT"),
            ValidationErrorKind::Dependency => write!(f, "DEPENDENCY"),
            ValidationErrorKind::InvalidValue => write!(f, "INVALID_VALUE"),
            ValidationErrorKind::Duplicate => write!(f, "DUPLICATE"),
        }
    }
}

// ============================================================================
// 配置验证常量
// ============================================================================

/// 最小队列容量
pub const MIN_QUEUE_CAPACITY: usize = 100;
/// 最大队列容量
pub const MAX_QUEUE_CAPACITY: usize = 1_000_000;

/// 最小批处理大小
pub const MIN_BATCH_SIZE: usize = 1;
/// 最大批处理大小
pub const MAX_BATCH_SIZE: usize = 10_000;

/// 最小刷新超时（毫秒）
pub const MIN_FLUSH_TIMEOUT_MS: u64 = 100;
/// 最大刷新超时（毫秒）
pub const MAX_FLUSH_TIMEOUT_MS: u64 = 60_000;

/// 最小缓冲区大小（字节）
pub const MIN_BUFFER_SIZE: usize = 1024;
/// 最大缓冲区大小（字节）
pub const MAX_BUFFER_SIZE: usize = 10 * 1024 * 1024; // 10MB

/// 最小文件大小（字节）
pub const MIN_FILE_SIZE: u64 = 1024; // 1KB
/// 最大文件大小（字节）
pub const MAX_FILE_SIZE: u64 = 10 * 1024 * 1024 * 1024; // 10GB

/// 最小保留天数
pub const MIN_HISTORY_DAYS: u32 = 30;
/// 最大保留天数
pub const MAX_HISTORY_DAYS: u32 = 3650; // 10 年

/// 最小时间间隔（天）
pub const MIN_TIME_INTERVAL_DAYS: u32 = 1;
/// 最大时间间隔（天）
pub const MAX_TIME_INTERVAL_DAYS: u32 = 365;

/// 最小连接池大小
pub const MIN_POOL_SIZE: usize = 1;
/// 最大连接池大小
pub const MAX_POOL_SIZE: usize = 100;

/// 最小告警冷却时间（秒）
pub const MIN_COOLDOWN_SECONDS: u64 = 60;
/// 最大告警冷却时间（秒）
pub const MAX_COOLDOWN_SECONDS: u64 = 86400; // 24 小时

// ============================================================================
// 配置验证器
// ============================================================================

/// 配置验证器
///
/// 提供配置验证功能，包括参数范围检查、依赖关系验证和冲突检测。
pub struct ConfigValidator;

impl ConfigValidator {
    /// 验证完整的日志配置
    ///
    /// 执行所有验证检查，返回所有发现的错误。
    ///
    /// # 参数
    ///
    /// * `config` - 要验证的配置
    ///
    /// # 返回
    ///
    /// 如果验证通过返回 `Ok(())`，否则返回包含所有错误的 `ValidationErrors`
    pub fn validate(config: &LogConfig) -> ValidationResult<()> {
        let mut errors = ValidationErrors::new();

        // 验证异步配置
        errors.merge(Self::validate_async_config(&config.async_config));

        // 验证轮转配置
        errors.merge(Self::validate_rolling_config(&config.rolling, "rolling"));

        // 验证 Appenders
        errors.merge(Self::validate_appenders(&config.appenders));

        // 验证过滤器
        errors.merge(Self::validate_filters(&config.filters));

        // 验证告警配置
        if let Some(ref alerts) = config.alerts {
            errors.merge(Self::validate_alert_config(alerts));
        }

        // 检查配置冲突
        errors.merge(Self::check_conflicts(config));

        if errors.has_errors() {
            Err(errors)
        } else {
            Ok(())
        }
    }

    /// 验证异步配置
    pub fn validate_async_config(config: &AsyncConfig) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证队列容量
        if config.queue_capacity < MIN_QUEUE_CAPACITY {
            errors.add(ValidationError::out_of_range(
                "async_config.queue_capacity",
                format!(
                    "Queue capacity {} is below minimum {}",
                    config.queue_capacity, MIN_QUEUE_CAPACITY
                ),
            ));
        }
        if config.queue_capacity > MAX_QUEUE_CAPACITY {
            errors.add(ValidationError::out_of_range(
                "async_config.queue_capacity",
                format!(
                    "Queue capacity {} exceeds maximum {}",
                    config.queue_capacity, MAX_QUEUE_CAPACITY
                ),
            ));
        }

        // 验证批处理大小
        if config.batch_size < MIN_BATCH_SIZE {
            errors.add(ValidationError::out_of_range(
                "async_config.batch_size",
                format!(
                    "Batch size {} is below minimum {}",
                    config.batch_size, MIN_BATCH_SIZE
                ),
            ));
        }
        if config.batch_size > MAX_BATCH_SIZE {
            errors.add(ValidationError::out_of_range(
                "async_config.batch_size",
                format!(
                    "Batch size {} exceeds maximum {}",
                    config.batch_size, MAX_BATCH_SIZE
                ),
            ));
        }

        // 验证刷新超时
        if config.flush_timeout_ms < MIN_FLUSH_TIMEOUT_MS {
            errors.add(ValidationError::out_of_range(
                "async_config.flush_timeout_ms",
                format!(
                    "Flush timeout {}ms is below minimum {}ms",
                    config.flush_timeout_ms, MIN_FLUSH_TIMEOUT_MS
                ),
            ));
        }
        if config.flush_timeout_ms > MAX_FLUSH_TIMEOUT_MS {
            errors.add(ValidationError::out_of_range(
                "async_config.flush_timeout_ms",
                format!(
                    "Flush timeout {}ms exceeds maximum {}ms",
                    config.flush_timeout_ms, MAX_FLUSH_TIMEOUT_MS
                ),
            ));
        }

        // 依赖关系：批处理大小不应超过队列容量
        if config.batch_size > config.queue_capacity {
            errors.add(ValidationError::dependency(
                "async_config.batch_size",
                format!(
                    "Batch size {} cannot exceed queue capacity {}",
                    config.batch_size, config.queue_capacity
                ),
            ));
        }

        errors
    }

    /// 验证轮转配置
    pub fn validate_rolling_config(config: &RollingConfig, path: &str) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证时间间隔
        if config.time_interval_days < MIN_TIME_INTERVAL_DAYS {
            errors.add(ValidationError::out_of_range(
                format!("{}.time_interval_days", path),
                format!(
                    "Time interval {} days is below minimum {} day(s)",
                    config.time_interval_days, MIN_TIME_INTERVAL_DAYS
                ),
            ));
        }
        if config.time_interval_days > MAX_TIME_INTERVAL_DAYS {
            errors.add(ValidationError::out_of_range(
                format!("{}.time_interval_days", path),
                format!(
                    "Time interval {} days exceeds maximum {} days",
                    config.time_interval_days, MAX_TIME_INTERVAL_DAYS
                ),
            ));
        }

        // 验证最大文件大小
        if config.max_size < MIN_FILE_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.max_size", path),
                format!(
                    "Max file size {} bytes is below minimum {} bytes",
                    config.max_size, MIN_FILE_SIZE
                ),
            ));
        }
        if config.max_size > MAX_FILE_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.max_size", path),
                format!(
                    "Max file size {} bytes exceeds maximum {} bytes",
                    config.max_size, MAX_FILE_SIZE
                ),
            ));
        }

        // 验证保留天数（最小 30 天）
        if config.max_history_days < MIN_HISTORY_DAYS {
            errors.add(ValidationError::out_of_range(
                format!("{}.max_history_days", path),
                format!(
                    "Max history {} days is below minimum {} days",
                    config.max_history_days, MIN_HISTORY_DAYS
                ),
            ));
        }
        if config.max_history_days > MAX_HISTORY_DAYS {
            errors.add(ValidationError::out_of_range(
                format!("{}.max_history_days", path),
                format!(
                    "Max history {} days exceeds maximum {} days",
                    config.max_history_days, MAX_HISTORY_DAYS
                ),
            ));
        }

        errors
    }

    /// 验证 Appenders 配置
    pub fn validate_appenders(appenders: &[AppenderConfig]) -> ValidationErrors {
        let mut errors = ValidationErrors::new();
        let mut names = HashSet::new();

        for (i, appender) in appenders.iter().enumerate() {
            let path = format!("appenders[{}]", i);

            match appender {
                AppenderConfig::Console(config) => {
                    errors.merge(Self::validate_console_config(config, &path));
                    if !names.insert(&config.name) {
                        errors.add(ValidationError::duplicate(
                            format!("{}.name", path),
                            format!("Duplicate appender name: '{}'", config.name),
                        ));
                    }
                }
                AppenderConfig::File(config) => {
                    errors.merge(Self::validate_file_config(config, &path));
                    if !names.insert(&config.name) {
                        errors.add(ValidationError::duplicate(
                            format!("{}.name", path),
                            format!("Duplicate appender name: '{}'", config.name),
                        ));
                    }
                }
                AppenderConfig::Database(config) => {
                    errors.merge(Self::validate_database_config(config, &path));
                    if !names.insert(&config.name) {
                        errors.add(ValidationError::duplicate(
                            format!("{}.name", path),
                            format!("Duplicate appender name: '{}'", config.name),
                        ));
                    }
                }
                AppenderConfig::Syslog(config) => {
                    errors.merge(Self::validate_syslog_config(config, &path));
                    if !names.insert(&config.name) {
                        errors.add(ValidationError::duplicate(
                            format!("{}.name", path),
                            format!("Duplicate appender name: '{}'", config.name),
                        ));
                    }
                }
            }
        }

        errors
    }

    /// 验证控制台配置
    fn validate_console_config(config: &ConsoleConfig, path: &str) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证名称不为空
        if config.name.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.name", path),
                "Appender name cannot be empty",
            ));
        }

        errors
    }

    /// 验证文件配置
    fn validate_file_config(config: &FileConfig, path: &str) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证名称不为空
        if config.name.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.name", path),
                "Appender name cannot be empty",
            ));
        }

        // 验证路径不为空
        if config.path.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.path", path),
                "File path cannot be empty",
            ));
        }

        // 验证缓冲区大小
        if config.buffer_size < MIN_BUFFER_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.buffer_size", path),
                format!(
                    "Buffer size {} bytes is below minimum {} bytes",
                    config.buffer_size, MIN_BUFFER_SIZE
                ),
            ));
        }
        if config.buffer_size > MAX_BUFFER_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.buffer_size", path),
                format!(
                    "Buffer size {} bytes exceeds maximum {} bytes",
                    config.buffer_size, MAX_BUFFER_SIZE
                ),
            ));
        }

        // 验证可选的轮转配置
        if let Some(ref rolling) = config.rolling {
            errors.merge(Self::validate_rolling_config(
                rolling,
                &format!("{}.rolling", path),
            ));
        }

        errors
    }

    /// 验证数据库配置
    fn validate_database_config(config: &DatabaseConfig, path: &str) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证名称不为空
        if config.name.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.name", path),
                "Appender name cannot be empty",
            ));
        }

        // 验证连接字符串不为空
        if config.connection_string.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.connection_string", path),
                "Database connection string cannot be empty",
            ));
        }

        // 验证表名不为空
        if config.table_name.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.table_name", path),
                "Database table name cannot be empty",
            ));
        }

        // 验证批处理大小
        if config.batch_size < MIN_BATCH_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.batch_size", path),
                format!(
                    "Batch size {} is below minimum {}",
                    config.batch_size, MIN_BATCH_SIZE
                ),
            ));
        }
        if config.batch_size > MAX_BATCH_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.batch_size", path),
                format!(
                    "Batch size {} exceeds maximum {}",
                    config.batch_size, MAX_BATCH_SIZE
                ),
            ));
        }

        // 验证连接池大小
        if config.pool_size < MIN_POOL_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.pool_size", path),
                format!(
                    "Pool size {} is below minimum {}",
                    config.pool_size, MIN_POOL_SIZE
                ),
            ));
        }
        if config.pool_size > MAX_POOL_SIZE {
            errors.add(ValidationError::out_of_range(
                format!("{}.pool_size", path),
                format!(
                    "Pool size {} exceeds maximum {}",
                    config.pool_size, MAX_POOL_SIZE
                ),
            ));
        }

        errors
    }

    /// 验证系统日志配置
    fn validate_syslog_config(config: &SyslogConfig, path: &str) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 验证名称不为空
        if config.name.is_empty() {
            errors.add(ValidationError::missing_required(
                format!("{}.name", path),
                "Appender name cannot be empty",
            ));
        }

        errors
    }

    /// 验证过滤器配置
    pub fn validate_filters(filters: &[FilterConfig]) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        for (i, filter) in filters.iter().enumerate() {
            let path = format!("filters[{}]", i);

            match filter {
                FilterConfig::Level { .. } => {
                    // 级别过滤器无需额外验证，Level 枚举已保证有效性
                }
                FilterConfig::Module { modules, .. } => {
                    if modules.is_empty() {
                        errors.add(ValidationError::missing_required(
                            format!("{}.modules", path),
                            "Module filter must specify at least one module path",
                        ));
                    }
                    for (j, module) in modules.iter().enumerate() {
                        if module.is_empty() {
                            errors.add(ValidationError::invalid_value(
                                format!("{}.modules[{}]", path, j),
                                "Module path cannot be empty",
                            ));
                        }
                    }
                }
                FilterConfig::Regex { pattern, .. } => {
                    if pattern.is_empty() {
                        errors.add(ValidationError::missing_required(
                            format!("{}.pattern", path),
                            "Regex filter must specify a pattern",
                        ));
                    } else {
                        // 验证正则表达式是否有效
                        if regex::Regex::new(pattern).is_err() {
                            errors.add(ValidationError::invalid_value(
                                format!("{}.pattern", path),
                                format!("Invalid regex pattern: '{}'", pattern),
                            ));
                        }
                    }
                }
            }
        }

        errors
    }

    /// 验证告警配置
    pub fn validate_alert_config(config: &AlertConfig) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        if !config.enabled {
            return errors;
        }

        // 验证邮件配置
        if let Some(ref email) = config.email {
            errors.merge(Self::validate_email_config(email));
        }

        // 验证告警规则
        let mut rule_names = HashSet::new();
        for (i, rule) in config.rules.iter().enumerate() {
            let path = format!("alerts.rules[{}]", i);

            if rule.name.is_empty() {
                errors.add(ValidationError::missing_required(
                    format!("{}.name", path),
                    "Alert rule name cannot be empty",
                ));
            } else if !rule_names.insert(&rule.name) {
                errors.add(ValidationError::duplicate(
                    format!("{}.name", path),
                    format!("Duplicate alert rule name: '{}'", rule.name),
                ));
            }

            if rule.condition.is_empty() {
                errors.add(ValidationError::missing_required(
                    format!("{}.condition", path),
                    "Alert rule condition cannot be empty",
                ));
            }

            // 验证冷却时间
            if rule.cooldown_seconds < MIN_COOLDOWN_SECONDS {
                errors.add(ValidationError::out_of_range(
                    format!("{}.cooldown_seconds", path),
                    format!(
                        "Cooldown {} seconds is below minimum {} seconds",
                        rule.cooldown_seconds, MIN_COOLDOWN_SECONDS
                    ),
                ));
            }
            if rule.cooldown_seconds > MAX_COOLDOWN_SECONDS {
                errors.add(ValidationError::out_of_range(
                    format!("{}.cooldown_seconds", path),
                    format!(
                        "Cooldown {} seconds exceeds maximum {} seconds",
                        rule.cooldown_seconds, MAX_COOLDOWN_SECONDS
                    ),
                ));
            }

            // 验证通道配置
            for channel in &rule.channels {
                let valid_channels = ["email", "sms", "wechat"];
                if !valid_channels.contains(&channel.as_str()) {
                    errors.add(ValidationError::invalid_value(
                        format!("{}.channels", path),
                        format!(
                            "Invalid alert channel '{}'. Valid channels: {:?}",
                            channel, valid_channels
                        ),
                    ));
                }
            }

            // 依赖关系：如果规则使用某个通道，该通道必须已配置
            for channel in &rule.channels {
                match channel.as_str() {
                    "email" if config.email.is_none() => {
                        errors.add(ValidationError::dependency(
                            format!("{}.channels", path),
                            "Alert rule uses 'email' channel but email is not configured",
                        ));
                    }
                    "sms" if config.sms.is_none() => {
                        errors.add(ValidationError::dependency(
                            format!("{}.channels", path),
                            "Alert rule uses 'sms' channel but SMS is not configured",
                        ));
                    }
                    "wechat" if config.wechat.is_none() => {
                        errors.add(ValidationError::dependency(
                            format!("{}.channels", path),
                            "Alert rule uses 'wechat' channel but WeChat is not configured",
                        ));
                    }
                    _ => {}
                }
            }
        }

        errors
    }

    /// 验证邮件配置
    fn validate_email_config(config: &EmailConfig) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        if config.smtp_host.is_empty() {
            errors.add(ValidationError::missing_required(
                "alerts.email.smtp_host",
                "SMTP host cannot be empty",
            ));
        }

        if config.from.is_empty() {
            errors.add(ValidationError::missing_required(
                "alerts.email.from",
                "Email sender address cannot be empty",
            ));
        }

        if config.to.is_empty() {
            errors.add(ValidationError::missing_required(
                "alerts.email.to",
                "Email recipient list cannot be empty",
            ));
        }

        // 验证端口范围
        if config.smtp_port == 0 {
            errors.add(ValidationError::out_of_range(
                "alerts.email.smtp_port",
                "SMTP port cannot be 0",
            ));
        }

        errors
    }

    /// 检查配置冲突
    pub fn check_conflicts(config: &LogConfig) -> ValidationErrors {
        let mut errors = ValidationErrors::new();

        // 检查文件 Appender 路径冲突
        let mut file_paths: Vec<(&str, &str)> = Vec::new();
        for appender in &config.appenders {
            if let AppenderConfig::File(file_config) = appender {
                for (existing_name, existing_path) in &file_paths {
                    if file_config.path == *existing_path {
                        errors.add(ValidationError::conflict(
                            format!("appenders.{}.path", file_config.name),
                            format!(
                                "File path '{}' is already used by appender '{}'",
                                file_config.path, existing_name
                            ),
                        ));
                    }
                }
                file_paths.push((&file_config.name, &file_config.path));
            }
        }

        // 检查数据库 Appender 表名冲突（同一连接字符串下）
        let mut db_tables: Vec<(&str, &str, &str)> = Vec::new();
        for appender in &config.appenders {
            if let AppenderConfig::Database(db_config) = appender {
                for (existing_name, existing_conn, existing_table) in &db_tables {
                    if db_config.connection_string == *existing_conn
                        && db_config.table_name == *existing_table
                    {
                        errors.add(ValidationError::conflict(
                            format!("appenders.{}.table_name", db_config.name),
                            format!(
                                "Table '{}' on connection '{}' is already used by appender '{}'",
                                db_config.table_name, db_config.connection_string, existing_name
                            ),
                        ));
                    }
                }
                db_tables.push((
                    &db_config.name,
                    &db_config.connection_string,
                    &db_config.table_name,
                ));
            }
        }

        errors
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{BackpressureStrategy, ConsoleTarget, FormatType};
    use crate::level::Level;

    // ========================================================================
    // 基础验证测试
    // ========================================================================

    #[test]
    fn test_validate_default_config() {
        let config = LogConfig::default();
        let result = ConfigValidator::validate(&config);
        assert!(result.is_ok());
    }

    #[test]
    fn test_validation_errors_display() {
        let mut errors = ValidationErrors::new();
        errors.add(ValidationError::out_of_range(
            "test.field",
            "Value out of range",
        ));
        errors.add(ValidationError::missing_required(
            "test.name",
            "Name is required",
        ));

        let display = format!("{}", errors);
        assert!(display.contains("2 error(s)"));
        assert!(display.contains("OUT_OF_RANGE"));
        assert!(display.contains("MISSING_REQUIRED"));
    }

    #[test]
    fn test_validation_errors_merge() {
        let mut errors1 = ValidationErrors::new();
        errors1.add(ValidationError::out_of_range("field1", "Error 1"));

        let mut errors2 = ValidationErrors::new();
        errors2.add(ValidationError::missing_required("field2", "Error 2"));

        errors1.merge(errors2);
        assert_eq!(errors1.len(), 2);
    }

    #[test]
    fn test_validation_errors_into_config_error() {
        let mut errors = ValidationErrors::new();
        errors.add(ValidationError::out_of_range("test", "Error 1"));
        errors.add(ValidationError::conflict("test2", "Error 2"));

        let config_error = errors.into_config_error();
        let msg = config_error.to_string();
        assert!(msg.contains("Error 1"));
        assert!(msg.contains("Error 2"));
    }

    // ========================================================================
    // 异步配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_async_config_valid() {
        let config = AsyncConfig::default();
        let errors = ConfigValidator::validate_async_config(&config);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_async_config_queue_capacity_too_small() {
        let config = AsyncConfig {
            queue_capacity: 10, // 低于最小值 100
            ..Default::default()
        };
        let errors = ConfigValidator::validate_async_config(&config);
        assert!(errors.has_errors());
        assert!(errors.errors.iter().any(
            |e| e.path.contains("queue_capacity") && e.kind == ValidationErrorKind::OutOfRange
        ));
    }

    #[test]
    fn test_validate_async_config_queue_capacity_too_large() {
        let config = AsyncConfig {
            queue_capacity: 2_000_000, // 超过最大值
            ..Default::default()
        };
        let errors = ConfigValidator::validate_async_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.path.contains("queue_capacity")));
    }

    #[test]
    fn test_validate_async_config_batch_size_exceeds_queue() {
        let config = AsyncConfig {
            queue_capacity: 100,
            batch_size: 200, // 批处理大小超过队列容量
            ..Default::default()
        };
        let errors = ConfigValidator::validate_async_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::Dependency));
    }

    #[test]
    fn test_validate_async_config_flush_timeout_too_small() {
        let config = AsyncConfig {
            flush_timeout_ms: 10, // 低于最小值 100ms
            ..Default::default()
        };
        let errors = ConfigValidator::validate_async_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.path.contains("flush_timeout_ms")));
    }

    // ========================================================================
    // 轮转配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_rolling_config_valid() {
        let config = RollingConfig::default();
        let errors = ConfigValidator::validate_rolling_config(&config, "rolling");
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_rolling_config_history_too_small() {
        let config = RollingConfig {
            max_history_days: 10, // 低于最小值 30 天
            ..Default::default()
        };
        let errors = ConfigValidator::validate_rolling_config(&config, "rolling");
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.path.contains("max_history_days")));
    }

    #[test]
    fn test_validate_rolling_config_file_size_too_small() {
        let config = RollingConfig {
            max_size: 100, // 低于最小值 1KB
            ..Default::default()
        };
        let errors = ConfigValidator::validate_rolling_config(&config, "rolling");
        assert!(errors.has_errors());
        assert!(errors.errors.iter().any(|e| e.path.contains("max_size")));
    }

    // ========================================================================
    // Appender 配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_appenders_empty_name() {
        let appenders = vec![AppenderConfig::Console(ConsoleConfig {
            name: String::new(), // 空名称
            target: ConsoleTarget::Stdout,
            level: Level::Info,
            color: true,
            format: FormatType::Text,
        })];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::MissingRequired));
    }

    #[test]
    fn test_validate_appenders_duplicate_names() {
        let appenders = vec![
            AppenderConfig::Console(ConsoleConfig {
                name: "stdout".to_string(),
                target: ConsoleTarget::Stdout,
                level: Level::Info,
                color: true,
                format: FormatType::Text,
            }),
            AppenderConfig::Console(ConsoleConfig {
                name: "stdout".to_string(), // 重复名称
                target: ConsoleTarget::Stderr,
                level: Level::Error,
                color: true,
                format: FormatType::Text,
            }),
        ];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::Duplicate));
    }

    #[test]
    fn test_validate_file_appender_empty_path() {
        let appenders = vec![AppenderConfig::File(FileConfig {
            name: "file".to_string(),
            path: String::new(), // 空路径
            level: Level::Info,
            format: FormatType::Text,
            buffer_size: 8192,
            rolling: None,
        })];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.path.contains("path") && e.kind == ValidationErrorKind::MissingRequired));
    }

    #[test]
    fn test_validate_file_appender_buffer_too_small() {
        let appenders = vec![AppenderConfig::File(FileConfig {
            name: "file".to_string(),
            path: "logs/app.log".to_string(),
            level: Level::Info,
            format: FormatType::Text,
            buffer_size: 100, // 低于最小值 1KB
            rolling: None,
        })];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors.errors.iter().any(|e| e.path.contains("buffer_size")));
    }

    #[test]
    fn test_validate_database_appender_missing_fields() {
        let appenders = vec![AppenderConfig::Database(DatabaseConfig {
            name: "db".to_string(),
            connection_string: String::new(), // 空连接字符串
            table_name: String::new(),        // 空表名
            batch_size: 100,
            pool_size: 5,
        })];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors.errors.len() >= 2); // 至少两个错误
    }

    #[test]
    fn test_validate_database_appender_pool_size_out_of_range() {
        let appenders = vec![AppenderConfig::Database(DatabaseConfig {
            name: "db".to_string(),
            connection_string: "postgres://localhost/test".to_string(),
            table_name: "logs".to_string(),
            batch_size: 100,
            pool_size: 200, // 超过最大值 100
        })];
        let errors = ConfigValidator::validate_appenders(&appenders);
        assert!(errors.has_errors());
        assert!(errors.errors.iter().any(|e| e.path.contains("pool_size")));
    }

    // ========================================================================
    // 过滤器配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_filters_valid() {
        let filters = vec![
            FilterConfig::Level { level: Level::Info },
            FilterConfig::Module {
                modules: vec!["my_app::core".to_string()],
                level: Level::Debug,
            },
            FilterConfig::Regex {
                pattern: "error.*".to_string(),
                accept: false,
            },
        ];
        let errors = ConfigValidator::validate_filters(&filters);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_filters_empty_modules() {
        let filters = vec![FilterConfig::Module {
            modules: vec![], // 空模块列表
            level: Level::Debug,
        }];
        let errors = ConfigValidator::validate_filters(&filters);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::MissingRequired));
    }

    #[test]
    fn test_validate_filters_empty_module_path() {
        let filters = vec![FilterConfig::Module {
            modules: vec!["".to_string()], // 空模块路径
            level: Level::Debug,
        }];
        let errors = ConfigValidator::validate_filters(&filters);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::InvalidValue));
    }

    #[test]
    fn test_validate_filters_empty_regex_pattern() {
        let filters = vec![FilterConfig::Regex {
            pattern: String::new(), // 空正则表达式
            accept: true,
        }];
        let errors = ConfigValidator::validate_filters(&filters);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::MissingRequired));
    }

    #[test]
    fn test_validate_filters_invalid_regex() {
        let filters = vec![FilterConfig::Regex {
            pattern: "[invalid".to_string(), // 无效正则表达式
            accept: true,
        }];
        let errors = ConfigValidator::validate_filters(&filters);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::InvalidValue));
    }

    // ========================================================================
    // 冲突检测测试
    // ========================================================================

    #[test]
    fn test_check_conflicts_duplicate_file_paths() {
        let config = LogConfig {
            appenders: vec![
                AppenderConfig::File(FileConfig {
                    name: "file1".to_string(),
                    path: "logs/app.log".to_string(),
                    level: Level::Info,
                    format: FormatType::Text,
                    buffer_size: 8192,
                    rolling: None,
                }),
                AppenderConfig::File(FileConfig {
                    name: "file2".to_string(),
                    path: "logs/app.log".to_string(), // 相同路径
                    level: Level::Error,
                    format: FormatType::Text,
                    buffer_size: 8192,
                    rolling: None,
                }),
            ],
            ..Default::default()
        };
        let errors = ConfigValidator::check_conflicts(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::Conflict));
    }

    #[test]
    fn test_check_conflicts_duplicate_db_tables() {
        let config = LogConfig {
            appenders: vec![
                AppenderConfig::Database(DatabaseConfig {
                    name: "db1".to_string(),
                    connection_string: "postgres://localhost/test".to_string(),
                    table_name: "logs".to_string(),
                    batch_size: 100,
                    pool_size: 5,
                }),
                AppenderConfig::Database(DatabaseConfig {
                    name: "db2".to_string(),
                    connection_string: "postgres://localhost/test".to_string(), // 相同连接
                    table_name: "logs".to_string(),                             // 相同表名
                    batch_size: 100,
                    pool_size: 5,
                }),
            ],
            ..Default::default()
        };
        let errors = ConfigValidator::check_conflicts(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::Conflict));
    }

    #[test]
    fn test_check_conflicts_different_db_connections_same_table() {
        // 不同连接字符串使用相同表名应该是允许的
        let config = LogConfig {
            appenders: vec![
                AppenderConfig::Database(DatabaseConfig {
                    name: "db1".to_string(),
                    connection_string: "postgres://localhost/test1".to_string(),
                    table_name: "logs".to_string(),
                    batch_size: 100,
                    pool_size: 5,
                }),
                AppenderConfig::Database(DatabaseConfig {
                    name: "db2".to_string(),
                    connection_string: "postgres://localhost/test2".to_string(), // 不同连接
                    table_name: "logs".to_string(),                              // 相同表名
                    batch_size: 100,
                    pool_size: 5,
                }),
            ],
            ..Default::default()
        };
        let errors = ConfigValidator::check_conflicts(&config);
        assert!(errors.is_empty());
    }

    // ========================================================================
    // 告警配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_alert_config_disabled() {
        let config = AlertConfig {
            enabled: false,
            ..Default::default()
        };
        let errors = ConfigValidator::validate_alert_config(&config);
        assert!(errors.is_empty());
    }

    #[test]
    fn test_validate_alert_config_missing_email_fields() {
        let config = AlertConfig {
            enabled: true,
            email: Some(EmailConfig {
                smtp_host: String::new(), // 空主机
                smtp_port: 587,
                from: String::new(), // 空发件人
                to: vec![],          // 空收件人列表
                username: None,
                password: None,
                use_tls: true,
            }),
            ..Default::default()
        };
        let errors = ConfigValidator::validate_alert_config(&config);
        assert!(errors.has_errors());
        assert!(errors.errors.len() >= 3); // 至少三个错误
    }

    #[test]
    fn test_validate_alert_rule_missing_channel_config() {
        use crate::config::{AlertRule, AlertSeverity};

        let config = AlertConfig {
            enabled: true,
            email: None, // 未配置邮件
            sms: None,
            wechat: None,
            rules: vec![AlertRule {
                name: "test_rule".to_string(),
                condition: "level == ERROR".to_string(),
                severity: AlertSeverity::Warning,
                channels: vec!["email".to_string()], // 使用未配置的通道
                cooldown_seconds: 300,
            }],
        };
        let errors = ConfigValidator::validate_alert_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::Dependency));
    }

    #[test]
    fn test_validate_alert_rule_invalid_channel() {
        use crate::config::{AlertRule, AlertSeverity};

        let config = AlertConfig {
            enabled: true,
            email: Some(EmailConfig {
                smtp_host: "smtp.example.com".to_string(),
                smtp_port: 587,
                from: "test@example.com".to_string(),
                to: vec!["admin@example.com".to_string()],
                username: None,
                password: None,
                use_tls: true,
            }),
            sms: None,
            wechat: None,
            rules: vec![AlertRule {
                name: "test_rule".to_string(),
                condition: "level == ERROR".to_string(),
                severity: AlertSeverity::Warning,
                channels: vec!["invalid_channel".to_string()], // 无效通道
                cooldown_seconds: 300,
            }],
        };
        let errors = ConfigValidator::validate_alert_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.kind == ValidationErrorKind::InvalidValue));
    }

    #[test]
    fn test_validate_alert_rule_cooldown_out_of_range() {
        use crate::config::{AlertRule, AlertSeverity};

        let config = AlertConfig {
            enabled: true,
            email: Some(EmailConfig {
                smtp_host: "smtp.example.com".to_string(),
                smtp_port: 587,
                from: "test@example.com".to_string(),
                to: vec!["admin@example.com".to_string()],
                username: None,
                password: None,
                use_tls: true,
            }),
            sms: None,
            wechat: None,
            rules: vec![AlertRule {
                name: "test_rule".to_string(),
                condition: "level == ERROR".to_string(),
                severity: AlertSeverity::Warning,
                channels: vec!["email".to_string()],
                cooldown_seconds: 10, // 低于最小值 60 秒
            }],
        };
        let errors = ConfigValidator::validate_alert_config(&config);
        assert!(errors.has_errors());
        assert!(errors
            .errors
            .iter()
            .any(|e| e.path.contains("cooldown_seconds")));
    }

    // ========================================================================
    // 完整配置验证测试
    // ========================================================================

    #[test]
    fn test_validate_complete_valid_config() {
        let config = LogConfig {
            level: Level::Info,
            appenders: vec![
                AppenderConfig::Console(ConsoleConfig {
                    name: "stdout".to_string(),
                    target: ConsoleTarget::Stdout,
                    level: Level::Debug,
                    color: true,
                    format: FormatType::Text,
                }),
                AppenderConfig::File(FileConfig {
                    name: "file".to_string(),
                    path: "logs/app.log".to_string(),
                    level: Level::Info,
                    format: FormatType::Text,
                    buffer_size: 8192,
                    rolling: None,
                }),
            ],
            filters: vec![FilterConfig::Level { level: Level::Info }],
            async_config: AsyncConfig::default(),
            rolling: RollingConfig::default(),
            alerts: None,
        };
        let result = ConfigValidator::validate(&config);
        assert!(result.is_ok());
    }

    #[test]
    fn test_validate_complete_invalid_config() {
        let config = LogConfig {
            level: Level::Info,
            appenders: vec![AppenderConfig::Console(ConsoleConfig {
                name: String::new(), // 空名称
                target: ConsoleTarget::Stdout,
                level: Level::Debug,
                color: true,
                format: FormatType::Text,
            })],
            filters: vec![FilterConfig::Regex {
                pattern: "[invalid".to_string(), // 无效正则
                accept: true,
            }],
            async_config: AsyncConfig {
                queue_capacity: 10, // 太小
                batch_size: 100,
                flush_timeout_ms: 1000,
                backpressure: BackpressureStrategy::Block,
            },
            rolling: RollingConfig {
                max_history_days: 10, // 低于最小值
                ..Default::default()
            },
            alerts: None,
        };
        let result = ConfigValidator::validate(&config);
        assert!(result.is_err());
        let errors = result.unwrap_err();
        assert!(errors.len() >= 4); // 至少 4 个错误
    }
}
