//! 配置热加载模块
//!
//! 实现配置文件变更监听和热加载功能。
//!
//! # 功能
//!
//! - 使用 notify crate 监听配置文件变化
//! - 自动重新加载配置
//! - 加载失败时回滚到上一个有效配置
//! - 应用退出时写回有效配置
//!
//! # 示例
//!
//! ```rust,no_run
//! use log4r::config::hot_reload::HotReloader;
//! use std::path::Path;
//!
//! # async fn example() -> Result<(), Box<dyn std::error::Error>> {
//! let mut reloader = HotReloader::new(Path::new("config/app.cfg"))?;
//!
//! // 启动热加载监听
//! reloader.start()?;
//!
//! // 获取当前配置
//! let config = reloader.get_config();
//!
//! // 停止热加载并写回配置
//! reloader.stop()?;
//! # Ok(())
//! # }
//! ```

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use notify::{Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher};

use crate::config::validate::ConfigValidator;
use crate::config::{ConfigLoader, LogConfig};
use crate::error::ConfigError;

/// 配置变更回调类型
pub type ConfigChangeCallback = Box<dyn Fn(&LogConfig) + Send + Sync>;

/// 热加载状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HotReloadStatus {
    /// 未启动
    Stopped,
    /// 运行中
    Running,
    /// 暂停
    Paused,
}

/// 热加载统计信息
#[derive(Debug, Clone, Default)]
pub struct HotReloadStats {
    /// 成功重载次数
    pub reload_success_count: u64,
    /// 失败重载次数（回滚）
    pub reload_failure_count: u64,
    /// 最后一次重载时间戳（Unix 毫秒）
    pub last_reload_timestamp: Option<u64>,
    /// 最后一次错误信息
    pub last_error: Option<String>,
}

/// 配置热加载器
///
/// 监听配置文件变化并自动重新加载配置。
/// 如果新配置解析或验证失败，将回滚到上一个有效配置。
pub struct HotReloader {
    /// 配置文件路径
    path: PathBuf,
    /// 当前有效配置
    current_config: Arc<RwLock<LogConfig>>,
    /// 文件监视器
    watcher: Option<RecommendedWatcher>,
    /// 运行状态
    running: Arc<AtomicBool>,
    /// 热加载状态
    status: Arc<RwLock<HotReloadStatus>>,
    /// 统计信息
    stats: Arc<RwLock<HotReloadStats>>,
    /// 配置变更回调
    callbacks: Arc<RwLock<Vec<ConfigChangeCallback>>>,
    /// 是否在退出时写回配置
    write_on_exit: bool,
}

impl HotReloader {
    /// 创建新的热加载器
    ///
    /// # 参数
    ///
    /// * `path` - 配置文件路径
    ///
    /// # 返回
    ///
    /// 成功返回 `HotReloader`，失败返回 `ConfigError`
    pub fn new(path: &Path) -> Result<Self, ConfigError> {
        // 加载初始配置
        let config = ConfigLoader::load_from_file(path)?;

        // 验证配置
        ConfigValidator::validate(&config).map_err(|e| {
            ConfigError::Validation(format!("Initial configuration validation failed: {}", e))
        })?;

        Ok(Self {
            path: path.to_path_buf(),
            current_config: Arc::new(RwLock::new(config)),
            watcher: None,
            running: Arc::new(AtomicBool::new(false)),
            status: Arc::new(RwLock::new(HotReloadStatus::Stopped)),
            stats: Arc::new(RwLock::new(HotReloadStats::default())),
            callbacks: Arc::new(RwLock::new(Vec::new())),
            write_on_exit: true,
        })
    }

    /// 使用指定配置创建热加载器
    ///
    /// # 参数
    ///
    /// * `path` - 配置文件路径
    /// * `config` - 初始配置
    pub fn with_config(path: &Path, config: LogConfig) -> Result<Self, ConfigError> {
        // 验证配置
        ConfigValidator::validate(&config).map_err(|e| {
            ConfigError::Validation(format!("Configuration validation failed: {}", e))
        })?;

        Ok(Self {
            path: path.to_path_buf(),
            current_config: Arc::new(RwLock::new(config)),
            watcher: None,
            running: Arc::new(AtomicBool::new(false)),
            status: Arc::new(RwLock::new(HotReloadStatus::Stopped)),
            stats: Arc::new(RwLock::new(HotReloadStats::default())),
            callbacks: Arc::new(RwLock::new(Vec::new())),
            write_on_exit: true,
        })
    }

    /// 设置是否在退出时写回配置
    pub fn set_write_on_exit(&mut self, write: bool) {
        self.write_on_exit = write;
    }

    /// 添加配置变更回调
    ///
    /// 当配置成功重载时，将调用所有注册的回调函数。
    pub fn on_config_change(&self, callback: ConfigChangeCallback) {
        let mut callbacks = self.callbacks.write().unwrap();
        callbacks.push(callback);
    }

    /// 启动热加载监听
    ///
    /// 开始监听配置文件变化，当文件被修改时自动重新加载。
    pub fn start(&mut self) -> Result<(), ConfigError> {
        if self.running.load(Ordering::SeqCst) {
            return Ok(()); // 已经在运行
        }

        // 创建文件监视器
        let config = Arc::clone(&self.current_config);
        let _path = self.path.clone();
        let running = Arc::clone(&self.running);
        let stats = Arc::clone(&self.stats);
        let callbacks = Arc::clone(&self.callbacks);

        // 创建通道用于接收文件变更事件
        let (tx, rx) = std::sync::mpsc::channel();

        // 创建监视器
        let mut watcher = RecommendedWatcher::new(
            move |res: Result<Event, notify::Error>| {
                if let Ok(event) = res {
                    let _ = tx.send(event);
                }
            },
            Config::default().with_poll_interval(Duration::from_secs(1)),
        )
        .map_err(|e| ConfigError::HotReload(format!("Failed to create file watcher: {}", e)))?;

        // 监视配置文件所在目录（因为某些编辑器会删除并重建文件）
        let watch_path = self.path.parent().unwrap_or(Path::new("."));
        watcher
            .watch(watch_path, RecursiveMode::NonRecursive)
            .map_err(|e| ConfigError::HotReload(format!("Failed to watch directory: {}", e)))?;

        self.watcher = Some(watcher);
        self.running.store(true, Ordering::SeqCst);
        *self.status.write().unwrap() = HotReloadStatus::Running;

        // 启动后台线程处理文件变更事件
        let target_path = self.path.clone();
        std::thread::spawn(move || {
            Self::event_loop(rx, config, target_path, running, stats, callbacks);
        });

        Ok(())
    }

    /// 事件处理循环
    fn event_loop(
        rx: std::sync::mpsc::Receiver<Event>,
        config: Arc<RwLock<LogConfig>>,
        path: PathBuf,
        running: Arc<AtomicBool>,
        stats: Arc<RwLock<HotReloadStats>>,
        callbacks: Arc<RwLock<Vec<ConfigChangeCallback>>>,
    ) {
        // 防抖动：记录最后一次处理时间
        let mut last_reload = std::time::Instant::now();
        let debounce_duration = Duration::from_millis(500);

        while running.load(Ordering::SeqCst) {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(event) => {
                    // 检查是否是目标文件的修改事件
                    if Self::is_target_file_modified(&event, &path) {
                        // 防抖动检查
                        let now = std::time::Instant::now();
                        if now.duration_since(last_reload) < debounce_duration {
                            continue;
                        }
                        last_reload = now;

                        // 尝试重新加载配置
                        Self::try_reload(&config, &path, &stats, &callbacks);
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    // 超时，继续循环
                    continue;
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    // 通道断开，退出循环
                    break;
                }
            }
        }
    }

    /// 检查事件是否是目标文件的修改
    fn is_target_file_modified(event: &Event, target_path: &Path) -> bool {
        // 检查事件类型
        let is_modify = matches!(
            event.kind,
            EventKind::Modify(_) | EventKind::Create(_) | EventKind::Remove(_)
        );

        if !is_modify {
            return false;
        }

        // 检查路径是否匹配
        let target_name = target_path.file_name();
        event.paths.iter().any(|p| p.file_name() == target_name)
    }

    /// 尝试重新加载配置
    fn try_reload(
        config: &Arc<RwLock<LogConfig>>,
        path: &Path,
        stats: &Arc<RwLock<HotReloadStats>>,
        callbacks: &Arc<RwLock<Vec<ConfigChangeCallback>>>,
    ) {
        // 尝试加载新配置
        let new_config = match ConfigLoader::load_from_file(path) {
            Ok(c) => c,
            Err(e) => {
                // 解析失败，记录错误并保持原配置
                let mut stats = stats.write().unwrap();
                stats.reload_failure_count += 1;
                stats.last_error = Some(format!("Failed to parse config: {}", e));
                eprintln!(
                    "[log4r] Hot reload failed: parse error - {}. Keeping previous configuration.",
                    e
                );
                return;
            }
        };

        // 验证新配置
        if let Err(e) = ConfigValidator::validate(&new_config) {
            // 验证失败，记录错误并保持原配置
            let mut stats = stats.write().unwrap();
            stats.reload_failure_count += 1;
            stats.last_error = Some(format!("Validation failed: {}", e));
            eprintln!(
                "[log4r] Hot reload failed: validation error - {}. Keeping previous configuration.",
                e
            );
            return;
        }

        // 更新配置
        {
            let mut current = config.write().unwrap();
            *current = new_config.clone();
        }

        // 更新统计信息
        {
            let mut stats = stats.write().unwrap();
            stats.reload_success_count += 1;
            stats.last_reload_timestamp = Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
            );
            stats.last_error = None;
        }

        // 调用回调
        let callbacks = callbacks.read().unwrap();
        for callback in callbacks.iter() {
            callback(&new_config);
        }

        eprintln!("[log4r] Configuration reloaded successfully.");
    }

    /// 停止热加载监听
    ///
    /// 停止监听并可选地将当前有效配置写回文件。
    pub fn stop(&mut self) -> Result<(), ConfigError> {
        if !self.running.load(Ordering::SeqCst) {
            return Ok(()); // 已经停止
        }

        // 停止监听
        self.running.store(false, Ordering::SeqCst);
        *self.status.write().unwrap() = HotReloadStatus::Stopped;

        // 移除监视器
        self.watcher = None;

        // 写回配置
        if self.write_on_exit {
            self.write_config()?;
        }

        Ok(())
    }

    /// 暂停热加载监听
    pub fn pause(&self) {
        *self.status.write().unwrap() = HotReloadStatus::Paused;
    }

    /// 恢复热加载监听
    pub fn resume(&self) {
        if self.running.load(Ordering::SeqCst) {
            *self.status.write().unwrap() = HotReloadStatus::Running;
        }
    }

    /// 获取当前配置
    pub fn get_config(&self) -> LogConfig {
        self.current_config.read().unwrap().clone()
    }

    /// 获取当前配置的引用
    pub fn config_ref(&self) -> Arc<RwLock<LogConfig>> {
        Arc::clone(&self.current_config)
    }

    /// 手动更新配置
    ///
    /// 更新当前配置，但不会触发文件写入。
    /// 配置将在调用 `stop()` 或 `write_config()` 时写入文件。
    pub fn update_config(&self, config: LogConfig) -> Result<(), ConfigError> {
        // 验证新配置
        ConfigValidator::validate(&config).map_err(|e| {
            ConfigError::Validation(format!("Configuration validation failed: {}", e))
        })?;

        // 更新配置
        let mut current = self.current_config.write().unwrap();
        *current = config;

        Ok(())
    }

    /// 将当前配置写入文件
    pub fn write_config(&self) -> Result<(), ConfigError> {
        let config = self.current_config.read().unwrap();
        ConfigLoader::save_to_file(&config, &self.path)
    }

    /// 手动触发重新加载
    ///
    /// 强制从文件重新加载配置，即使文件没有变化。
    pub fn reload(&self) -> Result<(), ConfigError> {
        // 加载新配置
        let new_config = ConfigLoader::load_from_file(&self.path)?;

        // 验证新配置
        ConfigValidator::validate(&new_config).map_err(|e| {
            ConfigError::Validation(format!("Configuration validation failed: {}", e))
        })?;

        // 更新配置
        {
            let mut current = self.current_config.write().unwrap();
            *current = new_config.clone();
        }

        // 更新统计信息
        {
            let mut stats = self.stats.write().unwrap();
            stats.reload_success_count += 1;
            stats.last_reload_timestamp = Some(
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_millis() as u64)
                    .unwrap_or(0),
            );
            stats.last_error = None;
        }

        // 调用回调
        let callbacks = self.callbacks.read().unwrap();
        for callback in callbacks.iter() {
            callback(&new_config);
        }

        Ok(())
    }

    /// 获取热加载状态
    pub fn status(&self) -> HotReloadStatus {
        *self.status.read().unwrap()
    }

    /// 获取统计信息
    pub fn stats(&self) -> HotReloadStats {
        self.stats.read().unwrap().clone()
    }

    /// 获取配置文件路径
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 检查热加载是否正在运行
    pub fn is_running(&self) -> bool {
        self.running.load(Ordering::SeqCst)
    }
}

impl Drop for HotReloader {
    fn drop(&mut self) {
        // 停止监听
        self.running.store(false, Ordering::SeqCst);

        // 写回配置（忽略错误）
        if self.write_on_exit {
            let _ = self.write_config();
        }
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{AppenderConfig, ConsoleTarget};
    use crate::level::Level;
    use std::io::Write;
    use tempfile::TempDir;

    /// 创建测试配置文件
    fn create_test_config_file(dir: &Path, content: &str) -> PathBuf {
        let config_dir = dir.join("config");
        std::fs::create_dir_all(&config_dir).unwrap();
        let config_path = config_dir.join("test.cfg");
        let mut file = std::fs::File::create(&config_path).unwrap();
        file.write_all(content.as_bytes()).unwrap();
        config_path
    }

    #[test]
    fn test_hot_reloader_new() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();
        assert_eq!(reloader.get_config().level, Level::Info);
        assert_eq!(reloader.status(), HotReloadStatus::Stopped);
        assert!(!reloader.is_running());
    }

    #[test]
    fn test_hot_reloader_with_config() {
        let temp_dir = TempDir::new().unwrap();
        let config_path = temp_dir.path().join("config").join("test.cfg");

        let config = LogConfig::with_level(Level::Debug);
        let reloader = HotReloader::with_config(&config_path, config).unwrap();

        assert_eq!(reloader.get_config().level, Level::Debug);
    }

    #[test]
    fn test_hot_reloader_start_stop() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let mut reloader = HotReloader::new(&config_path).unwrap();
        reloader.set_write_on_exit(false); // 测试时不写回

        // 启动
        reloader.start().unwrap();
        assert!(reloader.is_running());
        assert_eq!(reloader.status(), HotReloadStatus::Running);

        // 停止
        reloader.stop().unwrap();
        assert!(!reloader.is_running());
        assert_eq!(reloader.status(), HotReloadStatus::Stopped);
    }

    #[test]
    fn test_hot_reloader_pause_resume() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let mut reloader = HotReloader::new(&config_path).unwrap();
        reloader.set_write_on_exit(false);

        reloader.start().unwrap();
        assert_eq!(reloader.status(), HotReloadStatus::Running);

        reloader.pause();
        assert_eq!(reloader.status(), HotReloadStatus::Paused);

        reloader.resume();
        assert_eq!(reloader.status(), HotReloadStatus::Running);

        reloader.stop().unwrap();
    }

    #[test]
    fn test_hot_reloader_manual_reload() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();
        assert_eq!(reloader.get_config().level, Level::Info);

        // 修改配置文件
        let new_content = r#"
[logging]
level = "debug"
"#;
        std::fs::write(&config_path, new_content).unwrap();

        // 手动重载
        reloader.reload().unwrap();
        assert_eq!(reloader.get_config().level, Level::Debug);

        // 检查统计信息
        let stats = reloader.stats();
        assert_eq!(stats.reload_success_count, 1);
        assert!(stats.last_reload_timestamp.is_some());
    }

    #[test]
    fn test_hot_reloader_update_config() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();

        // 更新配置
        let new_config = LogConfig::with_level(Level::Warn);
        reloader.update_config(new_config).unwrap();

        assert_eq!(reloader.get_config().level, Level::Warn);
    }

    #[test]
    fn test_hot_reloader_write_config() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();

        // 更新配置
        let new_config = LogConfig::with_level(Level::Error);
        reloader.update_config(new_config).unwrap();

        // 写入文件
        reloader.write_config().unwrap();

        // 重新加载验证
        let loaded = ConfigLoader::load_from_file(&config_path).unwrap();
        assert_eq!(loaded.level, Level::Error);
    }

    #[test]
    fn test_hot_reloader_invalid_config_rollback() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();

        // 尝试更新无效配置（队列容量太小）
        let mut invalid_config = LogConfig::default();
        invalid_config.async_config.queue_capacity = 1; // 低于最小值

        let result = reloader.update_config(invalid_config);
        assert!(result.is_err());

        // 原配置应该保持不变
        assert_eq!(reloader.get_config().level, Level::Info);
    }

    #[test]
    fn test_hot_reloader_callback() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();

        // 添加回调
        let callback_called = Arc::new(AtomicBool::new(false));
        let callback_called_clone = Arc::clone(&callback_called);
        reloader.on_config_change(Box::new(move |_config| {
            callback_called_clone.store(true, Ordering::SeqCst);
        }));

        // 修改配置文件并重载
        let new_content = r#"
[logging]
level = "debug"
"#;
        std::fs::write(&config_path, new_content).unwrap();
        reloader.reload().unwrap();

        // 验证回调被调用
        assert!(callback_called.load(Ordering::SeqCst));
    }

    #[test]
    fn test_hot_reloader_stats() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();

        // 初始统计
        let stats = reloader.stats();
        assert_eq!(stats.reload_success_count, 0);
        assert_eq!(stats.reload_failure_count, 0);
        assert!(stats.last_reload_timestamp.is_none());
        assert!(stats.last_error.is_none());

        // 成功重载
        reloader.reload().unwrap();
        let stats = reloader.stats();
        assert_eq!(stats.reload_success_count, 1);
        assert!(stats.last_reload_timestamp.is_some());
    }

    #[test]
    fn test_hot_reloader_config_ref() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();
        let config_ref = reloader.config_ref();

        // 通过引用读取配置
        let config = config_ref.read().unwrap();
        assert_eq!(config.level, Level::Info);
    }

    #[test]
    fn test_hot_reloader_path() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();
        assert_eq!(reloader.path(), config_path);
    }

    #[test]
    fn test_hot_reload_status_display() {
        assert_eq!(format!("{:?}", HotReloadStatus::Stopped), "Stopped");
        assert_eq!(format!("{:?}", HotReloadStatus::Running), "Running");
        assert_eq!(format!("{:?}", HotReloadStatus::Paused), "Paused");
    }

    #[test]
    fn test_hot_reload_with_appenders() {
        let temp_dir = TempDir::new().unwrap();
        let config_content = r#"
[logging]
level = "info"

[[logging.appenders]]
type = "console"
name = "stdout"
target = "stdout"
level = "debug"
color = true
format = "text"
"#;
        let config_path = create_test_config_file(temp_dir.path(), config_content);

        let reloader = HotReloader::new(&config_path).unwrap();
        let config = reloader.get_config();

        assert_eq!(config.appenders.len(), 1);
        match &config.appenders[0] {
            AppenderConfig::Console(c) => {
                assert_eq!(c.name, "stdout");
                assert_eq!(c.target, ConsoleTarget::Stdout);
                assert!(c.color);
            }
            _ => panic!("Expected Console appender"),
        }
    }
}
