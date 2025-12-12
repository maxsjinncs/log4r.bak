//! CLI 彩色输出样式模块
//!
//! 模仿 Cargo 的输出风格，提供统一的彩色输出功能。
//!
//! # 输出风格
//!
//! - 状态标签（如 "Compiling", "Finished"）使用绿色加粗
//! - 警告使用黄色加粗
//! - 错误使用红色加粗
//! - 信息使用青色
//! - 成功标记使用绿色

#![allow(dead_code)]

use owo_colors::OwoColorize;
use std::fmt::Display;
use std::io::{self, Write};

/// 初始化终端颜色支持
///
/// 在 Windows 上启用虚拟终端处理，使 ANSI 颜色代码生效
pub fn init() {
    #[cfg(windows)]
    {
        // 启用 Windows 虚拟终端处理
        use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
        use windows_sys::Win32::System::Console::{
            GetConsoleMode, GetStdHandle, SetConsoleMode, ENABLE_VIRTUAL_TERMINAL_PROCESSING,
            STD_ERROR_HANDLE, STD_OUTPUT_HANDLE,
        };

        unsafe {
            // 启用 stdout 的虚拟终端处理
            let stdout = GetStdHandle(STD_OUTPUT_HANDLE);
            if stdout != INVALID_HANDLE_VALUE && !stdout.is_null() {
                let mut mode = 0;
                if GetConsoleMode(stdout, &mut mode) != 0 {
                    let _ = SetConsoleMode(stdout, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }

            // 启用 stderr 的虚拟终端处理
            let stderr = GetStdHandle(STD_ERROR_HANDLE);
            if stderr != INVALID_HANDLE_VALUE && !stderr.is_null() {
                let mut mode = 0;
                if GetConsoleMode(stderr, &mut mode) != 0 {
                    let _ = SetConsoleMode(stderr, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
                }
            }
        }
    }

    // 强制启用 owo-colors 的颜色输出
    // 这会覆盖自动检测，确保在支持 ANSI 的终端中显示颜色
    if std::env::var("NO_COLOR").is_err() {
        owo_colors::set_override(true);
    }
}

/// 状态类型，决定输出颜色
#[derive(Debug, Clone, Copy)]
pub enum Status {
    /// 正在进行的操作（绿色加粗）
    Running,
    /// 成功完成（绿色加粗）
    Success,
    /// 警告信息（黄色加粗）
    Warning,
    /// 错误信息（红色加粗）
    Error,
    /// 一般信息（青色加粗）
    Info,
    /// 详细信息（灰色）
    Verbose,
}

/// 打印带状态标签的消息（类似 Cargo 风格）
///
/// # 示例
///
/// ```text
///    Converting log4j.xml -> log4r.cfg
///     Finished conversion in 0.5s
/// ```
pub fn print_status<T: Display>(status: &str, message: T, status_type: Status) {
    let status_width = 12; // Cargo 使用 12 字符宽度
    let formatted_status = format!("{:>width$}", status, width = status_width);

    match status_type {
        Status::Running | Status::Success => {
            print!("{} ", formatted_status.green().bold());
        }
        Status::Warning => {
            print!("{} ", formatted_status.yellow().bold());
        }
        Status::Error => {
            print!("{} ", formatted_status.red().bold());
        }
        Status::Info => {
            print!("{} ", formatted_status.cyan().bold());
        }
        Status::Verbose => {
            print!("{} ", formatted_status.bright_black());
        }
    }
    println!("{}", message);
}

/// 打印带状态标签的消息到 stderr
pub fn eprint_status<T: Display>(status: &str, message: T, status_type: Status) {
    let status_width = 12;
    let formatted_status = format!("{:>width$}", status, width = status_width);

    match status_type {
        Status::Running | Status::Success => {
            eprint!("{} ", formatted_status.green().bold());
        }
        Status::Warning => {
            eprint!("{} ", formatted_status.yellow().bold());
        }
        Status::Error => {
            eprint!("{} ", formatted_status.red().bold());
        }
        Status::Info => {
            eprint!("{} ", formatted_status.cyan().bold());
        }
        Status::Verbose => {
            eprint!("{} ", formatted_status.bright_black());
        }
    }
    eprintln!("{}", message);
}

/// 打印成功消息
pub fn success<T: Display>(message: T) {
    println!("{} {}", "✓".green().bold(), message);
}

/// 打印警告消息
pub fn warning<T: Display>(message: T) {
    println!("{} {}", "⚠".yellow().bold(), message);
}

/// 打印错误消息
pub fn error<T: Display>(message: T) {
    eprintln!("{} {}", "✗".red().bold(), message);
}

/// 打印详细信息（仅在 verbose 模式下）
pub fn verbose<T: Display>(message: T, is_verbose: bool) {
    if is_verbose {
        println!("{}", message.bright_black());
    }
}

/// 打印带缩进的详细信息
pub fn detail<T: Display>(label: &str, value: T) {
    println!("  {}: {}", label.bright_black(), value);
}

/// 打印分隔线
pub fn separator() {
    println!("{}", "─".repeat(50).bright_black());
}

/// 打印标题
pub fn header<T: Display>(title: T) {
    println!();
    println!("{}", format!("=== {} ===", title).cyan().bold());
    println!();
}

/// 打印子标题
pub fn subheader<T: Display>(title: T) {
    println!("{}", format!("【{}】", title).cyan());
}

/// 格式化文件路径（高亮显示）
pub fn path<T: Display>(p: T) -> String {
    p.cyan().to_string()
}

/// 格式化数值（高亮显示）
pub fn number<T: Display>(n: T) -> String {
    n.yellow().to_string()
}

/// 格式化百分比
pub fn percent(value: f64) -> String {
    format!("{:.1}%", value).yellow().to_string()
}

/// 格式化字节大小（人类可读）
pub fn bytes(size: u64) -> String {
    if size >= 1024 * 1024 * 1024 {
        format!("{:.2} GB", size as f64 / 1024.0 / 1024.0 / 1024.0)
            .yellow()
            .to_string()
    } else if size >= 1024 * 1024 {
        format!("{:.2} MB", size as f64 / 1024.0 / 1024.0)
            .yellow()
            .to_string()
    } else if size >= 1024 {
        format!("{:.2} KB", size as f64 / 1024.0)
            .yellow()
            .to_string()
    } else {
        format!("{} B", size).yellow().to_string()
    }
}

/// 刷新 stdout
pub fn flush() {
    let _ = io::stdout().flush();
}
