//! 配置文件示例
//!
//! 演示使用配置文件初始化日志系统，包括：
//! - 从 TOML 配置文件加载配置
//! - 配置文件的结构和选项
//! - 环境变量覆盖
//! - 配置热加载
//! - 运行时级别调整
//!
//! # 运行方式
//!
//! ```bash
//! cargo run --example config_file
//! ```

use log4r::config::{
    AppenderConfig, AsyncConfig, BackpressureStrategy, CompressionFormat, ConsoleConfig,
    ConsoleTarget, FilterConfig, FormatType, LogConfig, RollingConfig, RollingPolicy,
};
use log4r::{debug, error, info, warn, Level, Log4r};

#[tokio::main]
async fn main() {
    println!("=== log4r 配置文件示例 ===\n");

    // ========================================================================
    // 方式一：从配置文件加载
    // ========================================================================
    println!("--- 方式一：从配置文件加载 ---");
    println!("默认配置文件路径: {{app_dir}}/config/{{app_name}}.cfg");
    println!("如果文件不存在，会自动创建默认配置\n");

    // 注意：实际使用时可以这样加载：
    // Log4r::init().expect("初始化失败");
    // 或者指定配置文件路径：
    // Log4r::init_with_file(Path::new("config/my_app.cfg")).expect("初始化失败");

    // ========================================================================
    // 方式二：程序化配置（本示例使用此方式演示配置选项）
    // ========================================================================
    println!("--- 方式二：程序化配置 ---\n");

    // 创建完整的配置示例
    let config = create_example_config();

    // 打印配置信息
    print_config_info(&config);

    // 初始化日志系统
    Log4r::with_config(config).expect("初始化日志系统失败");

    info!("日志系统已使用程序化配置初始化");

    // ========================================================================
    // 演示配置效果
    // ========================================================================
    println!("\n--- 配置效果演示 ---");

    // 这些日志会根据配置的级别和过滤器进行处理
    debug!("这是 DEBUG 级别日志");
    info!("这是 INFO 级别日志");
    warn!("这是 WARN 级别日志");
    error!("这是 ERROR 级别日志");

    // ========================================================================
    // 运行时级别调整
    // ========================================================================
    println!("\n--- 运行时级别调整 ---");

    info!("当前全局日志级别: {:?}", Log4r::level());

    // 调整全局级别
    Log4r::set_level(Level::Warn).expect("设置级别失败");
    info!("这条 INFO 日志不会显示（级别已调整为 WARN）");
    warn!("这条 WARN 日志会显示");

    // 为特定模块设置级别
    Log4r::set_module_level("my_app::core", Level::Debug).expect("设置模块级别失败");
    info!("已为 my_app::core 模块设置 DEBUG 级别");

    // 查看所有模块级别设置
    if let Some(module_levels) = Log4r::module_levels() {
        info!("模块级别设置: {:?}", module_levels);
    }

    // 恢复全局级别
    Log4r::set_level(Level::Debug).expect("设置级别失败");

    // ========================================================================
    // 配置文件格式说明
    // ========================================================================
    println!("\n--- 配置文件格式说明 ---");
    print_config_format_help();

    // ========================================================================
    // 环境变量覆盖
    // ========================================================================
    println!("\n--- 环境变量覆盖 ---");
    print_env_override_help();

    // ========================================================================
    // 优雅关闭
    // ========================================================================
    info!("示例即将结束");
    Log4r::shutdown_async().await.expect("关闭日志系统失败");

    println!("\n=== 示例结束 ===");
}

/// 创建示例配置
fn create_example_config() -> LogConfig {
    LogConfig {
        // 全局日志级别
        level: Level::Debug,

        // Appender 配置
        appenders: vec![
            // 控制台输出
            AppenderConfig::Console(ConsoleConfig {
                name: "console".to_string(),
                target: ConsoleTarget::Stdout,
                level: Level::Debug,
                color: true,
                format: FormatType::Text,
            }),
            // 文件输出（注释掉以避免创建文件）
            // AppenderConfig::File(FileConfig {
            //     name: "file".to_string(),
            //     path: "logs/example.log".to_string(),
            //     level: Level::Info,
            //     format: FormatType::Text,
            //     buffer_size: 8192,
            //     rolling: None,
            // }),
        ],

        // 过滤器配置
        filters: vec![
            // 级别过滤器
            FilterConfig::Level {
                level: Level::Debug,
            },
        ],

        // 异步配置
        async_config: AsyncConfig {
            queue_capacity: 10000,
            batch_size: 100,
            flush_timeout_ms: 1000,
            backpressure: BackpressureStrategy::Block,
        },

        // 文件轮转配置
        rolling: RollingConfig {
            policy: RollingPolicy::TimeAndSize,
            time_interval_days: 1,
            max_size: 104857600, // 100MB
            max_history_days: 30,
            compression: CompressionFormat::Gzip,
        },

        // 告警配置（可选）
        alerts: None,
    }
}

/// 打印配置信息
fn print_config_info(config: &LogConfig) {
    println!("配置信息:");
    println!("  全局日志级别: {:?}", config.level);
    println!("  Appender 数量: {}", config.appenders.len());
    println!("  过滤器数量: {}", config.filters.len());
    println!("  异步配置:");
    println!("    队列容量: {}", config.async_config.queue_capacity);
    println!("    批量大小: {}", config.async_config.batch_size);
    println!("    刷新超时: {}ms", config.async_config.flush_timeout_ms);
    println!("    背压策略: {:?}", config.async_config.backpressure);
    println!("  轮转配置:");
    println!("    策略: {:?}", config.rolling.policy);
    println!("    时间间隔: {} 天", config.rolling.time_interval_days);
    println!("    最大文件大小: {} 字节", config.rolling.max_size);
    println!("    保留天数: {} 天", config.rolling.max_history_days);
    println!("    压缩格式: {:?}", config.rolling.compression);
}

/// 打印配置文件格式帮助
fn print_config_format_help() {
    println!(
        r#"
TOML 配置文件格式示例:

```toml
[logging]
# 全局日志级别: trace, debug, info, warn, error, fatal
level = "info"

# 异步处理配置
[logging.async_config]
queue_capacity = 10000      # 队列容量
batch_size = 100            # 批量大小
flush_timeout_ms = 1000     # 刷新超时（毫秒）
backpressure = "block"      # 背压策略: block, synchronous, discard_by_level

# 文件轮转配置
[logging.rolling]
policy = "time_and_size"    # 轮转策略: time, size, time_and_size
time_interval_days = 1      # 时间间隔（天）
max_size = 104857600        # 最大文件大小（字节）
max_history_days = 30       # 保留天数（最小 30 天）
compression = "gzip"        # 压缩格式: none, gzip, zstd

# 控制台输出配置
[[logging.appenders]]
type = "console"
name = "stdout"
target = "stdout"           # stdout 或 stderr
level = "debug"
color = true
format = "text"             # text 或 json

# 文件输出配置
[[logging.appenders]]
type = "file"
name = "file"
path = "logs/app.log"
level = "info"
format = "text"
buffer_size = 8192

# 过滤器配置
[[logging.filters]]
type = "level"
level = "info"

[[logging.filters]]
type = "module"
modules = ["my_app::core", "my_app::api"]
level = "debug"

[[logging.filters]]
type = "regex"
pattern = "password.*"
accept = false
```
"#
    );
}

/// 打印环境变量覆盖帮助
fn print_env_override_help() {
    println!(
        r#"
支持的环境变量:

LOG4R_LEVEL          - 覆盖全局日志级别
LOG4R_FILE_PATH      - 覆盖日志文件路径
LOG4R_QUEUE_CAPACITY - 覆盖队列容量
LOG4R_BATCH_SIZE     - 覆盖批量大小
LOG4R_FLUSH_TIMEOUT  - 覆盖刷新超时（毫秒）

使用示例:
  LOG4R_LEVEL=debug cargo run --example config_file
  LOG4R_FILE_PATH=/var/log/myapp.log cargo run --example config_file

环境变量优先级高于配置文件。
"#
    );
}
