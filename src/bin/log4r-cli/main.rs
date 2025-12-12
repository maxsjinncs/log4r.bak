#![doc(html_no_source)]
//! log4r 命令行工具
//!
//! 提供日志管理和配置转换功能。
//!
//! # 功能
//!
//! - `convert`: 将 log4j 配置转换为 log4r 配置
//! - `rotate`: 手动触发日志轮转
//! - `status`: 查看日志系统状态
//! - `validate`: 验证配置文件
//!
//! # 使用示例
//!
//! ```bash
//! # 查看帮助
//! log4r-cli --help
//!
//! # 转换 log4j 配置
//! log4r-cli convert --input log4j.xml --output log4r.cfg
//!
//! # 验证配置文件
//! log4r-cli validate --config config/app.cfg
//!
//! # 手动触发日志轮转
//! log4r-cli rotate --path logs/app.log
//!
//! # 查看状态
//! log4r-cli status --config config/app.cfg
//! ```

mod convert;
mod rotate;
mod status;
mod style;
mod validate;

use clap::builder::styling::{AnsiColor, Effects, Styles};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::process::ExitCode;

/// 定义 CLI 帮助信息的颜色样式（类似 Cargo）
const STYLES: Styles = Styles::styled()
    .header(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .usage(AnsiColor::Green.on_default().effects(Effects::BOLD))
    .literal(AnsiColor::Cyan.on_default().effects(Effects::BOLD))
    .placeholder(AnsiColor::Cyan.on_default())
    .valid(AnsiColor::Green.on_default())
    .invalid(AnsiColor::Red.on_default());

/// log4r 命令行管理工具
///
/// 提供日志配置转换、验证和管理功能
#[derive(Parser)]
#[command(name = "log4r-cli")]
#[command(author, version, about, long_about = None)]
#[command(propagate_version = true)]
#[command(styles = STYLES)]
struct Cli {
    /// 子命令
    #[command(subcommand)]
    command: Commands,

    /// 启用详细输出
    #[arg(short, long, global = true)]
    verbose: bool,
}

/// 可用的子命令
#[derive(Subcommand)]
enum Commands {
    /// 将 log4j 配置转换为 log4r 配置
    Convert {
        /// 输入文件路径 (log4j XML 或 properties 文件)
        #[arg(short, long)]
        input: PathBuf,

        /// 输出文件路径 (log4r TOML 配置)
        #[arg(short, long)]
        output: Option<PathBuf>,

        /// 输出格式
        #[arg(short, long, default_value = "toml")]
        format: String,
    },

    /// 验证 log4r 配置文件
    Validate {
        /// 配置文件路径
        #[arg(short, long)]
        config: PathBuf,

        /// 严格模式（警告也视为错误）
        #[arg(long)]
        strict: bool,
    },

    /// 手动触发日志轮转
    Rotate {
        /// 日志文件路径
        #[arg(short, long)]
        path: PathBuf,

        /// 强制轮转（忽略时间和大小条件）
        #[arg(long)]
        force: bool,

        /// 轮转后压缩格式 (none, gzip, zstd)
        #[arg(short, long, default_value = "none")]
        compress: String,

        /// 清理过期文件（指定保留天数，最小 30 天）
        #[arg(long)]
        cleanup: Option<u32>,
    },

    /// 查看日志系统状态
    Status {
        /// 配置文件路径
        #[arg(short, long)]
        config: Option<PathBuf>,

        /// 输出格式 (text, json)
        #[arg(short, long, default_value = "text")]
        format: String,
    },
}

fn main() -> ExitCode {
    // 初始化终端颜色支持（Windows 需要启用虚拟终端处理）
    style::init();

    let cli = Cli::parse();

    let result = match cli.command {
        Commands::Convert {
            input,
            output,
            format,
        } => convert::execute(&input, output.as_deref(), &format, cli.verbose),

        Commands::Validate { config, strict } => validate::execute(&config, strict, cli.verbose),

        Commands::Rotate {
            path,
            force,
            compress,
            cleanup,
        } => rotate::execute(&path, force, &compress, cleanup, cli.verbose),

        Commands::Status { config, format } => {
            status::execute(config.as_deref(), &format, cli.verbose)
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            style::eprint_status("Error", &e, style::Status::Error);
            ExitCode::FAILURE
        }
    }
}
