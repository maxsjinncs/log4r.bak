//! 日志级别模块
//!
//! 定义日志级别枚举和相关操作。
//!
//! # 日志级别
//!
//! 支持 6 个日志级别，按严重程度从低到高排序：
//! - TRACE: 最详细的跟踪信息
//! - DEBUG: 调试信息
//! - INFO: 一般信息
//! - WARN: 警告信息
//! - ERROR: 错误信息
//! - FATAL: 致命错误，需要写入系统日志

use owo_colors::OwoColorize;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::str::FromStr;

/// 日志级别解析错误
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseLevelError {
    /// 无效的输入字符串
    pub input: String,
}

impl fmt::Display for ParseLevelError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid log level: '{}'", self.input)
    }
}

impl std::error::Error for ParseLevelError {}

/// 日志级别枚举，支持 6 个级别
///
/// 级别按严重程度排序：TRACE < DEBUG < INFO < WARN < ERROR < FATAL
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
#[repr(u8)]
pub enum Level {
    /// 最详细的跟踪信息
    Trace = 0,
    /// 调试信息
    Debug = 1,
    /// 一般信息
    #[default]
    Info = 2,
    /// 警告信息
    Warn = 3,
    /// 错误信息
    Error = 4,
    /// 致命错误，需要写入系统日志
    Fatal = 5,
}

// 自定义 serde 序列化/反序列化，支持小写格式
impl Serialize for Level {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        // 序列化为小写字符串
        serializer.serialize_str(self.as_str_lowercase())
    }
}

impl<'de> Deserialize<'de> for Level {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let s = String::deserialize(deserializer)?;
        Level::from_str_ignore_case(&s).map_err(serde::de::Error::custom)
    }
}

/// 终端颜色类型
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LevelColor {
    /// 灰色 - TRACE
    Gray,
    /// 蓝色 - DEBUG
    Blue,
    /// 绿色 - INFO
    Green,
    /// 黄色 - WARN
    Yellow,
    /// 红色 - ERROR
    Red,
    /// 亮红色 - FATAL
    BrightRed,
}

impl Level {
    /// 所有日志级别，按严重程度从低到高排序
    pub const ALL: [Level; 6] = [
        Level::Trace,
        Level::Debug,
        Level::Info,
        Level::Warn,
        Level::Error,
        Level::Fatal,
    ];

    /// 从字符串解析日志级别（不区分大小写）
    pub fn from_str_ignore_case(s: &str) -> Result<Self, ParseLevelError> {
        match s.to_uppercase().as_str() {
            "TRACE" => Ok(Level::Trace),
            "DEBUG" => Ok(Level::Debug),
            "INFO" => Ok(Level::Info),
            "WARN" | "WARNING" => Ok(Level::Warn),
            "ERROR" => Ok(Level::Error),
            "FATAL" => Ok(Level::Fatal),
            _ => Err(ParseLevelError {
                input: s.to_string(),
            }),
        }
    }

    /// 转换为字符串（大写形式）
    #[inline]
    pub const fn as_str(&self) -> &'static str {
        match self {
            Level::Trace => "TRACE",
            Level::Debug => "DEBUG",
            Level::Info => "INFO",
            Level::Warn => "WARN",
            Level::Error => "ERROR",
            Level::Fatal => "FATAL",
        }
    }

    /// 转换为字符串（小写形式，用于配置文件）
    #[inline]
    pub const fn as_str_lowercase(&self) -> &'static str {
        match self {
            Level::Trace => "trace",
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warn => "warn",
            Level::Error => "error",
            Level::Fatal => "fatal",
        }
    }

    /// 检查是否需要写入系统日志（只有 FATAL 级别需要）
    #[inline]
    pub const fn requires_syslog(&self) -> bool {
        matches!(self, Level::Fatal)
    }

    /// 获取日志级别对应的数值
    #[inline]
    pub const fn as_u8(&self) -> u8 {
        *self as u8
    }

    /// 从数值创建日志级别
    #[inline]
    pub const fn from_u8(value: u8) -> Option<Self> {
        match value {
            0 => Some(Level::Trace),
            1 => Some(Level::Debug),
            2 => Some(Level::Info),
            3 => Some(Level::Warn),
            4 => Some(Level::Error),
            5 => Some(Level::Fatal),
            _ => None,
        }
    }

    /// 获取日志级别对应的终端颜色
    #[inline]
    pub const fn color(&self) -> LevelColor {
        match self {
            Level::Trace => LevelColor::Gray,
            Level::Debug => LevelColor::Blue,
            Level::Info => LevelColor::Green,
            Level::Warn => LevelColor::Yellow,
            Level::Error => LevelColor::Red,
            Level::Fatal => LevelColor::BrightRed,
        }
    }

    /// 格式化带颜色的日志级别字符串
    pub fn colored_str(&self) -> String {
        match self {
            Level::Trace => self.as_str().bright_black().to_string(),
            Level::Debug => self.as_str().blue().to_string(),
            Level::Info => self.as_str().green().to_string(),
            Level::Warn => self.as_str().yellow().to_string(),
            Level::Error => self.as_str().red().to_string(),
            Level::Fatal => self.as_str().bright_red().bold().to_string(),
        }
    }

    /// 格式化带颜色的日志级别字符串（固定宽度 5 字符）
    pub fn colored_str_padded(&self) -> String {
        let padded = format!("{:5}", self.as_str());
        match self {
            Level::Trace => padded.bright_black().to_string(),
            Level::Debug => padded.blue().to_string(),
            Level::Info => padded.green().to_string(),
            Level::Warn => padded.yellow().to_string(),
            Level::Error => padded.red().to_string(),
            Level::Fatal => padded.bright_red().bold().to_string(),
        }
    }
}

// 实现 PartialOrd 和 Ord trait 用于级别比较
impl PartialOrd for Level {
    #[inline]
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Level {
    #[inline]
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.as_u8().cmp(&other.as_u8())
    }
}

// 实现 Display trait 用于格式化输出
impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

// 实现 FromStr trait 用于从字符串解析
impl FromStr for Level {
    type Err = ParseLevelError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Level::from_str_ignore_case(s)
    }
}

// 与 tracing 级别的转换
impl From<tracing::Level> for Level {
    fn from(level: tracing::Level) -> Self {
        match level {
            tracing::Level::TRACE => Level::Trace,
            tracing::Level::DEBUG => Level::Debug,
            tracing::Level::INFO => Level::Info,
            tracing::Level::WARN => Level::Warn,
            tracing::Level::ERROR => Level::Error,
        }
    }
}

impl From<Level> for tracing::Level {
    fn from(level: Level) -> Self {
        match level {
            Level::Trace => tracing::Level::TRACE,
            Level::Debug => tracing::Level::DEBUG,
            Level::Info => tracing::Level::INFO,
            Level::Warn => tracing::Level::WARN,
            // ERROR 和 FATAL 都映射到 tracing 的 ERROR（tracing 没有 FATAL）
            Level::Error | Level::Fatal => tracing::Level::ERROR,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_level_ordering() {
        // 测试级别排序：TRACE < DEBUG < INFO < WARN < ERROR < FATAL
        assert!(Level::Trace < Level::Debug);
        assert!(Level::Debug < Level::Info);
        assert!(Level::Info < Level::Warn);
        assert!(Level::Warn < Level::Error);
        assert!(Level::Error < Level::Fatal);
        assert_eq!(Level::Info, Level::Info);
        assert_ne!(Level::Info, Level::Debug);
    }

    #[test]
    fn test_level_as_str() {
        assert_eq!(Level::Trace.as_str(), "TRACE");
        assert_eq!(Level::Debug.as_str(), "DEBUG");
        assert_eq!(Level::Info.as_str(), "INFO");
        assert_eq!(Level::Warn.as_str(), "WARN");
        assert_eq!(Level::Error.as_str(), "ERROR");
        assert_eq!(Level::Fatal.as_str(), "FATAL");
    }

    #[test]
    fn test_level_from_str() {
        assert_eq!(Level::from_str("TRACE"), Ok(Level::Trace));
        assert_eq!(Level::from_str("info"), Ok(Level::Info));
        assert_eq!(Level::from_str("WaRn"), Ok(Level::Warn));
        assert_eq!(Level::from_str("WARNING"), Ok(Level::Warn));
        assert!(Level::from_str("invalid").is_err());
    }

    #[test]
    fn test_level_display() {
        assert_eq!(format!("{}", Level::Info), "INFO");
        assert_eq!(format!("{}", Level::Fatal), "FATAL");
    }

    #[test]
    fn test_level_roundtrip() {
        for level in Level::ALL {
            let s = level.as_str();
            let parsed = Level::from_str(s).unwrap();
            assert_eq!(level, parsed);
        }
    }

    #[test]
    fn test_requires_syslog() {
        assert!(!Level::Trace.requires_syslog());
        assert!(!Level::Error.requires_syslog());
        assert!(Level::Fatal.requires_syslog());
    }

    #[test]
    fn test_level_color() {
        assert_eq!(Level::Trace.color(), LevelColor::Gray);
        assert_eq!(Level::Debug.color(), LevelColor::Blue);
        assert_eq!(Level::Info.color(), LevelColor::Green);
        assert_eq!(Level::Warn.color(), LevelColor::Yellow);
        assert_eq!(Level::Error.color(), LevelColor::Red);
        assert_eq!(Level::Fatal.color(), LevelColor::BrightRed);
    }

    #[test]
    fn test_level_from_u8() {
        assert_eq!(Level::from_u8(0), Some(Level::Trace));
        assert_eq!(Level::from_u8(5), Some(Level::Fatal));
        assert_eq!(Level::from_u8(6), None);
    }

    #[test]
    fn test_tracing_level_conversion() {
        assert_eq!(tracing::Level::from(Level::Trace), tracing::Level::TRACE);
        assert_eq!(tracing::Level::from(Level::Fatal), tracing::Level::ERROR);
        assert_eq!(Level::from(tracing::Level::INFO), Level::Info);
    }

    #[test]
    fn test_default_level() {
        assert_eq!(Level::default(), Level::Info);
    }

    #[test]
    fn test_colored_str() {
        for level in Level::ALL {
            let _ = level.colored_str();
            let _ = level.colored_str_padded();
        }
    }
}
