//! 配置验证命令模块
//!
//! 实现 log4r 配置文件的验证功能。

use crate::style::{self, Status};
use std::path::Path;

/// 执行配置验证命令
pub fn execute(config: &Path, strict: bool, verbose: bool) -> Result<(), String> {
    // 检查文件是否存在
    if !config.exists() {
        return Err(format!("配置文件不存在: {}", config.display()));
    }

    style::print_status("Validating", style::path(config.display()), Status::Running);

    if verbose {
        style::detail("严格模式", if strict { "是" } else { "否" });
    }

    // 加载并验证配置
    let log_config = log4r::config::ConfigLoader::load_from_file(config)
        .map_err(|e| format!("加载配置失败: {}", e))?;

    if verbose {
        style::detail("Appenders", log_config.appenders.len());
        style::detail("Filters", log_config.filters.len());
        style::detail("日志级别", log_config.level.as_str());
    }

    // 执行验证
    match log4r::config::validate::ConfigValidator::validate(&log_config) {
        Ok(()) => {
            style::print_status("Finished", "配置文件有效", Status::Success);
            Ok(())
        }
        Err(errors) => {
            // 打印所有错误
            for error in &errors.errors {
                style::error(error);
            }

            if strict || errors.has_errors() {
                Err("配置验证失败".to_string())
            } else {
                style::print_status("Finished", "配置文件有效（存在警告）", Status::Warning);
                Ok(())
            }
        }
    }
}
