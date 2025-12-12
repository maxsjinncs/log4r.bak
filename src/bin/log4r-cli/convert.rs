//! log4j 配置转换模块
//!
//! 实现 log4j XML/properties 配置到 log4r TOML 配置的转换。

use crate::style::{self, Status};
use log4r::config::{
    AppenderConfig, BackpressureStrategy, CompressionFormat, ConsoleConfig, ConsoleTarget,
    FileConfig, FilterConfig, FormatType, LogConfig, RollingConfig, RollingPolicy,
};
use log4r::Level;
use std::collections::HashMap;
use std::path::Path;

/// 执行配置转换命令
pub fn execute(
    input: &Path,
    output: Option<&Path>,
    format: &str,
    verbose: bool,
) -> Result<(), String> {
    // 检查输入文件是否存在
    if !input.exists() {
        return Err(format!("输入文件不存在: {}", input.display()));
    }

    style::print_status("Converting", style::path(input.display()), Status::Running);

    if verbose {
        style::detail(
            "输入格式",
            input
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("unknown"),
        );
        style::detail("输出格式", format);
    }

    // 检查输入文件格式
    let extension = input.extension().and_then(|e| e.to_str()).unwrap_or("");

    let config_result = match extension.to_lowercase().as_str() {
        "xml" => convert_log4j_xml(input),
        "properties" => convert_log4j_properties(input),
        _ => Err(format!(
            "不支持的输入格式: {}。支持的格式: xml, properties",
            extension
        )),
    };

    let config = config_result?;

    if verbose {
        style::detail("Appenders", config.appenders.len());
        style::detail("Filters", config.filters.len());
    }

    // 序列化输出
    let output_content = match format.to_lowercase().as_str() {
        "toml" => serialize_to_toml(&config)?,
        "json" => serialize_to_json(&config)?,
        _ => {
            return Err(format!(
                "不支持的输出格式: {}。支持的格式: toml, json",
                format
            ))
        }
    };

    // 写入输出文件或打印到标准输出
    if let Some(output_path) = output {
        std::fs::write(output_path, &output_content)
            .map_err(|e| format!("写入输出文件失败: {}", e))?;
        style::print_status(
            "Finished",
            format!("配置已保存到 {}", style::path(output_path.display())),
            Status::Success,
        );
    } else {
        println!();
        println!("{}", output_content);
    }

    Ok(())
}

/// 从 log4j XML 配置文件转换
pub fn convert_log4j_xml(path: &Path) -> Result<LogConfig, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("读取文件失败: {}", e))?;

    parse_log4j_xml(&content)
}

/// 从 log4j properties 配置文件转换
pub fn convert_log4j_properties(path: &Path) -> Result<LogConfig, String> {
    let content = std::fs::read_to_string(path).map_err(|e| format!("读取文件失败: {}", e))?;

    parse_log4j_properties(&content)
}

/// 解析 log4j XML 配置
fn parse_log4j_xml(content: &str) -> Result<LogConfig, String> {
    let mut config = LogConfig::default();
    let mut appenders = Vec::new();
    let mut filters = Vec::new();

    // 解析根日志级别（支持多种格式）
    if let Some(level) = extract_xml_attribute(content, "Root", "level") {
        config.level = parse_log4j_level(&level)?;
    } else if let Some(level) = extract_xml_element_text(content, "level") {
        config.level = parse_log4j_level(&level)?;
    }

    // 解析 Console Appender
    for appender_content in extract_xml_elements(content, "Console") {
        let name = extract_xml_attribute(&appender_content, "Console", "name")
            .unwrap_or_else(|| "console".to_string());
        let target = extract_xml_attribute(&appender_content, "Console", "target")
            .unwrap_or_else(|| "SYSTEM_OUT".to_string());

        let console_target = match target.to_uppercase().as_str() {
            "SYSTEM_ERR" => ConsoleTarget::Stderr,
            _ => ConsoleTarget::Stdout,
        };

        let format = detect_layout_format(&appender_content);

        appenders.push(AppenderConfig::Console(ConsoleConfig {
            name,
            target: console_target,
            level: config.level,
            color: true,
            format,
        }));
    }

    // 解析 RollingFile Appender
    for appender_content in extract_xml_elements(content, "RollingFile") {
        let name = extract_xml_attribute(&appender_content, "RollingFile", "name")
            .unwrap_or_else(|| "file".to_string());
        let file_name = extract_xml_attribute(&appender_content, "RollingFile", "fileName")
            .unwrap_or_else(|| "logs/app.log".to_string());

        let rolling = parse_rolling_policy(&appender_content);
        let format = detect_layout_format(&appender_content);

        appenders.push(AppenderConfig::File(FileConfig {
            name,
            path: file_name,
            level: config.level,
            format,
            buffer_size: 8192,
            rolling: Some(rolling),
        }));
    }

    // 解析普通 File Appender
    for appender_content in extract_xml_elements(content, "File") {
        if appender_content.contains("RollingFile") {
            continue;
        }

        let name = extract_xml_attribute(&appender_content, "File", "name")
            .unwrap_or_else(|| "file".to_string());
        let file_name = extract_xml_attribute(&appender_content, "File", "fileName")
            .unwrap_or_else(|| "logs/app.log".to_string());

        let format = detect_layout_format(&appender_content);

        appenders.push(AppenderConfig::File(FileConfig {
            name,
            path: file_name,
            level: config.level,
            format,
            buffer_size: 8192,
            rolling: None,
        }));
    }

    // 解析 Logger 元素
    for logger_content in extract_xml_elements(content, "Logger") {
        if let Some(logger_name) = extract_xml_attribute(&logger_content, "Logger", "name") {
            if let Some(level_str) = extract_xml_attribute(&logger_content, "Logger", "level") {
                if let Ok(level) = parse_log4j_level(&level_str) {
                    filters.push(FilterConfig::Module {
                        modules: vec![logger_name],
                        level,
                    });
                }
            }
        }
    }

    // 解析 log4j 1.x 风格的 logger 配置
    for logger_content in extract_xml_elements(content, "logger") {
        if let Some(logger_name) = extract_xml_attribute(&logger_content, "logger", "name") {
            if let Some(level_elem) = extract_xml_elements(&logger_content, "level").first() {
                if let Some(level_str) = extract_xml_attribute(level_elem, "level", "value") {
                    if let Ok(level) = parse_log4j_level(&level_str) {
                        filters.push(FilterConfig::Module {
                            modules: vec![logger_name],
                            level,
                        });
                    }
                }
            }
        }
    }

    // 如果没有解析到任何 Appender，添加默认的控制台 Appender
    if appenders.is_empty() {
        appenders.push(AppenderConfig::Console(ConsoleConfig {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            level: config.level,
            color: true,
            format: FormatType::Text,
        }));
    }

    config.appenders = appenders;
    config.filters = filters;

    Ok(config)
}

/// 检测 Layout 格式类型
fn detect_layout_format(content: &str) -> FormatType {
    if content.contains("JsonLayout") || content.contains("JSONLayout") {
        FormatType::Json
    } else {
        FormatType::Text
    }
}

/// 解析轮转策略配置
fn parse_rolling_policy(content: &str) -> RollingConfig {
    let mut rolling = RollingConfig::default();

    if content.contains("TimeBasedTriggeringPolicy") {
        rolling.policy = RollingPolicy::Time;
        if let Some(interval) =
            extract_xml_attribute(content, "TimeBasedTriggeringPolicy", "interval")
        {
            if let Ok(days) = interval.parse::<u32>() {
                rolling.time_interval_days = days;
            }
        }
    }

    if content.contains("SizeBasedTriggeringPolicy") {
        if rolling.policy == RollingPolicy::Time {
            rolling.policy = RollingPolicy::TimeAndSize;
        } else {
            rolling.policy = RollingPolicy::Size;
        }
        if let Some(size_str) = extract_xml_attribute(content, "SizeBasedTriggeringPolicy", "size")
        {
            rolling.max_size = parse_size_string(&size_str);
        }
    }

    if content.contains(".gz") {
        rolling.compression = CompressionFormat::Gzip;
    } else if content.contains(".zst") {
        rolling.compression = CompressionFormat::Zstd;
    }

    if let Some(max) = extract_xml_attribute(content, "DefaultRolloverStrategy", "max") {
        if let Ok(max_files) = max.parse::<u32>() {
            rolling.max_history_days = max_files.max(30);
        }
    }

    rolling
}

/// 解析大小字符串
fn parse_size_string(size_str: &str) -> u64 {
    let size_str = size_str.trim().to_uppercase();
    let mut num_str = String::new();
    let mut unit_str = String::new();

    for c in size_str.chars() {
        if c.is_ascii_digit() || c == '.' {
            num_str.push(c);
        } else {
            unit_str.push(c);
        }
    }

    let num: f64 = num_str.parse().unwrap_or(100.0);
    let multiplier: u64 = match unit_str.trim() {
        "KB" | "K" => 1024,
        "MB" | "M" => 1024 * 1024,
        "GB" | "G" => 1024 * 1024 * 1024,
        _ => 1,
    };

    (num * multiplier as f64) as u64
}

/// 从 XML 内容中提取元素文本内容
fn extract_xml_element_text(content: &str, element: &str) -> Option<String> {
    let pattern = format!(
        r#"<{}\s*>([^<]*)</{}>|<{}\s+value="([^"]*)""#,
        element, element, element
    );
    let re = regex::Regex::new(&pattern).ok()?;
    re.captures(content).and_then(|c| {
        c.get(1)
            .or_else(|| c.get(2))
            .map(|m| m.as_str().trim().to_string())
    })
}

/// 解析 log4j properties 配置
fn parse_log4j_properties(content: &str) -> Result<LogConfig, String> {
    let mut config = LogConfig::default();
    let mut appenders = Vec::new();
    let mut filters = Vec::new();
    let mut appender_configs: HashMap<String, HashMap<String, String>> = HashMap::new();

    for line in content.lines() {
        let line = line.trim();

        if line.is_empty() || line.starts_with('#') || line.starts_with('!') {
            continue;
        }

        let (key, value) = if let Some((k, v)) = line.split_once('=') {
            (k.trim(), v.trim())
        } else if let Some((k, v)) = line.split_once(':') {
            (k.trim(), v.trim())
        } else {
            continue;
        };

        if key == "log4j.rootLogger" || key == "log4j.rootCategory" {
            let parts: Vec<&str> = value.split(',').map(|s| s.trim()).collect();
            if let Some(level_str) = parts.first() {
                if let Ok(level) = parse_log4j_level(level_str) {
                    config.level = level;
                }
            }
        } else if key.starts_with("log4j.logger.") {
            let module_name = &key["log4j.logger.".len()..];
            let parts: Vec<&str> = value.split(',').map(|s| s.trim()).collect();
            if let Some(level_str) = parts.first() {
                if let Ok(level) = parse_log4j_level(level_str) {
                    filters.push(FilterConfig::Module {
                        modules: vec![module_name.to_string()],
                        level,
                    });
                }
            }
        } else if key.starts_with("log4j.appender.") {
            let rest = &key["log4j.appender.".len()..];
            if let Some((appender_name, prop)) = rest.split_once('.') {
                appender_configs
                    .entry(appender_name.to_string())
                    .or_default()
                    .insert(prop.to_string(), value.to_string());
            } else {
                appender_configs
                    .entry(rest.to_string())
                    .or_default()
                    .insert("_type".to_string(), value.to_string());
            }
        }
    }

    // 转换 Appender 配置
    for (name, props) in appender_configs {
        let appender_type = props.get("_type").map(|s| s.as_str()).unwrap_or("");

        if appender_type.contains("ConsoleAppender") {
            let target = props
                .get("Target")
                .or_else(|| props.get("target"))
                .map(|s| {
                    if s.to_lowercase().contains("err") {
                        ConsoleTarget::Stderr
                    } else {
                        ConsoleTarget::Stdout
                    }
                })
                .unwrap_or(ConsoleTarget::Stdout);

            let format = detect_properties_layout_format(&props);

            appenders.push(AppenderConfig::Console(ConsoleConfig {
                name,
                target,
                level: config.level,
                color: true,
                format,
            }));
        } else if appender_type.contains("FileAppender")
            || appender_type.contains("RollingFileAppender")
            || appender_type.contains("DailyRollingFileAppender")
        {
            let path = props
                .get("File")
                .or_else(|| props.get("file"))
                .cloned()
                .unwrap_or_else(|| "logs/app.log".to_string());

            let has_rolling = appender_type.contains("Rolling") || appender_type.contains("Daily");
            let format = detect_properties_layout_format(&props);

            let rolling = if has_rolling {
                Some(parse_properties_rolling(&props, appender_type))
            } else {
                None
            };

            appenders.push(AppenderConfig::File(FileConfig {
                name,
                path,
                level: config.level,
                format,
                buffer_size: parse_buffer_size(&props),
                rolling,
            }));
        }
    }

    if appenders.is_empty() {
        appenders.push(AppenderConfig::Console(ConsoleConfig {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            level: config.level,
            color: true,
            format: FormatType::Text,
        }));
    }

    config.appenders = appenders;
    config.filters = filters;

    Ok(config)
}

/// 检测 properties 配置中的 Layout 格式
fn detect_properties_layout_format(props: &HashMap<String, String>) -> FormatType {
    if let Some(layout) = props.get("layout") {
        if layout.contains("JSONLayout") || layout.contains("JsonLayout") {
            return FormatType::Json;
        }
    }
    FormatType::Text
}

/// 解析 properties 配置中的轮转策略
fn parse_properties_rolling(props: &HashMap<String, String>, appender_type: &str) -> RollingConfig {
    let mut rolling = RollingConfig::default();

    if appender_type.contains("Daily") {
        rolling.policy = RollingPolicy::Time;
    }

    if let Some(max_size) = props
        .get("MaxFileSize")
        .or_else(|| props.get("maxFileSize"))
    {
        rolling.max_size = parse_size_string(max_size);
        if rolling.policy == RollingPolicy::Time {
            rolling.policy = RollingPolicy::TimeAndSize;
        } else {
            rolling.policy = RollingPolicy::Size;
        }
    }

    if let Some(max_backup) = props
        .get("MaxBackupIndex")
        .or_else(|| props.get("maxBackupIndex"))
    {
        if let Ok(max) = max_backup.parse::<u32>() {
            rolling.max_history_days = max.max(30);
        }
    }

    rolling
}

/// 解析缓冲区大小配置
fn parse_buffer_size(props: &HashMap<String, String>) -> usize {
    props
        .get("BufferSize")
        .or_else(|| props.get("bufferSize"))
        .and_then(|s| s.parse().ok())
        .unwrap_or(8192)
}

/// 解析 log4j 日志级别
fn parse_log4j_level(level: &str) -> Result<Level, String> {
    match level.to_uppercase().as_str() {
        "TRACE" | "ALL" => Ok(Level::Trace),
        "DEBUG" => Ok(Level::Debug),
        "INFO" => Ok(Level::Info),
        "WARN" | "WARNING" => Ok(Level::Warn),
        "ERROR" => Ok(Level::Error),
        "FATAL" | "OFF" => Ok(Level::Fatal),
        _ => Err(format!("未知的日志级别: {}", level)),
    }
}

/// 从 XML 内容中提取指定元素的属性值
fn extract_xml_attribute(content: &str, element: &str, attribute: &str) -> Option<String> {
    let pattern = format!(r#"<{}\s+[^>]*{}="([^"]*)""#, element, attribute);
    let re = regex::Regex::new(&pattern).ok()?;
    re.captures(content).map(|c| c[1].to_string())
}

/// 从 XML 内容中提取所有指定元素
fn extract_xml_elements(content: &str, element: &str) -> Vec<String> {
    let mut elements = Vec::new();

    let self_closing_pattern = format!(r#"<{}\s+[^>]*/>"#, element);
    if let Ok(re) = regex::Regex::new(&self_closing_pattern) {
        for cap in re.find_iter(content) {
            elements.push(cap.as_str().to_string());
        }
    }

    let open_close_pattern = format!(
        r#"<{}\s+[^>]*>[\s\S]*?</{}>|<{}\s+[^>]*/>"#,
        element, element, element
    );
    if let Ok(re) = regex::Regex::new(&open_close_pattern) {
        for cap in re.find_iter(content) {
            let matched = cap.as_str().to_string();
            if !elements.contains(&matched) {
                elements.push(matched);
            }
        }
    }

    elements
}

/// 将配置序列化为 TOML 格式
pub fn serialize_to_toml(config: &LogConfig) -> Result<String, String> {
    let mut output = String::new();

    output.push_str("# log4r 配置文件\n");
    output.push_str("# 由 log4r-cli convert 命令从 log4j 配置转换生成\n\n");

    output.push_str("[logging]\n");
    output.push_str("# 全局日志级别\n");
    output.push_str(&format!(
        "level = \"{}\"\n\n",
        config.level.as_str().to_lowercase()
    ));

    output.push_str("[logging.async]\n");
    output.push_str("# 队列容量\n");
    output.push_str(&format!(
        "queue_capacity = {}\n",
        config.async_config.queue_capacity
    ));
    output.push_str("# 批量大小\n");
    output.push_str(&format!(
        "batch_size = {}\n",
        config.async_config.batch_size
    ));
    output.push_str("# 刷新超时（毫秒）\n");
    output.push_str(&format!(
        "flush_timeout_ms = {}\n",
        config.async_config.flush_timeout_ms
    ));
    output.push_str("# 背压策略: block, synchronous, discard_by_level\n");
    output.push_str(&format!(
        "backpressure = \"{}\"\n\n",
        match config.async_config.backpressure {
            BackpressureStrategy::Block => "block",
            BackpressureStrategy::Synchronous => "synchronous",
            BackpressureStrategy::DiscardByLevel => "discard_by_level",
        }
    ));

    for appender in &config.appenders {
        match appender {
            AppenderConfig::Console(c) => {
                output.push_str("[[logging.appenders]]\n");
                output.push_str("type = \"console\"\n");
                output.push_str(&format!("name = \"{}\"\n", c.name));
                output.push_str(&format!(
                    "target = \"{}\"\n",
                    match c.target {
                        ConsoleTarget::Stdout => "stdout",
                        ConsoleTarget::Stderr => "stderr",
                    }
                ));
                output.push_str(&format!(
                    "level = \"{}\"\n",
                    c.level.as_str().to_lowercase()
                ));
                output.push_str(&format!("color = {}\n", c.color));
                output.push_str(&format!(
                    "format = \"{}\"\n\n",
                    match c.format {
                        FormatType::Text => "text",
                        FormatType::Json => "json",
                        FormatType::Pattern => "text",
                    }
                ));
            }
            AppenderConfig::File(f) => {
                output.push_str("[[logging.appenders]]\n");
                output.push_str("type = \"file\"\n");
                output.push_str(&format!("name = \"{}\"\n", f.name));
                output.push_str(&format!("path = \"{}\"\n", f.path));
                output.push_str(&format!(
                    "level = \"{}\"\n",
                    f.level.as_str().to_lowercase()
                ));
                output.push_str(&format!(
                    "format = \"{}\"\n",
                    match f.format {
                        FormatType::Text => "text",
                        FormatType::Json => "json",
                        FormatType::Pattern => "text",
                    }
                ));
                output.push_str(&format!("buffer_size = {}\n", f.buffer_size));

                if let Some(rolling) = &f.rolling {
                    output.push_str("\n[logging.appenders.rolling]\n");
                    output.push_str(&format!(
                        "policy = \"{}\"\n",
                        match rolling.policy {
                            RollingPolicy::Time => "time",
                            RollingPolicy::Size => "size",
                            RollingPolicy::TimeAndSize => "time_and_size",
                        }
                    ));
                    output.push_str(&format!(
                        "time_interval_days = {}\n",
                        rolling.time_interval_days
                    ));
                    output.push_str(&format!("max_size = {}\n", rolling.max_size));
                    output.push_str(&format!(
                        "max_history_days = {}\n",
                        rolling.max_history_days
                    ));
                    output.push_str(&format!(
                        "compression = \"{}\"\n",
                        match rolling.compression {
                            CompressionFormat::None => "none",
                            CompressionFormat::Gzip => "gzip",
                            CompressionFormat::Zstd => "zstd",
                        }
                    ));
                }
                output.push_str("\n");
            }
            _ => {}
        }
    }

    for filter in &config.filters {
        match filter {
            FilterConfig::Level { level } => {
                output.push_str("[[logging.filters]]\n");
                output.push_str("type = \"level\"\n");
                output.push_str(&format!(
                    "level = \"{}\"\n\n",
                    level.as_str().to_lowercase()
                ));
            }
            FilterConfig::Module { modules, level } => {
                output.push_str("[[logging.filters]]\n");
                output.push_str("type = \"module\"\n");
                output.push_str(&format!("modules = {:?}\n", modules));
                output.push_str(&format!(
                    "level = \"{}\"\n\n",
                    level.as_str().to_lowercase()
                ));
            }
            FilterConfig::Regex { pattern, accept } => {
                output.push_str("[[logging.filters]]\n");
                output.push_str("type = \"regex\"\n");
                output.push_str(&format!("pattern = \"{}\"\n", pattern));
                output.push_str(&format!("accept = {}\n\n", accept));
            }
        }
    }

    Ok(output)
}

/// 将配置序列化为 JSON 格式
pub fn serialize_to_json(config: &LogConfig) -> Result<String, String> {
    serde_json::to_string_pretty(config).map_err(|e| format!("序列化失败: {}", e))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_log4j_level() {
        assert_eq!(parse_log4j_level("DEBUG").unwrap(), Level::Debug);
        assert_eq!(parse_log4j_level("INFO").unwrap(), Level::Info);
        assert_eq!(parse_log4j_level("WARN").unwrap(), Level::Warn);
        assert_eq!(parse_log4j_level("ERROR").unwrap(), Level::Error);
        assert_eq!(parse_log4j_level("FATAL").unwrap(), Level::Fatal);
        assert_eq!(parse_log4j_level("TRACE").unwrap(), Level::Trace);
        assert_eq!(parse_log4j_level("WARNING").unwrap(), Level::Warn);
        assert_eq!(parse_log4j_level("ALL").unwrap(), Level::Trace);
        assert_eq!(parse_log4j_level("OFF").unwrap(), Level::Fatal);
        assert_eq!(parse_log4j_level("debug").unwrap(), Level::Debug);
        assert_eq!(parse_log4j_level("Info").unwrap(), Level::Info);
    }

    #[test]
    fn test_parse_log4j_level_invalid() {
        assert!(parse_log4j_level("INVALID").is_err());
        assert!(parse_log4j_level("").is_err());
    }

    #[test]
    fn test_parse_log4j_properties_basic() {
        let content = r#"
log4j.rootLogger=INFO, console, file
log4j.appender.console=org.apache.log4j.ConsoleAppender
log4j.appender.console.Target=System.out
log4j.appender.file=org.apache.log4j.RollingFileAppender
log4j.appender.file.File=logs/app.log
"#;

        let config = parse_log4j_properties(content).unwrap();
        assert_eq!(config.level, Level::Info);
        assert_eq!(config.appenders.len(), 2);
    }

    #[test]
    fn test_parse_log4j_xml_basic() {
        let content = r#"
<?xml version="1.0" encoding="UTF-8"?>
<Configuration status="WARN">
    <Appenders>
        <Console name="Console" target="SYSTEM_OUT">
            <PatternLayout pattern="%d{HH:mm:ss.SSS} [%t] %-5level %logger{36} - %msg%n"/>
        </Console>
    </Appenders>
    <Loggers>
        <Root level="info">
            <AppenderRef ref="Console"/>
        </Root>
    </Loggers>
</Configuration>
"#;

        let config = parse_log4j_xml(content).unwrap();
        assert_eq!(config.level, Level::Info);
        assert!(config.appenders.len() >= 1);
    }
}
