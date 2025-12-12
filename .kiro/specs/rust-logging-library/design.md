# Design Document

## Overview

log4r 是一个基于 Rust tracing 生态系统的高性能、跨平台日志库。本设计文档描述了系统的整体架构、核心组件、数据模型和实现策略。

### Design Goals

1. **零日志丢失**: 通过异步队列、批量处理和优雅关闭机制确保日志完整性
2. **高性能**: 利用 Rust 零成本抽象、无锁队列和批量 I/O 优化性能
3. **跨平台**: 统一 API 支持 Windows、macOS、Linux
4. **可配置**: TOML 配置文件、环境变量覆盖、运行时动态调整
5. **可扩展**: 插件化 Appender 和 Filter 架构

### Technology Stack

- **核心框架**: tracing, tracing-subscriber, tracing-appender
- **异步运行时**: tokio
- **无锁队列**: crossbeam-channel
- **时间处理**: time
- **彩色输出**: owo-colors
- **配置解析**: toml, serde
- **Windows API**: windows-sys
- **压缩**: flate2 (gzip), zstd

## Architecture

### High-Level Architecture

```
┌─────────────────────────────────────────────────────────────────┐
│                        Application                               │
│                    (log4r macros/API)                           │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                      Log4r Core Layer                            │
│  ┌─────────────┐  ┌─────────────┐  ┌─────────────────────────┐  │
│  │ Log Level   │  │ Formatter   │  │ Filter Engine           │  │
│  │ Manager     │  │ (Layout)    │  │ (Level/Module/Regex)    │  │
│  └─────────────┘  └─────────────┘  └─────────────────────────┘  │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                    Async Processing Layer                        │
│  ┌─────────────────────────────────────────────────────────┐    │
│  │              Crossbeam Channel (Lock-free Queue)         │    │
│  └─────────────────────────────────────────────────────────┘    │
│  ┌─────────────────────────────────────────────────────────┐    │
│  │              Batch Processor (Aggregation + Timeout)     │    │
│  └─────────────────────────────────────────────────────────┘    │
└─────────────────────────────────────────────────────────────────┘
                              │
                              ▼
┌─────────────────────────────────────────────────────────────────┐
│                      Appender Layer                              │
│  ┌──────────┐ ┌──────────┐ ┌──────────┐ ┌──────────┐           │
│  │ Console  │ │  File    │ │ Database │ │ System   │           │
│  │ Appender │ │ Appender │ │ Appender │ │ Log      │           │
│  └──────────┘ └──────────┘ └──────────┘ └──────────┘           │
└─────────────────────────────────────────────────────────────────┘
```


### Module Structure

```
log4r/
├── src/
│   ├── lib.rs                 # 库入口，导出公共 API
│   ├── level.rs               # 日志级别定义和比较
│   ├── event.rs               # 日志事件数据结构
│   ├── format/
│   │   ├── mod.rs             # 格式化模块
│   │   ├── text.rs            # 文本格式化
│   │   ├── json.rs            # JSON 格式化
│   │   └── pattern.rs         # 自定义模式格式化
│   ├── appender/
│   │   ├── mod.rs             # Appender trait 定义
│   │   ├── console.rs         # 控制台输出
│   │   ├── file.rs            # 文件输出
│   │   ├── rolling.rs         # 文件轮转
│   │   ├── database.rs        # 数据库输出
│   │   └── syslog/
│   │       ├── mod.rs         # 系统日志统一接口
│   │       ├── windows.rs     # Windows Event Log
│   │       ├── macos.rs       # macOS Console.app
│   │       └── linux.rs       # Linux systemd journal
│   ├── filter/
│   │   ├── mod.rs             # Filter trait 定义
│   │   ├── level.rs           # 级别过滤
│   │   ├── module.rs          # 模块过滤
│   │   └── regex.rs           # 正则过滤
│   ├── config/
│   │   ├── mod.rs             # 配置模块
│   │   ├── toml.rs            # TOML 解析
│   │   ├── env.rs             # 环境变量覆盖
│   │   ├── validate.rs        # 配置验证
│   │   └── hot_reload.rs      # 热加载
│   ├── async_runtime/
│   │   ├── mod.rs             # 异步运行时
│   │   ├── channel.rs         # 消息队列
│   │   └── batch.rs           # 批量处理
│   ├── monitor/
│   │   ├── mod.rs             # 监控模块
│   │   ├── metrics.rs         # 性能指标
│   │   └── health.rs          # 健康检查
│   ├── alert/
│   │   ├── mod.rs             # 告警模块
│   │   ├── email.rs           # 邮件告警
│   │   ├── sms.rs             # 短信告警
│   │   └── wechat.rs          # 微信告警
│   ├── api/
│   │   ├── mod.rs             # HTTP API
│   │   └── auth.rs            # 认证
│   ├── cli/
│   │   ├── mod.rs             # 命令行工具
│   │   └── convert.rs         # log4j 配置转换
│   ├── error.rs               # 错误类型定义
│   └── util/
│       ├── mod.rs             # 工具函数
│       ├── app_name.rs        # 应用名获取
│       ├── path.rs            # 路径处理
│       └── time.rs            # 时间处理
├── examples/
│   ├── basic.rs               # 基础用法
│   ├── async_logging.rs       # 异步日志
│   └── config_file.rs         # 配置文件用法
└── benches/
    └── throughput.rs          # 性能基准测试
```

## Components and Interfaces

### 1. Log Level (level.rs)

```rust
/// 日志级别枚举，支持 6 个级别
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum Level {
    Trace = 0,
    Debug = 1,
    Info = 2,
    Warn = 3,
    Error = 4,
    Fatal = 5,
}

impl Level {
    /// 从字符串解析日志级别
    pub fn from_str(s: &str) -> Result<Self, ParseLevelError>;
    
    /// 转换为字符串
    pub fn as_str(&self) -> &'static str;
    
    /// 检查是否需要写入系统日志
    pub fn requires_syslog(&self) -> bool;
    
    /// 获取对应的终端颜色
    pub fn color(&self) -> Color;
}
```


### 2. Log Event (event.rs)

```rust
/// 日志事件结构
#[derive(Debug, Clone)]
pub struct LogEvent {
    /// 时间戳
    pub timestamp: OffsetDateTime,
    /// 日志级别
    pub level: Level,
    /// 线程 ID
    pub thread_id: ThreadId,
    /// 线程名称（可选）
    pub thread_name: Option<String>,
    /// 目标模块
    pub target: String,
    /// 日志消息
    pub message: String,
    /// 结构化字段
    pub fields: HashMap<String, Value>,
    /// 源文件位置
    pub location: Option<Location>,
}

/// 结构化字段值类型
#[derive(Debug, Clone)]
pub enum Value {
    String(String),
    Int(i64),
    Float(f64),
    Bool(bool),
    Null,
}

/// 源代码位置
#[derive(Debug, Clone)]
pub struct Location {
    pub file: &'static str,
    pub line: u32,
    pub module_path: &'static str,
}
```

### 3. Appender Trait (appender/mod.rs)

```rust
/// Appender trait - 所有输出目标必须实现
#[async_trait]
pub trait Appender: Send + Sync {
    /// 获取 Appender 名称
    fn name(&self) -> &str;
    
    /// 写入单条日志
    async fn append(&self, event: &LogEvent) -> Result<(), AppenderError>;
    
    /// 批量写入日志
    async fn append_batch(&self, events: &[LogEvent]) -> Result<(), AppenderError>;
    
    /// 刷新缓冲区
    async fn flush(&self) -> Result<(), AppenderError>;
    
    /// 关闭 Appender
    async fn close(&self) -> Result<(), AppenderError>;
    
    /// 健康检查
    fn health_check(&self) -> HealthStatus;
}

/// Appender 错误类型
#[derive(Debug, thiserror::Error)]
pub enum AppenderError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Configuration error: {0}")]
    Config(String),
    #[error("Connection error: {0}")]
    Connection(String),
    #[error("Permission denied: {0}")]
    Permission(String),
}
```

### 4. Console Appender (appender/console.rs)

```rust
/// 控制台输出 Appender
pub struct ConsoleAppender {
    /// 输出目标 (stdout/stderr)
    target: ConsoleTarget,
    /// 格式化器
    formatter: Box<dyn Formatter>,
    /// 是否启用彩色输出
    color_enabled: bool,
    /// 最小日志级别
    min_level: Level,
}

impl ConsoleAppender {
    pub fn builder() -> ConsoleAppenderBuilder;
}

/// 控制台输出目标
pub enum ConsoleTarget {
    Stdout,
    Stderr,
}
```

### 5. File Appender with Rolling (appender/file.rs, appender/rolling.rs)

```rust
/// 文件输出 Appender
pub struct FileAppender {
    /// 文件路径
    path: PathBuf,
    /// 格式化器
    formatter: Box<dyn Formatter>,
    /// 缓冲写入器
    writer: BufWriter<File>,
    /// 轮转策略
    rolling_policy: Box<dyn RollingPolicy>,
    /// 文件锁
    file_lock: FileLock,
}

/// 轮转策略 trait
pub trait RollingPolicy: Send + Sync {
    /// 检查是否需要轮转
    fn should_roll(&self, current_size: u64, current_time: OffsetDateTime) -> bool;
    
    /// 生成轮转后的文件名
    fn roll_file_name(&self, base_name: &str, timestamp: OffsetDateTime) -> String;
    
    /// 获取保留文件数量
    fn max_history(&self) -> usize;
}

/// 时间+大小混合轮转策略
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

/// 压缩格式
pub enum CompressionFormat {
    None,
    Gzip,
    Zstd,
}
```


### 6. System Log Appender (appender/syslog/mod.rs)

```rust
/// 系统日志 Appender - 跨平台统一接口
pub struct SystemLogAppender {
    /// 平台特定实现
    inner: Box<dyn PlatformSyslog>,
    /// 应用名称
    app_name: String,
}

/// 平台特定系统日志 trait
trait PlatformSyslog: Send + Sync {
    /// 同步写入系统日志
    fn write_sync(&self, event: &LogEvent) -> Result<(), SyslogError>;
}

/// 系统日志错误
#[derive(Debug, thiserror::Error)]
pub enum SyslogError {
    #[error("Windows Event Log error: {0}")]
    WindowsEventLog(String),
    #[error("macOS Console error: {0}")]
    MacOsConsole(String),
    #[error("Linux journal error: {0}")]
    LinuxJournal(String),
    #[error("Platform not supported")]
    Unsupported,
}

impl SystemLogAppender {
    /// FATAL 日志同步写入系统日志
    /// 如果写入失败，返回错误信息用于生成 ERROR 日志
    pub fn write_fatal_sync(&self, event: &LogEvent) -> Result<(), SyslogError>;
}
```

### 7. Filter Trait (filter/mod.rs)

```rust
/// 过滤器 trait
pub trait Filter: Send + Sync {
    /// 判断是否应该处理该日志事件
    fn filter(&self, event: &LogEvent) -> FilterResult;
}

/// 过滤结果
pub enum FilterResult {
    /// 接受，继续处理
    Accept,
    /// 拒绝，跳过处理
    Reject,
    /// 中立，由下一个过滤器决定
    Neutral,
}

/// 组合过滤器
pub struct CompositeFilter {
    filters: Vec<Box<dyn Filter>>,
    logic: FilterLogic,
}

pub enum FilterLogic {
    And,
    Or,
}
```

### 8. Formatter Trait (format/mod.rs)

```rust
/// 格式化器 trait
pub trait Formatter: Send + Sync {
    /// 格式化日志事件为字符串
    fn format(&self, event: &LogEvent) -> Result<String, FormatError>;
    
    /// 解析格式化后的字符串（用于测试）
    fn parse(&self, formatted: &str) -> Result<LogEvent, FormatError>;
}

/// 文本格式化器
pub struct TextFormatter {
    /// 时间格式
    time_format: &'static str,
    /// 是否包含位置信息
    include_location: bool,
}

/// JSON 格式化器
pub struct JsonFormatter {
    /// 是否美化输出
    pretty: bool,
    /// 自定义字段映射
    field_mapping: HashMap<String, String>,
}

/// 模式格式化器
pub struct PatternFormatter {
    /// 格式模式字符串
    pattern: String,
    /// 编译后的模式
    compiled: CompiledPattern,
}
```


### 9. Async Runtime (async_runtime/mod.rs)

```rust
/// 异步日志运行时
pub struct AsyncRuntime {
    /// 发送端
    sender: crossbeam_channel::Sender<LogEvent>,
    /// 接收端（内部使用）
    receiver: crossbeam_channel::Receiver<LogEvent>,
    /// 批处理器
    batch_processor: BatchProcessor,
    /// 运行时句柄
    runtime_handle: tokio::runtime::Handle,
    /// 关闭信号
    shutdown: Arc<AtomicBool>,
}

impl AsyncRuntime {
    /// 创建新的异步运行时
    pub fn new(config: AsyncConfig) -> Result<Self, RuntimeError>;
    
    /// 发送日志事件（非阻塞）
    pub fn send(&self, event: LogEvent) -> Result<(), SendError>;
    
    /// 优雅关闭，等待所有日志写入完成
    pub async fn shutdown(&self) -> Result<(), RuntimeError>;
}

/// 批处理器
pub struct BatchProcessor {
    /// 批量大小
    batch_size: usize,
    /// 刷新超时（毫秒）
    flush_timeout_ms: u64,
    /// 当前批次
    current_batch: Vec<LogEvent>,
    /// Appenders
    appenders: Vec<Arc<dyn Appender>>,
}

impl BatchProcessor {
    /// 处理日志事件
    pub async fn process(&mut self, event: LogEvent) -> Result<(), ProcessError>;
    
    /// 强制刷新当前批次
    pub async fn flush(&mut self) -> Result<(), ProcessError>;
}
```

### 10. Configuration (config/mod.rs)

```rust
/// 日志配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogConfig {
    /// 全局最小日志级别
    pub level: Level,
    /// Appender 配置列表
    pub appenders: Vec<AppenderConfig>,
    /// 过滤器配置
    pub filters: Vec<FilterConfig>,
    /// 异步配置
    pub async_config: AsyncConfig,
    /// 文件轮转配置
    pub rolling: RollingConfig,
    /// 告警配置
    pub alerts: Option<AlertConfig>,
}

/// Appender 配置
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum AppenderConfig {
    Console(ConsoleConfig),
    File(FileConfig),
    Database(DatabaseConfig),
    Syslog(SyslogConfig),
}

/// 异步配置
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AsyncConfig {
    /// 队列容量
    pub queue_capacity: usize,
    /// 批量大小
    pub batch_size: usize,
    /// 刷新超时（毫秒）
    pub flush_timeout_ms: u64,
    /// 背压策略
    pub backpressure: BackpressureStrategy,
}

/// 背压策略
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum BackpressureStrategy {
    /// 阻塞等待
    Block,
    /// 丢弃最旧的
    DropOldest,
    /// 丢弃当前的
    DropCurrent,
}

/// 配置加载器
pub struct ConfigLoader {
    /// 配置文件路径
    path: PathBuf,
    /// 当前配置
    current: Arc<RwLock<LogConfig>>,
    /// 文件监视器
    watcher: Option<notify::RecommendedWatcher>,
}

impl ConfigLoader {
    /// 从文件加载配置
    pub fn load_from_file(path: &Path) -> Result<LogConfig, ConfigError>;
    
    /// 应用环境变量覆盖
    pub fn apply_env_overrides(config: &mut LogConfig) -> Result<(), ConfigError>;
    
    /// 验证配置
    pub fn validate(config: &LogConfig) -> Result<(), ValidationError>;
    
    /// 启动热加载监听
    pub fn start_hot_reload(&mut self) -> Result<(), ConfigError>;
    
    /// 序列化配置到 TOML
    pub fn to_toml(config: &LogConfig) -> Result<String, ConfigError>;
}
```


### 11. Application Name Utility (util/app_name.rs)

```rust
/// 应用名称获取器
pub struct AppNameResolver;

impl AppNameResolver {
    /// 获取当前应用名称
    pub fn resolve() -> String {
        Self::from_executable()
            .unwrap_or_else(|| "unknown-app".to_string())
    }
    
    /// 从可执行文件路径获取应用名
    fn from_executable() -> Option<String> {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .map(|name| Self::sanitize(&name))
    }
    
    /// 清理文件名，确保文件系统安全
    fn sanitize(name: &str) -> String {
        name.chars()
            .map(|c| match c {
                ' ' => '-',
                c if c.is_alphanumeric() || c == '-' || c == '_' => c,
                _ => '_',
            })
            .collect()
    }
}
```

### 12. Error Types (error.rs)

```rust
/// Log4r 错误类型
#[derive(Debug, thiserror::Error)]
pub enum Log4rError {
    #[error("Configuration error: {0}")]
    Config(#[from] ConfigError),
    
    #[error("Appender error: {0}")]
    Appender(#[from] AppenderError),
    
    #[error("Runtime error: {0}")]
    Runtime(#[from] RuntimeError),
    
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    
    #[error("System log error: {0}")]
    Syslog(#[from] SyslogError),
}

/// 配置错误
#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("File not found: {0}")]
    FileNotFound(PathBuf),
    
    #[error("Parse error: {0}")]
    Parse(String),
    
    #[error("Validation error: {0}")]
    Validation(String),
    
    #[error("Hot reload error: {0}")]
    HotReload(String),
}
```

## Data Models

### Configuration File Format (TOML)

```toml
# log4r 配置文件示例
# 文件路径: {app_dir}/config/{app_name}.cfg

[logging]
# 全局日志级别
level = "info"

[logging.async]
# 队列容量
queue_capacity = 10000
# 批量大小
batch_size = 100
# 刷新超时（毫秒）
flush_timeout_ms = 1000
# 背压策略: block, drop_oldest, drop_current
backpressure = "block"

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
path = "logs/{app_name}.log"
level = "info"
format = "text"
buffer_size = 8192

[logging.appenders.rolling]
# 轮转策略: time, size, time_and_size
policy = "time_and_size"
# 时间间隔（天）
time_interval_days = 1
# 最大文件大小（字节）
max_size = 104857600  # 100MB
# 最大保留天数
max_history_days = 30
# 压缩格式: none, gzip, zstd
compression = "gzip"

[[logging.filters]]
type = "level"
level = "info"

[[logging.filters]]
type = "module"
# 模块路径前缀
modules = ["my_app::core", "my_app::api"]
level = "debug"

[logging.alerts]
enabled = false

[logging.alerts.email]
smtp_host = "smtp.example.com"
smtp_port = 587
from = "alerts@example.com"
to = ["admin@example.com"]
```


### Log Entry Format

**Text Format:**
```
2025-12-11 14:30:45.123@thread-1 [INFO ] my_app::core - User logged in successfully
2025-12-11 14:30:45.456@main     [ERROR] my_app::api  - Connection failed: timeout
2025-12-11 14:30:45.789@worker-3 [FATAL] my_app::db   - Database connection lost
```

**JSON Format:**
```json
{
  "timestamp": "2025-12-11T14:30:45.123+08:00",
  "level": "INFO",
  "thread_id": "thread-1",
  "target": "my_app::core",
  "message": "User logged in successfully",
  "fields": {
    "user_id": 12345,
    "ip": "192.168.1.100"
  },
  "location": {
    "file": "src/core/auth.rs",
    "line": 42
  }
}
```

### Rotated File Naming

```
logs/
├── my_app.log                           # 当前日志文件
├── my_app.2025-12-10.log.gz            # 前一天的压缩日志
├── my_app.2025-12-10.1.log.gz          # 同一天因大小轮转的第二个文件
├── my_app.2025-12-09.log.gz
└── ...
```

## Correctness Properties


*A property is a characteristic or behavior that should hold true across all valid executions of a system-essentially, a formal statement about what the system should do. Properties serve as the bridge between human-readable specifications and machine-verifiable correctness guarantees.*

### Property 1: Log Level Ordering Consistency
*For any* two distinct log levels A and B, the comparison result SHALL be consistent with the defined ordering: TRACE < DEBUG < INFO < WARN < ERROR < FATAL
**Validates: Requirements 1.2**

### Property 2: Log Level Round-Trip
*For any* valid log level, formatting the level to a string and parsing it back SHALL produce the same level
**Validates: Requirements 1.8**

### Property 3: Level Filter Correctness
*For any* configured minimum log level M and any log event with level L, the event SHALL be filtered out if and only if L < M
**Validates: Requirements 1.6**

### Property 4: Log Entry Text Round-Trip
*For any* valid log event, serializing to text format and parsing back SHALL preserve timestamp, thread ID, level, and message
**Validates: Requirements 2.6**

### Property 5: Application Name Sanitization - Spaces
*For any* application name containing spaces, the sanitized name SHALL have all spaces replaced with hyphens
**Validates: Requirements 3.3**

### Property 6: Application Name Sanitization - Unsafe Characters
*For any* application name, the sanitized result SHALL contain only alphanumeric characters, hyphens, and underscores
**Validates: Requirements 3.4**

### Property 7: Batch Processing Order Preservation
*For any* sequence of log events submitted to the batch processor, the flushed output SHALL maintain the same chronological order
**Validates: Requirements 5.3**

### Property 8: Batch Processing No Duplicates
*For any* sequence of unique log events submitted to the batch processor, the flushed output SHALL contain no duplicates
**Validates: Requirements 5.4**

### Property 9: Batch Processing No Loss
*For any* sequence of log events submitted to the batch processor, the count of flushed events SHALL equal the count of submitted events
**Validates: Requirements 5.5**

### Property 10: JSON Structured Log Round-Trip
*For any* valid structured log event, serializing to JSON and parsing back SHALL produce an equivalent log event
**Validates: Requirements 6.5**

### Property 11: Multi-Appender Fault Isolation
*For any* set of configured Appenders where one fails, all other Appenders SHALL continue to receive and process log events
**Validates: Requirements 15.2**

### Property 12: Level Filter Accuracy
*For any* log event and level filter configuration, the filter SHALL accept events at or above the configured level and reject events below
**Validates: Requirements 17.1**

### Property 13: Configuration TOML Round-Trip
*For any* valid LogConfig, serializing to TOML and parsing back SHALL produce an equivalent configuration
**Validates: Requirements 30.6**

### Property 14: Configuration Conflict Detection
*For any* configuration containing conflicting settings, validation SHALL detect and report the conflicts
**Validates: Requirements 33.3**

### Property 15: Log Entry Completeness (No Loss)
*For any* sequence of log events sent through the async runtime, all events SHALL eventually be written to configured Appenders
**Validates: Requirements 59.1**

### Property 16: Log Entry Uniqueness (No Duplicates)
*For any* sequence of log events sent through the async runtime, each event SHALL appear exactly once in the output
**Validates: Requirements 59.2**


## Error Handling

### Error Handling Strategy

1. **使用 Result 类型**: 所有可能失败的操作返回 `Result<T, E>`
2. **错误分类**: 使用 thiserror 定义结构化错误类型
3. **错误传播**: 使用 `?` 操作符传播错误
4. **错误恢复**: 实现自动重试和降级机制
5. **错误日志**: 错误信息使用英文，便于国际化

### Error Recovery Strategies

| 错误类型 | 恢复策略 |
|---------|---------|
| 文件 I/O 失败 | 重试 3 次，间隔指数增长；失败后降级到 stderr |
| 配置解析失败 | 使用上一个有效配置；首次启动使用默认配置 |
| 系统日志写入失败 | 生成 ERROR 级别日志到 Appenders |
| 队列满 | 根据背压策略处理（阻塞/丢弃） |
| Appender 失败 | 隔离失败的 Appender，继续使用其他 Appender |

### FATAL Log System Log Failure Handling

```rust
impl Log4rCore {
    fn handle_fatal_event(&self, event: &LogEvent) {
        // 1. 写入配置的 Appenders
        self.write_to_appenders(event);
        
        // 2. 同步写入系统日志
        if let Err(e) = self.syslog_appender.write_fatal_sync(event) {
            // 3. 写入失败时，生成 ERROR 日志
            let error_event = LogEvent {
                level: Level::Error,
                message: format!(
                    "Failed to write FATAL log to system log: {}. Original message: {}",
                    e, event.message
                ),
                timestamp: OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc()),
                ..event.clone()
            };
            self.write_to_appenders(&error_event);
        }
    }
}
```

## Testing Strategy

### Dual Testing Approach

本项目采用单元测试和属性测试相结合的测试策略：

1. **单元测试**: 验证具体示例和边界情况
2. **属性测试**: 验证在所有有效输入上都应成立的通用属性

### Property-Based Testing Framework

使用 **proptest** 作为属性测试框架：

```toml
[dev-dependencies]
proptest = "1.4"
```

### Test Organization

```
tests/
├── unit/
│   ├── level_tests.rs         # 日志级别单元测试
│   ├── format_tests.rs        # 格式化单元测试
│   ├── config_tests.rs        # 配置单元测试
│   └── appender_tests.rs      # Appender 单元测试
├── property/
│   ├── level_props.rs         # 日志级别属性测试
│   ├── format_props.rs        # 格式化往返属性测试
│   ├── config_props.rs        # 配置往返属性测试
│   ├── batch_props.rs         # 批处理属性测试
│   └── integrity_props.rs     # 数据完整性属性测试
└── integration/
    ├── async_logging_test.rs  # 异步日志集成测试
    ├── rolling_test.rs        # 文件轮转集成测试
    └── hot_reload_test.rs     # 热加载集成测试
```

### Property Test Examples

```rust
use proptest::prelude::*;

// Property 2: Log Level Round-Trip
// **Feature: rust-logging-library, Property 2: Log Level Round-Trip**
proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]
    
    #[test]
    fn level_roundtrip(level in any::<Level>()) {
        let formatted = level.as_str();
        let parsed = Level::from_str(formatted).unwrap();
        prop_assert_eq!(level, parsed);
    }
}

// Property 7: Batch Processing Order Preservation
// **Feature: rust-logging-library, Property 7: Batch Processing Order Preservation**
proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]
    
    #[test]
    fn batch_order_preserved(events in prop::collection::vec(any::<LogEvent>(), 1..100)) {
        let mut processor = BatchProcessor::new(BatchConfig::default());
        let original_order: Vec<_> = events.iter().map(|e| e.id()).collect();
        
        for event in events {
            processor.process(event).await.unwrap();
        }
        let flushed = processor.flush().await.unwrap();
        let flushed_order: Vec<_> = flushed.iter().map(|e| e.id()).collect();
        
        prop_assert_eq!(original_order, flushed_order);
    }
}

// Property 13: Configuration TOML Round-Trip
// **Feature: rust-logging-library, Property 13: Configuration TOML Round-Trip**
proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]
    
    #[test]
    fn config_toml_roundtrip(config in arb_valid_config()) {
        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::from_toml(&toml_str).unwrap();
        prop_assert_eq!(config, parsed);
    }
}
```

### Test Coverage Requirements

- 单元测试覆盖率目标: 80%+
- 属性测试每个属性运行 100 次迭代
- 集成测试覆盖所有主要使用场景
