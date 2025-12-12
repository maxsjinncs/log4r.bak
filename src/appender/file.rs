//! 文件 Appender
//!
//! 实现文件日志输出，支持异步写入和缓冲优化。
//!
//! # 功能特性
//!
//! - 异步文件写入
//! - 缓冲写入优化
//! - 文件权限设置
//! - 自动创建目录
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::appender::file::FileAppender;
//! use log4r::appender::Appender;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建文件 Appender
//! let appender = FileAppender::builder()
//!     .name("file")
//!     .path("logs/app.log")
//!     .buffer_size(8192)
//!     .build()
//!     .await?;
//!
//! // 写入日志
//! let event = LogEvent::new(Level::Info, "my_app", "Hello, world!");
//! appender.append(&event).await?;
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F013: 文件输出
//! - F028: 文件权限管理

use crate::appender::{Appender, HealthStatus};
use crate::error::AppenderError;
use crate::event::LogEvent;
use crate::format::text::TextFormatter;
use crate::format::Formatter;
use crate::level::Level;
use async_trait::async_trait;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use tokio::sync::Mutex;

/// 默认缓冲区大小 (8KB)
const DEFAULT_BUFFER_SIZE: usize = 8 * 1024;

/// 文件输出 Appender
///
/// 将日志输出到文件，支持异步写入和缓冲优化。
///
/// # 缓冲写入
///
/// 使用内存缓冲区减少磁盘 I/O 操作，提高写入性能。
/// 缓冲区满或达到刷新间隔时自动刷新到磁盘。
///
/// # 文件权限
///
/// 在 Unix 系统上，默认设置文件权限为 0o644（所有者读写，其他人只读）。
/// 在 Windows 系统上，使用系统默认权限。
pub struct FileAppender {
    /// Appender 名称
    name: String,
    /// 文件路径
    path: PathBuf,
    /// 格式化器
    formatter: Box<dyn Formatter>,
    /// 最小日志级别
    min_level: Level,
    /// 缓冲区大小
    buffer_size: usize,
    /// 是否已关闭
    closed: AtomicBool,
    /// 写入字节数统计
    bytes_written: AtomicU64,
    /// 写入器（带锁保护）
    writer: Mutex<FileWriter>,
}

/// 文件写入器
///
/// 封装文件句柄和缓冲区
struct FileWriter {
    /// 文件句柄
    file: Option<std::fs::File>,
    /// 内存缓冲区
    buffer: Vec<u8>,
    /// 缓冲区容量
    buffer_capacity: usize,
}

impl FileWriter {
    /// 创建新的文件写入器
    fn new(file: std::fs::File, buffer_capacity: usize) -> Self {
        Self {
            file: Some(file),
            buffer: Vec::with_capacity(buffer_capacity),
            buffer_capacity,
        }
    }

    /// 写入数据到缓冲区
    fn write(&mut self, data: &[u8]) -> std::io::Result<()> {
        // 如果缓冲区空间不足，先刷新
        if self.buffer.len() + data.len() > self.buffer_capacity {
            self.flush_buffer()?;
        }

        // 如果数据大于缓冲区容量，直接写入文件
        if data.len() > self.buffer_capacity {
            if let Some(ref mut file) = self.file {
                file.write_all(data)?;
            }
        } else {
            // 否则写入缓冲区
            self.buffer.extend_from_slice(data);
        }

        Ok(())
    }

    /// 刷新缓冲区到文件
    fn flush_buffer(&mut self) -> std::io::Result<()> {
        if self.buffer.is_empty() {
            return Ok(());
        }

        if let Some(ref mut file) = self.file {
            file.write_all(&self.buffer)?;
            file.flush()?;
        }

        self.buffer.clear();
        Ok(())
    }

    /// 关闭写入器
    fn close(&mut self) -> std::io::Result<()> {
        self.flush_buffer()?;
        self.file = None;
        Ok(())
    }

    /// 检查是否已关闭
    #[allow(dead_code)]
    fn is_closed(&self) -> bool {
        self.file.is_none()
    }
}

impl FileAppender {
    /// 创建一个新的文件 Appender
    ///
    /// # 参数
    ///
    /// * `name` - Appender 名称
    /// * `path` - 日志文件路径
    ///
    /// # 错误
    ///
    /// 如果无法创建文件或目录，返回错误。
    pub async fn new(
        name: impl Into<String>,
        path: impl AsRef<Path>,
    ) -> Result<Self, AppenderError> {
        Self::builder().name(name).path(path).build().await
    }

    /// 创建一个构建器
    pub fn builder() -> FileAppenderBuilder {
        FileAppenderBuilder::new()
    }

    /// 获取文件路径
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 获取缓冲区大小
    pub fn buffer_size(&self) -> usize {
        self.buffer_size
    }

    /// 获取最小日志级别
    pub fn min_level(&self) -> Level {
        self.min_level
    }

    /// 获取已写入的字节数
    pub fn bytes_written(&self) -> u64 {
        self.bytes_written.load(Ordering::Relaxed)
    }

    /// 检查日志级别是否应该被过滤
    fn should_filter(&self, level: Level) -> bool {
        level < self.min_level
    }

    /// 格式化日志事件
    fn format_event(&self, event: &LogEvent) -> Result<String, AppenderError> {
        self.formatter
            .format(event)
            .map_err(|e| AppenderError::Config(e.to_string()))
    }
}

#[async_trait]
impl Appender for FileAppender {
    fn name(&self) -> &str {
        &self.name
    }

    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError> {
        // 检查是否已关闭
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "FileAppender '{}' is closed",
                self.name
            )));
        }

        // 检查日志级别
        if self.should_filter(event.level) {
            return Ok(());
        }

        // 格式化日志
        let formatted = self.format_event(event)?;
        let data = format!("{}\n", formatted);
        let data_bytes = data.as_bytes();

        // 写入文件
        let mut writer = self.writer.lock().await;
        writer.write(data_bytes)?;

        // 更新统计
        self.bytes_written
            .fetch_add(data_bytes.len() as u64, Ordering::Relaxed);

        Ok(())
    }

    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError> {
        // 检查是否已关闭
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "FileAppender '{}' is closed",
                self.name
            )));
        }

        // 批量格式化和写入
        let mut writer = self.writer.lock().await;
        let mut total_bytes = 0u64;

        for event in events {
            if self.should_filter(event.level) {
                continue;
            }

            let formatted = self.format_event(event)?;
            let data = format!("{}\n", formatted);
            let data_bytes = data.as_bytes();

            writer.write(data_bytes)?;
            total_bytes += data_bytes.len() as u64;
        }

        // 批量写入后刷新
        writer.flush_buffer()?;

        // 更新统计
        self.bytes_written.fetch_add(total_bytes, Ordering::Relaxed);

        Ok(())
    }

    async fn flush(&self) -> Result<(), AppenderError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(AppenderError::Closed(format!(
                "FileAppender '{}' is closed",
                self.name
            )));
        }

        let mut writer = self.writer.lock().await;
        writer.flush_buffer()?;
        Ok(())
    }

    async fn close(&self) -> Result<(), AppenderError> {
        // 标记为已关闭
        self.closed.store(true, Ordering::Release);

        // 关闭写入器
        let mut writer = self.writer.lock().await;
        writer.close()?;

        Ok(())
    }

    fn health_check(&self) -> HealthStatus {
        if self.closed.load(Ordering::Acquire) {
            return HealthStatus::Unhealthy;
        }
        HealthStatus::Healthy
    }
}

/// 文件 Appender 构建器
pub struct FileAppenderBuilder {
    name: String,
    path: Option<PathBuf>,
    formatter: Option<Box<dyn Formatter>>,
    min_level: Level,
    buffer_size: usize,
    create_dirs: bool,
    #[cfg(unix)]
    file_mode: Option<u32>,
}

impl std::fmt::Debug for FileAppenderBuilder {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut debug = f.debug_struct("FileAppenderBuilder");
        debug
            .field("name", &self.name)
            .field("path", &self.path)
            .field("formatter", &self.formatter.as_ref().map(|f| f.name()))
            .field("min_level", &self.min_level)
            .field("buffer_size", &self.buffer_size)
            .field("create_dirs", &self.create_dirs);

        #[cfg(unix)]
        debug.field("file_mode", &self.file_mode);

        debug.finish()
    }
}

impl Default for FileAppenderBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl FileAppenderBuilder {
    /// 创建一个新的构建器
    pub fn new() -> Self {
        Self {
            name: "file".to_string(),
            path: None,
            formatter: None,
            min_level: Level::Trace,
            buffer_size: DEFAULT_BUFFER_SIZE,
            create_dirs: true,
            #[cfg(unix)]
            file_mode: Some(0o644),
        }
    }

    /// 设置 Appender 名称
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = name.into();
        self
    }

    /// 设置文件路径
    pub fn path(mut self, path: impl AsRef<Path>) -> Self {
        self.path = Some(path.as_ref().to_path_buf());
        self
    }

    /// 设置格式化器
    pub fn formatter(mut self, formatter: Box<dyn Formatter>) -> Self {
        self.formatter = Some(formatter);
        self
    }

    /// 设置最小日志级别
    pub fn min_level(mut self, level: Level) -> Self {
        self.min_level = level;
        self
    }

    /// 设置缓冲区大小
    pub fn buffer_size(mut self, size: usize) -> Self {
        self.buffer_size = size;
        self
    }

    /// 设置是否自动创建目录
    pub fn create_dirs(mut self, create: bool) -> Self {
        self.create_dirs = create;
        self
    }

    /// 设置文件权限模式 (仅 Unix)
    #[cfg(unix)]
    pub fn file_mode(mut self, mode: u32) -> Self {
        self.file_mode = Some(mode);
        self
    }

    /// 构建 FileAppender
    ///
    /// # 错误
    ///
    /// - 如果未设置文件路径，返回配置错误
    /// - 如果无法创建目录或文件，返回 I/O 错误
    pub async fn build(self) -> Result<FileAppender, AppenderError> {
        let path = self
            .path
            .ok_or_else(|| AppenderError::Config("file path is required".to_string()))?;

        // 创建目录（如果需要）
        if self.create_dirs {
            if let Some(parent) = path.parent() {
                if !parent.exists() {
                    std::fs::create_dir_all(parent)?;
                }
            }
        }

        // 打开或创建文件
        let file = open_file_with_permissions(&path, self.buffer_size)?;

        // 设置文件权限 (Unix)
        #[cfg(unix)]
        if let Some(mode) = self.file_mode {
            set_file_permissions(&path, mode)?;
        }

        let writer = FileWriter::new(file, self.buffer_size);

        Ok(FileAppender {
            name: self.name,
            path,
            formatter: self
                .formatter
                .unwrap_or_else(|| Box::new(TextFormatter::new())),
            min_level: self.min_level,
            buffer_size: self.buffer_size,
            closed: AtomicBool::new(false),
            bytes_written: AtomicU64::new(0),
            writer: Mutex::new(writer),
        })
    }
}

/// 打开文件并设置适当的选项
fn open_file_with_permissions(
    path: &Path,
    _buffer_size: usize,
) -> Result<std::fs::File, AppenderError> {
    use std::fs::OpenOptions;

    // 使用 append(true) 模式，不需要 truncate
    // append 模式会自动将写入位置定位到文件末尾
    let file = OpenOptions::new().create(true).append(true).open(path)?;

    Ok(file)
}

/// 设置文件权限 (Unix)
#[cfg(unix)]
fn set_file_permissions(path: &Path, mode: u32) -> Result<(), AppenderError> {
    use std::os::unix::fs::PermissionsExt;

    let permissions = std::fs::Permissions::from_mode(mode);
    std::fs::set_permissions(path, permissions)?;
    Ok(())
}

/// 文件 Appender 配置
///
/// 用于从配置文件加载文件 Appender 设置。
#[derive(Debug, Clone)]
pub struct FileConfig {
    /// Appender 名称
    pub name: String,
    /// 文件路径
    pub path: PathBuf,
    /// 最小日志级别
    pub min_level: Level,
    /// 缓冲区大小
    pub buffer_size: usize,
    /// 格式化器类型
    pub format: String,
    /// 是否自动创建目录
    pub create_dirs: bool,
}

impl Default for FileConfig {
    fn default() -> Self {
        Self {
            name: "file".to_string(),
            path: PathBuf::from("logs/app.log"),
            min_level: Level::Trace,
            buffer_size: DEFAULT_BUFFER_SIZE,
            format: "text".to_string(),
            create_dirs: true,
        }
    }
}

impl FileConfig {
    /// 从配置创建 FileAppender
    pub async fn build(&self) -> Result<FileAppender, AppenderError> {
        FileAppender::builder()
            .name(&self.name)
            .path(&self.path)
            .min_level(self.min_level)
            .buffer_size(self.buffer_size)
            .create_dirs(self.create_dirs)
            .build()
            .await
    }
}

// 为 FileAppender 实现 Debug
impl std::fmt::Debug for FileAppender {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FileAppender")
            .field("name", &self.name)
            .field("path", &self.path)
            .field("min_level", &self.min_level)
            .field("buffer_size", &self.buffer_size)
            .field("closed", &self.closed.load(Ordering::Relaxed))
            .field("bytes_written", &self.bytes_written.load(Ordering::Relaxed))
            .finish()
    }
}

// ============================================================================
// Drop 实现 - 确保缓冲区被刷新
// ============================================================================

impl Drop for FileAppender {
    fn drop(&mut self) {
        // 确保所有缓冲日志写入完成
        //
        // # Requirements
        //
        // - F005.4: 应用终止时刷新所有待处理日志
        // - NF012: 优雅关闭
        if !self.closed.load(Ordering::Acquire) {
            // 标记为已关闭
            self.closed.store(true, Ordering::Release);

            // 尝试同步刷新和关闭写入器
            // 由于 Drop 是同步的，我们需要使用 try_lock 避免死锁
            if let Ok(mut writer) = self.writer.try_lock() {
                if let Err(e) = writer.close() {
                    eprintln!(
                        "Warning: Failed to flush FileAppender '{}' during drop: {}",
                        self.name, e
                    );
                }
            } else {
                // 无法获取锁，可能有其他操作正在进行
                // 这种情况下我们只能放弃，让操作系统处理文件关闭
                eprintln!(
                    "Warning: Could not acquire lock for FileAppender '{}' during drop, \
                     some buffered logs may be lost",
                    self.name
                );
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_file_writer_new() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");
        let file = std::fs::File::create(&file_path).unwrap();

        let writer = FileWriter::new(file, 1024);
        assert!(!writer.is_closed());
        assert!(writer.buffer.is_empty());
        assert_eq!(writer.buffer_capacity, 1024);
    }

    #[test]
    fn test_file_writer_write_small() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&file_path)
            .unwrap();

        let mut writer = FileWriter::new(file, 1024);

        // 写入小数据，应该进入缓冲区
        writer.write(b"hello").unwrap();
        assert_eq!(writer.buffer.len(), 5);

        // 刷新缓冲区
        writer.flush_buffer().unwrap();
        assert!(writer.buffer.is_empty());

        // 验证文件内容
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "hello");
    }

    #[test]
    fn test_file_writer_write_large() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&file_path)
            .unwrap();

        let mut writer = FileWriter::new(file, 10); // 小缓冲区

        // 写入大于缓冲区的数据，应该直接写入文件
        let large_data = b"this is a large data that exceeds buffer";
        writer.write(large_data).unwrap();

        // 验证文件内容
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "this is a large data that exceeds buffer");
    }

    #[test]
    fn test_file_writer_auto_flush() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&file_path)
            .unwrap();

        let mut writer = FileWriter::new(file, 10); // 小缓冲区

        // 写入数据，触发自动刷新
        writer.write(b"12345").unwrap();
        writer.write(b"67890").unwrap(); // 缓冲区满，应该自动刷新
        writer.write(b"abc").unwrap();

        // 手动刷新剩余数据
        writer.flush_buffer().unwrap();

        // 验证文件内容
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "1234567890abc");
    }

    #[test]
    fn test_file_writer_close() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");
        let file = std::fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(&file_path)
            .unwrap();

        let mut writer = FileWriter::new(file, 1024);
        writer.write(b"test data").unwrap();

        // 关闭写入器
        writer.close().unwrap();
        assert!(writer.is_closed());

        // 验证数据已刷新
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert_eq!(content, "test data");
    }

    #[tokio::test]
    async fn test_file_appender_new() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        assert_eq!(appender.name(), "test");
        assert_eq!(appender.path(), file_path);
        assert_eq!(appender.min_level(), Level::Trace);
        assert_eq!(appender.bytes_written(), 0);
    }

    #[tokio::test]
    async fn test_file_appender_builder() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("logs/test.log");

        let appender = FileAppender::builder()
            .name("custom")
            .path(&file_path)
            .min_level(Level::Info)
            .buffer_size(4096)
            .create_dirs(true)
            .build()
            .await
            .unwrap();

        assert_eq!(appender.name(), "custom");
        assert_eq!(appender.path(), file_path);
        assert_eq!(appender.min_level(), Level::Info);
        assert_eq!(appender.buffer_size(), 4096);
    }

    #[tokio::test]
    async fn test_file_appender_builder_no_path() {
        let result = FileAppender::builder().name("test").build().await;

        assert!(result.is_err());
        match result {
            Err(AppenderError::Config(msg)) => {
                assert!(msg.contains("path"));
            }
            _ => panic!("Expected Config error"),
        }
    }

    #[tokio::test]
    async fn test_file_appender_append() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        let event = LogEvent::new(Level::Info, "test::module", "Test message");
        appender.append(&event).await.unwrap();

        // 刷新确保数据写入
        appender.flush().await.unwrap();

        // 验证文件内容
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.contains("Test message"));
        assert!(content.contains("INFO"));
        assert!(appender.bytes_written() > 0);
    }

    #[tokio::test]
    async fn test_file_appender_append_filtered() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::builder()
            .name("test")
            .path(&file_path)
            .min_level(Level::Warn)
            .build()
            .await
            .unwrap();

        // DEBUG 级别应该被过滤
        let event = LogEvent::new(Level::Debug, "test", "Should be filtered");
        appender.append(&event).await.unwrap();
        appender.flush().await.unwrap();

        // 文件应该为空
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.is_empty());
        assert_eq!(appender.bytes_written(), 0);
    }

    #[tokio::test]
    async fn test_file_appender_append_batch() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        let events = vec![
            LogEvent::new(Level::Info, "test", "Message 1"),
            LogEvent::new(Level::Warn, "test", "Message 2"),
            LogEvent::new(Level::Error, "test", "Message 3"),
        ];

        appender.append_batch(&events).await.unwrap();

        // 验证文件内容
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.contains("Message 1"));
        assert!(content.contains("Message 2"));
        assert!(content.contains("Message 3"));
    }

    #[tokio::test]
    async fn test_file_appender_flush() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        let event = LogEvent::new(Level::Info, "test", "Flush test");
        appender.append(&event).await.unwrap();

        // 刷新
        let result = appender.flush().await;
        assert!(result.is_ok());

        // 验证数据已写入
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.contains("Flush test"));
    }

    #[tokio::test]
    async fn test_file_appender_close() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        // 关闭前健康
        assert_eq!(appender.health_check(), HealthStatus::Healthy);

        // 写入数据
        let event = LogEvent::new(Level::Info, "test", "Before close");
        appender.append(&event).await.unwrap();

        // 关闭
        let result = appender.close().await;
        assert!(result.is_ok());

        // 关闭后不健康
        assert_eq!(appender.health_check(), HealthStatus::Unhealthy);

        // 验证数据已写入
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.contains("Before close"));
    }

    #[tokio::test]
    async fn test_file_appender_append_after_close() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();
        appender.close().await.unwrap();

        let event = LogEvent::new(Level::Info, "test", "Should fail");
        let result = appender.append(&event).await;

        assert!(result.is_err());
        match result {
            Err(AppenderError::Closed(_)) => {}
            _ => panic!("Expected Closed error"),
        }
    }

    #[tokio::test]
    async fn test_file_appender_all_levels() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("test.log");

        let appender = FileAppender::new("test", &file_path).await.unwrap();

        for level in Level::ALL {
            let event = LogEvent::new(level, "test", format!("{} message", level));
            let result = appender.append(&event).await;
            assert!(result.is_ok(), "Failed for level {:?}", level);
        }

        appender.flush().await.unwrap();

        // 验证所有级别都写入了
        let content = std::fs::read_to_string(&file_path).unwrap();
        assert!(content.contains("TRACE"));
        assert!(content.contains("DEBUG"));
        assert!(content.contains("INFO"));
        assert!(content.contains("WARN"));
        assert!(content.contains("ERROR"));
        assert!(content.contains("FATAL"));
    }

    #[tokio::test]
    async fn test_file_appender_create_dirs() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("nested/dir/test.log");

        // 目录不存在，应该自动创建
        let appender = FileAppender::builder()
            .name("test")
            .path(&file_path)
            .create_dirs(true)
            .build()
            .await
            .unwrap();

        let event = LogEvent::new(Level::Info, "test", "Nested dir test");
        appender.append(&event).await.unwrap();
        appender.flush().await.unwrap();

        // 验证文件存在
        assert!(file_path.exists());
    }

    #[test]
    fn test_file_config_default() {
        let config = FileConfig::default();
        assert_eq!(config.name, "file");
        assert_eq!(config.path, PathBuf::from("logs/app.log"));
        assert_eq!(config.min_level, Level::Trace);
        assert_eq!(config.buffer_size, DEFAULT_BUFFER_SIZE);
        assert_eq!(config.format, "text");
        assert!(config.create_dirs);
    }

    #[tokio::test]
    async fn test_file_config_build() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("config_test.log");

        let config = FileConfig {
            name: "config-appender".to_string(),
            path: file_path.clone(),
            min_level: Level::Info,
            buffer_size: 4096,
            format: "text".to_string(),
            create_dirs: true,
        };

        let appender = config.build().await.unwrap();
        assert_eq!(appender.name(), "config-appender");
        assert_eq!(appender.path(), file_path);
        assert_eq!(appender.min_level(), Level::Info);
    }

    #[test]
    fn test_file_appender_builder_default() {
        let builder = FileAppenderBuilder::default();
        assert_eq!(builder.name, "file");
        assert!(builder.path.is_none());
        assert_eq!(builder.min_level, Level::Trace);
        assert_eq!(builder.buffer_size, DEFAULT_BUFFER_SIZE);
        assert!(builder.create_dirs);
    }

    #[tokio::test]
    async fn test_file_appender_debug() {
        let temp_dir = TempDir::new().unwrap();
        let file_path = temp_dir.path().join("debug_test.log");

        let appender = FileAppender::new("debug-test", &file_path).await.unwrap();
        let debug_str = format!("{:?}", appender);

        assert!(debug_str.contains("FileAppender"));
        assert!(debug_str.contains("debug-test"));
    }
}
