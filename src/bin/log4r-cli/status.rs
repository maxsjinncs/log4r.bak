//! 状态查看命令模块
//!
//! 实现日志系统状态查看功能。

use crate::style::{self, Status};
use owo_colors::OwoColorize;
use std::path::Path;
use time::OffsetDateTime;

/// 执行状态查看命令
///
/// # Requirements
///
/// - F056: 命令行工具
pub fn execute(config: Option<&Path>, format: &str, verbose: bool) -> Result<(), String> {
    style::print_status("Checking", "日志系统状态", Status::Running);

    // 加载配置（如果指定）
    let log_config = if let Some(config_path) = config {
        if !config_path.exists() {
            return Err(format!("配置文件不存在: {}", config_path.display()));
        }
        if verbose {
            style::detail("配置文件", style::path(config_path.display()));
        }
        Some(
            log4r::config::ConfigLoader::load_from_file(config_path)
                .map_err(|e| format!("加载配置失败: {}", e))?,
        )
    } else {
        None
    };

    // 收集日志文件状态信息
    let log_files_info = if let Some(ref cfg) = log_config {
        collect_log_files_info(cfg)
    } else {
        Vec::new()
    };

    // 获取当前时间
    let current_time = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());
    let timestamp = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
        current_time.year(),
        current_time.month() as u8,
        current_time.day(),
        current_time.hour(),
        current_time.minute(),
        current_time.second()
    );

    // 收集状态信息
    let status_info = StatusInfo {
        timestamp,
        initialized: log4r::Log4r::is_initialized(),
        level: log4r::Log4r::level().map(|l| l.to_string()),
        queue_len: log4r::Log4r::queue_len(),
        queue_fill_ratio: log4r::Log4r::queue_fill_ratio(),
        config_path: config.map(|p| p.to_string_lossy().to_string()),
        appender_count: log_config.as_ref().map(|c| c.appenders.len()),
        log_files: log_files_info,
        rolling_config: log_config.as_ref().map(|c| RollingInfo {
            policy: format!("{:?}", c.rolling.policy),
            time_interval_days: c.rolling.time_interval_days,
            max_size: c.rolling.max_size,
            max_history_days: c.rolling.max_history_days,
            compression: format!("{:?}", c.rolling.compression),
        }),
    };

    // 输出状态
    match format.to_lowercase().as_str() {
        "text" => print_status_text(&status_info),
        "json" => print_status_json(&status_info)?,
        _ => return Err(format!("不支持的输出格式: {}", format)),
    }

    Ok(())
}

/// 收集日志文件信息
fn collect_log_files_info(config: &log4r::config::LogConfig) -> Vec<LogFileInfo> {
    let mut files = Vec::new();

    for appender in &config.appenders {
        if let log4r::config::AppenderConfig::File(file_config) = appender {
            let path = Path::new(&file_config.path);
            let (exists, size) = if path.exists() {
                let size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
                (true, size)
            } else {
                (false, 0)
            };

            // 统计轮转文件
            let (rolled_count, rolled_size) = if let Some(parent) = path.parent() {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    count_rolled_files(parent, stem)
                } else {
                    (0, 0)
                }
            } else {
                (0, 0)
            };

            files.push(LogFileInfo {
                name: file_config.name.clone(),
                path: file_config.path.clone(),
                exists,
                size,
                rolled_count,
                rolled_size,
            });
        }
    }

    files
}

/// 统计轮转文件数量和大小
fn count_rolled_files(dir: &Path, base_name: &str) -> (usize, u64) {
    let mut count = 0;
    let mut total_size = 0u64;

    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten() {
            if let Some(file_name) = entry.file_name().to_str() {
                if file_name.starts_with(base_name) && file_name != format!("{}.log", base_name) {
                    if let Ok(metadata) = entry.metadata() {
                        if metadata.is_file() {
                            count += 1;
                            total_size += metadata.len();
                        }
                    }
                }
            }
        }
    }

    (count, total_size)
}

/// 状态信息结构
#[derive(serde::Serialize)]
struct StatusInfo {
    timestamp: String,
    initialized: bool,
    level: Option<String>,
    queue_len: Option<usize>,
    queue_fill_ratio: Option<f64>,
    config_path: Option<String>,
    appender_count: Option<usize>,
    log_files: Vec<LogFileInfo>,
    rolling_config: Option<RollingInfo>,
}

/// 日志文件信息
#[derive(serde::Serialize)]
struct LogFileInfo {
    name: String,
    path: String,
    exists: bool,
    size: u64,
    rolled_count: usize,
    rolled_size: u64,
}

/// 轮转配置信息
#[derive(serde::Serialize)]
struct RollingInfo {
    policy: String,
    time_interval_days: u32,
    max_size: u64,
    max_history_days: u32,
    compression: String,
}

/// 以文本格式打印状态
fn print_status_text(status: &StatusInfo) {
    style::header("log4r 状态");
    println!("  查询时间: {}", status.timestamp.cyan());
    println!();

    // 运行时状态
    style::subheader("运行时状态");
    let init_status = if status.initialized {
        "是".green().to_string()
    } else {
        "否".red().to_string()
    };
    println!("  已初始化: {}", init_status);

    if let Some(level) = &status.level {
        println!("  日志级别: {}", level.yellow());
    }

    if let Some(queue_len) = status.queue_len {
        println!("  队列长度: {}", style::number(queue_len));
    }

    if let Some(ratio) = status.queue_fill_ratio {
        let ratio_str = style::percent(ratio * 100.0);
        let colored_ratio = if ratio > 0.8 {
            ratio_str.red().to_string()
        } else if ratio > 0.5 {
            ratio_str.yellow().to_string()
        } else {
            ratio_str.green().to_string()
        };
        println!("  队列填充率: {}", colored_ratio);
    }

    println!();

    // 配置信息
    style::subheader("配置信息");
    if let Some(path) = &status.config_path {
        println!("  配置文件: {}", style::path(path));
    } else {
        println!("  配置文件: {}", "未指定".bright_black());
    }

    if let Some(count) = status.appender_count {
        println!("  Appender 数量: {}", style::number(count));
    }

    // 轮转配置
    if let Some(rolling) = &status.rolling_config {
        println!();
        style::subheader("轮转配置");
        println!("  策略: {}", rolling.policy.cyan());
        println!(
            "  时间间隔: {} 天",
            style::number(rolling.time_interval_days)
        );
        println!("  最大文件大小: {}", style::bytes(rolling.max_size));
        println!(
            "  最大保留天数: {} 天",
            style::number(rolling.max_history_days)
        );
        println!("  压缩格式: {}", rolling.compression.cyan());
    }

    // 日志文件信息
    if !status.log_files.is_empty() {
        println!();
        style::subheader("日志文件");
        for file in &status.log_files {
            println!("  {} ({}):", file.name.bold(), style::path(&file.path));
            let status_str = if file.exists {
                "存在".green().to_string()
            } else {
                "不存在".red().to_string()
            };
            println!("    状态: {}", status_str);
            if file.exists {
                println!("    当前大小: {}", style::bytes(file.size));
            }
            if file.rolled_count > 0 {
                println!("    轮转文件: {} 个", style::number(file.rolled_count));
                println!("    轮转文件总大小: {}", style::bytes(file.rolled_size));
            }
        }
    }

    println!();
    style::print_status("Finished", "状态检查完成", Status::Success);
}

/// 以 JSON 格式打印状态
fn print_status_json(status: &StatusInfo) -> Result<(), String> {
    let json =
        serde_json::to_string_pretty(status).map_err(|e| format!("序列化状态失败: {}", e))?;
    println!("{}", json);
    Ok(())
}
