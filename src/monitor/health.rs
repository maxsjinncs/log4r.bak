//! 健康检查模块
//!
//! 实现组件健康检查、整体健康评估和问题诊断建议。
//!
//! # 功能特性
//!
//! - **组件状态检查**: 检查各个组件（Appender、队列、磁盘等）的健康状态
//! - **整体健康评估**: 综合所有组件状态，给出系统整体健康评估
//! - **问题诊断建议**: 根据检测到的问题，提供具体的诊断建议
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::monitor::health::{HealthChecker, HealthCheckConfig, OverallHealth};
//!
//! // 创建健康检查器
//! let checker = HealthChecker::new(HealthCheckConfig::default());
//!
//! // 执行健康检查
//! let report = checker.check();
//!
//! // 检查整体健康状态
//! match report.overall {
//!     OverallHealth::Healthy => println!("系统健康"),
//!     OverallHealth::Degraded => println!("系统降级"),
//!     OverallHealth::Unhealthy => println!("系统不健康"),
//! }
//!
//! // 查看诊断建议
//! for recommendation in &report.recommendations {
//!     println!("建议: {}", recommendation);
//! }
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F055: 健康检查

use crate::appender::HealthStatus as AppenderHealthStatus;
use crate::monitor::disk::{DiskMonitor, DiskSpaceLevel};
use crate::monitor::metrics::MetricsCollector;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use tokio::sync::RwLock;

// ============================================================================
// 配置
// ============================================================================

/// 默认错误率阈值（警告）
const DEFAULT_ERROR_RATE_WARNING_THRESHOLD: f64 = 0.01; // 1%

/// 默认错误率阈值（严重）
const DEFAULT_ERROR_RATE_CRITICAL_THRESHOLD: f64 = 0.05; // 5%

/// 默认队列填充率阈值（警告）
const DEFAULT_QUEUE_FILL_WARNING_THRESHOLD: f64 = 0.7; // 70%

/// 默认队列填充率阈值（严重）
const DEFAULT_QUEUE_FILL_CRITICAL_THRESHOLD: f64 = 0.9; // 90%

/// 默认延迟阈值（警告，毫秒）
const DEFAULT_LATENCY_WARNING_THRESHOLD_MS: u64 = 100;

/// 默认延迟阈值（严重，毫秒）
const DEFAULT_LATENCY_CRITICAL_THRESHOLD_MS: u64 = 500;

/// 健康检查配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HealthCheckConfig {
    /// 错误率警告阈值 (0.0 - 1.0)
    #[serde(default = "default_error_rate_warning")]
    pub error_rate_warning_threshold: f64,

    /// 错误率严重阈值 (0.0 - 1.0)
    #[serde(default = "default_error_rate_critical")]
    pub error_rate_critical_threshold: f64,

    /// 队列填充率警告阈值 (0.0 - 1.0)
    #[serde(default = "default_queue_fill_warning")]
    pub queue_fill_warning_threshold: f64,

    /// 队列填充率严重阈值 (0.0 - 1.0)
    #[serde(default = "default_queue_fill_critical")]
    pub queue_fill_critical_threshold: f64,

    /// 延迟警告阈值（毫秒）
    #[serde(default = "default_latency_warning")]
    pub latency_warning_threshold_ms: u64,

    /// 延迟严重阈值（毫秒）
    #[serde(default = "default_latency_critical")]
    pub latency_critical_threshold_ms: u64,
}

fn default_error_rate_warning() -> f64 {
    DEFAULT_ERROR_RATE_WARNING_THRESHOLD
}

fn default_error_rate_critical() -> f64 {
    DEFAULT_ERROR_RATE_CRITICAL_THRESHOLD
}

fn default_queue_fill_warning() -> f64 {
    DEFAULT_QUEUE_FILL_WARNING_THRESHOLD
}

fn default_queue_fill_critical() -> f64 {
    DEFAULT_QUEUE_FILL_CRITICAL_THRESHOLD
}

fn default_latency_warning() -> u64 {
    DEFAULT_LATENCY_WARNING_THRESHOLD_MS
}

fn default_latency_critical() -> u64 {
    DEFAULT_LATENCY_CRITICAL_THRESHOLD_MS
}

impl Default for HealthCheckConfig {
    fn default() -> Self {
        Self {
            error_rate_warning_threshold: DEFAULT_ERROR_RATE_WARNING_THRESHOLD,
            error_rate_critical_threshold: DEFAULT_ERROR_RATE_CRITICAL_THRESHOLD,
            queue_fill_warning_threshold: DEFAULT_QUEUE_FILL_WARNING_THRESHOLD,
            queue_fill_critical_threshold: DEFAULT_QUEUE_FILL_CRITICAL_THRESHOLD,
            latency_warning_threshold_ms: DEFAULT_LATENCY_WARNING_THRESHOLD_MS,
            latency_critical_threshold_ms: DEFAULT_LATENCY_CRITICAL_THRESHOLD_MS,
        }
    }
}

impl HealthCheckConfig {
    /// 创建新的配置
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置错误率警告阈值
    pub fn with_error_rate_warning(mut self, threshold: f64) -> Self {
        self.error_rate_warning_threshold = threshold.clamp(0.0, 1.0);
        self
    }

    /// 设置错误率严重阈值
    pub fn with_error_rate_critical(mut self, threshold: f64) -> Self {
        self.error_rate_critical_threshold = threshold.clamp(0.0, 1.0);
        self
    }

    /// 设置队列填充率警告阈值
    pub fn with_queue_fill_warning(mut self, threshold: f64) -> Self {
        self.queue_fill_warning_threshold = threshold.clamp(0.0, 1.0);
        self
    }

    /// 设置队列填充率严重阈值
    pub fn with_queue_fill_critical(mut self, threshold: f64) -> Self {
        self.queue_fill_critical_threshold = threshold.clamp(0.0, 1.0);
        self
    }

    /// 设置延迟警告阈值
    pub fn with_latency_warning(mut self, threshold_ms: u64) -> Self {
        self.latency_warning_threshold_ms = threshold_ms;
        self
    }

    /// 设置延迟严重阈值
    pub fn with_latency_critical(mut self, threshold_ms: u64) -> Self {
        self.latency_critical_threshold_ms = threshold_ms;
        self
    }
}

// ============================================================================
// 健康状态枚举
// ============================================================================

/// 整体健康状态
///
/// 表示系统的整体健康状态。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum OverallHealth {
    /// 健康 - 所有组件正常工作
    Healthy,
    /// 降级 - 部分组件有问题，但系统仍可运行
    Degraded,
    /// 不健康 - 系统存在严重问题
    Unhealthy,
}

impl OverallHealth {
    /// 检查是否健康
    #[inline]
    pub fn is_healthy(&self) -> bool {
        matches!(self, OverallHealth::Healthy)
    }

    /// 检查是否可用
    #[inline]
    pub fn is_available(&self) -> bool {
        !matches!(self, OverallHealth::Unhealthy)
    }

    /// 获取状态名称
    pub fn as_str(&self) -> &'static str {
        match self {
            OverallHealth::Healthy => "healthy",
            OverallHealth::Degraded => "degraded",
            OverallHealth::Unhealthy => "unhealthy",
        }
    }
}

impl Default for OverallHealth {
    fn default() -> Self {
        OverallHealth::Healthy
    }
}

impl std::fmt::Display for OverallHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// 组件健康状态
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ComponentHealth {
    /// 健康
    Healthy,
    /// 警告
    Warning,
    /// 严重
    Critical,
    /// 未知（无法检查）
    Unknown,
}

impl ComponentHealth {
    /// 检查是否健康
    #[inline]
    pub fn is_healthy(&self) -> bool {
        matches!(self, ComponentHealth::Healthy)
    }

    /// 检查是否有问题
    #[inline]
    pub fn has_issue(&self) -> bool {
        matches!(self, ComponentHealth::Warning | ComponentHealth::Critical)
    }

    /// 获取状态名称
    pub fn as_str(&self) -> &'static str {
        match self {
            ComponentHealth::Healthy => "healthy",
            ComponentHealth::Warning => "warning",
            ComponentHealth::Critical => "critical",
            ComponentHealth::Unknown => "unknown",
        }
    }
}

impl Default for ComponentHealth {
    fn default() -> Self {
        ComponentHealth::Unknown
    }
}

impl std::fmt::Display for ComponentHealth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// ============================================================================
// 组件状态
// ============================================================================

/// 组件状态详情
#[derive(Debug, Clone)]
pub struct ComponentStatus {
    /// 组件名称
    pub name: String,
    /// 健康状态
    pub health: ComponentHealth,
    /// 状态消息
    pub message: String,
    /// 详细信息
    pub details: HashMap<String, String>,
    /// 检查时间
    pub checked_at: Instant,
}

impl ComponentStatus {
    /// 创建健康状态
    pub fn healthy(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            health: ComponentHealth::Healthy,
            message: "Component is healthy".to_string(),
            details: HashMap::new(),
            checked_at: Instant::now(),
        }
    }

    /// 创建警告状态
    pub fn warning(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            health: ComponentHealth::Warning,
            message: message.into(),
            details: HashMap::new(),
            checked_at: Instant::now(),
        }
    }

    /// 创建严重状态
    pub fn critical(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            health: ComponentHealth::Critical,
            message: message.into(),
            details: HashMap::new(),
            checked_at: Instant::now(),
        }
    }

    /// 创建未知状态
    pub fn unknown(name: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            health: ComponentHealth::Unknown,
            message: message.into(),
            details: HashMap::new(),
            checked_at: Instant::now(),
        }
    }

    /// 添加详细信息
    pub fn with_detail(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.details.insert(key.into(), value.into());
        self
    }

    /// 添加多个详细信息
    pub fn with_details(mut self, details: HashMap<String, String>) -> Self {
        self.details.extend(details);
        self
    }
}

// ============================================================================
// 健康检查报告
// ============================================================================

/// 健康检查报告
///
/// 包含所有组件的健康状态、整体评估和诊断建议。
#[derive(Debug, Clone)]
pub struct HealthReport {
    /// 整体健康状态
    pub overall: OverallHealth,
    /// 各组件状态
    pub components: Vec<ComponentStatus>,
    /// 诊断建议
    pub recommendations: Vec<String>,
    /// 检查时间
    pub checked_at: Instant,
    /// 检查耗时
    pub check_duration: Duration,
}

impl HealthReport {
    /// 创建新的健康报告
    pub fn new(
        overall: OverallHealth,
        components: Vec<ComponentStatus>,
        recommendations: Vec<String>,
        check_duration: Duration,
    ) -> Self {
        Self {
            overall,
            components,
            recommendations,
            checked_at: Instant::now(),
            check_duration,
        }
    }

    /// 获取健康组件数量
    pub fn healthy_count(&self) -> usize {
        self.components
            .iter()
            .filter(|c| c.health.is_healthy())
            .count()
    }

    /// 获取有问题的组件数量
    pub fn issue_count(&self) -> usize {
        self.components
            .iter()
            .filter(|c| c.health.has_issue())
            .count()
    }

    /// 获取严重问题的组件数量
    pub fn critical_count(&self) -> usize {
        self.components
            .iter()
            .filter(|c| matches!(c.health, ComponentHealth::Critical))
            .count()
    }

    /// 获取摘要信息
    pub fn summary(&self) -> String {
        format!(
            "Health: {} ({} healthy, {} issues, {} critical) - {} recommendations",
            self.overall,
            self.healthy_count(),
            self.issue_count(),
            self.critical_count(),
            self.recommendations.len()
        )
    }

    /// 获取按组件名称索引的状态
    pub fn get_component(&self, name: &str) -> Option<&ComponentStatus> {
        self.components.iter().find(|c| c.name == name)
    }
}

impl Default for HealthReport {
    fn default() -> Self {
        Self {
            overall: OverallHealth::Healthy,
            components: Vec::new(),
            recommendations: Vec::new(),
            checked_at: Instant::now(),
            check_duration: Duration::ZERO,
        }
    }
}

// ============================================================================
// 健康检查器
// ============================================================================

/// 健康检查器
///
/// 执行组件健康检查，生成健康报告和诊断建议。
///
/// # 检查项目
///
/// - **Appender 状态**: 检查所有 Appender 的健康状态
/// - **队列状态**: 检查消息队列的填充率
/// - **错误率**: 检查日志写入的错误率
/// - **延迟**: 检查日志写入的延迟
/// - **磁盘空间**: 检查磁盘可用空间
///
/// # Requirements
///
/// - F055: 健康检查
pub struct HealthChecker {
    /// 配置
    config: HealthCheckConfig,
    /// 指标收集器
    metrics: Option<Arc<MetricsCollector>>,
    /// 磁盘监控器
    disk_monitor: Option<Arc<DiskMonitor>>,
    /// Appender 健康检查回调
    appender_checks: Vec<Box<dyn Fn() -> (String, AppenderHealthStatus) + Send + Sync>>,
    /// 上次检查报告
    last_report: RwLock<Option<HealthReport>>,
}

impl HealthChecker {
    /// 创建新的健康检查器
    pub fn new(config: HealthCheckConfig) -> Self {
        Self {
            config,
            metrics: None,
            disk_monitor: None,
            appender_checks: Vec::new(),
            last_report: RwLock::new(None),
        }
    }

    /// 使用默认配置创建
    pub fn with_defaults() -> Self {
        Self::new(HealthCheckConfig::default())
    }

    /// 设置指标收集器
    pub fn with_metrics(mut self, metrics: Arc<MetricsCollector>) -> Self {
        self.metrics = Some(metrics);
        self
    }

    /// 设置磁盘监控器
    pub fn with_disk_monitor(mut self, monitor: Arc<DiskMonitor>) -> Self {
        self.disk_monitor = Some(monitor);
        self
    }

    /// 添加 Appender 健康检查
    pub fn add_appender_check<F>(mut self, check: F) -> Self
    where
        F: Fn() -> (String, AppenderHealthStatus) + Send + Sync + 'static,
    {
        self.appender_checks.push(Box::new(check));
        self
    }

    /// 获取配置
    pub fn config(&self) -> &HealthCheckConfig {
        &self.config
    }

    /// 执行健康检查
    ///
    /// 检查所有组件的健康状态，生成健康报告。
    pub fn check(&self) -> HealthReport {
        let start = Instant::now();
        let mut components = Vec::new();
        let mut recommendations = Vec::new();

        // 检查 Appender 状态
        self.check_appenders(&mut components, &mut recommendations);

        // 检查指标（队列、错误率、延迟）
        self.check_metrics(&mut components, &mut recommendations);

        // 检查磁盘空间
        self.check_disk(&mut components, &mut recommendations);

        // 计算整体健康状态
        let overall = self.calculate_overall_health(&components);

        let check_duration = start.elapsed();

        HealthReport::new(overall, components, recommendations, check_duration)
    }

    /// 异步执行健康检查并缓存结果
    pub async fn check_async(&self) -> HealthReport {
        let report = self.check();

        // 缓存报告
        {
            let mut last_report = self.last_report.write().await;
            *last_report = Some(report.clone());
        }

        report
    }

    /// 获取上次检查报告
    pub async fn last_report(&self) -> Option<HealthReport> {
        let last_report = self.last_report.read().await;
        last_report.clone()
    }

    /// 检查 Appender 状态
    fn check_appenders(
        &self,
        components: &mut Vec<ComponentStatus>,
        recommendations: &mut Vec<String>,
    ) {
        for check in &self.appender_checks {
            let (name, status) = check();
            let component = match status {
                AppenderHealthStatus::Healthy => ComponentStatus::healthy(&name),
                AppenderHealthStatus::Degraded => {
                    recommendations.push(format!(
                        "Appender '{}' is degraded. Check configuration and resources.",
                        name
                    ));
                    ComponentStatus::warning(&name, "Appender is degraded")
                }
                AppenderHealthStatus::Unhealthy => {
                    recommendations.push(format!(
                        "Appender '{}' is unhealthy. Immediate attention required.",
                        name
                    ));
                    ComponentStatus::critical(&name, "Appender is unhealthy")
                }
            };
            components.push(component);
        }
    }

    /// 检查指标（队列、错误率、延迟）
    fn check_metrics(
        &self,
        components: &mut Vec<ComponentStatus>,
        recommendations: &mut Vec<String>,
    ) {
        let Some(metrics) = &self.metrics else {
            components.push(ComponentStatus::unknown(
                "metrics",
                "Metrics collector not configured",
            ));
            return;
        };

        let snapshot = metrics.snapshot();

        // 检查队列填充率
        let queue_status = self.check_queue_fill(snapshot.queue.fill_ratio, recommendations);
        let queue_component = queue_status
            .with_detail("current_length", snapshot.queue.current_length.to_string())
            .with_detail("capacity", snapshot.queue.capacity.to_string())
            .with_detail(
                "fill_ratio",
                format!("{:.2}%", snapshot.queue.fill_ratio * 100.0),
            )
            .with_detail("max_length", snapshot.queue.max_length.to_string());
        components.push(queue_component);

        // 检查错误率
        let error_status = self.check_error_rate(snapshot.errors.error_rate, recommendations);
        let error_component = error_status
            .with_detail(
                "total_operations",
                snapshot.errors.total_operations.to_string(),
            )
            .with_detail("failure_count", snapshot.errors.failure_count.to_string())
            .with_detail(
                "error_rate",
                format!("{:.4}%", snapshot.errors.error_rate * 100.0),
            )
            .with_detail("retry_count", snapshot.errors.retry_count.to_string())
            .with_detail("dropped_count", snapshot.errors.dropped_count.to_string());
        components.push(error_component);

        // 检查延迟
        let latency_status = self.check_latency(snapshot.latency.p99_latency_us, recommendations);
        let latency_component = latency_status
            .with_detail(
                "avg_latency_us",
                format!("{:.2}", snapshot.latency.avg_latency_us),
            )
            .with_detail(
                "p50_latency_us",
                snapshot.latency.p50_latency_us.to_string(),
            )
            .with_detail(
                "p90_latency_us",
                snapshot.latency.p90_latency_us.to_string(),
            )
            .with_detail(
                "p95_latency_us",
                snapshot.latency.p95_latency_us.to_string(),
            )
            .with_detail(
                "p99_latency_us",
                snapshot.latency.p99_latency_us.to_string(),
            )
            .with_detail(
                "max_latency_us",
                snapshot.latency.max_latency_us.to_string(),
            );
        components.push(latency_component);

        // 添加写入速度信息（仅作为信息，不影响健康状态）
        let write_rate_component = ComponentStatus::healthy("write_rate")
            .with_detail("total_events", snapshot.write_rate.total_events.to_string())
            .with_detail("total_bytes", snapshot.write_rate.total_bytes.to_string())
            .with_detail(
                "events_per_second",
                format!("{:.2}", snapshot.write_rate.events_per_second),
            )
            .with_detail(
                "bytes_per_second",
                format!("{:.2}", snapshot.write_rate.bytes_per_second),
            );
        components.push(write_rate_component);
    }

    /// 检查队列填充率
    fn check_queue_fill(
        &self,
        fill_ratio: f64,
        recommendations: &mut Vec<String>,
    ) -> ComponentStatus {
        if fill_ratio >= self.config.queue_fill_critical_threshold {
            recommendations.push(
                "Queue is nearly full. Consider increasing queue capacity or reducing log volume."
                    .to_string(),
            );
            recommendations
                .push("Check if Appenders are keeping up with log throughput.".to_string());
            ComponentStatus::critical(
                "queue",
                format!("Queue fill ratio is critical: {:.1}%", fill_ratio * 100.0),
            )
        } else if fill_ratio >= self.config.queue_fill_warning_threshold {
            recommendations.push(
                "Queue fill ratio is elevated. Monitor for potential backpressure.".to_string(),
            );
            ComponentStatus::warning(
                "queue",
                format!("Queue fill ratio is elevated: {:.1}%", fill_ratio * 100.0),
            )
        } else {
            ComponentStatus::healthy("queue")
        }
    }

    /// 检查错误率
    fn check_error_rate(
        &self,
        error_rate: f64,
        recommendations: &mut Vec<String>,
    ) -> ComponentStatus {
        if error_rate >= self.config.error_rate_critical_threshold {
            recommendations.push(
                "High error rate detected. Check Appender configurations and connectivity."
                    .to_string(),
            );
            recommendations.push("Review error logs for specific failure reasons.".to_string());
            ComponentStatus::critical(
                "error_rate",
                format!("Error rate is critical: {:.2}%", error_rate * 100.0),
            )
        } else if error_rate >= self.config.error_rate_warning_threshold {
            recommendations.push("Elevated error rate. Monitor for potential issues.".to_string());
            ComponentStatus::warning(
                "error_rate",
                format!("Error rate is elevated: {:.2}%", error_rate * 100.0),
            )
        } else {
            ComponentStatus::healthy("error_rate")
        }
    }

    /// 检查延迟
    fn check_latency(
        &self,
        p99_latency_us: u64,
        recommendations: &mut Vec<String>,
    ) -> ComponentStatus {
        let p99_latency_ms = p99_latency_us / 1000;

        if p99_latency_ms >= self.config.latency_critical_threshold_ms {
            recommendations.push(
                "High latency detected. Check I/O performance and system resources.".to_string(),
            );
            recommendations
                .push("Consider enabling async logging or increasing batch size.".to_string());
            ComponentStatus::critical(
                "latency",
                format!("P99 latency is critical: {}ms", p99_latency_ms),
            )
        } else if p99_latency_ms >= self.config.latency_warning_threshold_ms {
            recommendations.push(
                "Elevated latency. Monitor for potential performance degradation.".to_string(),
            );
            ComponentStatus::warning(
                "latency",
                format!("P99 latency is elevated: {}ms", p99_latency_ms),
            )
        } else {
            ComponentStatus::healthy("latency")
        }
    }

    /// 检查磁盘空间
    fn check_disk(&self, components: &mut Vec<ComponentStatus>, recommendations: &mut Vec<String>) {
        let Some(disk_monitor) = &self.disk_monitor else {
            components.push(ComponentStatus::unknown(
                "disk",
                "Disk monitor not configured",
            ));
            return;
        };

        match disk_monitor.check_space() {
            Ok(status) => {
                let component = match status.level {
                    DiskSpaceLevel::Normal => ComponentStatus::healthy("disk"),
                    DiskSpaceLevel::Warning => {
                        recommendations.push(
                            "Disk space is low. Consider cleaning up old log files.".to_string(),
                        );
                        ComponentStatus::warning(
                            "disk",
                            format!(
                                "Disk space warning: {:.1}% available",
                                status.info.available_percent
                            ),
                        )
                    }
                    DiskSpaceLevel::Critical => {
                        recommendations.push(
                            "Disk space is critically low. Immediate cleanup required.".to_string(),
                        );
                        recommendations.push(
                            "Consider increasing disk space or reducing log retention.".to_string(),
                        );
                        ComponentStatus::critical(
                            "disk",
                            format!(
                                "Disk space critical: {:.1}% available",
                                status.info.available_percent
                            ),
                        )
                    }
                    DiskSpaceLevel::Emergency => {
                        recommendations.push(
                            "Disk space emergency! Logging may fail. Free up space immediately."
                                .to_string(),
                        );
                        ComponentStatus::critical(
                            "disk",
                            format!(
                                "Disk space emergency: {:.1}% available",
                                status.info.available_percent
                            ),
                        )
                    }
                };

                let component = component
                    .with_detail(
                        "available_bytes",
                        crate::monitor::disk::DiskSpaceInfo::format_bytes(
                            status.info.available_bytes,
                        ),
                    )
                    .with_detail(
                        "total_bytes",
                        crate::monitor::disk::DiskSpaceInfo::format_bytes(status.info.total_bytes),
                    )
                    .with_detail(
                        "available_percent",
                        format!("{:.1}%", status.info.available_percent),
                    )
                    .with_detail("used_percent", format!("{:.1}%", status.info.used_percent));

                components.push(component);
            }
            Err(e) => {
                recommendations.push(format!(
                    "Unable to check disk space: {}. Verify path exists and is accessible.",
                    e
                ));
                components.push(ComponentStatus::unknown(
                    "disk",
                    format!("Failed to check disk space: {}", e),
                ));
            }
        }
    }

    /// 计算整体健康状态
    fn calculate_overall_health(&self, components: &[ComponentStatus]) -> OverallHealth {
        let mut has_critical = false;
        let mut has_warning = false;

        for component in components {
            match component.health {
                ComponentHealth::Critical => has_critical = true,
                ComponentHealth::Warning => has_warning = true,
                ComponentHealth::Healthy | ComponentHealth::Unknown => {}
            }
        }

        if has_critical {
            OverallHealth::Unhealthy
        } else if has_warning {
            OverallHealth::Degraded
        } else {
            OverallHealth::Healthy
        }
    }
}

impl Default for HealthChecker {
    fn default() -> Self {
        Self::with_defaults()
    }
}

// ============================================================================
// 全局健康检查器
// ============================================================================

/// 全局健康检查器
static GLOBAL_HEALTH_CHECKER: std::sync::OnceLock<Arc<HealthChecker>> = std::sync::OnceLock::new();

/// 初始化全局健康检查器
pub fn init_global_health_checker(checker: HealthChecker) -> &'static Arc<HealthChecker> {
    GLOBAL_HEALTH_CHECKER.get_or_init(|| Arc::new(checker))
}

/// 获取全局健康检查器
pub fn global_health_checker() -> Option<&'static Arc<HealthChecker>> {
    GLOBAL_HEALTH_CHECKER.get()
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_health_check_config_default() {
        let config = HealthCheckConfig::default();
        assert_eq!(config.error_rate_warning_threshold, 0.01);
        assert_eq!(config.error_rate_critical_threshold, 0.05);
        assert_eq!(config.queue_fill_warning_threshold, 0.7);
        assert_eq!(config.queue_fill_critical_threshold, 0.9);
        assert_eq!(config.latency_warning_threshold_ms, 100);
        assert_eq!(config.latency_critical_threshold_ms, 500);
    }

    #[test]
    fn test_health_check_config_builder() {
        let config = HealthCheckConfig::new()
            .with_error_rate_warning(0.02)
            .with_error_rate_critical(0.10)
            .with_queue_fill_warning(0.6)
            .with_queue_fill_critical(0.8)
            .with_latency_warning(200)
            .with_latency_critical(1000);

        assert_eq!(config.error_rate_warning_threshold, 0.02);
        assert_eq!(config.error_rate_critical_threshold, 0.10);
        assert_eq!(config.queue_fill_warning_threshold, 0.6);
        assert_eq!(config.queue_fill_critical_threshold, 0.8);
        assert_eq!(config.latency_warning_threshold_ms, 200);
        assert_eq!(config.latency_critical_threshold_ms, 1000);
    }

    #[test]
    fn test_overall_health_ordering() {
        assert!(OverallHealth::Healthy < OverallHealth::Degraded);
        assert!(OverallHealth::Degraded < OverallHealth::Unhealthy);
    }

    #[test]
    fn test_overall_health_is_healthy() {
        assert!(OverallHealth::Healthy.is_healthy());
        assert!(!OverallHealth::Degraded.is_healthy());
        assert!(!OverallHealth::Unhealthy.is_healthy());
    }

    #[test]
    fn test_overall_health_is_available() {
        assert!(OverallHealth::Healthy.is_available());
        assert!(OverallHealth::Degraded.is_available());
        assert!(!OverallHealth::Unhealthy.is_available());
    }

    #[test]
    fn test_component_health_is_healthy() {
        assert!(ComponentHealth::Healthy.is_healthy());
        assert!(!ComponentHealth::Warning.is_healthy());
        assert!(!ComponentHealth::Critical.is_healthy());
        assert!(!ComponentHealth::Unknown.is_healthy());
    }

    #[test]
    fn test_component_health_has_issue() {
        assert!(!ComponentHealth::Healthy.has_issue());
        assert!(ComponentHealth::Warning.has_issue());
        assert!(ComponentHealth::Critical.has_issue());
        assert!(!ComponentHealth::Unknown.has_issue());
    }

    #[test]
    fn test_component_status_healthy() {
        let status = ComponentStatus::healthy("test");
        assert_eq!(status.name, "test");
        assert_eq!(status.health, ComponentHealth::Healthy);
    }

    #[test]
    fn test_component_status_warning() {
        let status = ComponentStatus::warning("test", "warning message");
        assert_eq!(status.name, "test");
        assert_eq!(status.health, ComponentHealth::Warning);
        assert_eq!(status.message, "warning message");
    }

    #[test]
    fn test_component_status_critical() {
        let status = ComponentStatus::critical("test", "critical message");
        assert_eq!(status.name, "test");
        assert_eq!(status.health, ComponentHealth::Critical);
        assert_eq!(status.message, "critical message");
    }

    #[test]
    fn test_component_status_with_detail() {
        let status = ComponentStatus::healthy("test")
            .with_detail("key1", "value1")
            .with_detail("key2", "value2");

        assert_eq!(status.details.get("key1"), Some(&"value1".to_string()));
        assert_eq!(status.details.get("key2"), Some(&"value2".to_string()));
    }

    #[test]
    fn test_health_report_counts() {
        let components = vec![
            ComponentStatus::healthy("comp1"),
            ComponentStatus::warning("comp2", "warning"),
            ComponentStatus::critical("comp3", "critical"),
            ComponentStatus::healthy("comp4"),
        ];

        let report = HealthReport::new(
            OverallHealth::Unhealthy,
            components,
            vec![],
            Duration::from_millis(10),
        );

        assert_eq!(report.healthy_count(), 2);
        assert_eq!(report.issue_count(), 2);
        assert_eq!(report.critical_count(), 1);
    }

    #[test]
    fn test_health_report_get_component() {
        let components = vec![
            ComponentStatus::healthy("comp1"),
            ComponentStatus::warning("comp2", "warning"),
        ];

        let report = HealthReport::new(
            OverallHealth::Degraded,
            components,
            vec![],
            Duration::from_millis(10),
        );

        assert!(report.get_component("comp1").is_some());
        assert!(report.get_component("comp2").is_some());
        assert!(report.get_component("comp3").is_none());
    }

    #[test]
    fn test_health_checker_basic() {
        let checker = HealthChecker::with_defaults();
        let report = checker.check();

        // 没有配置任何组件，应该是健康的
        assert_eq!(report.overall, OverallHealth::Healthy);
    }

    #[test]
    fn test_health_checker_with_metrics() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        let checker = HealthChecker::with_defaults().with_metrics(metrics);

        let report = checker.check();

        // 应该有指标相关的组件
        assert!(report.get_component("queue").is_some());
        assert!(report.get_component("error_rate").is_some());
        assert!(report.get_component("latency").is_some());
        assert!(report.get_component("write_rate").is_some());
    }

    #[test]
    fn test_health_checker_with_appender_check() {
        let checker = HealthChecker::with_defaults()
            .add_appender_check(|| ("test_appender".to_string(), AppenderHealthStatus::Healthy));

        let report = checker.check();

        let appender_status = report.get_component("test_appender");
        assert!(appender_status.is_some());
        assert_eq!(appender_status.unwrap().health, ComponentHealth::Healthy);
    }

    #[test]
    fn test_health_checker_unhealthy_appender() {
        let checker = HealthChecker::with_defaults()
            .add_appender_check(|| ("bad_appender".to_string(), AppenderHealthStatus::Unhealthy));

        let report = checker.check();

        assert_eq!(report.overall, OverallHealth::Unhealthy);
        assert!(!report.recommendations.is_empty());
    }

    #[test]
    fn test_health_checker_degraded_appender() {
        let checker = HealthChecker::with_defaults()
            .add_appender_check(|| ("slow_appender".to_string(), AppenderHealthStatus::Degraded));

        let report = checker.check();

        assert_eq!(report.overall, OverallHealth::Degraded);
        assert!(!report.recommendations.is_empty());
    }

    #[test]
    fn test_health_checker_queue_warning() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        metrics.set_queue_capacity(100);
        // 模拟 75% 填充率
        for _ in 0..75 {
            metrics.update_queue_length(75);
        }

        let config = HealthCheckConfig::new()
            .with_queue_fill_warning(0.7)
            .with_queue_fill_critical(0.9);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let queue_status = report.get_component("queue").unwrap();
        assert_eq!(queue_status.health, ComponentHealth::Warning);
    }

    #[test]
    fn test_health_checker_queue_critical() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        metrics.set_queue_capacity(100);
        // 模拟 95% 填充率
        metrics.update_queue_length(95);

        let config = HealthCheckConfig::new()
            .with_queue_fill_warning(0.7)
            .with_queue_fill_critical(0.9);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let queue_status = report.get_component("queue").unwrap();
        assert_eq!(queue_status.health, ComponentHealth::Critical);
    }

    #[test]
    fn test_health_checker_error_rate_warning() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        // 模拟 2% 错误率
        for _ in 0..98 {
            metrics.record_success();
        }
        for _ in 0..2 {
            metrics.record_failure();
        }

        let config = HealthCheckConfig::new()
            .with_error_rate_warning(0.01)
            .with_error_rate_critical(0.05);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let error_status = report.get_component("error_rate").unwrap();
        assert_eq!(error_status.health, ComponentHealth::Warning);
    }

    #[test]
    fn test_health_checker_error_rate_critical() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        // 模拟 10% 错误率
        for _ in 0..90 {
            metrics.record_success();
        }
        for _ in 0..10 {
            metrics.record_failure();
        }

        let config = HealthCheckConfig::new()
            .with_error_rate_warning(0.01)
            .with_error_rate_critical(0.05);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let error_status = report.get_component("error_rate").unwrap();
        assert_eq!(error_status.health, ComponentHealth::Critical);
    }

    #[test]
    fn test_health_checker_latency_warning() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        // 模拟多个延迟样本，确保 P99 落在警告范围内
        // 延迟桶边界: 50-100ms 桶的上边界是 100,000us (100ms)
        // 我们需要 P99 在 100ms-500ms 之间
        // 使用 60ms 延迟，落入 50-100ms 桶，P99 返回 100,000us = 100ms
        for _ in 0..100 {
            metrics.record_latency_us(60_000); // 60ms -> 落入 50-100ms 桶
        }

        // 设置阈值：警告 50ms，严重 200ms
        // P99 = 100ms，在 50-200ms 之间，应该是 Warning
        let config = HealthCheckConfig::new()
            .with_latency_warning(50)
            .with_latency_critical(200);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let latency_status = report.get_component("latency").unwrap();
        assert_eq!(latency_status.health, ComponentHealth::Warning);
    }

    #[test]
    fn test_health_checker_latency_critical() {
        let metrics = Arc::new(MetricsCollector::with_defaults());
        // 模拟 600ms 延迟
        metrics.record_latency_us(600_000);

        let config = HealthCheckConfig::new()
            .with_latency_warning(100)
            .with_latency_critical(500);

        let checker = HealthChecker::new(config).with_metrics(metrics);
        let report = checker.check();

        let latency_status = report.get_component("latency").unwrap();
        assert_eq!(latency_status.health, ComponentHealth::Critical);
    }

    #[test]
    fn test_calculate_overall_health() {
        let checker = HealthChecker::with_defaults();

        // 全部健康
        let components = vec![ComponentStatus::healthy("a"), ComponentStatus::healthy("b")];
        assert_eq!(
            checker.calculate_overall_health(&components),
            OverallHealth::Healthy
        );

        // 有警告
        let components = vec![
            ComponentStatus::healthy("a"),
            ComponentStatus::warning("b", "warning"),
        ];
        assert_eq!(
            checker.calculate_overall_health(&components),
            OverallHealth::Degraded
        );

        // 有严重问题
        let components = vec![
            ComponentStatus::healthy("a"),
            ComponentStatus::critical("b", "critical"),
        ];
        assert_eq!(
            checker.calculate_overall_health(&components),
            OverallHealth::Unhealthy
        );

        // 混合情况（严重优先）
        let components = vec![
            ComponentStatus::warning("a", "warning"),
            ComponentStatus::critical("b", "critical"),
        ];
        assert_eq!(
            checker.calculate_overall_health(&components),
            OverallHealth::Unhealthy
        );
    }

    #[test]
    fn test_health_report_summary() {
        let components = vec![
            ComponentStatus::healthy("comp1"),
            ComponentStatus::warning("comp2", "warning"),
        ];
        let recommendations = vec!["Fix comp2".to_string()];

        let report = HealthReport::new(
            OverallHealth::Degraded,
            components,
            recommendations,
            Duration::from_millis(10),
        );

        let summary = report.summary();
        assert!(summary.contains("degraded"));
        assert!(summary.contains("1 healthy"));
        assert!(summary.contains("1 issues"));
        assert!(summary.contains("1 recommendations"));
    }

    #[tokio::test]
    async fn test_health_checker_async() {
        let checker = HealthChecker::with_defaults();

        let report = checker.check_async().await;
        assert_eq!(report.overall, OverallHealth::Healthy);

        // 检查缓存
        let cached = checker.last_report().await;
        assert!(cached.is_some());
    }
}
