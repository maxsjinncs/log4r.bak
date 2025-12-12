# log4r

[![License](https://img.shields.io/badge/license-Apache%202.0-blue.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/rust-1.83%2B-orange.svg)](https://www.rust-lang.org/)

A high-performance, cross-platform logging library for Rust based on the tracing ecosystem, providing features similar to Java's log4j.

English | [简体中文](README.md)

## Features

- 🚀 **High Performance** - Asynchronous log processing without blocking main business logic
- 📊 **6 Log Levels** - TRACE, DEBUG, INFO, WARN, ERROR, FATAL
- 🎨 **Colored Terminal Output** - Colorful logs using owo-colors
- 📁 **Multiple Output Targets** - Console, file, system log, database
- 🔄 **Smart File Rotation** - Hybrid rotation strategy based on time and size
- 📦 **Automatic Compression** - Support for gzip and zstd compression formats
- ⚙️ **TOML Configuration** - Clean configuration file format with hot-reload support
- 🔧 **Runtime Adjustment** - Dynamic log level adjustment without restart
- 📝 **Structured Logging** - JSON format output support
- 🔒 **Zero Log Loss** - Ensures log integrity through async queues and graceful shutdown
- 🖥️ **Cross-Platform** - Supports Windows, macOS, Linux

## Quick Start

### Add Dependency

Add to your `Cargo.toml`:

```toml
[dependencies]
log4r = { path = "path/to/log4r" }
```

### Basic Usage

```rust
use log4r::Log4r;

fn main() {
    // Initialize with default configuration
    Log4r::init().expect("Failed to initialize logger");

    // Log messages
    log4r::trace!("This is a TRACE level log");
    log4r::debug!("This is a DEBUG level log");
    log4r::info!("Application started");
    log4r::warn!("This is a warning");
    log4r::error!("An error occurred: {}", "connection timeout");
    log4r::fatal!("Fatal error, application will exit");

    // Graceful shutdown (ensures all logs are written)
    Log4r::shutdown().expect("Failed to shutdown logger");
}
```

### Using Configuration File

```rust
use log4r::Log4r;
use std::path::Path;

fn main() {
    // Load from configuration file
    Log4r::init_with_file(Path::new("config/app.cfg"))
        .expect("Failed to initialize logger");

    log4r::info!("Initialized with configuration file");
}
```

### Custom Configuration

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

    Log4r::with_config(config).expect("Failed to initialize logger");

    log4r::debug!("Initialized with custom configuration");
}
```

### Structured Logging

```rust
use log4r::Log4r;

fn main() {
    Log4r::init().expect("Failed to initialize logger");

    // Use structured fields
    log4r::info!(
        user_id = 12345,
        action = "login",
        ip = "192.168.1.100",
        "User logged in successfully"
    );
}
```


## Configuration

log4r uses TOML format configuration files. The default path is `{app_dir}/config/{app_name}.cfg`.

### Configuration File Example

```toml
[logging]
# Global log level: trace, debug, info, warn, error, fatal
level = "info"

# Async processing configuration
[logging.async_config]
queue_capacity = 10000    # Message queue capacity
batch_size = 100          # Batch processing size
flush_timeout_ms = 1000   # Flush timeout (milliseconds)
backpressure = "block"    # Backpressure strategy: block, synchronous, discard_by_level

# Console output
[[logging.appenders]]
type = "console"
name = "console"
target = "stdout"         # stdout or stderr
level = "debug"
color = true              # Colored output
format = "text"           # text, json, pattern

# File output
[[logging.appenders]]
type = "file"
name = "file"
path = "logs/{app_name}.log"
level = "info"
format = "text"
buffer_size = 8192

# File rotation configuration
[logging.rolling]
policy = "time_and_size"  # time, size, time_and_size
time_interval_days = 1    # Rotation interval (days)
max_size = 104857600      # Max file size (100MB)
max_history_days = 30     # Retention days (minimum 30)
compression = "gzip"      # none, gzip, zstd

# Filter configuration
[[logging.filters]]
type = "level"
level = "info"

# Alert configuration (optional)
[logging.alerts]
enabled = false
```

### Environment Variable Overrides

Configuration file settings can be overridden via environment variables:

| Environment Variable | Description |
|---------------------|-------------|
| `LOG4R_LEVEL` | Global log level |
| `LOG4R_FILE_PATH` | Log file path |
| `LOG4R_QUEUE_CAPACITY` | Queue capacity |
| `LOG4R_BATCH_SIZE` | Batch size |
| `LOG4R_COLOR` | Enable colored output |

### Configuration Templates

The project provides several configuration templates in the `config-templates/` directory:

- `development.cfg` - Development environment (verbose logging, colored output)
- `production.cfg` - Production environment (moderate log level, compression enabled)
- `high-performance.cfg` - High performance configuration (optimized throughput)

## Log Format

### Text Format

```
2025-12-11 14:30:45.123@thread-1 [INFO ] my_app::core - User logged in successfully
2025-12-11 14:30:45.456@main     [ERROR] my_app::api  - Connection failed: timeout
```

### JSON Format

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
  }
}
```

## Log Levels

| Level | Description | Color |
|-------|-------------|-------|
| TRACE | Most detailed tracing information | Gray |
| DEBUG | Debug information | Blue |
| INFO | General information | Green |
| WARN | Warning messages | Yellow |
| ERROR | Error messages | Red |
| FATAL | Fatal errors (also written to system log) | Bright Red |

## Runtime Level Adjustment

```rust
use log4r::{Log4r, Level};

// Adjust global log level
Log4r::set_level(Level::Debug).expect("Failed to set level");

// Set log level for specific module
Log4r::set_module_level("my_app::core", Level::Trace)
    .expect("Failed to set module level");

// Remove module level setting (revert to global level)
Log4r::remove_module_level("my_app::core")
    .expect("Failed to remove module level");
```

## Command Line Tool

log4r provides a CLI tool for log management:

```bash
# Validate configuration file
log4r-cli validate config/app.cfg

# Manually trigger log rotation
log4r-cli rotate logs/app.log

# View log status
log4r-cli status

# Convert log4j configuration to log4r format
log4r-cli convert log4j.xml -o app.cfg
```

## System Log Integration

FATAL level logs are automatically written synchronously to the operating system log:

- **Windows**: Windows Event Log
- **macOS**: Console.app (os_log)
- **Linux**: systemd journal

## File Rotation

Three rotation strategies are supported:

1. **Time-based** (`time`) - Daily rotation
2. **Size-based** (`size`) - Rotate when exceeding specified size
3. **Hybrid** (`time_and_size`) - Consider both time and size

Rotated file naming convention:
```
logs/
├── app.log                    # Current log
├── app.2025-12-10.log.gz     # Previous day's compressed log
├── app.2025-12-10.1.log.gz   # Second file of the same day
└── ...
```

## Performance Optimization

- Lock-free message queue using crossbeam-channel
- Batch processing to reduce I/O operations
- Lazy evaluation to avoid unnecessary string formatting
- Memory pooling and object reuse to reduce heap allocations

## Technology Stack

- **Core Framework**: tracing, tracing-subscriber, tracing-appender
- **Async Runtime**: tokio
- **Lock-free Queue**: crossbeam-channel
- **Time Handling**: time
- **Colored Output**: owo-colors
- **Configuration Parsing**: toml, serde
- **Compression**: flate2 (gzip), zstd

## System Requirements

- Rust 1.83+
- Supported Operating Systems: Windows, macOS, Linux

## License

This project is licensed under the [Apache License 2.0](LICENSE).

## Links

- [API Documentation](https://docs.rs/log4r) (Coming soon)
- [Changelog](CHANGELOG.md)
- [Contributing Guide](CONTRIBUTING.md)
