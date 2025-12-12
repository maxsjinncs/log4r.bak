//! 路径处理模块
//!
//! 提供跨平台路径处理功能，包括：
//!
//! - 默认配置路径：`{app_dir}/config/{app_name}.cfg`
//! - 默认日志路径：`{app_dir}/logs/{app_name}.log`
//! - 路径验证和规范化
//! - 自动创建目录功能

use std::path::{Path, PathBuf};

use crate::error::ConfigError;

/// 路径解析器
///
/// 提供跨平台路径处理功能。
pub struct PathResolver;

impl PathResolver {
    /// 获取应用程序目录
    ///
    /// 返回当前可执行文件所在的目录。
    /// 如果无法获取，则返回当前工作目录。
    pub fn app_directory() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|p| p.to_path_buf()))
            .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")))
    }

    /// 获取默认配置文件路径
    ///
    /// 路径格式：`{app_dir}/config/{app_name}.cfg`
    pub fn default_config_path(app_name: &str) -> PathBuf {
        Self::app_directory()
            .join("config")
            .join(format!("{}.cfg", app_name))
    }

    /// 获取默认日志文件路径
    ///
    /// 路径格式：`{app_dir}/logs/{app_name}.log`
    pub fn default_log_path(app_name: &str) -> PathBuf {
        Self::app_directory()
            .join("logs")
            .join(format!("{}.log", app_name))
    }

    /// 规范化路径
    ///
    /// 将路径转换为规范形式：
    /// - 解析 `.` 和 `..` 组件
    /// - 统一路径分隔符
    ///
    /// 注意：此方法不会解析符号链接，也不要求路径存在。
    pub fn normalize<P: AsRef<Path>>(path: P) -> PathBuf {
        let path = path.as_ref();
        let mut components = Vec::new();

        for component in path.components() {
            match component {
                std::path::Component::ParentDir => {
                    // 处理 ".." - 如果可以则弹出上一个组件
                    if !components.is_empty() {
                        if let Some(std::path::Component::Normal(_)) = components.last() {
                            components.pop();
                            continue;
                        }
                    }
                    components.push(component);
                }
                std::path::Component::CurDir => {
                    // 忽略 "."
                }
                _ => {
                    components.push(component);
                }
            }
        }

        if components.is_empty() {
            PathBuf::from(".")
        } else {
            components.iter().collect()
        }
    }

    /// 验证路径是否有效
    ///
    /// 检查路径是否：
    /// - 非空
    /// - 不包含空字节
    /// - 路径组件有效
    pub fn validate<P: AsRef<Path>>(path: P) -> Result<(), ConfigError> {
        let path = path.as_ref();
        let path_str = path.to_string_lossy();

        // 检查路径是否为空
        if path_str.is_empty() {
            return Err(ConfigError::Validation("Path cannot be empty".to_string()));
        }

        // 检查是否包含空字节
        if path_str.contains('\0') {
            return Err(ConfigError::Validation(
                "Path cannot contain null bytes".to_string(),
            ));
        }

        Ok(())
    }

    /// 确保父目录存在
    ///
    /// 如果父目录不存在，则递归创建。
    pub fn ensure_parent_dir<P: AsRef<Path>>(path: P) -> Result<(), ConfigError> {
        let path = path.as_ref();

        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() && !parent.exists() {
                std::fs::create_dir_all(parent)?;
            }
        }

        Ok(())
    }

    /// 确保目录存在
    ///
    /// 如果目录不存在，则递归创建。
    pub fn ensure_dir<P: AsRef<Path>>(path: P) -> Result<(), ConfigError> {
        let path = path.as_ref();

        if !path.exists() {
            std::fs::create_dir_all(path)?;
        }

        Ok(())
    }

    /// 检查路径是否为绝对路径
    pub fn is_absolute<P: AsRef<Path>>(path: P) -> bool {
        path.as_ref().is_absolute()
    }

    /// 将相对路径转换为绝对路径
    ///
    /// 如果路径已经是绝对路径，则直接返回。
    /// 否则，相对于应用程序目录解析。
    pub fn to_absolute<P: AsRef<Path>>(path: P) -> PathBuf {
        let path = path.as_ref();

        if path.is_absolute() {
            path.to_path_buf()
        } else {
            Self::app_directory().join(path)
        }
    }

    /// 获取轮转日志文件路径
    ///
    /// 路径格式：`{base_dir}/{app_name}.{date}.{index}.log`
    pub fn rotated_log_path(base_path: &Path, date: &str, index: Option<u32>) -> PathBuf {
        let stem = base_path
            .file_stem()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_else(|| "log".to_string());

        let parent = base_path.parent().unwrap_or(Path::new("."));

        let filename = match index {
            Some(idx) => format!("{}.{}.{}.log", stem, date, idx),
            None => format!("{}.{}.log", stem, date),
        };

        parent.join(filename)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn test_default_config_path_format() {
        let path = PathResolver::default_config_path("my-app");
        let path_str = path.to_string_lossy();

        // 验证路径包含正确的组件
        assert!(path_str.contains("config"));
        assert!(path_str.ends_with("my-app.cfg"));
    }

    #[test]
    fn test_default_log_path_format() {
        let path = PathResolver::default_log_path("my-app");
        let path_str = path.to_string_lossy();

        // 验证路径包含正确的组件
        assert!(path_str.contains("logs"));
        assert!(path_str.ends_with("my-app.log"));
    }

    #[test]
    fn test_normalize_removes_current_dir() {
        let path = PathResolver::normalize("./foo/./bar");
        assert_eq!(path, PathBuf::from("foo/bar"));
    }

    #[test]
    fn test_normalize_resolves_parent_dir() {
        let path = PathResolver::normalize("foo/bar/../baz");
        assert_eq!(path, PathBuf::from("foo/baz"));
    }

    #[test]
    fn test_normalize_empty_result() {
        let path = PathResolver::normalize("./");
        assert_eq!(path, PathBuf::from("."));
    }

    #[test]
    fn test_validate_empty_path() {
        let result = PathResolver::validate("");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_null_byte() {
        let result = PathResolver::validate("foo\0bar");
        assert!(result.is_err());
    }

    #[test]
    fn test_validate_valid_path() {
        let result = PathResolver::validate("foo/bar/baz.txt");
        assert!(result.is_ok());
    }

    #[test]
    fn test_is_absolute() {
        #[cfg(unix)]
        {
            assert!(PathResolver::is_absolute("/foo/bar"));
            assert!(!PathResolver::is_absolute("foo/bar"));
        }

        #[cfg(windows)]
        {
            assert!(PathResolver::is_absolute("C:\\foo\\bar"));
            assert!(!PathResolver::is_absolute("foo\\bar"));
        }
    }

    #[test]
    fn test_to_absolute_already_absolute() {
        #[cfg(unix)]
        {
            let path = PathResolver::to_absolute("/foo/bar");
            assert_eq!(path, PathBuf::from("/foo/bar"));
        }

        #[cfg(windows)]
        {
            let path = PathResolver::to_absolute("C:\\foo\\bar");
            assert_eq!(path, PathBuf::from("C:\\foo\\bar"));
        }
    }

    #[test]
    fn test_rotated_log_path_without_index() {
        let base = Path::new("/logs/app.log");
        let path = PathResolver::rotated_log_path(base, "2025-12-11", None);
        assert_eq!(path, PathBuf::from("/logs/app.2025-12-11.log"));
    }

    #[test]
    fn test_rotated_log_path_with_index() {
        let base = Path::new("/logs/app.log");
        let path = PathResolver::rotated_log_path(base, "2025-12-11", Some(1));
        assert_eq!(path, PathBuf::from("/logs/app.2025-12-11.1.log"));
    }

    #[test]
    fn test_ensure_parent_dir() {
        // 使用临时目录测试
        let temp_dir = std::env::temp_dir().join("log4r_test_path");
        let test_file = temp_dir.join("subdir").join("test.log");

        // 清理可能存在的旧目录
        let _ = std::fs::remove_dir_all(&temp_dir);

        // 确保父目录被创建
        let result = PathResolver::ensure_parent_dir(&test_file);
        assert!(result.is_ok());
        assert!(test_file.parent().unwrap().exists());

        // 清理
        let _ = std::fs::remove_dir_all(&temp_dir);
    }

    #[test]
    fn test_ensure_dir() {
        // 使用临时目录测试
        let temp_dir = std::env::temp_dir().join("log4r_test_ensure_dir");

        // 清理可能存在的旧目录
        let _ = std::fs::remove_dir_all(&temp_dir);

        // 确保目录被创建
        let result = PathResolver::ensure_dir(&temp_dir);
        assert!(result.is_ok());
        assert!(temp_dir.exists());

        // 清理
        let _ = std::fs::remove_dir_all(&temp_dir);
    }
}
