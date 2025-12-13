//! 磁盘空间监控模块
//!
//! 实现磁盘空间实时监控、阈值预警和自动清理策略。
//!
//! # 功能特性
//!
//! - **实时空间监控**: 监控指定路径的磁盘可用空间
//! - **阈值预警**: 当磁盘空间低于阈值时生成警告
//! - **自动清理策略**: 空间不足时自动清理旧日志文件
//!
//! # 示例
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
//! if let Ok(status) = monitor.check_space() {
//!     match status.level {
//!         DiskSpaceLevel::Normal => println!("磁盘空间正常"),
//!         DiskSpaceLevel::Warning => println!("磁盘空间警告"),
//!         DiskSpaceLevel::Critical => println!("磁盘空间严重不足"),
//!         DiskSpaceLevel::Emergency => println!("磁盘空间紧急"),
//!     }
//! }
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F027: 磁盘空间管理
//! - F042: 磁盘空间监控

use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime};
use tokio::sync::RwLock;

// ============================================================================
// 配置
// ============================================================================

/// 默认警告阈值（10%）
const DEFAULT_WARNING_THRESHOLD_PERCENT: f64 = 10.0;

/// 默认严重阈值（5%）
const DEFAULT_CRITICAL_THRESHOLD_PERCENT: f64 = 5.0;

/// 默认紧急阈值（1%）
const DEFAULT_EMERGENCY_THRESHOLD_PERCENT: f64 = 1.0;

/// 默认检查间隔（秒）
const DEFAULT_CHECK_INTERVAL_SECS: u64 = 60;

/// 默认最小保留空间（100MB）
const DEFAULT_MIN_FREE_BYTES: u64 = 100 * 1024 * 1024;

/// 磁盘监控配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiskMonitorConfig {
    /// 警告阈值（百分比，0-100）
    #[serde(default = "default_warning_threshold")]
    pub warning_threshold_percent: f64,

    /// 严重阈值（百分比，0-100）
    #[serde(default = "default_critical_threshold")]
    pub critical_threshold_percent: f64,

    /// 紧急阈值（百分比，0-100）
    #[serde(default = "default_emergency_threshold")]
    pub emergency_threshold_percent: f64,

    /// 最小保留空间（字节）
    #[serde(default = "default_min_free_bytes")]
    pub min_free_bytes: u64,

    /// 检查间隔（秒）
    #[serde(default = "default_check_interval")]
    pub check_interval_secs: u64,

    /// 是否启用自动清理
    #[serde(default = "default_auto_cleanup_enabled")]
    pub auto_cleanup_enabled: bool,

    /// 清理时保留的最小天数
    #[serde(default = "default_cleanup_min_age_days")]
    pub cleanup_min_age_days: u32,

    /// 清理文件扩展名过滤
    #[serde(default = "default_cleanup_extensions")]
    pub cleanup_extensions: Vec<String>,
}

fn default_warning_threshold() -> f64 {
    DEFAULT_WARNING_THRESHOLD_PERCENT
}

fn default_critical_threshold() -> f64 {
    DEFAULT_CRITICAL_THRESHOLD_PERCENT
}

fn default_emergency_threshold() -> f64 {
    DEFAULT_EMERGENCY_THRESHOLD_PERCENT
}

fn default_min_free_bytes() -> u64 {
    DEFAULT_MIN_FREE_BYTES
}

fn default_check_interval() -> u64 {
    DEFAULT_CHECK_INTERVAL_SECS
}

fn default_auto_cleanup_enabled() -> bool {
    true
}

fn default_cleanup_min_age_days() -> u32 {
    30 // 最小保留 30 天
}

fn default_cleanup_extensions() -> Vec<String> {
    vec!["log".to_string(), "gz".to_string(), "zst".to_string()]
}

impl Default for DiskMonitorConfig {
    fn default() -> Self {
        Self {
            warning_threshold_percent: DEFAULT_WARNING_THRESHOLD_PERCENT,
            critical_threshold_percent: DEFAULT_CRITICAL_THRESHOLD_PERCENT,
            emergency_threshold_percent: DEFAULT_EMERGENCY_THRESHOLD_PERCENT,
            min_free_bytes: DEFAULT_MIN_FREE_BYTES,
            check_interval_secs: DEFAULT_CHECK_INTERVAL_SECS,
            auto_cleanup_enabled: true,
            cleanup_min_age_days: 30,
            cleanup_extensions: default_cleanup_extensions(),
        }
    }
}

impl DiskMonitorConfig {
    /// 创建新的配置
    pub fn new() -> Self {
        Self::default()
    }

    /// 设置警告阈值
    pub fn with_warning_threshold(mut self, percent: f64) -> Self {
        self.warning_threshold_percent = percent.clamp(0.0, 100.0);
        self
    }

    /// 设置严重阈值
    pub fn with_critical_threshold(mut self, percent: f64) -> Self {
        self.critical_threshold_percent = percent.clamp(0.0, 100.0);
        self
    }

    /// 设置紧急阈值
    pub fn with_emergency_threshold(mut self, percent: f64) -> Self {
        self.emergency_threshold_percent = percent.clamp(0.0, 100.0);
        self
    }

    /// 设置最小保留空间
    pub fn with_min_free_bytes(mut self, bytes: u64) -> Self {
        self.min_free_bytes = bytes;
        self
    }

    /// 设置检查间隔
    pub fn with_check_interval(mut self, secs: u64) -> Self {
        self.check_interval_secs = secs;
        self
    }

    /// 设置是否启用自动清理
    pub fn with_auto_cleanup(mut self, enabled: bool) -> Self {
        self.auto_cleanup_enabled = enabled;
        self
    }

    /// 验证配置
    pub fn validate(&self) -> Result<(), DiskMonitorError> {
        // 验证阈值顺序
        if self.warning_threshold_percent < self.critical_threshold_percent {
            return Err(DiskMonitorError::InvalidConfig(
                "Warning threshold must be >= critical threshold".to_string(),
            ));
        }
        if self.critical_threshold_percent < self.emergency_threshold_percent {
            return Err(DiskMonitorError::InvalidConfig(
                "Critical threshold must be >= emergency threshold".to_string(),
            ));
        }
        Ok(())
    }
}

// ============================================================================
// 错误类型
// ============================================================================

/// 磁盘监控错误
#[derive(Debug, thiserror::Error)]
pub enum DiskMonitorError {
    /// I/O 错误
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    /// 无效配置
    #[error("Invalid configuration: {0}")]
    InvalidConfig(String),

    /// 路径不存在
    #[error("Path does not exist: {0}")]
    PathNotFound(PathBuf),

    /// 无法获取磁盘信息
    #[error("Failed to get disk info: {0}")]
    DiskInfoError(String),

    /// 清理失败
    #[error("Cleanup failed: {0}")]
    CleanupFailed(String),
}

// ============================================================================
// 磁盘空间级别
// ============================================================================

/// 磁盘空间级别
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DiskSpaceLevel {
    /// 正常
    Normal,
    /// 警告（低于警告阈值）
    Warning,
    /// 严重（低于严重阈值）
    Critical,
    /// 紧急（低于紧急阈值）
    Emergency,
}

impl DiskSpaceLevel {
    /// 是否需要采取行动
    pub fn requires_action(&self) -> bool {
        matches!(self, DiskSpaceLevel::Critical | DiskSpaceLevel::Emergency)
    }

    /// 是否需要告警
    pub fn requires_alert(&self) -> bool {
        !matches!(self, DiskSpaceLevel::Normal)
    }

    /// 获取级别描述
    pub fn description(&self) -> &'static str {
        match self {
            DiskSpaceLevel::Normal => "Disk space is normal",
            DiskSpaceLevel::Warning => "Disk space is low",
            DiskSpaceLevel::Critical => "Disk space is critically low",
            DiskSpaceLevel::Emergency => "Disk space is at emergency level",
        }
    }
}

impl std::fmt::Display for DiskSpaceLevel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiskSpaceLevel::Normal => write!(f, "NORMAL"),
            DiskSpaceLevel::Warning => write!(f, "WARNING"),
            DiskSpaceLevel::Critical => write!(f, "CRITICAL"),
            DiskSpaceLevel::Emergency => write!(f, "EMERGENCY"),
        }
    }
}

// ============================================================================
// 磁盘空间信息
// ============================================================================

/// 磁盘空间信息
#[derive(Debug, Clone, Copy)]
pub struct DiskSpaceInfo {
    /// 总空间（字节）
    pub total_bytes: u64,
    /// 可用空间（字节）
    pub available_bytes: u64,
    /// 已用空间（字节）
    pub used_bytes: u64,
    /// 可用百分比
    pub available_percent: f64,
    /// 已用百分比
    pub used_percent: f64,
}

impl DiskSpaceInfo {
    /// 从路径获取磁盘空间信息
    #[cfg(windows)]
    pub fn from_path(path: &Path) -> Result<Self, DiskMonitorError> {
        use std::ffi::OsStr;
        use std::os::windows::ffi::OsStrExt;

        // 获取路径的根目录
        let root = path
            .ancestors()
            .last()
            .unwrap_or(path)
            .to_string_lossy()
            .to_string();

        // 确保路径以反斜杠结尾
        let root_path = if root.ends_with('\\') || root.ends_with('/') {
            root
        } else {
            format!("{}\\", root)
        };

        // 转换为宽字符
        let wide_path: Vec<u16> = OsStr::new(&root_path)
            .encode_wide()
            .chain(std::iter::once(0))
            .collect();

        let mut free_bytes_available: u64 = 0;
        let mut total_bytes: u64 = 0;
        let mut total_free_bytes: u64 = 0;

        // 调用 Windows API
        let result = unsafe {
            windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                wide_path.as_ptr(),
                &mut free_bytes_available as *mut u64,
                &mut total_bytes as *mut u64,
                &mut total_free_bytes as *mut u64,
            )
        };

        if result == 0 {
            return Err(DiskMonitorError::DiskInfoError(format!(
                "GetDiskFreeSpaceExW failed for path: {}",
                root_path
            )));
        }

        let used_bytes = total_bytes.saturating_sub(free_bytes_available);
        let available_percent = if total_bytes > 0 {
            (free_bytes_available as f64 / total_bytes as f64) * 100.0
        } else {
            0.0
        };
        let used_percent = 100.0 - available_percent;

        Ok(Self {
            total_bytes,
            available_bytes: free_bytes_available,
            used_bytes,
            available_percent,
            used_percent,
        })
    }

    /// 从路径获取磁盘空间信息 (Unix)
    #[cfg(unix)]
    pub fn from_path(path: &Path) -> Result<Self, DiskMonitorError> {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;

        let c_path = CString::new(path.as_os_str().as_bytes())
            .map_err(|e| DiskMonitorError::DiskInfoError(e.to_string()))?;

        let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };

        let result = unsafe { libc::statvfs(c_path.as_ptr(), &mut stat) };

        if result != 0 {
            return Err(DiskMonitorError::DiskInfoError(format!(
                "statvfs failed for path: {}",
                path.display()
            )));
        }

        // 在不同平台上 statvfs 字段类型不同 (Linux: u64, macOS: u32)
        // 统一转换为 u64 以确保跨平台兼容性
        #[allow(clippy::unnecessary_cast)]
        let block_size = stat.f_frsize as u64;
        #[allow(clippy::unnecessary_cast)]
        let total_bytes = stat.f_blocks as u64 * block_size;
        #[allow(clippy::unnecessary_cast)]
        let available_bytes = stat.f_bavail as u64 * block_size;
        #[allow(clippy::unnecessary_cast)]
        let used_bytes = total_bytes.saturating_sub(stat.f_bfree as u64 * block_size);

        let available_percent = if total_bytes > 0 {
            (available_bytes as f64 / total_bytes as f64) * 100.0
        } else {
            0.0
        };
        let used_percent = 100.0 - available_percent;

        Ok(Self {
            total_bytes,
            available_bytes,
            used_bytes,
            available_percent,
            used_percent,
        })
    }

    /// 格式化字节为人类可读格式
    pub fn format_bytes(bytes: u64) -> String {
        const KB: u64 = 1024;
        const MB: u64 = KB * 1024;
        const GB: u64 = MB * 1024;
        const TB: u64 = GB * 1024;

        if bytes >= TB {
            format!("{:.2} TB", bytes as f64 / TB as f64)
        } else if bytes >= GB {
            format!("{:.2} GB", bytes as f64 / GB as f64)
        } else if bytes >= MB {
            format!("{:.2} MB", bytes as f64 / MB as f64)
        } else if bytes >= KB {
            format!("{:.2} KB", bytes as f64 / KB as f64)
        } else {
            format!("{} B", bytes)
        }
    }
}

// ============================================================================
// 磁盘空间状态
// ============================================================================

/// 磁盘空间状态
#[derive(Debug, Clone)]
pub struct DiskSpaceStatus {
    /// 空间级别
    pub level: DiskSpaceLevel,
    /// 空间信息
    pub info: DiskSpaceInfo,
    /// 检查时间
    pub checked_at: Instant,
    /// 建议操作
    pub recommendation: Option<String>,
}

impl DiskSpaceStatus {
    /// 创建新的状态
    pub fn new(level: DiskSpaceLevel, info: DiskSpaceInfo) -> Self {
        let recommendation = match level {
            DiskSpaceLevel::Normal => None,
            DiskSpaceLevel::Warning => {
                Some("Consider cleaning up old log files or increasing disk space".to_string())
            }
            DiskSpaceLevel::Critical => Some(
                "Immediate action required: clean up old log files or add disk space".to_string(),
            ),
            DiskSpaceLevel::Emergency => {
                Some("Emergency: logging may fail. Immediately free up disk space".to_string())
            }
        };

        Self {
            level,
            info,
            checked_at: Instant::now(),
            recommendation,
        }
    }

    /// 获取状态摘要
    pub fn summary(&self) -> String {
        format!(
            "Disk space {}: {} available ({:.1}%), {} used ({:.1}%)",
            self.level,
            DiskSpaceInfo::format_bytes(self.info.available_bytes),
            self.info.available_percent,
            DiskSpaceInfo::format_bytes(self.info.used_bytes),
            self.info.used_percent,
        )
    }
}

// ============================================================================
// 清理结果
// ============================================================================

/// 清理结果
#[derive(Debug, Clone)]
pub struct CleanupResult {
    /// 删除的文件数
    pub files_deleted: u32,
    /// 释放的空间（字节）
    pub bytes_freed: u64,
    /// 跳过的文件数
    pub files_skipped: u32,
    /// 错误数
    pub errors: u32,
    /// 错误详情
    pub error_details: Vec<String>,
}

impl CleanupResult {
    /// 创建空结果
    pub fn empty() -> Self {
        Self {
            files_deleted: 0,
            bytes_freed: 0,
            files_skipped: 0,
            errors: 0,
            error_details: Vec::new(),
        }
    }

    /// 是否成功
    pub fn is_success(&self) -> bool {
        self.errors == 0
    }

    /// 获取摘要
    pub fn summary(&self) -> String {
        format!(
            "Cleanup complete: {} files deleted, {} freed, {} skipped, {} errors",
            self.files_deleted,
            DiskSpaceInfo::format_bytes(self.bytes_freed),
            self.files_skipped,
            self.errors,
        )
    }
}

// ============================================================================
// 磁盘监控器
// ============================================================================

/// 磁盘监控器
///
/// 监控指定路径的磁盘空间，提供阈值预警和自动清理功能。
pub struct DiskMonitor {
    /// 配置
    config: DiskMonitorConfig,
    /// 监控路径
    path: PathBuf,
    /// 上次检查时间
    last_check: RwLock<Option<Instant>>,
    /// 上次状态
    last_status: RwLock<Option<DiskSpaceStatus>>,
    /// 是否正在清理
    cleaning: AtomicBool,
    /// 总清理次数
    cleanup_count: AtomicU64,
    /// 总释放空间
    total_bytes_freed: AtomicU64,
}

impl DiskMonitor {
    /// 创建新的磁盘监控器
    pub fn new(config: DiskMonitorConfig, path: PathBuf) -> Self {
        Self {
            config,
            path,
            last_check: RwLock::new(None),
            last_status: RwLock::new(None),
            cleaning: AtomicBool::new(false),
            cleanup_count: AtomicU64::new(0),
            total_bytes_freed: AtomicU64::new(0),
        }
    }

    /// 使用默认配置创建
    pub fn with_defaults(path: PathBuf) -> Self {
        Self::new(DiskMonitorConfig::default(), path)
    }

    /// 获取配置
    pub fn config(&self) -> &DiskMonitorConfig {
        &self.config
    }

    /// 获取监控路径
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 检查磁盘空间
    pub fn check_space(&self) -> Result<DiskSpaceStatus, DiskMonitorError> {
        // 确保路径存在
        if !self.path.exists() {
            return Err(DiskMonitorError::PathNotFound(self.path.clone()));
        }

        // 获取磁盘空间信息
        let info = DiskSpaceInfo::from_path(&self.path)?;

        // 确定空间级别
        let level = self.determine_level(&info);

        // 创建状态
        let status = DiskSpaceStatus::new(level, info);

        Ok(status)
    }

    /// 异步检查磁盘空间
    pub async fn check_space_async(&self) -> Result<DiskSpaceStatus, DiskMonitorError> {
        let status = self.check_space()?;

        // 更新缓存
        {
            let mut last_check = self.last_check.write().await;
            *last_check = Some(Instant::now());
        }
        {
            let mut last_status = self.last_status.write().await;
            *last_status = Some(status.clone());
        }

        Ok(status)
    }

    /// 获取缓存的状态（如果未过期）
    pub async fn get_cached_status(&self) -> Option<DiskSpaceStatus> {
        let last_check = self.last_check.read().await;
        let last_status = self.last_status.read().await;

        if let (Some(check_time), Some(status)) = (*last_check, last_status.clone()) {
            let interval = Duration::from_secs(self.config.check_interval_secs);
            if check_time.elapsed() < interval {
                return Some(status);
            }
        }

        None
    }

    /// 确定空间级别
    fn determine_level(&self, info: &DiskSpaceInfo) -> DiskSpaceLevel {
        // 检查绝对最小值
        if info.available_bytes < self.config.min_free_bytes {
            return DiskSpaceLevel::Emergency;
        }

        // 检查百分比阈值
        if info.available_percent <= self.config.emergency_threshold_percent {
            DiskSpaceLevel::Emergency
        } else if info.available_percent <= self.config.critical_threshold_percent {
            DiskSpaceLevel::Critical
        } else if info.available_percent <= self.config.warning_threshold_percent {
            DiskSpaceLevel::Warning
        } else {
            DiskSpaceLevel::Normal
        }
    }

    /// 是否需要清理
    pub fn needs_cleanup(&self, status: &DiskSpaceStatus) -> bool {
        self.config.auto_cleanup_enabled && status.level.requires_action()
    }

    /// 执行清理
    ///
    /// 删除超过保留期限的旧日志文件。
    pub fn cleanup(&self) -> Result<CleanupResult, DiskMonitorError> {
        // 防止并发清理
        if self
            .cleaning
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(CleanupResult::empty());
        }

        let result = self.do_cleanup();

        // 重置清理标志
        self.cleaning.store(false, Ordering::SeqCst);

        // 更新统计
        if let Ok(ref r) = result {
            self.cleanup_count.fetch_add(1, Ordering::Relaxed);
            self.total_bytes_freed
                .fetch_add(r.bytes_freed, Ordering::Relaxed);
        }

        result
    }

    /// 执行实际清理
    fn do_cleanup(&self) -> Result<CleanupResult, DiskMonitorError> {
        let mut result = CleanupResult::empty();

        // 确保路径存在
        if !self.path.exists() {
            return Err(DiskMonitorError::PathNotFound(self.path.clone()));
        }

        // 计算截止时间
        let min_age = Duration::from_secs(self.config.cleanup_min_age_days as u64 * 24 * 60 * 60);
        let cutoff_time = SystemTime::now() - min_age;

        // 收集要删除的文件
        let files_to_delete = self.collect_old_files(&cutoff_time)?;

        // 删除文件
        for file_path in files_to_delete {
            match self.delete_file(&file_path) {
                Ok(size) => {
                    result.files_deleted += 1;
                    result.bytes_freed += size;
                }
                Err(e) => {
                    result.errors += 1;
                    result.error_details.push(format!(
                        "Failed to delete {}: {}",
                        file_path.display(),
                        e
                    ));
                }
            }
        }

        Ok(result)
    }

    /// 收集旧文件
    fn collect_old_files(
        &self,
        cutoff_time: &SystemTime,
    ) -> Result<Vec<PathBuf>, DiskMonitorError> {
        let mut old_files = Vec::new();

        // 读取目录
        let entries = fs::read_dir(&self.path)?;

        for entry in entries.flatten() {
            let path = entry.path();

            // 只处理文件
            if !path.is_file() {
                continue;
            }

            // 检查扩展名
            if !self.should_cleanup_file(&path) {
                continue;
            }

            // 检查修改时间
            if let Ok(metadata) = path.metadata() {
                if let Ok(modified) = metadata.modified() {
                    if modified < *cutoff_time {
                        old_files.push(path);
                    }
                }
            }
        }

        // 按修改时间排序（最旧的在前）
        old_files.sort_by(|a, b| {
            let time_a = a
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            let time_b = b
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(SystemTime::UNIX_EPOCH);
            time_a.cmp(&time_b)
        });

        Ok(old_files)
    }

    /// 检查文件是否应该被清理
    fn should_cleanup_file(&self, path: &Path) -> bool {
        if let Some(ext) = path.extension() {
            let ext_str = ext.to_string_lossy().to_lowercase();
            self.config
                .cleanup_extensions
                .iter()
                .any(|e| e.to_lowercase() == ext_str)
        } else {
            false
        }
    }

    /// 删除文件并返回大小
    fn delete_file(&self, path: &Path) -> Result<u64, io::Error> {
        let size = path.metadata()?.len();
        fs::remove_file(path)?;
        Ok(size)
    }

    /// 异步执行清理
    pub async fn cleanup_async(&self) -> Result<CleanupResult, DiskMonitorError> {
        // 防止并发清理
        if self
            .cleaning
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_err()
        {
            return Ok(CleanupResult::empty());
        }

        // 在阻塞任务中执行清理
        let path = self.path.clone();
        let config = self.config.clone();

        let result = tokio::task::spawn_blocking(move || do_cleanup_internal(&path, &config))
            .await
            .map_err(|e| DiskMonitorError::CleanupFailed(e.to_string()))?;

        // 重置清理标志
        self.cleaning.store(false, Ordering::SeqCst);

        // 更新统计
        if let Ok(ref r) = result {
            self.cleanup_count.fetch_add(1, Ordering::Relaxed);
            self.total_bytes_freed
                .fetch_add(r.bytes_freed, Ordering::Relaxed);
        }

        result
    }

    /// 获取清理统计
    pub fn cleanup_stats(&self) -> (u64, u64) {
        (
            self.cleanup_count.load(Ordering::Relaxed),
            self.total_bytes_freed.load(Ordering::Relaxed),
        )
    }

    /// 是否正在清理
    pub fn is_cleaning(&self) -> bool {
        self.cleaning.load(Ordering::Relaxed)
    }
}

// ============================================================================
// 独立清理函数
// ============================================================================

/// 执行清理的独立函数（用于异步任务）
fn do_cleanup_internal(
    path: &Path,
    config: &DiskMonitorConfig,
) -> Result<CleanupResult, DiskMonitorError> {
    let mut result = CleanupResult::empty();

    // 确保路径存在
    if !path.exists() {
        return Err(DiskMonitorError::PathNotFound(path.to_path_buf()));
    }

    // 计算截止时间
    let min_age = Duration::from_secs(config.cleanup_min_age_days as u64 * 24 * 60 * 60);
    let cutoff_time = SystemTime::now() - min_age;

    // 收集要删除的文件
    let files_to_delete = collect_old_files_internal(path, config, &cutoff_time)?;

    // 删除文件
    for file_path in files_to_delete {
        match delete_file_internal(&file_path) {
            Ok(size) => {
                result.files_deleted += 1;
                result.bytes_freed += size;
            }
            Err(e) => {
                result.errors += 1;
                result.error_details.push(format!(
                    "Failed to delete {}: {}",
                    file_path.display(),
                    e
                ));
            }
        }
    }

    Ok(result)
}

/// 收集旧文件的独立函数
fn collect_old_files_internal(
    path: &Path,
    config: &DiskMonitorConfig,
    cutoff_time: &SystemTime,
) -> Result<Vec<PathBuf>, DiskMonitorError> {
    let mut old_files = Vec::new();

    // 读取目录
    let entries = fs::read_dir(path)?;

    for entry in entries.flatten() {
        let file_path = entry.path();

        // 只处理文件
        if !file_path.is_file() {
            continue;
        }

        // 检查扩展名
        if !should_cleanup_file_internal(&file_path, config) {
            continue;
        }

        // 检查修改时间
        if let Ok(metadata) = file_path.metadata() {
            if let Ok(modified) = metadata.modified() {
                if modified < *cutoff_time {
                    old_files.push(file_path);
                }
            }
        }
    }

    // 按修改时间排序（最旧的在前）
    old_files.sort_by(|a, b| {
        let time_a = a
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        let time_b = b
            .metadata()
            .and_then(|m| m.modified())
            .unwrap_or(SystemTime::UNIX_EPOCH);
        time_a.cmp(&time_b)
    });

    Ok(old_files)
}

/// 检查文件是否应该被清理的独立函数
fn should_cleanup_file_internal(path: &Path, config: &DiskMonitorConfig) -> bool {
    if let Some(ext) = path.extension() {
        let ext_str = ext.to_string_lossy().to_lowercase();
        config
            .cleanup_extensions
            .iter()
            .any(|e| e.to_lowercase() == ext_str)
    } else {
        false
    }
}

/// 删除文件并返回大小的独立函数
fn delete_file_internal(path: &Path) -> Result<u64, io::Error> {
    let size = path.metadata()?.len();
    fs::remove_file(path)?;
    Ok(size)
}

// ============================================================================
// 全局磁盘监控器
// ============================================================================

/// 全局磁盘监控器
static GLOBAL_DISK_MONITOR: std::sync::OnceLock<Arc<DiskMonitor>> = std::sync::OnceLock::new();

/// 初始化全局磁盘监控器
pub fn init_global_disk_monitor(
    config: DiskMonitorConfig,
    path: PathBuf,
) -> &'static Arc<DiskMonitor> {
    GLOBAL_DISK_MONITOR.get_or_init(|| Arc::new(DiskMonitor::new(config, path)))
}

/// 获取全局磁盘监控器
pub fn global_disk_monitor() -> Option<&'static Arc<DiskMonitor>> {
    GLOBAL_DISK_MONITOR.get()
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_disk_monitor_config_default() {
        let config = DiskMonitorConfig::default();
        assert_eq!(config.warning_threshold_percent, 10.0);
        assert_eq!(config.critical_threshold_percent, 5.0);
        assert_eq!(config.emergency_threshold_percent, 1.0);
        assert!(config.auto_cleanup_enabled);
        assert_eq!(config.cleanup_min_age_days, 30);
    }

    #[test]
    fn test_disk_monitor_config_validation() {
        // 有效配置
        let config = DiskMonitorConfig::default();
        assert!(config.validate().is_ok());

        // 无效配置：警告阈值小于严重阈值
        let invalid_config = DiskMonitorConfig {
            warning_threshold_percent: 3.0,
            critical_threshold_percent: 5.0,
            ..Default::default()
        };
        assert!(invalid_config.validate().is_err());
    }

    #[test]
    fn test_disk_space_level_ordering() {
        assert!(DiskSpaceLevel::Normal < DiskSpaceLevel::Warning);
        assert!(DiskSpaceLevel::Warning < DiskSpaceLevel::Critical);
        assert!(DiskSpaceLevel::Critical < DiskSpaceLevel::Emergency);
    }

    #[test]
    fn test_disk_space_level_requires_action() {
        assert!(!DiskSpaceLevel::Normal.requires_action());
        assert!(!DiskSpaceLevel::Warning.requires_action());
        assert!(DiskSpaceLevel::Critical.requires_action());
        assert!(DiskSpaceLevel::Emergency.requires_action());
    }

    #[test]
    fn test_disk_space_level_requires_alert() {
        assert!(!DiskSpaceLevel::Normal.requires_alert());
        assert!(DiskSpaceLevel::Warning.requires_alert());
        assert!(DiskSpaceLevel::Critical.requires_alert());
        assert!(DiskSpaceLevel::Emergency.requires_alert());
    }

    #[test]
    fn test_format_bytes() {
        assert_eq!(DiskSpaceInfo::format_bytes(0), "0 B");
        assert_eq!(DiskSpaceInfo::format_bytes(512), "512 B");
        assert_eq!(DiskSpaceInfo::format_bytes(1024), "1.00 KB");
        assert_eq!(DiskSpaceInfo::format_bytes(1536), "1.50 KB");
        assert_eq!(DiskSpaceInfo::format_bytes(1024 * 1024), "1.00 MB");
        assert_eq!(DiskSpaceInfo::format_bytes(1024 * 1024 * 1024), "1.00 GB");
        assert_eq!(
            DiskSpaceInfo::format_bytes(1024 * 1024 * 1024 * 1024),
            "1.00 TB"
        );
    }

    #[test]
    fn test_disk_monitor_check_space() {
        let temp_dir = TempDir::new().unwrap();
        let monitor = DiskMonitor::with_defaults(temp_dir.path().to_path_buf());

        let status = monitor.check_space().unwrap();
        // 临时目录应该有足够的空间
        assert!(status.info.total_bytes > 0);
        assert!(status.info.available_bytes > 0);
    }

    #[test]
    fn test_disk_monitor_path_not_found() {
        let monitor = DiskMonitor::with_defaults(PathBuf::from("/nonexistent/path/12345"));
        let result = monitor.check_space();
        assert!(result.is_err());
    }

    #[test]
    fn test_cleanup_result() {
        let result = CleanupResult::empty();
        assert!(result.is_success());
        assert_eq!(result.files_deleted, 0);
        assert_eq!(result.bytes_freed, 0);
    }

    #[test]
    fn test_disk_monitor_cleanup() {
        let temp_dir = TempDir::new().unwrap();
        let log_dir = temp_dir.path().join("logs");
        fs::create_dir_all(&log_dir).unwrap();

        // 创建一些测试文件
        let old_file = log_dir.join("old.log");
        fs::write(&old_file, "old log content").unwrap();

        // 设置文件修改时间为 31 天前
        // 注意：在某些系统上可能无法设置修改时间，所以这个测试可能会跳过文件

        let config = DiskMonitorConfig {
            cleanup_min_age_days: 0, // 立即清理
            ..Default::default()
        };
        let monitor = DiskMonitor::new(config, log_dir.clone());

        let result = monitor.cleanup().unwrap();
        // 清理应该成功完成
        assert!(result.is_success());
    }

    #[test]
    fn test_should_cleanup_file() {
        let config = DiskMonitorConfig::default();
        let monitor = DiskMonitor::new(config, PathBuf::from("."));

        assert!(monitor.should_cleanup_file(Path::new("test.log")));
        assert!(monitor.should_cleanup_file(Path::new("test.gz")));
        assert!(monitor.should_cleanup_file(Path::new("test.zst")));
        assert!(!monitor.should_cleanup_file(Path::new("test.txt")));
        assert!(!monitor.should_cleanup_file(Path::new("test")));
    }
}
