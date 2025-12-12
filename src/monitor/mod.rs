//! 监控模块
//!
//! 实现性能监控、磁盘空间监控和健康检查。
//!
//! # 模块结构
//!
//! - `metrics`: 性能指标收集（写入速度、队列长度、延迟统计、错误率统计）
//! - `disk`: 磁盘空间监控（实时监控、阈值预警、自动清理）
//! - `health`: 健康检查（组件状态检查、整体健康评估、问题诊断建议）
//!
//! # 示例
//!
//! ```rust
//! use log4r::monitor::metrics::{MetricsCollector, MetricsConfig};
//!
//! // 创建指标收集器
//! let collector = MetricsCollector::new(MetricsConfig::default());
//!
//! // 记录写入事件
//! collector.record_write(1024);
//!
//! // 记录延迟
//! collector.record_latency_us(500);
//!
//! // 获取快照
//! let snapshot = collector.snapshot();
//! println!("写入速度: {} events/s", snapshot.write_rate.events_per_second);
//! println!("错误率: {:.2}%", snapshot.errors.error_rate * 100.0);
//! ```
//!
//! # 磁盘监控示例
//!
//! ```rust,no_run
//! use log4r::monitor::disk::{DiskMonitor, DiskMonitorConfig, DiskSpaceLevel};
//! use std::path::PathBuf;
//!
//! // 创建磁盘监控器
//! let config = DiskMonitorConfig::default();
//! let monitor = DiskMonitor::new(config, PathBuf::from("./logs"));
//!
//! // 检查磁盘空间
//! let status = monitor.check_space().unwrap();
//! match status.level {
//!     DiskSpaceLevel::Normal => println!("磁盘空间正常"),
//!     DiskSpaceLevel::Warning => println!("磁盘空间警告"),
//!     DiskSpaceLevel::Critical => println!("磁盘空间严重不足"),
//!     DiskSpaceLevel::Emergency => println!("磁盘空间紧急"),
//! }
//! ```
//!
//! # 健康检查示例
//!
//! ```rust
//! use log4r::monitor::health::{HealthChecker, HealthCheckConfig, OverallHealth};
//! use log4r::monitor::metrics::MetricsCollector;
//! use std::sync::Arc;
//!
//! // 创建健康检查器
//! let metrics = Arc::new(MetricsCollector::with_defaults());
//! let checker = HealthChecker::new(HealthCheckConfig::default())
//!     .with_metrics(metrics);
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
//! - F027: 磁盘空间管理
//! - F041: 性能监控
//! - F042: 磁盘空间监控
//! - F055: 健康检查

pub mod disk;
pub mod health;
pub mod metrics;

// 重新导出常用类型
pub use disk::{
    global_disk_monitor, init_global_disk_monitor, CleanupResult, DiskMonitor, DiskMonitorConfig,
    DiskMonitorError, DiskSpaceInfo, DiskSpaceLevel, DiskSpaceStatus,
};
pub use health::{
    global_health_checker, init_global_health_checker, ComponentHealth, ComponentStatus,
    HealthCheckConfig, HealthChecker, HealthReport, OverallHealth,
};
pub use metrics::{
    global_metrics, init_global_metrics, ErrorStats, ErrorStatsSnapshot, LatencyStats,
    LatencyStatsSnapshot, MetricsCollector, MetricsConfig, MetricsSnapshot, QueueStats,
    QueueStatsSnapshot, WriteRateSnapshot, WriteRateStats,
};
