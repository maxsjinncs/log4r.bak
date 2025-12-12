//! 工具模块
//!
//! 提供通用工具函数，包括应用名获取、路径处理、时间处理和性能优化工具。
//!
//! # 模块结构
//!
//! - [`app_name`] - 应用名获取，从可执行文件路径提取应用名称
//! - [`path`] - 路径处理，提供跨平台路径操作功能
//! - [`perf`] - 性能优化工具，包括快速格式化和内联小字符串
//! - [`pool`] - 对象池，用于减少频繁创建对象的堆分配开销
//! - [`time`] - 时间处理，使用 time crate 处理时间
//!
//! # 示例
//!
//! ## 获取应用名
//!
//! ```rust
//! use log4r::util::app_name::AppNameResolver;
//!
//! let app_name = AppNameResolver::resolve();
//! println!("应用名: {}", app_name);
//!
//! // 清理不安全字符
//! let sanitized = AppNameResolver::sanitize("my app@v1.0");
//! assert_eq!(sanitized, "my-app_v1_0");
//! ```
//!
//! ## 路径处理
//!
//! ```rust
//! use log4r::util::path::PathResolver;
//!
//! // 获取默认配置路径
//! let config_path = PathResolver::default_config_path("my-app");
//!
//! // 获取默认日志路径
//! let log_path = PathResolver::default_log_path("my-app");
//!
//! // 规范化路径
//! let normalized = PathResolver::normalize("./foo/../bar");
//! ```
//!
//! ## 时间处理
//!
//! ```rust
//! use log4r::util::time::{now, format_timestamp, parse_timestamp};
//!
//! // 获取当前时间
//! let timestamp = now();
//!
//! // 格式化时间
//! let formatted = format_timestamp(&timestamp);
//! println!("当前时间: {}", formatted);
//!
//! // 解析时间字符串
//! if let Ok(parsed) = parse_timestamp(&formatted) {
//!     println!("解析结果: {:?}", parsed);
//! }
//! ```
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F003: 自动应用名获取
//! - F029: 文件路径处理
//! - F036: 标准配置文件路径
//! - F037: 标准日志文件路径
//! - C003: 使用 time crate 处理时间

pub mod app_name;
pub mod path;
pub mod perf;
pub mod pool;
pub mod time;

// 重新导出常用类型
pub use app_name::AppNameResolver;
pub use path::PathResolver;
pub use perf::{FastStringBuilder, SmallString};
pub use pool::{
    global_buffer_pool, global_string_pool, pooled_buffer, pooled_string, ByteBufferPool, Pool,
    Pooled, PooledBufferExt, PooledStringExt, StringPool,
};
pub use time::{
    format_timestamp, format_timestamp_with_thread, local_offset, now, parse_timestamp,
};
