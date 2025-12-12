//! Appender 模块
//!
//! 定义日志输出目标 trait 和实现。
//!
//! # 概述
//!
//! Appender 是日志输出目标的抽象，负责将日志事件写入特定目的地。
//! 所有 Appender 实现都必须实现 [`Appender`] trait。
//!
//! # 支持的 Appender 类型
//!
//! - [`console::ConsoleAppender`] - 控制台输出，支持彩色显示
//! - [`file::FileAppender`] - 文件输出，支持缓冲写入
//! - `rolling` 模块 - 支持文件轮转的文件输出
//! - `database` 模块 - 数据库输出（低优先级，待实现）
//! - [`syslog::SystemLogAppender`] - 系统日志输出（跨平台）
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::appender::{Appender, HealthStatus};
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建一个 Appender 并写入日志
//! let appender = ConsoleAppender::builder()
//!     .name("stdout")
//!     .color_enabled(true)
//!     .build();
//!
//! let event = LogEvent::new(Level::Info, "my_app", "Hello, world!");
//! appender.append(&event).await?;
//!
//! // 检查健康状态
//! match appender.health_check() {
//!     HealthStatus::Healthy => println!("Appender is healthy"),
//!     HealthStatus::Degraded => println!("Appender is degraded"),
//!     HealthStatus::Unhealthy => println!("Appender is unhealthy"),
//! }
//! ```
//!
//! # 多输出路由
//!
//! 可以配置多个 Appender 同时输出日志，单个 Appender 失败不会影响其他 Appender。
//! 参见 Requirements F016。

pub mod console;
pub mod database;
pub mod file;
pub mod rolling;
pub mod syslog;

use crate::error::AppenderError;
use crate::event::LogEvent;
use async_trait::async_trait;
use std::fmt;

/// 健康状态
///
/// 表示 Appender 的当前健康状态，用于监控和诊断。
///
/// # 状态说明
///
/// - `Healthy`: Appender 正常工作，所有功能可用
/// - `Degraded`: Appender 部分功能受限，但仍可写入日志
/// - `Unhealthy`: Appender 无法正常工作，需要干预
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HealthStatus {
    /// 健康 - Appender 正常工作
    #[default]
    Healthy,
    /// 降级 - Appender 部分功能受限
    Degraded,
    /// 不健康 - Appender 无法正常工作
    Unhealthy,
}

impl HealthStatus {
    /// 检查是否健康
    #[inline]
    pub fn is_healthy(&self) -> bool {
        matches!(self, HealthStatus::Healthy)
    }

    /// 检查是否可用（健康或降级）
    #[inline]
    pub fn is_available(&self) -> bool {
        !matches!(self, HealthStatus::Unhealthy)
    }

    /// 获取状态名称
    pub fn as_str(&self) -> &'static str {
        match self {
            HealthStatus::Healthy => "healthy",
            HealthStatus::Degraded => "degraded",
            HealthStatus::Unhealthy => "unhealthy",
        }
    }
}

impl fmt::Display for HealthStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// Appender trait - 所有输出目标必须实现
///
/// Appender 是日志输出目标的核心抽象。每个 Appender 负责将日志事件
/// 写入特定的目的地（如控制台、文件、数据库等）。
///
/// # 异步设计
///
/// 所有写入方法都是异步的，以支持非阻塞 I/O 操作。这对于高性能
/// 日志记录至关重要，特别是在处理文件 I/O 或网络操作时。
///
/// # 线程安全
///
/// Appender 必须实现 `Send + Sync`，以支持在多线程环境中安全使用。
///
/// # 错误处理
///
/// 所有方法返回 `Result<(), AppenderError>`，允许调用者处理错误。
/// 单个 Appender 的失败不应影响其他 Appender 的正常工作。
///
/// # 实现要求
///
/// 实现者需要注意：
/// - `append` 和 `append_batch` 应该是幂等的（如果可能）
/// - `flush` 应该确保所有缓冲的数据都被写入
/// - `close` 应该释放所有资源并确保数据完整性
/// - `health_check` 应该快速返回，不应阻塞
///
/// # Requirements
///
/// 此 trait 满足以下需求：
/// - F016: 多输出路由
#[async_trait]
pub trait Appender: Send + Sync {
    /// 获取 Appender 名称
    ///
    /// 返回此 Appender 的唯一标识名称，用于日志和监控。
    ///
    /// # 返回值
    ///
    /// Appender 的名称字符串引用
    fn name(&self) -> &str;

    /// 写入单条日志
    ///
    /// 将单个日志事件写入输出目标。
    ///
    /// # 参数
    ///
    /// * `event` - 要写入的日志事件
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 写入成功
    /// - `Err(AppenderError)` - 写入失败
    ///
    /// # 错误
    ///
    /// 可能返回以下错误：
    /// - `AppenderError::Io` - I/O 操作失败
    /// - `AppenderError::Closed` - Appender 已关闭
    /// - `AppenderError::Permission` - 权限不足
    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError>;

    /// 批量写入日志
    ///
    /// 将多个日志事件批量写入输出目标。批量写入可以提高 I/O 效率。
    ///
    /// # 参数
    ///
    /// * `events` - 要写入的日志事件切片
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 所有事件写入成功
    /// - `Err(AppenderError)` - 写入失败
    ///
    /// # 默认实现
    ///
    /// 默认实现会逐个调用 `append` 方法。实现者可以覆盖此方法
    /// 以提供更高效的批量写入实现。
    ///
    /// # 错误
    ///
    /// 如果任何事件写入失败，将返回错误。已成功写入的事件不会回滚。
    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
        for event in events {
            self.append(event).await?;
        }
        Ok(())
    }

    /// 刷新缓冲区
    ///
    /// 强制将所有缓冲的日志数据写入输出目标。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 刷新成功
    /// - `Err(AppenderError)` - 刷新失败
    ///
    /// # 注意
    ///
    /// 对于无缓冲的 Appender，此方法可能是空操作。
    async fn flush(&self) -> Result<(), AppenderError>;

    /// 关闭 Appender
    ///
    /// 关闭 Appender 并释放所有资源。关闭前会自动刷新缓冲区。
    ///
    /// # 返回值
    ///
    /// - `Ok(())` - 关闭成功
    /// - `Err(AppenderError)` - 关闭失败
    ///
    /// # 注意
    ///
    /// 关闭后，任何对 `append` 或 `append_batch` 的调用都应返回
    /// `AppenderError::Closed` 错误。
    async fn close(&self) -> Result<(), AppenderError>;

    /// 健康检查
    ///
    /// 检查 Appender 的当前健康状态。
    ///
    /// # 返回值
    ///
    /// 返回 [`HealthStatus`] 枚举值：
    /// - `Healthy` - Appender 正常工作
    /// - `Degraded` - Appender 部分功能受限
    /// - `Unhealthy` - Appender 无法正常工作
    ///
    /// # 性能
    ///
    /// 此方法应该快速返回，不应执行耗时操作。
    fn health_check(&self) -> HealthStatus;
}

/// Appender 配置基础 trait
///
/// 所有 Appender 配置结构体应实现此 trait。
pub trait AppenderConfig: Send + Sync {
    /// 获取 Appender 名称
    fn name(&self) -> &str;

    /// 验证配置是否有效
    fn validate(&self) -> Result<(), AppenderError>;
}

/// 空 Appender 实现
///
/// 一个不执行任何操作的 Appender，用于测试或禁用日志输出。
#[derive(Debug, Clone, Default)]
pub struct NullAppender {
    name: String,
}

impl NullAppender {
    /// 创建一个新的空 Appender
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into() }
    }
}

#[async_trait]
impl Appender for NullAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, _event: &LogEvent) -> Result<(), AppenderError> {
        // 不执行任何操作
        Ok(())
    }

    async fn append_batch(&self, _events: &[LogEvent]) -> Result<(), AppenderError> {
        // 不执行任何操作
        Ok(())
    }

    async fn flush(&self) -> Result<(), AppenderError> {
        // 不执行任何操作
        Ok(())
    }

    async fn close(&self) -> Result<(), AppenderError> {
        // 不执行任何操作
        Ok(())
    }

    fn health_check(&self) -> HealthStatus {
        HealthStatus::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    #[test]
    fn test_health_status_is_healthy() {
        assert!(HealthStatus::Healthy.is_healthy());
        assert!(!HealthStatus::Degraded.is_healthy());
        assert!(!HealthStatus::Unhealthy.is_healthy());
    }

    #[test]
    fn test_health_status_is_available() {
        assert!(HealthStatus::Healthy.is_available());
        assert!(HealthStatus::Degraded.is_available());
        assert!(!HealthStatus::Unhealthy.is_available());
    }

    #[test]
    fn test_health_status_as_str() {
        assert_eq!(HealthStatus::Healthy.as_str(), "healthy");
        assert_eq!(HealthStatus::Degraded.as_str(), "degraded");
        assert_eq!(HealthStatus::Unhealthy.as_str(), "unhealthy");
    }

    #[test]
    fn test_health_status_display() {
        assert_eq!(format!("{}", HealthStatus::Healthy), "healthy");
        assert_eq!(format!("{}", HealthStatus::Degraded), "degraded");
        assert_eq!(format!("{}", HealthStatus::Unhealthy), "unhealthy");
    }

    #[test]
    fn test_health_status_default() {
        assert_eq!(HealthStatus::default(), HealthStatus::Healthy);
    }

    #[tokio::test]
    async fn test_null_appender() {
        let appender = NullAppender::new("null");

        assert_eq!(appender.name(), "null");
        assert_eq!(appender.health_check(), HealthStatus::Healthy);

        // 测试所有方法都不会失败
        let event = LogEvent::new(Level::Info, "test", "test message");
        assert!(appender.append(&event).await.is_ok());
        assert!(appender
            .append_batch(std::slice::from_ref(&event))
            .await
            .is_ok());
        assert!(appender.flush().await.is_ok());
        assert!(appender.close().await.is_ok());
    }
}
