//! 文件轮转策略
//!
//! 实现日志文件轮转、压缩归档和保留期限管理。
//!
//! # 功能特性
//!
//! - 时间轮转：按天自动轮转
//! - 大小轮转：文件超过指定大小时轮转
//! - 混合策略：时间+大小混合轮转
//! - 原子文件操作：确保轮转过程数据安全
//! - 后台压缩：支持 gzip 和 zstd 压缩，不阻塞当前日志写入
//! - 保留期限管理：自动清理过期日志文件
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::appender::rolling::{RollingPolicy, TimeAndSizeRollingPolicy, CompressionFormat};
//! use time::OffsetDateTime;
//!
//! // 创建时间+大小混合轮转策略
//! let policy = TimeAndSizeRollingPolicy::builder()
//!     .time_interval_days(1)
//!     .max_size(100 * 1024 * 1024) // 100MB
//!     .max_history_days(30)
//!     .compression(CompressionFormat::Gzip)
//!     .build();
//!
//! // 检查是否需要轮转
//! let current_size = 50 * 1024 * 1024; // 50MB
//! let current_time = OffsetDateTime::now_utc();
//! if policy.should_roll(current_size, current_time) {
//!     // 执行轮转
//!     let new_name = policy.roll_file_name("app.log", current_time);
//!     println!("Rolling to: {}", new_name);
//! }
//! ```
//!
//! # 压缩归档示例
//!
//! ```rust,ignore
//! use log4r::appender::rolling::{FileCompressor, CompressionFormat};
//! use std::path::Path;
//!
//! // 同步压缩文件
//! let source = Path::new("logs/app.2025-12-11.log");
//! let result = FileCompressor::compress(source, CompressionFormat::Gzip);
//!
//! // 后台异步压缩（不阻塞当前线程）
//! FileCompressor::compress_background(source.to_path_buf(), CompressionFormat::Zstd);
//! ```
//!
//! # 保留期限管理示例
//!
//! ```rust,ignore
//! use log4r::appender::rolling::RetentionManager;
//! use std::path::Path;
//!
//! // 创建保留期限管理器（最小 30 天）
//! let manager = RetentionManager::new(30);
//!
//! // 清理过期文件
//! let log_dir = Path::new("logs");
//! let base_name = "app";
//! let result = manager.cleanup_expired_files(log_dir, base_name);
//! println!("Cleaned up {} files", result.deleted_count);
//!
//! // 后台清理（不阻塞当前线程）
//! RetentionManager::cleanup_background(log_dir.to_path_buf(), base_name.to_string(), 30);
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F021: 智能文件轮转
//! - F022: 文件压缩归档
//! - F023: 保留期限管理

use crate::error::AppenderError;
use flate2::write::GzEncoder;
use flate2::Compression as GzCompression;
use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread;
use time::{Date, OffsetDateTime};

/// 压缩格式
///
/// 定义轮转后日志文件的压缩格式。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CompressionFormat {
    /// 不压缩
    #[default]
    None,
    /// Gzip 压缩
    Gzip,
    /// Zstd 压缩
    Zstd,
}

impl CompressionFormat {
    /// 获取压缩格式对应的文件扩展名
    pub fn extension(&self) -> &'static str {
        match self {
            CompressionFormat::None => "",
            CompressionFormat::Gzip => ".gz",
            CompressionFormat::Zstd => ".zst",
        }
    }

    /// 从字符串解析压缩格式
    pub fn parse(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "none" | "" => Some(CompressionFormat::None),
            "gzip" | "gz" => Some(CompressionFormat::Gzip),
            "zstd" | "zst" => Some(CompressionFormat::Zstd),
            _ => None,
        }
    }

    /// 获取格式名称
    pub fn as_str(&self) -> &'static str {
        match self {
            CompressionFormat::None => "none",
            CompressionFormat::Gzip => "gzip",
            CompressionFormat::Zstd => "zstd",
        }
    }
}

impl std::fmt::Display for CompressionFormat {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

/// 轮转策略 trait
///
/// 定义日志文件轮转的核心接口。所有轮转策略都必须实现此 trait。
///
/// # 实现要求
///
/// - `should_roll`: 根据当前文件大小和时间判断是否需要轮转
/// - `roll_file_name`: 生成轮转后的文件名
/// - `max_history`: 返回最大保留文件数量
///
/// # Requirements
///
/// 此 trait 满足以下需求：
/// - F021.1: 支持时间轮转策略
/// - F021.2: 支持大小轮转策略
/// - F021.3: 支持混合轮转策略
pub trait RollingPolicy: Send + Sync {
    /// 检查是否需要轮转
    ///
    /// # 参数
    ///
    /// * `current_size` - 当前文件大小（字节）
    /// * `current_time` - 当前时间
    /// * `last_roll_time` - 上次轮转时间（可选）
    ///
    /// # 返回值
    ///
    /// 如果需要轮转返回 `true`，否则返回 `false`。
    fn should_roll(
        &self,
        current_size: u64,
        current_time: OffsetDateTime,
        last_roll_time: Option<OffsetDateTime>,
    ) -> bool;

    /// 生成轮转后的文件名
    ///
    /// # 参数
    ///
    /// * `base_name` - 基础文件名（不含路径）
    /// * `timestamp` - 轮转时间戳
    /// * `sequence` - 同一时间段内的序号（从 0 开始）
    ///
    /// # 返回值
    ///
    /// 返回轮转后的文件名。
    fn roll_file_name(&self, base_name: &str, timestamp: OffsetDateTime, sequence: u32) -> String;

    /// 获取最大保留天数
    ///
    /// # 返回值
    ///
    /// 返回日志文件的最大保留天数。
    fn max_history_days(&self) -> u32;

    /// 获取压缩格式
    ///
    /// # 返回值
    ///
    /// 返回轮转后文件的压缩格式。
    fn compression(&self) -> CompressionFormat;

    /// 获取策略名称
    fn name(&self) -> &'static str;
}

/// 时间+大小混合轮转策略
///
/// 支持按时间间隔和文件大小两种条件触发轮转。
/// 当任一条件满足时，都会触发轮转。
///
/// # 轮转规则
///
/// 1. 时间轮转：当距离上次轮转超过指定天数时触发
/// 2. 大小轮转：当文件大小超过指定阈值时触发
/// 3. 混合轮转：时间间隔未到但文件大小超限时也会触发
///
/// # 文件命名
///
/// 轮转后的文件名格式：`{base_name}.{YYYY-MM-DD}[.{sequence}].log[.{compression_ext}]`
///
/// 例如：
/// - `app.2025-12-11.1.log` - 当天第一个轮转文件
/// - `app.2025-12-11.2.log` - 当天第二个轮转文件（因大小轮转）
/// - `app.2025-12-11.1.log.gz` - 压缩后的轮转文件
#[derive(Debug, Clone)]
pub struct TimeAndSizeRollingPolicy {
    /// 时间间隔（天）
    time_interval_days: u32,
    /// 最大文件大小（字节）
    max_size: u64,
    /// 最大保留天数
    max_history_days: u32,
    /// 压缩格式
    compression: CompressionFormat,
}

impl TimeAndSizeRollingPolicy {
    /// 创建一个新的时间+大小混合轮转策略
    ///
    /// # 参数
    ///
    /// * `time_interval_days` - 时间间隔（天），最小为 1
    /// * `max_size` - 最大文件大小（字节）
    /// * `max_history_days` - 最大保留天数，最小为 30
    /// * `compression` - 压缩格式
    pub fn new(
        time_interval_days: u32,
        max_size: u64,
        max_history_days: u32,
        compression: CompressionFormat,
    ) -> Self {
        Self {
            time_interval_days: time_interval_days.max(1),
            max_size,
            max_history_days: max_history_days.max(30), // 最小保留 30 天
            compression,
        }
    }

    /// 创建一个构建器
    pub fn builder() -> TimeAndSizeRollingPolicyBuilder {
        TimeAndSizeRollingPolicyBuilder::new()
    }

    /// 获取时间间隔（天）
    pub fn time_interval_days(&self) -> u32 {
        self.time_interval_days
    }

    /// 获取最大文件大小
    pub fn max_size(&self) -> u64 {
        self.max_size
    }

    /// 检查是否需要基于时间轮转
    fn should_roll_by_time(
        &self,
        current_time: OffsetDateTime,
        last_roll_time: Option<OffsetDateTime>,
    ) -> bool {
        match last_roll_time {
            Some(last) => {
                // 比较日期，检查是否跨越了时间间隔
                let current_date = current_time.date();
                let last_date = last.date();

                // 计算天数差
                let days_diff = (current_date - last_date).whole_days();
                days_diff >= self.time_interval_days as i64
            }
            None => false, // 没有上次轮转时间，不基于时间轮转
        }
    }

    /// 检查是否需要基于大小轮转
    fn should_roll_by_size(&self, current_size: u64) -> bool {
        current_size >= self.max_size
    }

    /// 格式化日期为字符串
    fn format_date(date: Date) -> String {
        format!(
            "{:04}-{:02}-{:02}",
            date.year(),
            date.month() as u8,
            date.day()
        )
    }

    /// 从文件名中提取基础名称（不含扩展名）
    fn extract_base_name(file_name: &str) -> (&str, &str) {
        // 查找最后一个 .log 或其他扩展名
        if let Some(pos) = file_name.rfind('.') {
            let ext = &file_name[pos..];
            if ext == ".log" || ext == ".txt" {
                return (&file_name[..pos], ext);
            }
        }
        (file_name, "")
    }
}

impl Default for TimeAndSizeRollingPolicy {
    fn default() -> Self {
        Self {
            time_interval_days: 1,
            max_size: 10 * 1024 * 1024, // 10MB
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }
}

impl RollingPolicy for TimeAndSizeRollingPolicy {
    fn should_roll(
        &self,
        current_size: u64,
        current_time: OffsetDateTime,
        last_roll_time: Option<OffsetDateTime>,
    ) -> bool {
        // 任一条件满足即触发轮转
        self.should_roll_by_size(current_size)
            || self.should_roll_by_time(current_time, last_roll_time)
    }

    fn roll_file_name(&self, base_name: &str, timestamp: OffsetDateTime, sequence: u32) -> String {
        let (name, ext) = Self::extract_base_name(base_name);
        let date_str = Self::format_date(timestamp.date());
        let compression_ext = self.compression.extension();

        // 如果没有扩展名，使用 .log
        let ext = if ext.is_empty() { ".log" } else { ext };

        // 序号从 1 开始，始终显示
        format!(
            "{}.{}.{}{}{}",
            name, date_str, sequence, ext, compression_ext
        )
    }

    fn max_history_days(&self) -> u32 {
        self.max_history_days
    }

    fn compression(&self) -> CompressionFormat {
        self.compression
    }

    fn name(&self) -> &'static str {
        "TimeAndSizeRollingPolicy"
    }
}

/// 时间+大小混合轮转策略构建器
#[derive(Debug, Clone)]
pub struct TimeAndSizeRollingPolicyBuilder {
    time_interval_days: u32,
    max_size: u64,
    max_history_days: u32,
    compression: CompressionFormat,
}

impl Default for TimeAndSizeRollingPolicyBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeAndSizeRollingPolicyBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            time_interval_days: 1,
            max_size: 10 * 1024 * 1024, // 10MB
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }

    /// 设置时间间隔（天）
    ///
    /// 最小值为 1 天。
    pub fn time_interval_days(mut self, days: u32) -> Self {
        self.time_interval_days = days.max(1);
        self
    }

    /// 设置最大文件大小（字节）
    pub fn max_size(mut self, size: u64) -> Self {
        self.max_size = size;
        self
    }

    /// 设置最大保留天数
    ///
    /// 最小值为 30 天。
    pub fn max_history_days(mut self, days: u32) -> Self {
        self.max_history_days = days.max(30);
        self
    }

    /// 设置压缩格式
    pub fn compression(mut self, format: CompressionFormat) -> Self {
        self.compression = format;
        self
    }

    /// 构建轮转策略
    pub fn build(self) -> TimeAndSizeRollingPolicy {
        TimeAndSizeRollingPolicy::new(
            self.time_interval_days,
            self.max_size,
            self.max_history_days,
            self.compression,
        )
    }
}

// ============================================================================
// 时间轮转策略
// ============================================================================

/// 时间轮转策略
///
/// 仅基于时间间隔触发轮转，忽略文件大小。
///
/// # 轮转规则
///
/// 当距离上次轮转超过指定天数时触发轮转。
///
/// # 默认值
///
/// - 时间间隔：1 天
/// - 最大保留天数：30 天
/// - 压缩格式：无
#[derive(Debug, Clone)]
pub struct TimeRollingPolicy {
    /// 时间间隔（天）
    time_interval_days: u32,
    /// 最大保留天数
    max_history_days: u32,
    /// 压缩格式
    compression: CompressionFormat,
}

impl TimeRollingPolicy {
    /// 创建一个新的时间轮转策略
    ///
    /// # 参数
    ///
    /// * `time_interval_days` - 时间间隔（天），最小为 1
    /// * `max_history_days` - 最大保留天数，最小为 30
    /// * `compression` - 压缩格式
    pub fn new(
        time_interval_days: u32,
        max_history_days: u32,
        compression: CompressionFormat,
    ) -> Self {
        Self {
            time_interval_days: time_interval_days.max(1),
            max_history_days: max_history_days.max(30),
            compression,
        }
    }

    /// 创建一个构建器
    pub fn builder() -> TimeRollingPolicyBuilder {
        TimeRollingPolicyBuilder::new()
    }

    /// 获取时间间隔（天）
    pub fn time_interval_days(&self) -> u32 {
        self.time_interval_days
    }
}

impl Default for TimeRollingPolicy {
    fn default() -> Self {
        Self {
            time_interval_days: 1,
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }
}

impl RollingPolicy for TimeRollingPolicy {
    fn should_roll(
        &self,
        _current_size: u64,
        current_time: OffsetDateTime,
        last_roll_time: Option<OffsetDateTime>,
    ) -> bool {
        match last_roll_time {
            Some(last) => {
                let current_date = current_time.date();
                let last_date = last.date();
                let days_diff = (current_date - last_date).whole_days();
                days_diff >= self.time_interval_days as i64
            }
            None => false,
        }
    }

    fn roll_file_name(&self, base_name: &str, timestamp: OffsetDateTime, sequence: u32) -> String {
        let (name, ext) = TimeAndSizeRollingPolicy::extract_base_name(base_name);
        let date_str = TimeAndSizeRollingPolicy::format_date(timestamp.date());
        let compression_ext = self.compression.extension();
        let ext = if ext.is_empty() { ".log" } else { ext };

        // 序号从 1 开始，始终显示
        format!(
            "{}.{}.{}{}{}",
            name, date_str, sequence, ext, compression_ext
        )
    }

    fn max_history_days(&self) -> u32 {
        self.max_history_days
    }

    fn compression(&self) -> CompressionFormat {
        self.compression
    }

    fn name(&self) -> &'static str {
        "TimeRollingPolicy"
    }
}

/// 时间轮转策略构建器
#[derive(Debug, Clone)]
pub struct TimeRollingPolicyBuilder {
    time_interval_days: u32,
    max_history_days: u32,
    compression: CompressionFormat,
}

impl Default for TimeRollingPolicyBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeRollingPolicyBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            time_interval_days: 1,
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }

    /// 设置时间间隔（天）
    pub fn time_interval_days(mut self, days: u32) -> Self {
        self.time_interval_days = days.max(1);
        self
    }

    /// 设置最大保留天数
    pub fn max_history_days(mut self, days: u32) -> Self {
        self.max_history_days = days.max(30);
        self
    }

    /// 设置压缩格式
    pub fn compression(mut self, format: CompressionFormat) -> Self {
        self.compression = format;
        self
    }

    /// 构建轮转策略
    pub fn build(self) -> TimeRollingPolicy {
        TimeRollingPolicy::new(
            self.time_interval_days,
            self.max_history_days,
            self.compression,
        )
    }
}

// ============================================================================
// 大小轮转策略
// ============================================================================

/// 大小轮转策略
///
/// 仅基于文件大小触发轮转，忽略时间。
///
/// # 轮转规则
///
/// 当文件大小超过指定阈值时触发轮转。
///
/// # 默认值
///
/// - 最大文件大小：10 MB
/// - 最大保留天数：30 天
/// - 压缩格式：无
#[derive(Debug, Clone)]
pub struct SizeRollingPolicy {
    /// 最大文件大小（字节）
    max_size: u64,
    /// 最大保留天数
    max_history_days: u32,
    /// 压缩格式
    compression: CompressionFormat,
}

impl SizeRollingPolicy {
    /// 创建一个新的大小轮转策略
    ///
    /// # 参数
    ///
    /// * `max_size` - 最大文件大小（字节）
    /// * `max_history_days` - 最大保留天数，最小为 30
    /// * `compression` - 压缩格式
    pub fn new(max_size: u64, max_history_days: u32, compression: CompressionFormat) -> Self {
        Self {
            max_size,
            max_history_days: max_history_days.max(30),
            compression,
        }
    }

    /// 创建一个构建器
    pub fn builder() -> SizeRollingPolicyBuilder {
        SizeRollingPolicyBuilder::new()
    }

    /// 获取最大文件大小
    pub fn max_size(&self) -> u64 {
        self.max_size
    }
}

impl Default for SizeRollingPolicy {
    fn default() -> Self {
        Self {
            max_size: 10 * 1024 * 1024, // 10MB
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }
}

impl RollingPolicy for SizeRollingPolicy {
    fn should_roll(
        &self,
        current_size: u64,
        _current_time: OffsetDateTime,
        _last_roll_time: Option<OffsetDateTime>,
    ) -> bool {
        current_size >= self.max_size
    }

    fn roll_file_name(&self, base_name: &str, timestamp: OffsetDateTime, sequence: u32) -> String {
        let (name, ext) = TimeAndSizeRollingPolicy::extract_base_name(base_name);
        let date_str = TimeAndSizeRollingPolicy::format_date(timestamp.date());
        let compression_ext = self.compression.extension();
        let ext = if ext.is_empty() { ".log" } else { ext };

        // 序号从 1 开始，始终显示
        format!(
            "{}.{}.{}{}{}",
            name, date_str, sequence, ext, compression_ext
        )
    }

    fn max_history_days(&self) -> u32 {
        self.max_history_days
    }

    fn compression(&self) -> CompressionFormat {
        self.compression
    }

    fn name(&self) -> &'static str {
        "SizeRollingPolicy"
    }
}

/// 大小轮转策略构建器
#[derive(Debug, Clone)]
pub struct SizeRollingPolicyBuilder {
    max_size: u64,
    max_history_days: u32,
    compression: CompressionFormat,
}

impl Default for SizeRollingPolicyBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl SizeRollingPolicyBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            max_size: 10 * 1024 * 1024, // 10MB
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }

    /// 设置最大文件大小（字节）
    pub fn max_size(mut self, size: u64) -> Self {
        self.max_size = size;
        self
    }

    /// 设置最大保留天数
    pub fn max_history_days(mut self, days: u32) -> Self {
        self.max_history_days = days.max(30);
        self
    }

    /// 设置压缩格式
    pub fn compression(mut self, format: CompressionFormat) -> Self {
        self.compression = format;
        self
    }

    /// 构建轮转策略
    pub fn build(self) -> SizeRollingPolicy {
        SizeRollingPolicy::new(self.max_size, self.max_history_days, self.compression)
    }
}

/// 轮转文件信息
///
/// 包含轮转文件的元数据。
#[derive(Debug, Clone)]
pub struct RolledFileInfo {
    /// 原始文件路径
    pub original_path: PathBuf,
    /// 轮转后的文件路径
    pub rolled_path: PathBuf,
    /// 轮转时间
    pub roll_time: OffsetDateTime,
    /// 序号
    pub sequence: u32,
}

/// 原子文件操作
///
/// 提供原子性的文件轮转操作，确保数据安全。
pub struct AtomicRoller;

impl AtomicRoller {
    /// 执行原子轮转操作
    ///
    /// 将当前日志文件重命名为轮转文件名。
    /// 使用原子重命名操作确保数据不丢失。
    ///
    /// # 参数
    ///
    /// * `current_path` - 当前日志文件路径
    /// * `rolled_path` - 轮转后的文件路径
    ///
    /// # 返回值
    ///
    /// 成功返回 `Ok(())`，失败返回错误。
    ///
    /// # 错误
    ///
    /// - 如果源文件不存在
    /// - 如果目标文件已存在
    /// - 如果重命名操作失败
    pub fn roll(current_path: &Path, rolled_path: &Path) -> Result<(), AppenderError> {
        // 检查源文件是否存在
        if !current_path.exists() {
            return Err(AppenderError::Rolling(format!(
                "Source file does not exist: {}",
                current_path.display()
            )));
        }

        // 检查目标文件是否已存在
        if rolled_path.exists() {
            return Err(AppenderError::Rolling(format!(
                "Target file already exists: {}",
                rolled_path.display()
            )));
        }

        // 确保目标目录存在
        if let Some(parent) = rolled_path.parent() {
            if !parent.exists() {
                fs::create_dir_all(parent)?;
            }
        }

        // 执行原子重命名
        fs::rename(current_path, rolled_path)?;

        Ok(())
    }

    /// 执行带序号查找的轮转操作
    ///
    /// 自动查找可用的序号，避免文件名冲突。
    ///
    /// # 参数
    ///
    /// * `current_path` - 当前日志文件路径
    /// * `policy` - 轮转策略
    /// * `timestamp` - 轮转时间戳
    ///
    /// # 返回值
    ///
    /// 成功返回轮转文件信息，失败返回错误。
    pub fn roll_with_sequence(
        current_path: &Path,
        policy: &dyn RollingPolicy,
        timestamp: OffsetDateTime,
    ) -> Result<RolledFileInfo, AppenderError> {
        let base_name = current_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| {
                AppenderError::Rolling(format!("Invalid file name: {}", current_path.display()))
            })?;

        let parent = current_path.parent().unwrap_or(Path::new("."));

        // 查找可用的序号（从 1 开始）
        let mut sequence = 1u32;
        loop {
            let rolled_name = policy.roll_file_name(base_name, timestamp, sequence);
            let rolled_path = parent.join(&rolled_name);

            if !rolled_path.exists() {
                // 找到可用的文件名，执行轮转
                Self::roll(current_path, &rolled_path)?;

                return Ok(RolledFileInfo {
                    original_path: current_path.to_path_buf(),
                    rolled_path,
                    roll_time: timestamp,
                    sequence,
                });
            }

            sequence += 1;

            // 防止无限循环
            if sequence > 9999 {
                return Err(AppenderError::Rolling(
                    "Too many rolled files for the same timestamp".to_string(),
                ));
            }
        }
    }

    /// 获取文件大小
    ///
    /// # 参数
    ///
    /// * `path` - 文件路径
    ///
    /// # 返回值
    ///
    /// 成功返回文件大小（字节），失败返回 0。
    pub fn file_size(path: &Path) -> u64 {
        fs::metadata(path).map(|m| m.len()).unwrap_or(0)
    }
}

/// 轮转配置
///
/// 用于从配置文件加载轮转策略设置。
#[derive(Debug, Clone)]
pub struct RollingConfig {
    /// 轮转策略类型
    pub policy: String,
    /// 时间间隔（天）
    pub time_interval_days: u32,
    /// 最大文件大小（字节）
    pub max_size: u64,
    /// 最大保留天数
    pub max_history_days: u32,
    /// 压缩格式
    pub compression: CompressionFormat,
}

impl Default for RollingConfig {
    fn default() -> Self {
        Self {
            policy: "time_and_size".to_string(),
            time_interval_days: 1,
            max_size: 10 * 1024 * 1024, // 10MB
            max_history_days: 30,
            compression: CompressionFormat::None,
        }
    }
}

impl RollingConfig {
    /// 从配置创建轮转策略
    pub fn build(&self) -> Box<dyn RollingPolicy> {
        Box::new(TimeAndSizeRollingPolicy::new(
            self.time_interval_days,
            self.max_size,
            self.max_history_days,
            self.compression,
        ))
    }
}

// ============================================================================
// 文件压缩归档
// ============================================================================

/// 压缩任务状态
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CompressionStatus {
    /// 压缩成功
    Success,
    /// 压缩失败
    Failed(String),
    /// 压缩进行中
    InProgress,
}

/// 压缩任务结果
#[derive(Debug)]
pub struct CompressionResult {
    /// 源文件路径
    pub source_path: PathBuf,
    /// 压缩后文件路径
    pub compressed_path: PathBuf,
    /// 压缩状态
    pub status: CompressionStatus,
    /// 原始文件大小
    pub original_size: u64,
    /// 压缩后文件大小
    pub compressed_size: u64,
}

/// 文件压缩器
///
/// 提供 gzip 和 zstd 压缩功能，支持同步和后台异步压缩。
///
/// # 功能特性
///
/// - 支持 gzip 压缩（使用 flate2 库）
/// - 支持 zstd 压缩（使用 zstd 库）
/// - 后台压缩不阻塞当前日志写入
/// - 压缩完成后自动删除源文件
///
/// # Requirements
///
/// 此结构体满足以下需求：
/// - F022.1: 支持每日归档策略
/// - F022.2: 新一天开始时压缩前一天的日志文件
/// - F022.3: 支持 gzip 和 zstd 压缩格式
/// - F022.4: 后台压缩不影响当前日志记录
pub struct FileCompressor;

impl FileCompressor {
    /// 压缩缓冲区大小（64KB）
    const BUFFER_SIZE: usize = 64 * 1024;

    /// 同步压缩文件
    ///
    /// 将指定文件压缩为指定格式，压缩完成后删除源文件。
    ///
    /// # 参数
    ///
    /// * `source_path` - 源文件路径
    /// * `format` - 压缩格式
    ///
    /// # 返回值
    ///
    /// 成功返回压缩结果，失败返回错误。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::appender::rolling::{FileCompressor, CompressionFormat};
    /// use std::path::Path;
    ///
    /// let source = Path::new("logs/app.2025-12-11.log");
    /// let result = FileCompressor::compress(source, CompressionFormat::Gzip)?;
    /// println!("Compressed {} -> {}", result.original_size, result.compressed_size);
    /// ```
    pub fn compress(
        source_path: &Path,
        format: CompressionFormat,
    ) -> Result<CompressionResult, AppenderError> {
        // 如果格式为 None，直接返回
        if format == CompressionFormat::None {
            return Ok(CompressionResult {
                source_path: source_path.to_path_buf(),
                compressed_path: source_path.to_path_buf(),
                status: CompressionStatus::Success,
                original_size: AtomicRoller::file_size(source_path),
                compressed_size: AtomicRoller::file_size(source_path),
            });
        }

        // 检查源文件是否存在
        if !source_path.exists() {
            return Err(AppenderError::Compression(format!(
                "Source file does not exist: {}",
                source_path.display()
            )));
        }

        // 生成压缩后的文件路径
        let compressed_path = Self::get_compressed_path(source_path, format);

        // 检查目标文件是否已存在
        if compressed_path.exists() {
            return Err(AppenderError::Compression(format!(
                "Compressed file already exists: {}",
                compressed_path.display()
            )));
        }

        // 获取原始文件大小
        let original_size = AtomicRoller::file_size(source_path);

        // 执行压缩
        match format {
            CompressionFormat::Gzip => Self::compress_gzip(source_path, &compressed_path)?,
            CompressionFormat::Zstd => Self::compress_zstd(source_path, &compressed_path)?,
            CompressionFormat::None => unreachable!(),
        }

        // 获取压缩后文件大小
        let compressed_size = AtomicRoller::file_size(&compressed_path);

        // 删除源文件
        if let Err(e) = fs::remove_file(source_path) {
            // 如果删除失败，记录警告但不返回错误
            // 因为压缩已经成功完成
            eprintln!(
                "Warning: Failed to remove source file after compression: {} - {}",
                source_path.display(),
                e
            );
        }

        Ok(CompressionResult {
            source_path: source_path.to_path_buf(),
            compressed_path,
            status: CompressionStatus::Success,
            original_size,
            compressed_size,
        })
    }

    /// 后台异步压缩文件
    ///
    /// 在后台线程中执行压缩，不阻塞当前线程。
    /// 适用于日志轮转后的压缩操作，确保不影响当前日志写入。
    ///
    /// # 参数
    ///
    /// * `source_path` - 源文件路径
    /// * `format` - 压缩格式
    ///
    /// # 返回值
    ///
    /// 返回一个接收器，可用于获取压缩结果。
    /// 如果不需要结果，可以忽略返回值。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::appender::rolling::{FileCompressor, CompressionFormat};
    /// use std::path::PathBuf;
    ///
    /// let source = PathBuf::from("logs/app.2025-12-11.log");
    /// let receiver = FileCompressor::compress_background(source, CompressionFormat::Gzip);
    ///
    /// // 可选：等待压缩完成并获取结果
    /// if let Ok(result) = receiver.recv() {
    ///     println!("Compression completed: {:?}", result.status);
    /// }
    /// ```
    pub fn compress_background(
        source_path: PathBuf,
        format: CompressionFormat,
    ) -> mpsc::Receiver<CompressionResult> {
        let (sender, receiver) = mpsc::channel();

        thread::spawn(move || {
            let result = match Self::compress(&source_path, format) {
                Ok(result) => result,
                Err(e) => CompressionResult {
                    source_path: source_path.clone(),
                    compressed_path: Self::get_compressed_path(&source_path, format),
                    status: CompressionStatus::Failed(e.to_string()),
                    original_size: 0,
                    compressed_size: 0,
                },
            };

            // 发送结果，忽略发送失败（接收端可能已关闭）
            let _ = sender.send(result);
        });

        receiver
    }

    /// 后台异步压缩文件（无返回值版本）
    ///
    /// 在后台线程中执行压缩，不等待结果。
    /// 适用于不需要关心压缩结果的场景。
    ///
    /// # 参数
    ///
    /// * `source_path` - 源文件路径
    /// * `format` - 压缩格式
    pub fn compress_background_fire_and_forget(source_path: PathBuf, format: CompressionFormat) {
        thread::spawn(move || {
            if let Err(e) = Self::compress(&source_path, format) {
                eprintln!(
                    "Background compression failed for {}: {}",
                    source_path.display(),
                    e
                );
            }
        });
    }

    /// 使用 gzip 压缩文件
    fn compress_gzip(source_path: &Path, target_path: &Path) -> Result<(), AppenderError> {
        // 打开源文件
        let source_file = File::open(source_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to open source file {}: {}",
                source_path.display(),
                e
            ))
        })?;
        let mut reader = BufReader::with_capacity(Self::BUFFER_SIZE, source_file);

        // 创建目标文件
        let target_file = File::create(target_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to create compressed file {}: {}",
                target_path.display(),
                e
            ))
        })?;
        let writer = BufWriter::with_capacity(Self::BUFFER_SIZE, target_file);

        // 创建 gzip 编码器（使用默认压缩级别）
        let mut encoder = GzEncoder::new(writer, GzCompression::default());

        // 读取并压缩数据
        let mut buffer = vec![0u8; Self::BUFFER_SIZE];
        loop {
            let bytes_read = reader.read(&mut buffer).map_err(|e| {
                AppenderError::Compression(format!("Failed to read source file: {}", e))
            })?;

            if bytes_read == 0 {
                break;
            }

            encoder.write_all(&buffer[..bytes_read]).map_err(|e| {
                AppenderError::Compression(format!("Failed to write compressed data: {}", e))
            })?;
        }

        // 完成压缩
        encoder.finish().map_err(|e| {
            AppenderError::Compression(format!("Failed to finish gzip compression: {}", e))
        })?;

        Ok(())
    }

    /// 使用 zstd 压缩文件
    fn compress_zstd(source_path: &Path, target_path: &Path) -> Result<(), AppenderError> {
        // 打开源文件
        let source_file = File::open(source_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to open source file {}: {}",
                source_path.display(),
                e
            ))
        })?;
        let mut reader = BufReader::with_capacity(Self::BUFFER_SIZE, source_file);

        // 创建目标文件
        let target_file = File::create(target_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to create compressed file {}: {}",
                target_path.display(),
                e
            ))
        })?;
        let writer = BufWriter::with_capacity(Self::BUFFER_SIZE, target_file);

        // 创建 zstd 编码器（使用默认压缩级别 3）
        let mut encoder = zstd::stream::Encoder::new(writer, 3).map_err(|e| {
            AppenderError::Compression(format!("Failed to create zstd encoder: {}", e))
        })?;

        // 读取并压缩数据
        let mut buffer = vec![0u8; Self::BUFFER_SIZE];
        loop {
            let bytes_read = reader.read(&mut buffer).map_err(|e| {
                AppenderError::Compression(format!("Failed to read source file: {}", e))
            })?;

            if bytes_read == 0 {
                break;
            }

            encoder.write_all(&buffer[..bytes_read]).map_err(|e| {
                AppenderError::Compression(format!("Failed to write compressed data: {}", e))
            })?;
        }

        // 完成压缩
        encoder.finish().map_err(|e| {
            AppenderError::Compression(format!("Failed to finish zstd compression: {}", e))
        })?;

        Ok(())
    }

    /// 获取压缩后的文件路径
    ///
    /// 根据压缩格式在源文件路径后添加相应的扩展名。
    ///
    /// # 参数
    ///
    /// * `source_path` - 源文件路径
    /// * `format` - 压缩格式
    ///
    /// # 返回值
    ///
    /// 返回压缩后的文件路径。
    pub fn get_compressed_path(source_path: &Path, format: CompressionFormat) -> PathBuf {
        let extension = format.extension();
        if extension.is_empty() {
            source_path.to_path_buf()
        } else {
            let mut path = source_path.as_os_str().to_owned();
            path.push(extension);
            PathBuf::from(path)
        }
    }

    /// 解压缩文件
    ///
    /// 将压缩文件解压到指定路径。
    ///
    /// # 参数
    ///
    /// * `compressed_path` - 压缩文件路径
    /// * `target_path` - 解压后的目标路径
    /// * `format` - 压缩格式
    ///
    /// # 返回值
    ///
    /// 成功返回 `Ok(())`，失败返回错误。
    pub fn decompress(
        compressed_path: &Path,
        target_path: &Path,
        format: CompressionFormat,
    ) -> Result<(), AppenderError> {
        // 如果格式为 None，直接复制文件
        if format == CompressionFormat::None {
            fs::copy(compressed_path, target_path)
                .map_err(|e| AppenderError::Compression(format!("Failed to copy file: {}", e)))?;
            return Ok(());
        }

        // 检查源文件是否存在
        if !compressed_path.exists() {
            return Err(AppenderError::Compression(format!(
                "Compressed file does not exist: {}",
                compressed_path.display()
            )));
        }

        match format {
            CompressionFormat::Gzip => Self::decompress_gzip(compressed_path, target_path),
            CompressionFormat::Zstd => Self::decompress_zstd(compressed_path, target_path),
            CompressionFormat::None => unreachable!(),
        }
    }

    /// 使用 gzip 解压文件
    fn decompress_gzip(compressed_path: &Path, target_path: &Path) -> Result<(), AppenderError> {
        use flate2::read::GzDecoder;

        // 打开压缩文件
        let compressed_file = File::open(compressed_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to open compressed file {}: {}",
                compressed_path.display(),
                e
            ))
        })?;
        let reader = BufReader::with_capacity(Self::BUFFER_SIZE, compressed_file);
        let mut decoder = GzDecoder::new(reader);

        // 创建目标文件
        let target_file = File::create(target_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to create target file {}: {}",
                target_path.display(),
                e
            ))
        })?;
        let mut writer = BufWriter::with_capacity(Self::BUFFER_SIZE, target_file);

        // 解压数据
        let mut buffer = vec![0u8; Self::BUFFER_SIZE];
        loop {
            let bytes_read = decoder.read(&mut buffer).map_err(|e| {
                AppenderError::Compression(format!("Failed to read compressed data: {}", e))
            })?;

            if bytes_read == 0 {
                break;
            }

            writer.write_all(&buffer[..bytes_read]).map_err(|e| {
                AppenderError::Compression(format!("Failed to write decompressed data: {}", e))
            })?;
        }

        writer.flush().map_err(|e| {
            AppenderError::Compression(format!("Failed to flush decompressed data: {}", e))
        })?;

        Ok(())
    }

    /// 使用 zstd 解压文件
    fn decompress_zstd(compressed_path: &Path, target_path: &Path) -> Result<(), AppenderError> {
        // 打开压缩文件
        let compressed_file = File::open(compressed_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to open compressed file {}: {}",
                compressed_path.display(),
                e
            ))
        })?;
        let reader = BufReader::with_capacity(Self::BUFFER_SIZE, compressed_file);
        let mut decoder = zstd::stream::Decoder::new(reader).map_err(|e| {
            AppenderError::Compression(format!("Failed to create zstd decoder: {}", e))
        })?;

        // 创建目标文件
        let target_file = File::create(target_path).map_err(|e| {
            AppenderError::Compression(format!(
                "Failed to create target file {}: {}",
                target_path.display(),
                e
            ))
        })?;
        let mut writer = BufWriter::with_capacity(Self::BUFFER_SIZE, target_file);

        // 解压数据
        let mut buffer = vec![0u8; Self::BUFFER_SIZE];
        loop {
            let bytes_read = decoder.read(&mut buffer).map_err(|e| {
                AppenderError::Compression(format!("Failed to read compressed data: {}", e))
            })?;

            if bytes_read == 0 {
                break;
            }

            writer.write_all(&buffer[..bytes_read]).map_err(|e| {
                AppenderError::Compression(format!("Failed to write decompressed data: {}", e))
            })?;
        }

        writer.flush().map_err(|e| {
            AppenderError::Compression(format!("Failed to flush decompressed data: {}", e))
        })?;

        Ok(())
    }
}

// ============================================================================
// 保留期限管理
// ============================================================================

/// 最小保留天数
///
/// 根据需求 F023，日志文件最小保留期限为 30 天。
pub const MIN_RETENTION_DAYS: u32 = 30;

/// 清理结果
///
/// 包含过期文件清理操作的结果信息。
#[derive(Debug, Clone, Default)]
pub struct CleanupResult {
    /// 删除的文件数量
    pub deleted_count: usize,
    /// 删除的文件路径列表
    pub deleted_files: Vec<PathBuf>,
    /// 删除失败的文件数量
    pub failed_count: usize,
    /// 删除失败的文件及错误信息
    pub failed_files: Vec<(PathBuf, String)>,
    /// 释放的磁盘空间（字节）
    pub freed_bytes: u64,
}

impl CleanupResult {
    /// 创建一个新的清理结果
    pub fn new() -> Self {
        Self::default()
    }

    /// 记录成功删除的文件
    pub fn add_deleted(&mut self, path: PathBuf, size: u64) {
        self.deleted_count += 1;
        self.deleted_files.push(path);
        self.freed_bytes += size;
    }

    /// 记录删除失败的文件
    pub fn add_failed(&mut self, path: PathBuf, error: String) {
        self.failed_count += 1;
        self.failed_files.push((path, error));
    }

    /// 检查是否有删除失败的文件
    pub fn has_failures(&self) -> bool {
        self.failed_count > 0
    }

    /// 检查是否成功删除了文件
    pub fn has_deletions(&self) -> bool {
        self.deleted_count > 0
    }
}

/// 保留期限管理器
///
/// 负责管理日志文件的保留期限，自动清理过期的日志文件。
///
/// # 功能特性
///
/// - 支持配置保留天数（最小 30 天）
/// - 自动识别轮转的日志文件
/// - 支持同步和后台异步清理
/// - 提供详细的清理结果报告
///
/// # 文件匹配规则
///
/// 管理器会匹配以下格式的轮转日志文件：
/// - `{base_name}.{YYYY-MM-DD}.{sequence}.log`
/// - `{base_name}.{YYYY-MM-DD}.{sequence}.log.gz`
/// - `{base_name}.{YYYY-MM-DD}.{sequence}.log.zst`
///
/// # Requirements
///
/// 此结构体满足以下需求：
/// - F023.1: 日志文件最小保留 30 天
/// - F023.2: 支持可配置的保留期限（最小 30 天）
/// - F023.3: 超过保留期限的日志文件自动删除
#[derive(Debug, Clone)]
pub struct RetentionManager {
    /// 保留天数（最小 30 天）
    retention_days: u32,
}

impl RetentionManager {
    /// 创建一个新的保留期限管理器
    ///
    /// # 参数
    ///
    /// * `retention_days` - 保留天数，如果小于 30 天则自动调整为 30 天
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::appender::rolling::RetentionManager;
    ///
    /// // 创建保留 60 天的管理器
    /// let manager = RetentionManager::new(60);
    ///
    /// // 如果指定小于 30 天，会自动调整为 30 天
    /// let manager = RetentionManager::new(10);
    /// assert_eq!(manager.retention_days(), 30);
    /// ```
    pub fn new(retention_days: u32) -> Self {
        Self {
            retention_days: retention_days.max(MIN_RETENTION_DAYS),
        }
    }

    /// 获取保留天数
    pub fn retention_days(&self) -> u32 {
        self.retention_days
    }

    /// 清理过期的日志文件
    ///
    /// 扫描指定目录，删除超过保留期限的轮转日志文件。
    ///
    /// # 参数
    ///
    /// * `log_dir` - 日志文件所在目录
    /// * `base_name` - 日志文件基础名称（不含扩展名）
    ///
    /// # 返回值
    ///
    /// 返回清理结果，包含删除的文件数量和释放的空间。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::appender::rolling::RetentionManager;
    /// use std::path::Path;
    ///
    /// let manager = RetentionManager::new(30);
    /// let result = manager.cleanup_expired_files(Path::new("logs"), "app");
    ///
    /// println!("Deleted {} files, freed {} bytes",
    ///     result.deleted_count, result.freed_bytes);
    /// ```
    pub fn cleanup_expired_files(&self, log_dir: &Path, base_name: &str) -> CleanupResult {
        let mut result = CleanupResult::new();

        // 获取当前日期
        let current_date = match time::OffsetDateTime::now_local() {
            Ok(dt) => dt.date(),
            Err(_) => time::OffsetDateTime::now_utc().date(),
        };

        // 计算过期日期阈值
        let expiry_date = match self.calculate_expiry_date(current_date) {
            Some(date) => date,
            None => {
                // 无法计算过期日期，返回空结果
                return result;
            }
        };

        // 扫描目录中的文件
        let entries = match fs::read_dir(log_dir) {
            Ok(entries) => entries,
            Err(e) => {
                eprintln!(
                    "Warning: Failed to read log directory {}: {}",
                    log_dir.display(),
                    e
                );
                return result;
            }
        };

        // 遍历文件
        for entry in entries.flatten() {
            let path = entry.path();

            // 跳过目录
            if path.is_dir() {
                continue;
            }

            // 检查文件名是否匹配轮转日志格式
            if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                if let Some(file_date) = self.extract_date_from_filename(file_name, base_name) {
                    // 检查文件是否过期
                    if file_date < expiry_date {
                        // 获取文件大小
                        let file_size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0);

                        // 删除文件
                        match fs::remove_file(&path) {
                            Ok(()) => {
                                result.add_deleted(path, file_size);
                            }
                            Err(e) => {
                                result.add_failed(path, e.to_string());
                            }
                        }
                    }
                }
            }
        }

        result
    }

    /// 后台异步清理过期文件
    ///
    /// 在后台线程中执行清理操作，不阻塞当前线程。
    ///
    /// # 参数
    ///
    /// * `log_dir` - 日志文件所在目录
    /// * `base_name` - 日志文件基础名称
    /// * `retention_days` - 保留天数
    ///
    /// # 返回值
    ///
    /// 返回一个接收器，可用于获取清理结果。
    ///
    /// # 示例
    ///
    /// ```rust,ignore
    /// use log4r::appender::rolling::RetentionManager;
    /// use std::path::PathBuf;
    ///
    /// let receiver = RetentionManager::cleanup_background(
    ///     PathBuf::from("logs"),
    ///     "app".to_string(),
    ///     30
    /// );
    ///
    /// // 可选：等待清理完成并获取结果
    /// if let Ok(result) = receiver.recv() {
    ///     println!("Cleanup completed: {} files deleted", result.deleted_count);
    /// }
    /// ```
    pub fn cleanup_background(
        log_dir: PathBuf,
        base_name: String,
        retention_days: u32,
    ) -> mpsc::Receiver<CleanupResult> {
        let (sender, receiver) = mpsc::channel();

        thread::spawn(move || {
            let manager = RetentionManager::new(retention_days);
            let result = manager.cleanup_expired_files(&log_dir, &base_name);
            let _ = sender.send(result);
        });

        receiver
    }

    /// 后台异步清理（无返回值版本）
    ///
    /// 在后台线程中执行清理操作，不等待结果。
    ///
    /// # 参数
    ///
    /// * `log_dir` - 日志文件所在目录
    /// * `base_name` - 日志文件基础名称
    /// * `retention_days` - 保留天数
    pub fn cleanup_background_fire_and_forget(
        log_dir: PathBuf,
        base_name: String,
        retention_days: u32,
    ) {
        thread::spawn(move || {
            let manager = RetentionManager::new(retention_days);
            let result = manager.cleanup_expired_files(&log_dir, &base_name);

            if result.has_failures() {
                for (path, error) in &result.failed_files {
                    eprintln!(
                        "Warning: Failed to delete expired log file {}: {}",
                        path.display(),
                        error
                    );
                }
            }
        });
    }

    /// 计算过期日期阈值
    ///
    /// 返回早于此日期的文件应该被删除。
    fn calculate_expiry_date(&self, current_date: Date) -> Option<Date> {
        // 使用 time crate 的日期计算
        // 减去保留天数得到过期日期阈值
        let duration = time::Duration::days(self.retention_days as i64);
        current_date.checked_sub(duration)
    }

    /// 从文件名中提取日期
    ///
    /// 支持以下格式：
    /// - `{base_name}.{YYYY-MM-DD}.{sequence}.log`
    /// - `{base_name}.{YYYY-MM-DD}.{sequence}.log.gz`
    /// - `{base_name}.{YYYY-MM-DD}.{sequence}.log.zst`
    fn extract_date_from_filename(&self, file_name: &str, base_name: &str) -> Option<Date> {
        // 检查文件名是否以 base_name 开头
        if !file_name.starts_with(base_name) {
            return None;
        }

        // 移除 base_name 前缀和后面的点
        let remaining = file_name.strip_prefix(base_name)?.strip_prefix('.')?;

        // 提取日期部分（格式：YYYY-MM-DD）
        // 日期后面应该是 .{sequence}.log 或 .{sequence}.log.gz 等
        if remaining.len() < 10 {
            return None;
        }

        let date_str = &remaining[..10];

        // 验证日期格式
        if !Self::is_valid_date_format(date_str) {
            return None;
        }

        // 解析日期
        Self::parse_date(date_str)
    }

    /// 验证日期格式是否为 YYYY-MM-DD
    fn is_valid_date_format(s: &str) -> bool {
        if s.len() != 10 {
            return false;
        }

        let chars: Vec<char> = s.chars().collect();

        // 检查格式：YYYY-MM-DD
        chars[0].is_ascii_digit()
            && chars[1].is_ascii_digit()
            && chars[2].is_ascii_digit()
            && chars[3].is_ascii_digit()
            && chars[4] == '-'
            && chars[5].is_ascii_digit()
            && chars[6].is_ascii_digit()
            && chars[7] == '-'
            && chars[8].is_ascii_digit()
            && chars[9].is_ascii_digit()
    }

    /// 解析日期字符串
    fn parse_date(date_str: &str) -> Option<Date> {
        // 解析 YYYY-MM-DD 格式
        let parts: Vec<&str> = date_str.split('-').collect();
        if parts.len() != 3 {
            return None;
        }

        let year: i32 = parts[0].parse().ok()?;
        let month: u8 = parts[1].parse().ok()?;
        let day: u8 = parts[2].parse().ok()?;

        let month = time::Month::try_from(month).ok()?;
        Date::from_calendar_date(year, month, day).ok()
    }

    /// 获取目录中所有匹配的轮转日志文件
    ///
    /// # 参数
    ///
    /// * `log_dir` - 日志文件所在目录
    /// * `base_name` - 日志文件基础名称
    ///
    /// # 返回值
    ///
    /// 返回匹配的文件路径和对应日期的列表。
    pub fn list_rolled_files(&self, log_dir: &Path, base_name: &str) -> Vec<(PathBuf, Date)> {
        let mut files = Vec::new();

        let entries = match fs::read_dir(log_dir) {
            Ok(entries) => entries,
            Err(_) => return files,
        };

        for entry in entries.flatten() {
            let path = entry.path();

            if path.is_dir() {
                continue;
            }

            if let Some(file_name) = path.file_name().and_then(|n| n.to_str()) {
                if let Some(date) = self.extract_date_from_filename(file_name, base_name) {
                    files.push((path, date));
                }
            }
        }

        // 按日期排序（最新的在前）
        files.sort_by(|a, b| b.1.cmp(&a.1));

        files
    }

    /// 获取过期的文件列表
    ///
    /// # 参数
    ///
    /// * `log_dir` - 日志文件所在目录
    /// * `base_name` - 日志文件基础名称
    ///
    /// # 返回值
    ///
    /// 返回过期文件的路径列表。
    pub fn list_expired_files(&self, log_dir: &Path, base_name: &str) -> Vec<PathBuf> {
        let current_date = match time::OffsetDateTime::now_local() {
            Ok(dt) => dt.date(),
            Err(_) => time::OffsetDateTime::now_utc().date(),
        };

        let expiry_date = match self.calculate_expiry_date(current_date) {
            Some(date) => date,
            None => return Vec::new(),
        };

        self.list_rolled_files(log_dir, base_name)
            .into_iter()
            .filter(|(_, date)| *date < expiry_date)
            .map(|(path, _)| path)
            .collect()
    }
}

impl Default for RetentionManager {
    fn default() -> Self {
        Self::new(MIN_RETENTION_DAYS)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;
    use time::{Date, Month, Time};

    fn create_test_time(year: i32, month: u8, day: u8) -> OffsetDateTime {
        OffsetDateTime::new_utc(
            Date::from_calendar_date(year, Month::try_from(month).unwrap(), day).unwrap(),
            Time::from_hms(12, 0, 0).unwrap(),
        )
    }

    // ========================================================================
    // CompressionFormat 测试
    // ========================================================================

    #[test]
    fn test_compression_format_extension() {
        assert_eq!(CompressionFormat::None.extension(), "");
        assert_eq!(CompressionFormat::Gzip.extension(), ".gz");
        assert_eq!(CompressionFormat::Zstd.extension(), ".zst");
    }

    #[test]
    fn test_compression_format_parse() {
        assert_eq!(
            CompressionFormat::parse("none"),
            Some(CompressionFormat::None)
        );
        assert_eq!(CompressionFormat::parse(""), Some(CompressionFormat::None));
        assert_eq!(
            CompressionFormat::parse("gzip"),
            Some(CompressionFormat::Gzip)
        );
        assert_eq!(
            CompressionFormat::parse("gz"),
            Some(CompressionFormat::Gzip)
        );
        assert_eq!(
            CompressionFormat::parse("GZIP"),
            Some(CompressionFormat::Gzip)
        );
        assert_eq!(
            CompressionFormat::parse("zstd"),
            Some(CompressionFormat::Zstd)
        );
        assert_eq!(
            CompressionFormat::parse("zst"),
            Some(CompressionFormat::Zstd)
        );
        assert_eq!(CompressionFormat::parse("invalid"), None);
    }

    #[test]
    fn test_compression_format_as_str() {
        assert_eq!(CompressionFormat::None.as_str(), "none");
        assert_eq!(CompressionFormat::Gzip.as_str(), "gzip");
        assert_eq!(CompressionFormat::Zstd.as_str(), "zstd");
    }

    #[test]
    fn test_compression_format_display() {
        assert_eq!(format!("{}", CompressionFormat::None), "none");
        assert_eq!(format!("{}", CompressionFormat::Gzip), "gzip");
        assert_eq!(format!("{}", CompressionFormat::Zstd), "zstd");
    }

    #[test]
    fn test_compression_format_default() {
        assert_eq!(CompressionFormat::default(), CompressionFormat::None);
    }

    // ========================================================================
    // TimeAndSizeRollingPolicy 测试
    // ========================================================================

    #[test]
    fn test_policy_new() {
        let policy =
            TimeAndSizeRollingPolicy::new(1, 100 * 1024 * 1024, 30, CompressionFormat::Gzip);

        assert_eq!(policy.time_interval_days(), 1);
        assert_eq!(policy.max_size(), 100 * 1024 * 1024);
        assert_eq!(policy.max_history_days(), 30);
        assert_eq!(policy.compression(), CompressionFormat::Gzip);
    }

    #[test]
    fn test_policy_min_values() {
        // 时间间隔最小为 1 天
        let policy = TimeAndSizeRollingPolicy::new(0, 1024, 10, CompressionFormat::None);
        assert_eq!(policy.time_interval_days(), 1);

        // 保留天数最小为 30 天
        assert_eq!(policy.max_history_days(), 30);
    }

    #[test]
    fn test_policy_default() {
        let policy = TimeAndSizeRollingPolicy::default();

        assert_eq!(policy.time_interval_days(), 1);
        assert_eq!(policy.max_size(), 10 * 1024 * 1024); // 10MB
        assert_eq!(policy.max_history_days(), 30);
        assert_eq!(policy.compression(), CompressionFormat::None);
    }

    #[test]
    fn test_policy_builder() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .time_interval_days(7)
            .max_size(50 * 1024 * 1024)
            .max_history_days(60)
            .compression(CompressionFormat::Zstd)
            .build();

        assert_eq!(policy.time_interval_days(), 7);
        assert_eq!(policy.max_size(), 50 * 1024 * 1024);
        assert_eq!(policy.max_history_days(), 60);
        assert_eq!(policy.compression(), CompressionFormat::Zstd);
    }

    #[test]
    fn test_policy_builder_default() {
        let builder = TimeAndSizeRollingPolicyBuilder::default();
        let policy = builder.build();

        assert_eq!(policy.time_interval_days(), 1);
        assert_eq!(policy.max_size(), 10 * 1024 * 1024); // 10MB
    }

    #[test]
    fn test_should_roll_by_size() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .max_size(1024) // 1KB
            .build();

        let current_time = create_test_time(2025, 12, 11);

        // 小于阈值，不轮转
        assert!(!policy.should_roll(512, current_time, None));

        // 等于阈值，轮转
        assert!(policy.should_roll(1024, current_time, None));

        // 大于阈值，轮转
        assert!(policy.should_roll(2048, current_time, None));
    }

    #[test]
    fn test_should_roll_by_time() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .time_interval_days(1)
            .max_size(u64::MAX) // 禁用大小轮转
            .build();

        let last_roll = create_test_time(2025, 12, 10);
        let current_same_day = create_test_time(2025, 12, 10);
        let current_next_day = create_test_time(2025, 12, 11);
        let current_two_days = create_test_time(2025, 12, 12);

        // 同一天，不轮转
        assert!(!policy.should_roll(0, current_same_day, Some(last_roll)));

        // 第二天，轮转
        assert!(policy.should_roll(0, current_next_day, Some(last_roll)));

        // 两天后，轮转
        assert!(policy.should_roll(0, current_two_days, Some(last_roll)));
    }

    #[test]
    fn test_should_roll_by_time_interval() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .time_interval_days(7) // 每周轮转
            .max_size(u64::MAX)
            .build();

        let last_roll = create_test_time(2025, 12, 1);
        let current_3_days = create_test_time(2025, 12, 4);
        let current_7_days = create_test_time(2025, 12, 8);
        let current_10_days = create_test_time(2025, 12, 11);

        // 3 天后，不轮转
        assert!(!policy.should_roll(0, current_3_days, Some(last_roll)));

        // 7 天后，轮转
        assert!(policy.should_roll(0, current_7_days, Some(last_roll)));

        // 10 天后，轮转
        assert!(policy.should_roll(0, current_10_days, Some(last_roll)));
    }

    #[test]
    fn test_should_roll_no_last_time() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .time_interval_days(1)
            .max_size(u64::MAX)
            .build();

        let current_time = create_test_time(2025, 12, 11);

        // 没有上次轮转时间，不基于时间轮转
        assert!(!policy.should_roll(0, current_time, None));
    }

    #[test]
    fn test_should_roll_mixed() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .time_interval_days(1)
            .max_size(1024)
            .build();

        let last_roll = create_test_time(2025, 12, 10);
        let current_same_day = create_test_time(2025, 12, 10);

        // 同一天但大小超限，轮转
        assert!(policy.should_roll(2048, current_same_day, Some(last_roll)));
    }

    #[test]
    fn test_roll_file_name_basic() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .compression(CompressionFormat::None)
            .build();

        let timestamp = create_test_time(2025, 12, 11);

        // 序号从 1 开始，始终显示
        let name = policy.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log");

        let name = policy.roll_file_name("app.log", timestamp, 2);
        assert_eq!(name, "app.2025-12-11.2.log");

        let name = policy.roll_file_name("app.log", timestamp, 5);
        assert_eq!(name, "app.2025-12-11.5.log");
    }

    #[test]
    fn test_roll_file_name_with_compression() {
        let policy_gzip = TimeAndSizeRollingPolicy::builder()
            .compression(CompressionFormat::Gzip)
            .build();

        let policy_zstd = TimeAndSizeRollingPolicy::builder()
            .compression(CompressionFormat::Zstd)
            .build();

        let timestamp = create_test_time(2025, 12, 11);

        // Gzip 压缩
        let name = policy_gzip.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log.gz");

        // Zstd 压缩
        let name = policy_zstd.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log.zst");
    }

    #[test]
    fn test_roll_file_name_no_extension() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .compression(CompressionFormat::None)
            .build();

        let timestamp = create_test_time(2025, 12, 11);

        // 没有扩展名的文件
        let name = policy.roll_file_name("app", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log");
    }

    #[test]
    fn test_roll_file_name_txt_extension() {
        let policy = TimeAndSizeRollingPolicy::builder()
            .compression(CompressionFormat::None)
            .build();

        let timestamp = create_test_time(2025, 12, 11);

        // .txt 扩展名
        let name = policy.roll_file_name("app.txt", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.txt");
    }

    #[test]
    fn test_policy_name() {
        let policy = TimeAndSizeRollingPolicy::default();
        assert_eq!(policy.name(), "TimeAndSizeRollingPolicy");
    }

    // ========================================================================
    // AtomicRoller 测试
    // ========================================================================

    #[test]
    fn test_atomic_roller_roll() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let target = temp_dir.path().join("test.2025-12-11.log");

        // 创建源文件
        fs::write(&source, "test content").unwrap();

        // 执行轮转
        let result = AtomicRoller::roll(&source, &target);
        assert!(result.is_ok());

        // 验证结果
        assert!(!source.exists());
        assert!(target.exists());
        assert_eq!(fs::read_to_string(&target).unwrap(), "test content");
    }

    #[test]
    fn test_atomic_roller_roll_source_not_exists() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("nonexistent.log");
        let target = temp_dir.path().join("target.log");

        let result = AtomicRoller::roll(&source, &target);
        assert!(result.is_err());

        match result {
            Err(AppenderError::Rolling(msg)) => {
                assert!(msg.contains("does not exist"));
            }
            _ => panic!("Expected Rolling error"),
        }
    }

    #[test]
    fn test_atomic_roller_roll_target_exists() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("source.log");
        let target = temp_dir.path().join("target.log");

        // 创建源文件和目标文件
        fs::write(&source, "source content").unwrap();
        fs::write(&target, "target content").unwrap();

        let result = AtomicRoller::roll(&source, &target);
        assert!(result.is_err());

        match result {
            Err(AppenderError::Rolling(msg)) => {
                assert!(msg.contains("already exists"));
            }
            _ => panic!("Expected Rolling error"),
        }
    }

    #[test]
    fn test_atomic_roller_roll_creates_parent_dir() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let target = temp_dir.path().join("archive/2025/test.log");

        // 创建源文件
        fs::write(&source, "test content").unwrap();

        // 执行轮转（目标目录不存在）
        let result = AtomicRoller::roll(&source, &target);
        assert!(result.is_ok());

        // 验证目录被创建
        assert!(target.parent().unwrap().exists());
        assert!(target.exists());
    }

    #[test]
    fn test_atomic_roller_roll_with_sequence() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("app.log");
        let policy = TimeAndSizeRollingPolicy::default();
        let timestamp = create_test_time(2025, 12, 11);

        // 创建源文件
        fs::write(&source, "test content").unwrap();

        // 执行轮转
        let result = AtomicRoller::roll_with_sequence(&source, &policy, timestamp);
        assert!(result.is_ok());

        let info = result.unwrap();
        assert_eq!(info.sequence, 1); // 序号从 1 开始
        assert!(info.rolled_path.exists());
        assert!(!source.exists());
    }

    #[test]
    fn test_atomic_roller_roll_with_sequence_increments() {
        let temp_dir = TempDir::new().unwrap();
        let policy = TimeAndSizeRollingPolicy::default();
        let timestamp = create_test_time(2025, 12, 11);

        // 创建第一个轮转文件（序号 1）
        let first_rolled = temp_dir.path().join("app.2025-12-11.1.log");
        fs::write(&first_rolled, "first").unwrap();

        // 创建源文件
        let source = temp_dir.path().join("app.log");
        fs::write(&source, "second").unwrap();

        // 执行轮转，应该使用序号 2
        let result = AtomicRoller::roll_with_sequence(&source, &policy, timestamp);
        assert!(result.is_ok());

        let info = result.unwrap();
        assert_eq!(info.sequence, 2);
        assert!(info.rolled_path.to_string_lossy().contains(".2.log"));
    }

    #[test]
    fn test_atomic_roller_file_size() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        // 文件不存在
        assert_eq!(AtomicRoller::file_size(&file_path), 0);

        // 创建文件
        fs::write(&file_path, "hello world").unwrap();
        assert_eq!(AtomicRoller::file_size(&file_path), 11);
    }

    // ========================================================================
    // RollingConfig 测试
    // ========================================================================

    #[test]
    fn test_rolling_config_default() {
        let config = RollingConfig::default();

        assert_eq!(config.policy, "time_and_size");
        assert_eq!(config.time_interval_days, 1);
        assert_eq!(config.max_size, 10 * 1024 * 1024); // 10MB
        assert_eq!(config.max_history_days, 30);
        assert_eq!(config.compression, CompressionFormat::None);
    }

    #[test]
    fn test_rolling_config_build() {
        let config = RollingConfig {
            policy: "time_and_size".to_string(),
            time_interval_days: 7,
            max_size: 50 * 1024 * 1024,
            max_history_days: 60,
            compression: CompressionFormat::Gzip,
        };

        let policy = config.build();
        assert_eq!(policy.name(), "TimeAndSizeRollingPolicy");
        assert_eq!(policy.max_history_days(), 60);
        assert_eq!(policy.compression(), CompressionFormat::Gzip);
    }

    // ========================================================================
    // 边界情况测试
    // ========================================================================

    #[test]
    fn test_roll_file_name_date_formatting() {
        let policy = TimeAndSizeRollingPolicy::default();

        // 测试单位数月份和日期的格式化
        let timestamp = create_test_time(2025, 1, 5);
        let name = policy.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-01-05.1.log");

        // 测试年末
        let timestamp = create_test_time(2025, 12, 31);
        let name = policy.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-31.1.log");
    }

    #[test]
    fn test_extract_base_name() {
        assert_eq!(
            TimeAndSizeRollingPolicy::extract_base_name("app.log"),
            ("app", ".log")
        );
        assert_eq!(
            TimeAndSizeRollingPolicy::extract_base_name("app.txt"),
            ("app", ".txt")
        );
        assert_eq!(
            TimeAndSizeRollingPolicy::extract_base_name("app"),
            ("app", "")
        );
        assert_eq!(
            TimeAndSizeRollingPolicy::extract_base_name("my.app.log"),
            ("my.app", ".log")
        );
    }

    // ========================================================================
    // TimeRollingPolicy 测试
    // ========================================================================

    #[test]
    fn test_time_policy_default() {
        let policy = TimeRollingPolicy::default();

        assert_eq!(policy.time_interval_days(), 1);
        assert_eq!(policy.max_history_days(), 30);
        assert_eq!(policy.compression(), CompressionFormat::None);
        assert_eq!(policy.name(), "TimeRollingPolicy");
    }

    #[test]
    fn test_time_policy_builder() {
        let policy = TimeRollingPolicy::builder()
            .time_interval_days(7)
            .max_history_days(60)
            .compression(CompressionFormat::Gzip)
            .build();

        assert_eq!(policy.time_interval_days(), 7);
        assert_eq!(policy.max_history_days(), 60);
        assert_eq!(policy.compression(), CompressionFormat::Gzip);
    }

    #[test]
    fn test_time_policy_should_roll() {
        let policy = TimeRollingPolicy::builder().time_interval_days(1).build();

        let last_roll = create_test_time(2025, 12, 10);
        let current_same_day = create_test_time(2025, 12, 10);
        let current_next_day = create_test_time(2025, 12, 11);

        // 同一天，不轮转（忽略大小）
        assert!(!policy.should_roll(u64::MAX, current_same_day, Some(last_roll)));

        // 第二天，轮转（忽略大小）
        assert!(policy.should_roll(0, current_next_day, Some(last_roll)));
    }

    #[test]
    fn test_time_policy_ignores_size() {
        let policy = TimeRollingPolicy::default();

        let last_roll = create_test_time(2025, 12, 10);
        let current_same_day = create_test_time(2025, 12, 10);

        // 即使文件很大，同一天也不轮转
        assert!(!policy.should_roll(u64::MAX, current_same_day, Some(last_roll)));
    }

    #[test]
    fn test_time_policy_roll_file_name() {
        let policy = TimeRollingPolicy::default();
        let timestamp = create_test_time(2025, 12, 11);

        let name = policy.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log");
    }

    // ========================================================================
    // SizeRollingPolicy 测试
    // ========================================================================

    #[test]
    fn test_size_policy_default() {
        let policy = SizeRollingPolicy::default();

        assert_eq!(policy.max_size(), 10 * 1024 * 1024); // 10MB
        assert_eq!(policy.max_history_days(), 30);
        assert_eq!(policy.compression(), CompressionFormat::None);
        assert_eq!(policy.name(), "SizeRollingPolicy");
    }

    #[test]
    fn test_size_policy_builder() {
        let policy = SizeRollingPolicy::builder()
            .max_size(50 * 1024 * 1024)
            .max_history_days(60)
            .compression(CompressionFormat::Zstd)
            .build();

        assert_eq!(policy.max_size(), 50 * 1024 * 1024);
        assert_eq!(policy.max_history_days(), 60);
        assert_eq!(policy.compression(), CompressionFormat::Zstd);
    }

    #[test]
    fn test_size_policy_should_roll() {
        let policy = SizeRollingPolicy::builder()
            .max_size(1024) // 1KB
            .build();

        let current_time = create_test_time(2025, 12, 11);

        // 小于阈值，不轮转
        assert!(!policy.should_roll(512, current_time, None));

        // 等于阈值，轮转
        assert!(policy.should_roll(1024, current_time, None));

        // 大于阈值，轮转
        assert!(policy.should_roll(2048, current_time, None));
    }

    #[test]
    fn test_size_policy_ignores_time() {
        let policy = SizeRollingPolicy::builder()
            .max_size(u64::MAX) // 禁用大小轮转
            .build();

        let last_roll = create_test_time(2025, 1, 1);
        let current_time = create_test_time(2025, 12, 31);

        // 即使过了很长时间，文件小也不轮转
        assert!(!policy.should_roll(0, current_time, Some(last_roll)));
    }

    #[test]
    fn test_size_policy_roll_file_name() {
        let policy = SizeRollingPolicy::default();
        let timestamp = create_test_time(2025, 12, 11);

        let name = policy.roll_file_name("app.log", timestamp, 1);
        assert_eq!(name, "app.2025-12-11.1.log");

        let name = policy.roll_file_name("app.log", timestamp, 3);
        assert_eq!(name, "app.2025-12-11.3.log");
    }

    // ========================================================================
    // FileCompressor 测试
    // ========================================================================

    #[test]
    fn test_compressor_get_compressed_path() {
        let source = Path::new("logs/app.2025-12-11.log");

        // None 格式
        let path = FileCompressor::get_compressed_path(source, CompressionFormat::None);
        assert_eq!(path, PathBuf::from("logs/app.2025-12-11.log"));

        // Gzip 格式
        let path = FileCompressor::get_compressed_path(source, CompressionFormat::Gzip);
        assert_eq!(path, PathBuf::from("logs/app.2025-12-11.log.gz"));

        // Zstd 格式
        let path = FileCompressor::get_compressed_path(source, CompressionFormat::Zstd);
        assert_eq!(path, PathBuf::from("logs/app.2025-12-11.log.zst"));
    }

    #[test]
    fn test_compressor_compress_none() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for compression";

        // 创建源文件
        fs::write(&source, content).unwrap();

        // 使用 None 格式压缩（实际上不压缩）
        let result = FileCompressor::compress(&source, CompressionFormat::None);
        assert!(result.is_ok());

        let result = result.unwrap();
        assert_eq!(result.status, CompressionStatus::Success);
        assert_eq!(result.source_path, source);
        assert_eq!(result.compressed_path, source);
    }

    #[test]
    fn test_compressor_compress_gzip() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for gzip compression\n".repeat(100);

        // 创建源文件
        fs::write(&source, &content).unwrap();
        let original_size = fs::metadata(&source).unwrap().len();

        // 使用 Gzip 压缩
        let result = FileCompressor::compress(&source, CompressionFormat::Gzip);
        assert!(result.is_ok());

        let result = result.unwrap();
        assert_eq!(result.status, CompressionStatus::Success);
        assert_eq!(result.original_size, original_size);
        assert!(result.compressed_size < original_size); // 压缩后应该更小
        assert!(!source.exists()); // 源文件应该被删除
        assert!(result.compressed_path.exists()); // 压缩文件应该存在
        assert!(result.compressed_path.to_string_lossy().ends_with(".gz"));

        // 验证可以解压
        let decompressed = temp_dir.path().join("decompressed.log");
        let decompress_result = FileCompressor::decompress(
            &result.compressed_path,
            &decompressed,
            CompressionFormat::Gzip,
        );
        assert!(decompress_result.is_ok());
        assert_eq!(fs::read_to_string(&decompressed).unwrap(), content);
    }

    #[test]
    fn test_compressor_compress_zstd() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for zstd compression\n".repeat(100);

        // 创建源文件
        fs::write(&source, &content).unwrap();
        let original_size = fs::metadata(&source).unwrap().len();

        // 使用 Zstd 压缩
        let result = FileCompressor::compress(&source, CompressionFormat::Zstd);
        assert!(result.is_ok());

        let result = result.unwrap();
        assert_eq!(result.status, CompressionStatus::Success);
        assert_eq!(result.original_size, original_size);
        assert!(result.compressed_size < original_size); // 压缩后应该更小
        assert!(!source.exists()); // 源文件应该被删除
        assert!(result.compressed_path.exists()); // 压缩文件应该存在
        assert!(result.compressed_path.to_string_lossy().ends_with(".zst"));

        // 验证可以解压
        let decompressed = temp_dir.path().join("decompressed.log");
        let decompress_result = FileCompressor::decompress(
            &result.compressed_path,
            &decompressed,
            CompressionFormat::Zstd,
        );
        assert!(decompress_result.is_ok());
        assert_eq!(fs::read_to_string(&decompressed).unwrap(), content);
    }

    #[test]
    fn test_compressor_compress_source_not_exists() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("nonexistent.log");

        let result = FileCompressor::compress(&source, CompressionFormat::Gzip);
        assert!(result.is_err());

        match result {
            Err(AppenderError::Compression(msg)) => {
                assert!(msg.contains("does not exist"));
            }
            _ => panic!("Expected Compression error"),
        }
    }

    #[test]
    fn test_compressor_compress_target_exists() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let target = temp_dir.path().join("test.log.gz");

        // 创建源文件和目标文件
        fs::write(&source, "source content").unwrap();
        fs::write(&target, "existing compressed").unwrap();

        let result = FileCompressor::compress(&source, CompressionFormat::Gzip);
        assert!(result.is_err());

        match result {
            Err(AppenderError::Compression(msg)) => {
                assert!(msg.contains("already exists"));
            }
            _ => panic!("Expected Compression error"),
        }
    }

    #[test]
    fn test_compressor_compress_background() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for background compression\n".repeat(50);

        // 创建源文件
        fs::write(&source, &content).unwrap();

        // 后台压缩
        let receiver = FileCompressor::compress_background(source.clone(), CompressionFormat::Gzip);

        // 等待压缩完成
        let result = receiver.recv().unwrap();
        assert_eq!(result.status, CompressionStatus::Success);
        assert!(!source.exists());
        assert!(result.compressed_path.exists());
    }

    #[test]
    fn test_compressor_decompress_gzip() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for decompression";

        // 创建并压缩文件
        fs::write(&source, content).unwrap();
        let compress_result = FileCompressor::compress(&source, CompressionFormat::Gzip).unwrap();

        // 解压文件
        let decompressed = temp_dir.path().join("decompressed.log");
        let result = FileCompressor::decompress(
            &compress_result.compressed_path,
            &decompressed,
            CompressionFormat::Gzip,
        );
        assert!(result.is_ok());

        // 验证内容
        assert_eq!(fs::read_to_string(&decompressed).unwrap(), content);
    }

    #[test]
    fn test_compressor_decompress_zstd() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("test.log");
        let content = "test content for zstd decompression";

        // 创建并压缩文件
        fs::write(&source, content).unwrap();
        let compress_result = FileCompressor::compress(&source, CompressionFormat::Zstd).unwrap();

        // 解压文件
        let decompressed = temp_dir.path().join("decompressed.log");
        let result = FileCompressor::decompress(
            &compress_result.compressed_path,
            &decompressed,
            CompressionFormat::Zstd,
        );
        assert!(result.is_ok());

        // 验证内容
        assert_eq!(fs::read_to_string(&decompressed).unwrap(), content);
    }

    #[test]
    fn test_compressor_decompress_source_not_exists() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("nonexistent.log.gz");
        let target = temp_dir.path().join("target.log");

        let result = FileCompressor::decompress(&source, &target, CompressionFormat::Gzip);
        assert!(result.is_err());

        match result {
            Err(AppenderError::Compression(msg)) => {
                assert!(msg.contains("does not exist"));
            }
            _ => panic!("Expected Compression error"),
        }
    }

    #[test]
    fn test_compression_status() {
        assert_eq!(CompressionStatus::Success, CompressionStatus::Success);
        assert_eq!(
            CompressionStatus::Failed("error".to_string()),
            CompressionStatus::Failed("error".to_string())
        );
        assert_eq!(CompressionStatus::InProgress, CompressionStatus::InProgress);

        // 不同状态不相等
        assert_ne!(CompressionStatus::Success, CompressionStatus::InProgress);
    }

    #[test]
    fn test_compressor_large_file() {
        let temp_dir = TempDir::new().unwrap();
        let source = temp_dir.path().join("large.log");

        // 创建一个较大的文件（约 1MB）
        let line = "This is a test log line with some content for compression testing.\n";
        let content = line.repeat(15000); // 约 1MB

        fs::write(&source, &content).unwrap();
        let original_size = fs::metadata(&source).unwrap().len();

        // Gzip 压缩
        let result = FileCompressor::compress(&source, CompressionFormat::Gzip);
        assert!(result.is_ok());

        let result = result.unwrap();
        assert!(result.compressed_size < original_size);

        // 验证压缩比（文本文件通常能压缩到原来的 10% 以下）
        let compression_ratio = result.compressed_size as f64 / original_size as f64;
        assert!(
            compression_ratio < 0.2,
            "Compression ratio should be less than 20%"
        );
    }

    // ========================================================================
    // RetentionManager 测试
    // ========================================================================

    #[test]
    fn test_retention_manager_new() {
        // 正常创建
        let manager = RetentionManager::new(60);
        assert_eq!(manager.retention_days(), 60);

        // 小于最小值时自动调整为 30 天
        let manager = RetentionManager::new(10);
        assert_eq!(manager.retention_days(), MIN_RETENTION_DAYS);

        // 等于最小值
        let manager = RetentionManager::new(30);
        assert_eq!(manager.retention_days(), 30);
    }

    #[test]
    fn test_retention_manager_default() {
        let manager = RetentionManager::default();
        assert_eq!(manager.retention_days(), MIN_RETENTION_DAYS);
    }

    #[test]
    fn test_retention_manager_min_retention_days() {
        // 验证最小保留天数常量
        assert_eq!(MIN_RETENTION_DAYS, 30);
    }

    #[test]
    fn test_retention_manager_extract_date_from_filename() {
        let manager = RetentionManager::new(30);

        // 标准格式
        let date = manager.extract_date_from_filename("app.2025-12-11.1.log", "app");
        assert!(date.is_some());
        let date = date.unwrap();
        assert_eq!(date.year(), 2025);
        assert_eq!(date.month() as u8, 12);
        assert_eq!(date.day(), 11);

        // 带 gzip 压缩扩展名
        let date = manager.extract_date_from_filename("app.2025-12-11.1.log.gz", "app");
        assert!(date.is_some());

        // 带 zstd 压缩扩展名
        let date = manager.extract_date_from_filename("app.2025-12-11.1.log.zst", "app");
        assert!(date.is_some());

        // 多位序号
        let date = manager.extract_date_from_filename("app.2025-12-11.123.log", "app");
        assert!(date.is_some());

        // 不匹配的 base_name
        let date = manager.extract_date_from_filename("other.2025-12-11.1.log", "app");
        assert!(date.is_none());

        // 无效的日期格式
        let date = manager.extract_date_from_filename("app.2025-13-11.1.log", "app");
        assert!(date.is_none()); // 月份 13 无效

        // 太短的文件名
        let date = manager.extract_date_from_filename("app.log", "app");
        assert!(date.is_none());

        // 当前日志文件（不是轮转文件）
        let date = manager.extract_date_from_filename("app.log", "app");
        assert!(date.is_none());
    }

    #[test]
    fn test_retention_manager_is_valid_date_format() {
        // 有效格式
        assert!(RetentionManager::is_valid_date_format("2025-12-11"));
        assert!(RetentionManager::is_valid_date_format("2025-01-01"));
        assert!(RetentionManager::is_valid_date_format("1999-12-31"));

        // 无效格式
        assert!(!RetentionManager::is_valid_date_format("2025/12/11")); // 错误的分隔符
        assert!(!RetentionManager::is_valid_date_format("25-12-11")); // 年份太短
        assert!(!RetentionManager::is_valid_date_format("2025-1-11")); // 月份太短
        assert!(!RetentionManager::is_valid_date_format("2025-12-1")); // 日期太短
        assert!(!RetentionManager::is_valid_date_format("20251211")); // 没有分隔符
        assert!(!RetentionManager::is_valid_date_format("")); // 空字符串
    }

    #[test]
    fn test_retention_manager_parse_date() {
        // 有效日期
        let date = RetentionManager::parse_date("2025-12-11");
        assert!(date.is_some());
        let date = date.unwrap();
        assert_eq!(date.year(), 2025);
        assert_eq!(date.month() as u8, 12);
        assert_eq!(date.day(), 11);

        // 边界日期
        let date = RetentionManager::parse_date("2025-01-01");
        assert!(date.is_some());

        let date = RetentionManager::parse_date("2025-12-31");
        assert!(date.is_some());

        // 无效日期（月份超出范围）
        let date = RetentionManager::parse_date("2025-13-01");
        assert!(date.is_none());

        // 无效日期（日期超出范围）
        let date = RetentionManager::parse_date("2025-02-30");
        assert!(date.is_none());
    }

    #[test]
    fn test_retention_manager_calculate_expiry_date() {
        let manager = RetentionManager::new(30);
        let current_date = Date::from_calendar_date(2025, Month::December, 11).unwrap();

        let expiry_date = manager.calculate_expiry_date(current_date);
        assert!(expiry_date.is_some());

        let expiry_date = expiry_date.unwrap();
        // 2025-12-11 减去 30 天 = 2025-11-11
        assert_eq!(expiry_date.year(), 2025);
        assert_eq!(expiry_date.month() as u8, 11);
        assert_eq!(expiry_date.day(), 11);
    }

    #[test]
    fn test_retention_manager_cleanup_expired_files() {
        let temp_dir = TempDir::new().unwrap();
        let manager = RetentionManager::new(30);

        // 创建一些测试文件
        // 过期文件（超过 30 天）
        let old_file = temp_dir.path().join("app.2020-01-01.1.log");
        fs::write(&old_file, "old content").unwrap();

        let old_file_gz = temp_dir.path().join("app.2020-01-02.1.log.gz");
        fs::write(&old_file_gz, "old compressed content").unwrap();

        // 新文件（不应该被删除）
        // 使用当前日期
        let today = time::OffsetDateTime::now_utc().date();
        let new_file_name = format!(
            "app.{:04}-{:02}-{:02}.1.log",
            today.year(),
            today.month() as u8,
            today.day()
        );
        let new_file = temp_dir.path().join(&new_file_name);
        fs::write(&new_file, "new content").unwrap();

        // 当前日志文件（不是轮转文件，不应该被删除）
        let current_file = temp_dir.path().join("app.log");
        fs::write(&current_file, "current content").unwrap();

        // 执行清理
        let result = manager.cleanup_expired_files(temp_dir.path(), "app");

        // 验证结果
        assert_eq!(result.deleted_count, 2); // 两个过期文件被删除
        assert!(!old_file.exists());
        assert!(!old_file_gz.exists());
        assert!(new_file.exists()); // 新文件保留
        assert!(current_file.exists()); // 当前文件保留
    }

    #[test]
    fn test_retention_manager_cleanup_empty_directory() {
        let temp_dir = TempDir::new().unwrap();
        let manager = RetentionManager::new(30);

        // 空目录
        let result = manager.cleanup_expired_files(temp_dir.path(), "app");

        assert_eq!(result.deleted_count, 0);
        assert_eq!(result.failed_count, 0);
        assert!(!result.has_deletions());
        assert!(!result.has_failures());
    }

    #[test]
    fn test_retention_manager_cleanup_nonexistent_directory() {
        let manager = RetentionManager::new(30);

        // 不存在的目录
        let result = manager.cleanup_expired_files(Path::new("/nonexistent/path"), "app");

        assert_eq!(result.deleted_count, 0);
        assert_eq!(result.failed_count, 0);
    }

    #[test]
    fn test_retention_manager_list_rolled_files() {
        let temp_dir = TempDir::new().unwrap();
        let manager = RetentionManager::new(30);

        // 创建一些轮转文件
        let file1 = temp_dir.path().join("app.2025-12-11.1.log");
        let file2 = temp_dir.path().join("app.2025-12-10.1.log");
        let file3 = temp_dir.path().join("app.2025-12-09.1.log.gz");
        let current = temp_dir.path().join("app.log");
        let other = temp_dir.path().join("other.2025-12-11.1.log");

        fs::write(&file1, "content").unwrap();
        fs::write(&file2, "content").unwrap();
        fs::write(&file3, "content").unwrap();
        fs::write(&current, "content").unwrap();
        fs::write(&other, "content").unwrap();

        // 列出轮转文件
        let files = manager.list_rolled_files(temp_dir.path(), "app");

        // 应该只包含 app 的轮转文件，不包含当前文件和其他应用的文件
        assert_eq!(files.len(), 3);

        // 验证按日期排序（最新的在前）
        assert_eq!(files[0].1.day(), 11);
        assert_eq!(files[1].1.day(), 10);
        assert_eq!(files[2].1.day(), 9);
    }

    #[test]
    fn test_retention_manager_list_expired_files() {
        let temp_dir = TempDir::new().unwrap();
        let manager = RetentionManager::new(30);

        // 创建过期文件
        let old_file = temp_dir.path().join("app.2020-01-01.1.log");
        fs::write(&old_file, "content").unwrap();

        // 创建新文件
        let today = time::OffsetDateTime::now_utc().date();
        let new_file_name = format!(
            "app.{:04}-{:02}-{:02}.1.log",
            today.year(),
            today.month() as u8,
            today.day()
        );
        let new_file = temp_dir.path().join(&new_file_name);
        fs::write(&new_file, "content").unwrap();

        // 列出过期文件
        let expired = manager.list_expired_files(temp_dir.path(), "app");

        assert_eq!(expired.len(), 1);
        assert_eq!(expired[0], old_file);
    }

    #[test]
    fn test_retention_manager_cleanup_background() {
        let temp_dir = TempDir::new().unwrap();

        // 创建过期文件
        let old_file = temp_dir.path().join("app.2020-01-01.1.log");
        fs::write(&old_file, "old content").unwrap();

        // 后台清理
        let receiver = RetentionManager::cleanup_background(
            temp_dir.path().to_path_buf(),
            "app".to_string(),
            30,
        );

        // 等待清理完成
        let result = receiver.recv().unwrap();

        assert_eq!(result.deleted_count, 1);
        assert!(!old_file.exists());
    }

    #[test]
    fn test_cleanup_result() {
        let mut result = CleanupResult::new();

        // 初始状态
        assert_eq!(result.deleted_count, 0);
        assert_eq!(result.failed_count, 0);
        assert_eq!(result.freed_bytes, 0);
        assert!(!result.has_deletions());
        assert!(!result.has_failures());

        // 添加删除成功的文件
        result.add_deleted(PathBuf::from("test1.log"), 1024);
        assert_eq!(result.deleted_count, 1);
        assert_eq!(result.freed_bytes, 1024);
        assert!(result.has_deletions());

        // 添加删除失败的文件
        result.add_failed(PathBuf::from("test2.log"), "Permission denied".to_string());
        assert_eq!(result.failed_count, 1);
        assert!(result.has_failures());
    }
}
