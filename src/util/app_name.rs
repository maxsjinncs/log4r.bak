//! 应用名获取模块
//!
//! 从可执行文件路径获取应用名称，支持跨平台处理。
//!
//! # 功能
//!
//! - 自动从可执行文件路径提取应用名
//! - Windows 平台自动移除 `.exe` 扩展名
//! - 空格替换为连字符
//! - 不安全字符替换为下划线
//! - 失败时回退到 "unknown-app"
//!
//! # 示例
//!
//! ```rust
//! use log4r::util::app_name::AppNameResolver;
//!
//! let app_name = AppNameResolver::resolve();
//! println!("应用名: {}", app_name);
//! ```

/// 应用名称获取器
///
/// 提供从可执行文件路径获取应用名称的功能。
pub struct AppNameResolver;

impl AppNameResolver {
    /// 获取当前应用名称
    ///
    /// 从可执行文件路径提取应用名，并进行清理处理。
    /// 如果无法获取，则返回 "unknown-app"。
    ///
    /// # 返回值
    ///
    /// 清理后的应用名称字符串
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::util::app_name::AppNameResolver;
    ///
    /// let name = AppNameResolver::resolve();
    /// assert!(!name.is_empty());
    /// ```
    pub fn resolve() -> String {
        Self::from_executable().unwrap_or_else(|| "unknown-app".to_string())
    }

    /// 从可执行文件路径获取应用名
    ///
    /// 使用 `std::env::current_exe()` 获取当前可执行文件路径，
    /// 然后提取文件名（不含扩展名）并进行清理。
    ///
    /// # 返回值
    ///
    /// - `Some(String)` - 成功获取并清理后的应用名
    /// - `None` - 无法获取可执行文件路径
    fn from_executable() -> Option<String> {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.file_stem().map(|s| s.to_string_lossy().into_owned()))
            .map(|name| Self::sanitize(&name))
    }

    /// 清理文件名，确保文件系统安全
    ///
    /// 处理规则：
    /// - 空格替换为连字符 `-`
    /// - 保留字母数字字符、连字符 `-` 和下划线 `_`
    /// - 其他字符替换为下划线 `_`
    ///
    /// # 参数
    ///
    /// * `name` - 原始应用名称
    ///
    /// # 返回值
    ///
    /// 清理后的安全文件名
    ///
    /// # 示例
    ///
    /// ```rust
    /// use log4r::util::app_name::AppNameResolver;
    ///
    /// assert_eq!(AppNameResolver::sanitize("my app"), "my-app");
    /// assert_eq!(AppNameResolver::sanitize("app@v1.0"), "app_v1_0");
    /// ```
    pub fn sanitize(name: &str) -> String {
        name.chars()
            .map(|c| match c {
                ' ' => '-',
                c if c.is_alphanumeric() || c == '-' || c == '_' => c,
                _ => '_',
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_resolve_returns_non_empty() {
        // resolve() 应该总是返回非空字符串
        let name = AppNameResolver::resolve();
        assert!(!name.is_empty());
    }

    #[test]
    fn test_sanitize_spaces_to_hyphens() {
        // 空格应该被替换为连字符
        assert_eq!(AppNameResolver::sanitize("my app"), "my-app");
        assert_eq!(AppNameResolver::sanitize("my  app"), "my--app");
        assert_eq!(AppNameResolver::sanitize(" app "), "-app-");
    }

    #[test]
    fn test_sanitize_preserves_safe_chars() {
        // 字母数字、连字符和下划线应该保留
        assert_eq!(AppNameResolver::sanitize("my-app"), "my-app");
        assert_eq!(AppNameResolver::sanitize("my_app"), "my_app");
        assert_eq!(AppNameResolver::sanitize("myApp123"), "myApp123");
        assert_eq!(AppNameResolver::sanitize("my-app_v2"), "my-app_v2");
    }

    #[test]
    fn test_sanitize_unsafe_chars_to_underscore() {
        // 不安全字符应该被替换为下划线
        assert_eq!(AppNameResolver::sanitize("app@v1"), "app_v1");
        assert_eq!(AppNameResolver::sanitize("app.exe"), "app_exe");
        assert_eq!(AppNameResolver::sanitize("app/name"), "app_name");
        assert_eq!(AppNameResolver::sanitize("app\\name"), "app_name");
        assert_eq!(AppNameResolver::sanitize("app:name"), "app_name");
        assert_eq!(AppNameResolver::sanitize("app*name"), "app_name");
        assert_eq!(AppNameResolver::sanitize("app?name"), "app_name");
        assert_eq!(AppNameResolver::sanitize("app<name>"), "app_name_");
        assert_eq!(AppNameResolver::sanitize("app|name"), "app_name");
    }

    #[test]
    fn test_sanitize_mixed_chars() {
        // 混合字符测试
        assert_eq!(AppNameResolver::sanitize("My App@v1.0"), "My-App_v1_0");
        assert_eq!(
            AppNameResolver::sanitize("test app (beta)"),
            "test-app-_beta_"
        );
    }

    #[test]
    fn test_sanitize_empty_string() {
        // 空字符串应该返回空字符串
        assert_eq!(AppNameResolver::sanitize(""), "");
    }

    #[test]
    fn test_sanitize_unicode_chars() {
        // Unicode 字母数字应该保留
        assert_eq!(AppNameResolver::sanitize("应用"), "应用");
        assert_eq!(AppNameResolver::sanitize("app日志"), "app日志");
    }
}
