//! 配置往返属性测试
//!
//! 验证配置的 TOML 序列化/反序列化往返一致性。

use log4r::config::ConfigLoader;
use log4r::config::{
    AlertConfig, AlertRule, AlertSeverity, AppenderConfig, AsyncConfig, BackpressureStrategy,
    CompressionFormat, ConsoleConfig, ConsoleTarget, DatabaseConfig, EmailConfig, FileConfig,
    FilterConfig, FormatType, LogConfig, RollingConfig, RollingPolicy, SmsConfig, SyslogConfig,
    WechatConfig,
};
use log4r::Level;
use proptest::prelude::*;

// ============================================================================
// 生成器策略
// ============================================================================

/// 生成任意日志级别
fn arb_level() -> impl Strategy<Value = Level> {
    prop_oneof![
        Just(Level::Trace),
        Just(Level::Debug),
        Just(Level::Info),
        Just(Level::Warn),
        Just(Level::Error),
        Just(Level::Fatal),
    ]
}

/// 生成有效的名称字符串（非空，不含特殊字符）
fn arb_name() -> impl Strategy<Value = String> {
    "[a-zA-Z][a-zA-Z0-9_-]{0,20}".prop_map(|s| s)
}

/// 生成有效的路径字符串
fn arb_path() -> impl Strategy<Value = String> {
    "[a-zA-Z0-9_/.-]{1,50}".prop_map(|s| s)
}

/// 生成控制台目标
fn arb_console_target() -> impl Strategy<Value = ConsoleTarget> {
    prop_oneof![Just(ConsoleTarget::Stdout), Just(ConsoleTarget::Stderr),]
}

/// 生成格式类型
fn arb_format_type() -> impl Strategy<Value = FormatType> {
    prop_oneof![
        Just(FormatType::Text),
        Just(FormatType::Json),
        Just(FormatType::Pattern),
    ]
}

/// 生成背压策略
fn arb_backpressure() -> impl Strategy<Value = BackpressureStrategy> {
    prop_oneof![
        Just(BackpressureStrategy::Block),
        Just(BackpressureStrategy::Synchronous),
        Just(BackpressureStrategy::DiscardByLevel),
    ]
}

/// 生成轮转策略
fn arb_rolling_policy() -> impl Strategy<Value = RollingPolicy> {
    prop_oneof![
        Just(RollingPolicy::Time),
        Just(RollingPolicy::Size),
        Just(RollingPolicy::TimeAndSize),
    ]
}

/// 生成压缩格式
fn arb_compression() -> impl Strategy<Value = CompressionFormat> {
    prop_oneof![
        Just(CompressionFormat::None),
        Just(CompressionFormat::Gzip),
        Just(CompressionFormat::Zstd),
    ]
}

/// 生成控制台配置
fn arb_console_config() -> impl Strategy<Value = ConsoleConfig> {
    (
        arb_name(),
        arb_console_target(),
        arb_level(),
        any::<bool>(),
        arb_format_type(),
    )
        .prop_map(|(name, target, level, color, format)| ConsoleConfig {
            name,
            target,
            level,
            color,
            format,
        })
}

/// 生成文件配置
fn arb_file_config() -> impl Strategy<Value = FileConfig> {
    (
        arb_name(),
        arb_path(),
        arb_level(),
        arb_format_type(),
        1024usize..65536usize,
    )
        .prop_map(|(name, path, level, format, buffer_size)| FileConfig {
            name,
            path,
            level,
            format,
            buffer_size,
            rolling: None, // 简化：不嵌套轮转配置
        })
}

/// 生成数据库配置
fn arb_database_config() -> impl Strategy<Value = DatabaseConfig> {
    (
        arb_name(),
        arb_path(),
        arb_name(),
        10usize..1000usize,
        1usize..20usize,
    )
        .prop_map(
            |(name, connection_string, table_name, batch_size, pool_size)| DatabaseConfig {
                name,
                connection_string,
                table_name,
                batch_size,
                pool_size,
            },
        )
}

/// 生成系统日志配置
fn arb_syslog_config() -> impl Strategy<Value = SyslogConfig> {
    (arb_name(), proptest::option::of(arb_name())).prop_map(|(name, app_identifier)| SyslogConfig {
        name,
        app_identifier,
    })
}

/// 生成 Appender 配置
fn arb_appender_config() -> impl Strategy<Value = AppenderConfig> {
    prop_oneof![
        arb_console_config().prop_map(AppenderConfig::Console),
        arb_file_config().prop_map(AppenderConfig::File),
        arb_database_config().prop_map(AppenderConfig::Database),
        arb_syslog_config().prop_map(AppenderConfig::Syslog),
    ]
}

/// 生成级别过滤器配置
fn arb_level_filter() -> impl Strategy<Value = FilterConfig> {
    arb_level().prop_map(|level| FilterConfig::Level { level })
}

/// 生成模块过滤器配置
fn arb_module_filter() -> impl Strategy<Value = FilterConfig> {
    (
        proptest::collection::vec("[a-z_][a-z0-9_:]{0,30}", 1..5),
        arb_level(),
    )
        .prop_map(|(modules, level)| FilterConfig::Module { modules, level })
}

/// 生成正则过滤器配置
fn arb_regex_filter() -> impl Strategy<Value = FilterConfig> {
    // 使用简单的正则模式，避免无效正则
    (
        prop_oneof![
            Just("error.*".to_string()),
            Just("warn.*".to_string()),
            Just("debug.*".to_string()),
            Just("[a-z]+".to_string()),
        ],
        any::<bool>(),
    )
        .prop_map(|(pattern, accept)| FilterConfig::Regex { pattern, accept })
}

/// 生成过滤器配置
fn arb_filter_config() -> impl Strategy<Value = FilterConfig> {
    prop_oneof![arb_level_filter(), arb_module_filter(), arb_regex_filter(),]
}

/// 生成异步配置
fn arb_async_config() -> impl Strategy<Value = AsyncConfig> {
    (
        1000usize..100000usize,
        10usize..1000usize,
        100u64..10000u64,
        arb_backpressure(),
    )
        .prop_map(
            |(queue_capacity, batch_size, flush_timeout_ms, backpressure)| AsyncConfig {
                queue_capacity,
                batch_size,
                flush_timeout_ms,
                backpressure,
            },
        )
}

/// 生成轮转配置
fn arb_rolling_config() -> impl Strategy<Value = RollingConfig> {
    (
        arb_rolling_policy(),
        1u32..30u32,
        1048576u64..1073741824u64, // 1MB - 1GB
        30u32..365u32,
        arb_compression(),
    )
        .prop_map(
            |(policy, time_interval_days, max_size, max_history_days, compression)| RollingConfig {
                policy,
                time_interval_days,
                max_size,
                max_history_days,
                compression,
            },
        )
}

/// 生成告警严重程度
fn arb_alert_severity() -> impl Strategy<Value = AlertSeverity> {
    prop_oneof![
        Just(AlertSeverity::Info),
        Just(AlertSeverity::Warning),
        Just(AlertSeverity::Critical),
    ]
}

/// 生成告警规则
fn arb_alert_rule() -> impl Strategy<Value = AlertRule> {
    (
        arb_name(),
        "[a-z_]+".prop_map(|s| s),
        arb_alert_severity(),
        proptest::collection::vec(
            prop_oneof![
                Just("email".to_string()),
                Just("sms".to_string()),
                Just("wechat".to_string()),
            ],
            0..3,
        ),
        60u64..3600u64,
    )
        .prop_map(
            |(name, condition, severity, channels, cooldown_seconds)| AlertRule {
                name,
                condition,
                severity,
                channels,
                cooldown_seconds,
            },
        )
}

/// 生成邮件配置
fn arb_email_config() -> impl Strategy<Value = EmailConfig> {
    (
        arb_name(),
        25u16..65535u16,
        "[a-z]+@[a-z]+\\.[a-z]+".prop_map(|s| s),
        proptest::collection::vec("[a-z]+@[a-z]+\\.[a-z]+".prop_map(|s| s), 1..3),
        any::<bool>(),
    )
        .prop_map(|(smtp_host, smtp_port, from, to, use_tls)| EmailConfig {
            smtp_host,
            smtp_port,
            from,
            to,
            username: None,
            password: None,
            use_tls,
        })
}

/// 生成短信配置
fn arb_sms_config() -> impl Strategy<Value = SmsConfig> {
    (
        arb_name(),
        "[a-zA-Z0-9]{16,32}".prop_map(|s| s),
        proptest::collection::vec("[0-9]{11}".prop_map(|s| s), 1..3),
    )
        .prop_map(|(provider, api_key, phone_numbers)| SmsConfig {
            provider,
            api_key,
            phone_numbers,
            template_id: None,
        })
}

/// 生成微信配置
fn arb_wechat_config() -> impl Strategy<Value = WechatConfig> {
    (
        "https://[a-z]+\\.[a-z]+/[a-z]+".prop_map(|s| s),
        prop_oneof![Just("text".to_string()), Just("markdown".to_string()),],
        any::<bool>(),
    )
        .prop_map(|(webhook_url, msg_type, mention_all)| WechatConfig {
            webhook_url,
            msg_type,
            mention_all,
            mention_users: vec![],
        })
}

/// 生成告警配置
fn arb_alert_config() -> impl Strategy<Value = AlertConfig> {
    (
        any::<bool>(),
        proptest::option::of(arb_email_config()),
        proptest::option::of(arb_sms_config()),
        proptest::option::of(arb_wechat_config()),
        proptest::collection::vec(arb_alert_rule(), 0..3),
    )
        .prop_map(|(enabled, email, sms, wechat, rules)| AlertConfig {
            enabled,
            email,
            sms,
            wechat,
            rules,
        })
}

/// 生成完整的日志配置
fn arb_log_config() -> impl Strategy<Value = LogConfig> {
    (
        arb_level(),
        proptest::collection::vec(arb_appender_config(), 0..3),
        proptest::collection::vec(arb_filter_config(), 0..3),
        arb_async_config(),
        arb_rolling_config(),
        proptest::option::of(arb_alert_config()),
    )
        .prop_map(
            |(level, appenders, filters, async_config, rolling, alerts)| LogConfig {
                level,
                appenders,
                filters,
                async_config,
                rolling,
                alerts,
            },
        )
}

// ============================================================================
// 属性测试
// ============================================================================

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 13: Configuration TOML Round-Trip**
    ///
    /// *For any* valid LogConfig, serializing to TOML and parsing back SHALL produce
    /// an equivalent configuration
    ///
    /// **Validates: Requirements 30.6**
    #[test]
    fn prop_config_toml_roundtrip(config in arb_log_config()) {
        // 序列化为 TOML
        let toml_str = ConfigLoader::to_toml(&config);
        prop_assert!(toml_str.is_ok(),
            "Failed to serialize config to TOML: {:?}", toml_str.err());
        let toml_str = toml_str.unwrap();

        // 反序列化回 LogConfig
        let parsed = ConfigLoader::parse_toml(&toml_str);
        prop_assert!(parsed.is_ok(),
            "Failed to parse TOML back to config: {:?}\nTOML content:\n{}", parsed.as_ref().err(), toml_str);
        let parsed = parsed.unwrap();

        // 验证往返一致性
        prop_assert_eq!(&config, &parsed,
            "Round-trip failed:\nOriginal: {:?}\nParsed: {:?}\nTOML:\n{}", &config, &parsed, toml_str);
    }

    /// 测试异步配置的往返一致性
    #[test]
    fn prop_async_config_roundtrip(async_config in arb_async_config()) {
        let config = LogConfig {
            async_config: async_config.clone(),
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();

        prop_assert_eq!(async_config, parsed.async_config,
            "Async config round-trip failed");
    }

    /// 测试轮转配置的往返一致性
    #[test]
    fn prop_rolling_config_roundtrip(rolling in arb_rolling_config()) {
        let config = LogConfig {
            rolling: rolling.clone(),
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();

        prop_assert_eq!(rolling, parsed.rolling,
            "Rolling config round-trip failed");
    }

    /// 测试 Appender 配置的往返一致性
    #[test]
    fn prop_appender_config_roundtrip(appender in arb_appender_config()) {
        let config = LogConfig {
            appenders: vec![appender.clone()],
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();

        prop_assert_eq!(1, parsed.appenders.len(),
            "Expected 1 appender, got {}", parsed.appenders.len());
        prop_assert_eq!(&appender, &parsed.appenders[0],
            "Appender config round-trip failed");
    }

    /// 测试过滤器配置的往返一致性
    #[test]
    fn prop_filter_config_roundtrip(filter in arb_filter_config()) {
        let config = LogConfig {
            filters: vec![filter.clone()],
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();

        prop_assert_eq!(1, parsed.filters.len(),
            "Expected 1 filter, got {}", parsed.filters.len());
        prop_assert_eq!(&filter, &parsed.filters[0],
            "Filter config round-trip failed");
    }
}

// ============================================================================
// 单元测试
// ============================================================================

// ============================================================================
// Property 14: 配置冲突检测属性测试
// ============================================================================

use log4r::config::validate::{ConfigValidator, ValidationErrorKind};

/// 生成具有重复文件路径的配置（冲突配置）
fn arb_config_with_duplicate_file_paths() -> impl Strategy<Value = LogConfig> {
    (
        arb_name(),
        arb_path(),
        arb_level(),
        arb_format_type(),
        1024usize..65536usize,
    )
        .prop_map(|(name1, path, level, format, buffer_size)| {
            // 生成两个使用相同路径的文件 Appender
            let name2 = format!("{}_dup", name1);
            LogConfig {
                appenders: vec![
                    AppenderConfig::File(FileConfig {
                        name: name1,
                        path: path.clone(),
                        level,
                        format,
                        buffer_size,
                        rolling: None,
                    }),
                    AppenderConfig::File(FileConfig {
                        name: name2,
                        path, // 相同路径
                        level,
                        format,
                        buffer_size,
                        rolling: None,
                    }),
                ],
                ..Default::default()
            }
        })
}

/// 生成具有重复数据库表的配置（冲突配置）
fn arb_config_with_duplicate_db_tables() -> impl Strategy<Value = LogConfig> {
    (
        arb_name(),
        arb_path(),
        arb_name(),
        10usize..1000usize,
        1usize..20usize,
    )
        .prop_map(
            |(name1, connection_string, table_name, batch_size, pool_size)| {
                // 生成两个使用相同连接字符串和表名的数据库 Appender
                let name2 = format!("{}_dup", name1);
                LogConfig {
                    appenders: vec![
                        AppenderConfig::Database(DatabaseConfig {
                            name: name1,
                            connection_string: connection_string.clone(),
                            table_name: table_name.clone(),
                            batch_size,
                            pool_size,
                        }),
                        AppenderConfig::Database(DatabaseConfig {
                            name: name2,
                            connection_string, // 相同连接字符串
                            table_name,        // 相同表名
                            batch_size,
                            pool_size,
                        }),
                    ],
                    ..Default::default()
                }
            },
        )
}

/// 生成无冲突的多文件 Appender 配置
fn arb_config_with_unique_file_paths() -> impl Strategy<Value = LogConfig> {
    (
        arb_name(),
        arb_name(),
        arb_path(),
        arb_path(),
        arb_level(),
        arb_format_type(),
        1024usize..65536usize,
    )
        .prop_filter_map(
            "paths must be different",
            |(name1, name2, path1, path2, level, format, buffer_size)| {
                // 确保路径不同且名称不同
                if path1 == path2 || name1 == name2 {
                    None
                } else {
                    Some(LogConfig {
                        appenders: vec![
                            AppenderConfig::File(FileConfig {
                                name: name1,
                                path: path1,
                                level,
                                format,
                                buffer_size,
                                rolling: None,
                            }),
                            AppenderConfig::File(FileConfig {
                                name: name2,
                                path: path2,
                                level,
                                format,
                                buffer_size,
                                rolling: None,
                            }),
                        ],
                        ..Default::default()
                    })
                }
            },
        )
}

/// 生成无冲突的多数据库 Appender 配置（不同连接或不同表）
fn arb_config_with_unique_db_tables() -> impl Strategy<Value = LogConfig> {
    (
        arb_name(),
        arb_name(),
        arb_path(),
        arb_path(),
        arb_name(),
        arb_name(),
        10usize..1000usize,
        1usize..20usize,
    )
        .prop_filter_map(
            "connection+table combinations must be different",
            |(name1, name2, conn1, conn2, table1, table2, batch_size, pool_size)| {
                // 确保名称不同，且连接+表组合不同
                if name1 == name2 || (conn1 == conn2 && table1 == table2) {
                    None
                } else {
                    Some(LogConfig {
                        appenders: vec![
                            AppenderConfig::Database(DatabaseConfig {
                                name: name1,
                                connection_string: conn1,
                                table_name: table1,
                                batch_size,
                                pool_size,
                            }),
                            AppenderConfig::Database(DatabaseConfig {
                                name: name2,
                                connection_string: conn2,
                                table_name: table2,
                                batch_size,
                                pool_size,
                            }),
                        ],
                        ..Default::default()
                    })
                }
            },
        )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(100))]

    /// **Feature: rust-logging-library, Property 14: Configuration Conflict Detection**
    ///
    /// *For any* configuration containing duplicate file paths, validation SHALL detect
    /// and report the conflict
    ///
    /// **Validates: Requirements 33.3**
    #[test]
    fn prop_config_conflict_detection_duplicate_file_paths(config in arb_config_with_duplicate_file_paths()) {
        // 验证配置冲突检测
        let errors = ConfigValidator::check_conflicts(&config);

        // 应该检测到冲突
        prop_assert!(errors.has_errors(),
            "Expected conflict detection for duplicate file paths, but no errors found");

        // 应该是 Conflict 类型的错误
        prop_assert!(errors.errors.iter().any(|e| e.kind == ValidationErrorKind::Conflict),
            "Expected Conflict error kind, but got: {:?}", errors.errors);
    }

    /// **Feature: rust-logging-library, Property 14: Configuration Conflict Detection**
    ///
    /// *For any* configuration containing duplicate database tables on the same connection,
    /// validation SHALL detect and report the conflict
    ///
    /// **Validates: Requirements 33.3**
    #[test]
    fn prop_config_conflict_detection_duplicate_db_tables(config in arb_config_with_duplicate_db_tables()) {
        // 验证配置冲突检测
        let errors = ConfigValidator::check_conflicts(&config);

        // 应该检测到冲突
        prop_assert!(errors.has_errors(),
            "Expected conflict detection for duplicate database tables, but no errors found");

        // 应该是 Conflict 类型的错误
        prop_assert!(errors.errors.iter().any(|e| e.kind == ValidationErrorKind::Conflict),
            "Expected Conflict error kind, but got: {:?}", errors.errors);
    }

    /// **Feature: rust-logging-library, Property 14: Configuration Conflict Detection**
    ///
    /// *For any* configuration with unique file paths, validation SHALL NOT report
    /// file path conflicts
    ///
    /// **Validates: Requirements 33.3**
    #[test]
    fn prop_config_no_conflict_unique_file_paths(config in arb_config_with_unique_file_paths()) {
        // 验证无冲突配置
        let errors = ConfigValidator::check_conflicts(&config);

        // 不应该有文件路径冲突错误
        let has_file_conflict = errors.errors.iter().any(|e|
            e.kind == ValidationErrorKind::Conflict && e.path.contains("path"));

        prop_assert!(!has_file_conflict,
            "Unexpected file path conflict for unique paths: {:?}", errors.errors);
    }

    /// **Feature: rust-logging-library, Property 14: Configuration Conflict Detection**
    ///
    /// *For any* configuration with unique database connection+table combinations,
    /// validation SHALL NOT report database table conflicts
    ///
    /// **Validates: Requirements 33.3**
    #[test]
    fn prop_config_no_conflict_unique_db_tables(config in arb_config_with_unique_db_tables()) {
        // 验证无冲突配置
        let errors = ConfigValidator::check_conflicts(&config);

        // 不应该有数据库表冲突错误
        let has_db_conflict = errors.errors.iter().any(|e|
            e.kind == ValidationErrorKind::Conflict && e.path.contains("table_name"));

        prop_assert!(!has_db_conflict,
            "Unexpected database table conflict for unique tables: {:?}", errors.errors);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 验证默认配置的往返一致性
    #[test]
    fn test_default_config_roundtrip() {
        let config = LogConfig::default();
        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();
        assert_eq!(config, parsed);
    }

    /// 验证带有所有 Appender 类型的配置往返
    #[test]
    fn test_all_appender_types_roundtrip() {
        let config = LogConfig {
            level: Level::Debug,
            appenders: vec![
                AppenderConfig::Console(ConsoleConfig {
                    name: "console".to_string(),
                    target: ConsoleTarget::Stdout,
                    level: Level::Debug,
                    color: true,
                    format: FormatType::Text,
                }),
                AppenderConfig::File(FileConfig {
                    name: "file".to_string(),
                    path: "logs/app.log".to_string(),
                    level: Level::Info,
                    format: FormatType::Json,
                    buffer_size: 8192,
                    rolling: None,
                }),
                AppenderConfig::Database(DatabaseConfig {
                    name: "db".to_string(),
                    connection_string: "postgres://localhost/logs".to_string(),
                    table_name: "logs".to_string(),
                    batch_size: 100,
                    pool_size: 5,
                }),
                AppenderConfig::Syslog(SyslogConfig {
                    name: "syslog".to_string(),
                    app_identifier: Some("myapp".to_string()),
                }),
            ],
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();
        assert_eq!(config, parsed);
    }

    /// 验证带有所有过滤器类型的配置往返
    #[test]
    fn test_all_filter_types_roundtrip() {
        let config = LogConfig {
            filters: vec![
                FilterConfig::Level { level: Level::Warn },
                FilterConfig::Module {
                    modules: vec!["my_app::core".to_string(), "my_app::api".to_string()],
                    level: Level::Debug,
                },
                FilterConfig::Regex {
                    pattern: "error.*".to_string(),
                    accept: false,
                },
            ],
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();
        assert_eq!(config, parsed);
    }

    /// 验证带有告警配置的往返
    #[test]
    fn test_alert_config_roundtrip() {
        let config = LogConfig {
            alerts: Some(AlertConfig {
                enabled: true,
                email: Some(EmailConfig {
                    smtp_host: "smtp.example.com".to_string(),
                    smtp_port: 587,
                    from: "alerts@example.com".to_string(),
                    to: vec!["admin@example.com".to_string()],
                    username: None,
                    password: None,
                    use_tls: true,
                }),
                sms: None,
                wechat: None,
                rules: vec![AlertRule {
                    name: "error_alert".to_string(),
                    condition: "level >= error".to_string(),
                    severity: AlertSeverity::Critical,
                    channels: vec!["email".to_string()],
                    cooldown_seconds: 300,
                }],
            }),
            ..Default::default()
        };

        let toml_str = ConfigLoader::to_toml(&config).unwrap();
        let parsed = ConfigLoader::parse_toml(&toml_str).unwrap();
        assert_eq!(config, parsed);
    }
}
