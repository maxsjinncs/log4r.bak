# log4r

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.83%2B-orange.svg)](https://www.rust-lang.org/)

基于 Rust tracing 生态系统的高性能、跨平台日志库，提供类似 Java log4j 的功能特性。

[English](README_EN.md) | 简体中文

## 特性

- 🚀 **高性能** - 异步日志处理，不阻塞主业务逻辑
- 📊 **6 个日志级别** - TRACE, DEBUG, INFO, WARN, ERROR, FATAL
- 🎨 **彩色终端输出** - 使用 owo-colors 实现彩色日志
- 📁 **多输出目标** - 控制台、文件、系统日志、数据库
- 🔄 **智能文件轮转** - 基于时间和大小的混合轮转策略
- 📦 **自动压缩归档** - 支持 gzip 和 zstd 压缩格式
- ⚙️ **TOML 配置** - 简洁的配置文件格式，支持热加载
- 🔧 **运行时调整** - 动态调整日志级别，无需重启
- 📝 **结构化日志** - 支持 JSON 格式输出
- 🔒 **零日志丢失** - 通过异步队列和优雅关闭确保日志完整性
- 🖥️ **跨平台** - 支持 Windows、macOS、Linux

## 快速开始

### 添加依赖

在 `Cargo.toml` 中添加：

```toml
[dependencies]
log4r = { path = "path/to/log4r" }
```

### 基础用法

```rust
use log4r::Log4r;

fn main() {
    // 使用默认配置初始化
    Log4r::init().expect("初始化日志系统失败");

    // 记录日志
    log4r::trace!("这是 TRACE 级别日志");
    log4r::debug!("这是 DEBUG 级别日志");
    log4r::info!("应用程序已启动");
    log4r::warn!("这是一个警告");
    log4r::error!("发生错误: {}", "连接超时");
    log4r::fatal!("致命错误，程序即将退出");

    // 优雅关闭（确保所有日志写入完成）
    Log4r::shutdown().expect("关闭日志系统失败");
}
```

### 使用配置文件

```rust
use log4r::Log4r;
use std::path::Path;

fn main() {
    // 从配置文件加载
    Log4r::init_with_file(Path::new("config/app.cfg"))
        .expect("初始化日志系统失败");

    log4r::info!("使用配置文件初始化成功");
}
```

### 自定义配置

```rust
use log4r::{Log4r, Level};
use log4r::config::{LogConfig, AppenderConfig, ConsoleConfig, ConsoleTarget, FormatType};

fn main() {
    let config = LogConfig::with_level(Level::Debug)
        .add_appender(AppenderConfig::Console(ConsoleConfig {
            name: "stdout".to_string(),
            target: ConsoleTarget::Stdout,
            level: Level::Debug,
            color: true,
            format: FormatType::Text,
        }));

    Log4r::with_config(config).expect("初始化日志系统失败");

    log4r::debug!("自定义配置初始化成功");
}
```

### 结构化日志

```rust
use log4r::Log4r;

fn main() {
    Log4r::init().expect("初始化日志系统失败");

    // 使用结构化字段
    log4r::info!(
        user_id = 12345,
        action = "login",
        ip = "192.168.1.100",
        "用户登录成功"
    );
}
```


## 配置说明

log4r 使用 TOML 格式的配置文件，默认路径为 `{app_dir}/config/{app_name}.cfg`。

### 配置文件示例

```toml
[logging]
# 全局日志级别: trace, debug, info, warn, error, fatal
level = "info"

# 异步处理配置
[logging.async_config]
queue_capacity = 10000    # 消息队列容量
batch_size = 100          # 批量处理大小
flush_timeout_ms = 1000   # 刷新超时（毫秒）
backpressure = "block"    # 背压策略: block, synchronous, discard_by_level

# 控制台输出
[[logging.appenders]]
type = "console"
name = "console"
target = "stdout"         # stdout 或 stderr
level = "debug"
color = true              # 彩色输出
format = "text"           # text, json, pattern

# 文件输出
[[logging.appenders]]
type = "file"
name = "file"
path = "logs/{app_name}.log"
level = "info"
format = "text"
buffer_size = 8192

# 文件轮转配置
[logging.rolling]
policy = "time_and_size"  # time, size, time_and_size
time_interval_days = 1    # 轮转间隔（天）
max_size = 104857600      # 最大文件大小（100MB）
max_history_days = 30     # 保留天数（最小 30 天）
compression = "gzip"      # none, gzip, zstd

# 过滤器配置
[[logging.filters]]
type = "level"
level = "info"

# 告警配置（可选）
[logging.alerts]
enabled = false
```

### 环境变量覆盖

支持通过环境变量覆盖配置文件中的设置：

| 环境变量 | 说明 |
|---------|------|
| `LOG4R_LEVEL` | 全局日志级别 |
| `LOG4R_FILE_PATH` | 日志文件路径 |
| `LOG4R_QUEUE_CAPACITY` | 队列容量 |
| `LOG4R_BATCH_SIZE` | 批量大小 |
| `LOG4R_COLOR` | 是否启用彩色输出 |

### 配置模板

项目提供了多个配置模板，位于 `config-templates/` 目录：

- `development.cfg` - 开发环境配置（详细日志，彩色输出）
- `production.cfg` - 生产环境配置（适中日志级别，启用压缩）
- `high-performance.cfg` - 高性能配置（优化吞吐量）

## 日志格式

### 文本格式

```
2025-12-11 14:30:45.123@thread-1 [INFO ] my_app::core - 用户登录成功
2025-12-11 14:30:45.456@main     [ERROR] my_app::api  - 连接失败: 超时
```

### JSON 格式

```json
{
  "timestamp": "2025-12-11T14:30:45.123+08:00",
  "level": "INFO",
  "thread_id": "thread-1",
  "target": "my_app::core",
  "message": "用户登录成功",
  "fields": {
    "user_id": 12345,
    "ip": "192.168.1.100"
  }
}
```

## 日志级别

| 级别 | 说明 | 颜色 |
|-----|------|------|
| TRACE | 最详细的跟踪信息 | 灰色 |
| DEBUG | 调试信息 | 蓝色 |
| INFO | 一般信息 | 绿色 |
| WARN | 警告信息 | 黄色 |
| ERROR | 错误信息 | 红色 |
| FATAL | 致命错误（同时写入系统日志） | 亮红色 |

## 运行时级别调整

```rust
use log4r::{Log4r, Level};

// 调整全局日志级别
Log4r::set_level(Level::Debug).expect("设置级别失败");

// 为特定模块设置日志级别
Log4r::set_module_level("my_app::core", Level::Trace)
    .expect("设置模块级别失败");

// 移除模块级别设置（恢复使用全局级别）
Log4r::remove_module_level("my_app::core")
    .expect("移除模块级别失败");
```

## 命令行工具

log4r 提供命令行工具用于日志管理：

```bash
# 验证配置文件
log4r-cli validate config/app.cfg

# 手动触发日志轮转
log4r-cli rotate logs/app.log

# 查看日志状态
log4r-cli status

# 转换 log4j 配置为 log4r 格式
log4r-cli convert log4j.xml -o app.cfg
```

## 系统日志集成

FATAL 级别的日志会自动同步写入操作系统日志：

- **Windows**: Windows Event Log
- **macOS**: Console.app (os_log)
- **Linux**: systemd journal

## 文件轮转

支持三种轮转策略：

1. **基于时间** (`time`) - 按天轮转
2. **基于大小** (`size`) - 超过指定大小时轮转
3. **混合策略** (`time_and_size`) - 同时考虑时间和大小

轮转后的文件命名规则：
```
logs/
├── app.log                    # 当前日志
├── app.2025-12-10.log.gz     # 前一天的压缩日志
├── app.2025-12-10.1.log.gz   # 同一天的第二个文件
└── ...
```

## 性能优化

- 使用 crossbeam-channel 实现无锁消息队列
- 批量处理减少 I/O 操作
- 惰性求值避免不必要的字符串格式化
- 内存池和对象复用减少堆分配

## 技术栈

- **核心框架**: tracing, tracing-subscriber, tracing-appender
- **异步运行时**: tokio
- **无锁队列**: crossbeam-channel
- **时间处理**: time
- **彩色输出**: owo-colors
- **配置解析**: toml, serde
- **压缩**: flate2 (gzip), zstd

## 系统要求

- Rust 1.83+
- 支持的操作系统: Windows, macOS, Linux

## 许可证

本项目采用 [Apache License 2.0](LICENSE) 许可证。

## 相关链接

- [API 文档](https://docs.rs/log4r) (待发布)
- [更新日志](CHANGELOG.md)
- [贡献指南](CONTRIBUTING.md)
