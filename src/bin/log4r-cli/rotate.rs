//! 日志轮转命令模块
//!
//! 实现手动触发日志轮转功能。

use crate::style::{self, Status};
use log4r::appender::rolling::{
    AtomicRoller, CompressionFormat, FileCompressor, RetentionManager, TimeAndSizeRollingPolicy,
};
use std::path::Path;
use time::OffsetDateTime;

/// 执行日志轮转命令
///
/// # Requirements
///
/// - F024: 手动轮转触发
pub fn execute(
    path: &Path,
    force: bool,
    compress: &str,
    cleanup: Option<u32>,
    verbose: bool,
) -> Result<(), String> {
    // 检查文件是否存在
    if !path.exists() {
        return Err(format!("日志文件不存在: {}", path.display()));
    }

    style::print_status("Rotating", style::path(path.display()), Status::Running);

    if verbose {
        if force {
            style::detail("强制模式", "是");
        }
        style::detail("压缩格式", compress);
        if let Some(days) = cleanup {
            style::detail("清理过期文件", format!("{} 天", days));
        }
    }

    // 获取文件大小
    let file_size = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);

    if verbose {
        style::detail("当前文件大小", style::bytes(file_size));
    }

    // 如果文件为空且非强制模式，跳过轮转
    if file_size == 0 && !force {
        style::print_status("Skipped", "日志文件为空", Status::Warning);
        return Ok(());
    }

    // 解析压缩格式
    let compression = parse_compression_format(compress)?;

    // 获取当前时间
    let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());

    // 创建轮转策略
    let policy = TimeAndSizeRollingPolicy::builder()
        .compression(CompressionFormat::None)
        .build();

    // 执行轮转
    let roll_result = AtomicRoller::roll_with_sequence(path, &policy, now)
        .map_err(|e| format!("轮转失败: {}", e))?;

    style::print_status(
        "Rolled",
        format!("序号 {}", style::number(roll_result.sequence)),
        Status::Success,
    );

    if verbose {
        style::detail("原文件", style::path(roll_result.original_path.display()));
        style::detail("新文件", style::path(roll_result.rolled_path.display()));
    }

    // 如果需要压缩，执行压缩
    if compression != CompressionFormat::None {
        compress_rolled_file(&roll_result.rolled_path, compression, verbose)?;
    }

    // 如果需要清理过期文件
    if let Some(retention_days) = cleanup {
        cleanup_expired_files(path, retention_days, verbose)?;
    }

    style::print_status("Finished", "轮转完成", Status::Success);
    Ok(())
}

/// 解析压缩格式字符串
fn parse_compression_format(compress: &str) -> Result<CompressionFormat, String> {
    match compress.to_lowercase().as_str() {
        "none" | "" => Ok(CompressionFormat::None),
        "gzip" | "gz" => Ok(CompressionFormat::Gzip),
        "zstd" | "zst" => Ok(CompressionFormat::Zstd),
        _ => Err(format!(
            "不支持的压缩格式: {}。支持的格式: none, gzip, zstd",
            compress
        )),
    }
}

/// 压缩轮转后的文件
fn compress_rolled_file(
    rolled_path: &std::path::Path,
    compression: CompressionFormat,
    verbose: bool,
) -> Result<(), String> {
    style::print_status(
        "Compressing",
        style::path(rolled_path.display()),
        Status::Running,
    );

    let compress_result = FileCompressor::compress(rolled_path, compression)
        .map_err(|e| format!("压缩失败: {}", e))?;

    let ratio = if compress_result.original_size > 0 {
        (compress_result.compressed_size as f64 / compress_result.original_size as f64) * 100.0
    } else {
        0.0
    };

    style::print_status(
        "Compressed",
        format!(
            "{} → {} ({})",
            style::bytes(compress_result.original_size),
            style::bytes(compress_result.compressed_size),
            style::percent(ratio)
        ),
        Status::Success,
    );

    if verbose {
        style::detail("原始大小", style::bytes(compress_result.original_size));
        style::detail("压缩后大小", style::bytes(compress_result.compressed_size));
        style::detail("压缩率", style::percent(ratio));
    }

    Ok(())
}

/// 清理过期文件
fn cleanup_expired_files(path: &Path, retention_days: u32, verbose: bool) -> Result<(), String> {
    style::print_status(
        "Cleaning",
        format!("保留 {} 天", retention_days),
        Status::Running,
    );

    // 获取日志目录和基础文件名
    let log_dir = path.parent().unwrap_or(Path::new("."));
    let base_name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .ok_or_else(|| "无法获取文件基础名称".to_string())?;

    let manager = RetentionManager::new(retention_days);
    let cleanup_result = manager.cleanup_expired_files(log_dir, base_name);

    if cleanup_result.deleted_count > 0 {
        style::print_status(
            "Cleaned",
            format!(
                "删除 {} 个文件，释放 {}",
                style::number(cleanup_result.deleted_count),
                style::bytes(cleanup_result.freed_bytes)
            ),
            Status::Success,
        );

        if verbose {
            for file in &cleanup_result.deleted_files {
                style::detail("已删除", style::path(file.display()));
            }
        }
    } else {
        style::print_status("Cleaned", "没有需要清理的过期文件", Status::Info);
    }

    if cleanup_result.has_failures() {
        style::warning("部分文件删除失败:");
        for (file, error) in &cleanup_result.failed_files {
            style::detail(&file.display().to_string(), error);
        }
    }

    Ok(())
}
