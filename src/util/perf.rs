//! 性能优化工具模块
//!
//! 提供各种性能优化工具和辅助函数。
//!
//! # 功能
//!
//! - 内联小字符串优化
//! - 预分配缓冲区
//! - 快速格式化工具
//!
//! # Requirements
//!
//! - F009: 内存安全保证
//! - F010: 性能优化

use std::fmt::Write;

/// 预分配的格式化缓冲区大小
pub const DEFAULT_FORMAT_BUFFER_SIZE: usize = 256;

/// 快速格式化整数到字符串
///
/// 避免使用 format! 宏的开销，直接写入预分配的缓冲区。
///
/// # 参数
///
/// * `value` - 要格式化的整数
/// * `buffer` - 目标缓冲区
///
/// # 示例
///
/// ```rust,ignore
/// use log4r::util::perf::format_u64;
///
/// let mut buf = String::with_capacity(20);
/// format_u64(12345, &mut buf);
/// assert_eq!(buf, "12345");
/// ```
#[inline]
pub fn format_u64(value: u64, buffer: &mut String) {
    let _ = write!(buffer, "{}", value);
}

/// 快速格式化整数到字符串（带填充）
///
/// # 参数
///
/// * `value` - 要格式化的整数
/// * `width` - 最小宽度
/// * `buffer` - 目标缓冲区
#[inline]
pub fn format_u64_padded(value: u64, width: usize, buffer: &mut String) {
    let _ = write!(buffer, "{:0width$}", value, width = width);
}

/// 快速格式化 i64 到字符串
#[inline]
pub fn format_i64(value: i64, buffer: &mut String) {
    let _ = write!(buffer, "{}", value);
}

/// 快速格式化 f64 到字符串
#[inline]
pub fn format_f64(value: f64, buffer: &mut String) {
    let _ = write!(buffer, "{}", value);
}

/// 快速格式化 f64 到字符串（指定精度）
#[inline]
pub fn format_f64_precision(value: f64, precision: usize, buffer: &mut String) {
    let _ = write!(buffer, "{:.precision$}", value, precision = precision);
}

/// 内联小字符串
///
/// 对于小于等于 23 字节的字符串，直接存储在栈上，避免堆分配。
/// 这是一个简化的实现，适用于日志级别名称等短字符串。
#[derive(Clone, Copy)]
pub struct SmallString {
    /// 内联存储
    data: [u8; 23],
    /// 长度
    len: u8,
}

impl SmallString {
    /// 最大内联长度
    pub const MAX_LEN: usize = 23;

    /// 创建空的小字符串
    #[inline]
    pub const fn new() -> Self {
        Self {
            data: [0; 23],
            len: 0,
        }
    }

    /// 从字符串切片创建
    ///
    /// 如果字符串超过最大长度，将被截断。
    #[inline]
    pub fn from_str(s: &str) -> Self {
        let bytes = s.as_bytes();
        let len = bytes.len().min(Self::MAX_LEN);
        let mut data = [0u8; 23];
        data[..len].copy_from_slice(&bytes[..len]);
        Self {
            data,
            len: len as u8,
        }
    }

    /// 获取字符串切片
    #[inline]
    pub fn as_str(&self) -> &str {
        // SAFETY: 我们只存储有效的 UTF-8 字符串
        unsafe { std::str::from_utf8_unchecked(&self.data[..self.len as usize]) }
    }

    /// 获取长度
    #[inline]
    pub const fn len(&self) -> usize {
        self.len as usize
    }

    /// 检查是否为空
    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl Default for SmallString {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Debug for SmallString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:?}", self.as_str())
    }
}

impl std::fmt::Display for SmallString {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.as_str())
    }
}

impl PartialEq for SmallString {
    fn eq(&self, other: &Self) -> bool {
        self.as_str() == other.as_str()
    }
}

impl Eq for SmallString {}

impl PartialEq<str> for SmallString {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl<'a> PartialEq<&'a str> for SmallString {
    fn eq(&self, other: &&'a str) -> bool {
        self.as_str() == *other
    }
}

impl From<&str> for SmallString {
    fn from(s: &str) -> Self {
        Self::from_str(s)
    }
}

/// 预分配的字符串构建器
///
/// 用于高效构建日志消息，避免多次重新分配。
pub struct FastStringBuilder {
    buffer: String,
}

impl FastStringBuilder {
    /// 创建一个新的构建器
    #[inline]
    pub fn new() -> Self {
        Self {
            buffer: String::with_capacity(DEFAULT_FORMAT_BUFFER_SIZE),
        }
    }

    /// 创建一个指定容量的构建器
    #[inline]
    pub fn with_capacity(capacity: usize) -> Self {
        Self {
            buffer: String::with_capacity(capacity),
        }
    }

    /// 追加字符串
    #[inline]
    pub fn push_str(&mut self, s: &str) -> &mut Self {
        self.buffer.push_str(s);
        self
    }

    /// 追加字符
    #[inline]
    pub fn push(&mut self, c: char) -> &mut Self {
        self.buffer.push(c);
        self
    }

    /// 追加格式化的整数
    #[inline]
    pub fn push_u64(&mut self, value: u64) -> &mut Self {
        format_u64(value, &mut self.buffer);
        self
    }

    /// 追加格式化的整数（带填充）
    #[inline]
    pub fn push_u64_padded(&mut self, value: u64, width: usize) -> &mut Self {
        format_u64_padded(value, width, &mut self.buffer);
        self
    }

    /// 追加格式化的浮点数
    #[inline]
    pub fn push_f64(&mut self, value: f64) -> &mut Self {
        format_f64(value, &mut self.buffer);
        self
    }

    /// 清空缓冲区（保留容量）
    #[inline]
    pub fn clear(&mut self) {
        self.buffer.clear();
    }

    /// 获取构建的字符串
    #[inline]
    pub fn as_str(&self) -> &str {
        &self.buffer
    }

    /// 消费构建器，返回字符串
    #[inline]
    pub fn into_string(self) -> String {
        self.buffer
    }

    /// 获取当前长度
    #[inline]
    pub fn len(&self) -> usize {
        self.buffer.len()
    }

    /// 检查是否为空
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.buffer.is_empty()
    }

    /// 获取容量
    #[inline]
    pub fn capacity(&self) -> usize {
        self.buffer.capacity()
    }
}

impl Default for FastStringBuilder {
    fn default() -> Self {
        Self::new()
    }
}

impl std::fmt::Write for FastStringBuilder {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.buffer.push_str(s);
        Ok(())
    }
}

/// 检查日志级别是否启用（内联优化）
///
/// 这是一个编译时优化提示，帮助编译器内联级别检查。
#[inline(always)]
pub fn is_level_enabled(current: u8, min: u8) -> bool {
    current >= min
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_format_u64() {
        let mut buf = String::new();
        format_u64(12345, &mut buf);
        assert_eq!(buf, "12345");

        buf.clear();
        format_u64(0, &mut buf);
        assert_eq!(buf, "0");

        buf.clear();
        format_u64(u64::MAX, &mut buf);
        assert_eq!(buf, "18446744073709551615");
    }

    #[test]
    fn test_format_u64_padded() {
        let mut buf = String::new();
        format_u64_padded(42, 5, &mut buf);
        assert_eq!(buf, "00042");

        buf.clear();
        format_u64_padded(12345, 3, &mut buf);
        assert_eq!(buf, "12345"); // 不截断
    }

    #[test]
    fn test_small_string() {
        let s = SmallString::from_str("hello");
        assert_eq!(s.as_str(), "hello");
        assert_eq!(s.len(), 5);
        assert!(!s.is_empty());

        let empty = SmallString::new();
        assert!(empty.is_empty());
        assert_eq!(empty.len(), 0);
    }

    #[test]
    fn test_small_string_truncation() {
        let long = "this is a very long string that exceeds the maximum length";
        let s = SmallString::from_str(long);
        assert_eq!(s.len(), SmallString::MAX_LEN);
        assert_eq!(s.as_str(), &long[..SmallString::MAX_LEN]);
    }

    #[test]
    fn test_small_string_equality() {
        let s1 = SmallString::from_str("hello");
        let s2 = SmallString::from_str("hello");
        let s3 = SmallString::from_str("world");

        assert_eq!(s1, s2);
        assert_ne!(s1, s3);
        assert_eq!(s1, "hello");
        assert!(s1 == "hello");
    }

    #[test]
    fn test_fast_string_builder() {
        let mut builder = FastStringBuilder::new();
        builder.push_str("Hello, ");
        builder.push_str("world!");
        assert_eq!(builder.as_str(), "Hello, world!");

        builder.clear();
        builder.push_u64(42);
        assert_eq!(builder.as_str(), "42");

        builder.clear();
        builder.push_u64_padded(7, 3);
        assert_eq!(builder.as_str(), "007");
    }

    #[test]
    fn test_fast_string_builder_capacity() {
        let builder = FastStringBuilder::with_capacity(1024);
        assert!(builder.capacity() >= 1024);
    }

    #[test]
    fn test_is_level_enabled() {
        assert!(is_level_enabled(2, 2)); // INFO >= INFO
        assert!(is_level_enabled(4, 2)); // ERROR >= INFO
        assert!(!is_level_enabled(1, 2)); // DEBUG < INFO
    }
}
