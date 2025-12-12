//! 邮件告警模块
//!
//! 实现基于 SMTP 的邮件告警功能。
//!
//! # 功能
//!
//! - SMTP 服务器配置
//! - 邮件模板支持
//! - 告警频率控制
//! - 异步邮件发送
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::alert::email::{EmailAlerter, EmailTemplate};
//! use log4r::config::EmailConfig;
//!
//! let config = EmailConfig {
//!     smtp_host: "smtp.example.com".to_string(),
//!     smtp_port: 587,
//!     from: "alerts@example.com".to_string(),
//!     to: vec!["admin@example.com".to_string()],
//!     username: Some("user".to_string()),
//!     password: Some("pass".to_string()),
//!     use_tls: true,
//! };
//!
//! let alerter = EmailAlerter::new(config)?;
//! alerter.send_alert(&alert).await?;
//! ```

use crate::alert::Alert;
use crate::config::{AlertSeverity, EmailConfig};
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};
use thiserror::Error;
use tokio::sync::RwLock;

#[cfg(feature = "email")]
use lettre::{
    message::header::ContentType, transport::smtp::authentication::Credentials, AsyncSmtpTransport,
    AsyncTransport, Message, Tokio1Executor,
};

// ============================================================================
// 错误类型
// ============================================================================

/// 邮件告警错误
#[derive(Debug, Error)]
pub enum EmailError {
    /// 配置错误
    #[error("Configuration error: {0}")]
    Config(String),

    /// SMTP 连接错误
    #[error("SMTP connection error: {0}")]
    Connection(String),

    /// 邮件发送错误
    #[error("Email send error: {0}")]
    Send(String),

    /// 邮件构建错误
    #[error("Email build error: {0}")]
    Build(String),

    /// 频率限制错误
    #[error("Rate limit exceeded: {0}")]
    RateLimit(String),

    /// 功能未启用
    #[error("Email feature not enabled. Enable 'email' feature in Cargo.toml")]
    FeatureNotEnabled,
}

// ============================================================================
// 邮件模板
// ============================================================================

/// 邮件模板
///
/// 定义告警邮件的格式和内容。
#[derive(Debug, Clone)]
pub struct EmailTemplate {
    /// 邮件主题模板
    pub subject: String,
    /// 邮件正文模板（纯文本）
    pub body_text: String,
    /// 邮件正文模板（HTML，可选）
    pub body_html: Option<String>,
}

impl Default for EmailTemplate {
    fn default() -> Self {
        Self {
            subject: "[{severity}] Log4r Alert: {rule_name}".to_string(),
            body_text: DEFAULT_TEXT_TEMPLATE.to_string(),
            body_html: Some(DEFAULT_HTML_TEMPLATE.to_string()),
        }
    }
}

/// 默认纯文本邮件模板
const DEFAULT_TEXT_TEMPLATE: &str = r#"Log4r Alert Notification
========================

Rule: {rule_name}
Severity: {severity}
Time: {timestamp}

Event Details:
- Level: {event_level}
- Target: {event_target}
- Message: {event_message}

---
This is an automated alert from Log4r logging system.
"#;

/// 默认 HTML 邮件模板
const DEFAULT_HTML_TEMPLATE: &str = r#"<!DOCTYPE html>
<html>
<head>
    <meta charset="UTF-8">
    <style>
        body { font-family: Arial, sans-serif; margin: 20px; }
        .header { background: #f44336; color: white; padding: 15px; border-radius: 5px; }
        .header.warning { background: #ff9800; }
        .header.info { background: #2196f3; }
        .content { padding: 20px; border: 1px solid #ddd; margin-top: 10px; border-radius: 5px; }
        .field { margin: 10px 0; }
        .label { font-weight: bold; color: #666; }
        .value { margin-left: 10px; }
        .footer { margin-top: 20px; color: #999; font-size: 12px; }
    </style>
</head>
<body>
    <div class="header {severity_class}">
        <h2>Log4r Alert: {rule_name}</h2>
    </div>
    <div class="content">
        <div class="field">
            <span class="label">Severity:</span>
            <span class="value">{severity}</span>
        </div>
        <div class="field">
            <span class="label">Time:</span>
            <span class="value">{timestamp}</span>
        </div>
        <div class="field">
            <span class="label">Log Level:</span>
            <span class="value">{event_level}</span>
        </div>
        <div class="field">
            <span class="label">Target:</span>
            <span class="value">{event_target}</span>
        </div>
        <div class="field">
            <span class="label">Message:</span>
            <span class="value">{event_message}</span>
        </div>
    </div>
    <div class="footer">
        This is an automated alert from Log4r logging system.
    </div>
</body>
</html>"#;

impl EmailTemplate {
    /// 创建新的邮件模板
    pub fn new(subject: impl Into<String>, body_text: impl Into<String>) -> Self {
        Self {
            subject: subject.into(),
            body_text: body_text.into(),
            body_html: None,
        }
    }

    /// 设置 HTML 正文
    pub fn with_html(mut self, body_html: impl Into<String>) -> Self {
        self.body_html = Some(body_html.into());
        self
    }

    /// 渲染邮件主题
    pub fn render_subject(&self, alert: &Alert, timestamp: &str) -> String {
        self.render_template(&self.subject, alert, timestamp)
    }

    /// 渲染纯文本正文
    pub fn render_body_text(&self, alert: &Alert, timestamp: &str) -> String {
        self.render_template(&self.body_text, alert, timestamp)
    }

    /// 渲染 HTML 正文
    pub fn render_body_html(&self, alert: &Alert, timestamp: &str) -> Option<String> {
        self.body_html
            .as_ref()
            .map(|html| self.render_template(html, alert, timestamp))
    }

    /// 渲染模板，替换占位符
    fn render_template(&self, template: &str, alert: &Alert, timestamp: &str) -> String {
        let severity_str = format!("{:?}", alert.severity);
        let severity_class = match alert.severity {
            AlertSeverity::Critical => "critical",
            AlertSeverity::Warning => "warning",
            AlertSeverity::Info => "info",
        };

        template
            .replace("{rule_name}", &alert.rule_name)
            .replace("{severity}", &severity_str)
            .replace("{severity_class}", severity_class)
            .replace("{timestamp}", timestamp)
            .replace("{event_level}", &format!("{:?}", alert.event_level))
            .replace("{event_target}", &alert.event_target)
            .replace("{event_message}", &alert.event_message)
    }
}

// ============================================================================
// 频率控制器
// ============================================================================

/// 告警频率控制器
///
/// 防止告警风暴，限制单位时间内的告警数量。
#[derive(Debug)]
pub struct RateLimiter {
    /// 时间窗口内的最大告警数
    max_alerts: u32,
    /// 时间窗口大小
    window: Duration,
    /// 告警记录（规则名 -> 告警时间列表）
    records: HashMap<String, Vec<Instant>>,
}

impl Default for RateLimiter {
    fn default() -> Self {
        Self::new(10, Duration::from_secs(60)) // 默认每分钟最多 10 条告警
    }
}

impl RateLimiter {
    /// 创建新的频率控制器
    ///
    /// # 参数
    /// - `max_alerts`: 时间窗口内允许的最大告警数
    /// - `window`: 时间窗口大小
    pub fn new(max_alerts: u32, window: Duration) -> Self {
        Self {
            max_alerts,
            window,
            records: HashMap::new(),
        }
    }

    /// 检查是否允许发送告警
    ///
    /// 返回 `true` 表示允许发送，`false` 表示被限流。
    pub fn check(&mut self, rule_name: &str) -> bool {
        let now = Instant::now();
        let cutoff = now - self.window;

        // 获取或创建记录
        let records = self.records.entry(rule_name.to_string()).or_default();

        // 清理过期记录
        records.retain(|&t| t > cutoff);

        // 检查是否超过限制
        if records.len() >= self.max_alerts as usize {
            return false;
        }

        // 记录本次告警
        records.push(now);
        true
    }

    /// 重置指定规则的记录
    pub fn reset(&mut self, rule_name: &str) {
        self.records.remove(rule_name);
    }

    /// 重置所有记录
    pub fn reset_all(&mut self) {
        self.records.clear();
    }

    /// 获取指定规则在当前窗口内的告警数
    pub fn count(&self, rule_name: &str) -> usize {
        let now = Instant::now();
        let cutoff = now - self.window;

        self.records
            .get(rule_name)
            .map(|records| records.iter().filter(|&&t| t > cutoff).count())
            .unwrap_or(0)
    }
}

// ============================================================================
// 邮件发送状态
// ============================================================================

/// 邮件发送结果
#[derive(Debug, Clone)]
pub struct SendResult {
    /// 是否成功
    pub success: bool,
    /// 消息 ID（如果成功）
    pub message_id: Option<String>,
    /// 错误信息（如果失败）
    pub error: Option<String>,
    /// 发送时间
    pub timestamp: Instant,
}

/// 邮件发送统计
#[derive(Debug, Default)]
pub struct EmailStats {
    /// 总发送数
    pub total_sent: u64,
    /// 成功数
    pub success_count: u64,
    /// 失败数
    pub failure_count: u64,
    /// 被限流数
    pub rate_limited_count: u64,
}

// ============================================================================
// 邮件告警器
// ============================================================================

/// 邮件告警器
///
/// 负责发送告警邮件，支持模板、频率控制和统计。
pub struct EmailAlerter {
    /// 邮件配置
    config: EmailConfig,
    /// 邮件模板
    template: EmailTemplate,
    /// 频率控制器
    rate_limiter: Arc<RwLock<RateLimiter>>,
    /// 发送统计
    stats: Arc<RwLock<EmailStats>>,
    /// 是否启用
    enabled: bool,
}

impl std::fmt::Debug for EmailAlerter {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EmailAlerter")
            .field("config", &self.config)
            .field("template", &self.template)
            .field("enabled", &self.enabled)
            .finish()
    }
}

impl EmailAlerter {
    /// 创建新的邮件告警器
    pub fn new(config: EmailConfig) -> Result<Self, EmailError> {
        // 验证配置
        if config.smtp_host.is_empty() {
            return Err(EmailError::Config("SMTP host cannot be empty".to_string()));
        }
        if config.from.is_empty() {
            return Err(EmailError::Config(
                "From address cannot be empty".to_string(),
            ));
        }
        if config.to.is_empty() {
            return Err(EmailError::Config(
                "At least one recipient is required".to_string(),
            ));
        }

        Ok(Self {
            config,
            template: EmailTemplate::default(),
            rate_limiter: Arc::new(RwLock::new(RateLimiter::default())),
            stats: Arc::new(RwLock::new(EmailStats::default())),
            enabled: true,
        })
    }

    /// 设置邮件模板
    pub fn with_template(mut self, template: EmailTemplate) -> Self {
        self.template = template;
        self
    }

    /// 设置频率限制
    pub fn with_rate_limit(self, max_alerts: u32, window: Duration) -> Self {
        let rate_limiter = RateLimiter::new(max_alerts, window);
        *self.rate_limiter.blocking_write() = rate_limiter;
        self
    }

    /// 启用/禁用告警器
    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// 检查是否启用
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    /// 获取配置
    pub fn config(&self) -> &EmailConfig {
        &self.config
    }

    /// 获取统计信息
    pub async fn stats(&self) -> EmailStats {
        let stats = self.stats.read().await;
        EmailStats {
            total_sent: stats.total_sent,
            success_count: stats.success_count,
            failure_count: stats.failure_count,
            rate_limited_count: stats.rate_limited_count,
        }
    }

    /// 发送告警邮件
    ///
    /// # 参数
    /// - `alert`: 告警信息
    ///
    /// # 返回
    /// - `Ok(SendResult)`: 发送结果
    /// - `Err(EmailError)`: 发送错误
    #[cfg(feature = "email")]
    pub async fn send_alert(&self, alert: &Alert) -> Result<SendResult, EmailError> {
        if !self.enabled {
            return Ok(SendResult {
                success: false,
                message_id: None,
                error: Some("Email alerter is disabled".to_string()),
                timestamp: Instant::now(),
            });
        }

        // 检查频率限制
        {
            let mut limiter = self.rate_limiter.write().await;
            if !limiter.check(&alert.rule_name) {
                let mut stats = self.stats.write().await;
                stats.rate_limited_count += 1;
                return Err(EmailError::RateLimit(format!(
                    "Rate limit exceeded for rule: {}",
                    alert.rule_name
                )));
            }
        }

        // 获取当前时间戳
        let timestamp = Self::format_timestamp();

        // 渲染邮件内容
        let subject = self.template.render_subject(alert, &timestamp);
        let body_text = self.template.render_body_text(alert, &timestamp);
        let body_html = self.template.render_body_html(alert, &timestamp);

        // 构建邮件
        let email = self.build_email(&subject, &body_text, body_html.as_deref())?;

        // 发送邮件
        let result = self.send_email(email).await;

        // 更新统计
        {
            let mut stats = self.stats.write().await;
            stats.total_sent += 1;
            if result.success {
                stats.success_count += 1;
            } else {
                stats.failure_count += 1;
            }
        }

        Ok(result)
    }

    /// 发送告警邮件（无 email 功能时的占位实现）
    #[cfg(not(feature = "email"))]
    pub async fn send_alert(&self, _alert: &Alert) -> Result<SendResult, EmailError> {
        Err(EmailError::FeatureNotEnabled)
    }

    /// 构建邮件消息
    #[cfg(feature = "email")]
    fn build_email(
        &self,
        subject: &str,
        body_text: &str,
        body_html: Option<&str>,
    ) -> Result<Message, EmailError> {
        let from = self
            .config
            .from
            .parse()
            .map_err(|e| EmailError::Build(format!("Invalid from address: {}", e)))?;

        let mut builder = Message::builder().from(from).subject(subject);

        // 添加所有收件人
        for to_addr in &self.config.to {
            let to = to_addr.parse().map_err(|e| {
                EmailError::Build(format!("Invalid to address '{}': {}", to_addr, e))
            })?;
            builder = builder.to(to);
        }

        // 构建邮件正文
        let message = if let Some(html) = body_html {
            // 多部分邮件（纯文本 + HTML）
            use lettre::message::{MultiPart, SinglePart};
            builder
                .multipart(
                    MultiPart::alternative()
                        .singlepart(
                            SinglePart::builder()
                                .header(ContentType::TEXT_PLAIN)
                                .body(body_text.to_string()),
                        )
                        .singlepart(
                            SinglePart::builder()
                                .header(ContentType::TEXT_HTML)
                                .body(html.to_string()),
                        ),
                )
                .map_err(|e| EmailError::Build(format!("Failed to build email: {}", e)))?
        } else {
            // 纯文本邮件
            builder
                .header(ContentType::TEXT_PLAIN)
                .body(body_text.to_string())
                .map_err(|e| EmailError::Build(format!("Failed to build email: {}", e)))?
        };

        Ok(message)
    }

    /// 发送邮件
    #[cfg(feature = "email")]
    async fn send_email(&self, email: Message) -> SendResult {
        let timestamp = Instant::now();

        // 创建 SMTP 传输
        let mailer = match self.create_transport() {
            Ok(m) => m,
            Err(e) => {
                return SendResult {
                    success: false,
                    message_id: None,
                    error: Some(e.to_string()),
                    timestamp,
                };
            }
        };

        // 发送邮件
        match mailer.send(email).await {
            Ok(response) => SendResult {
                success: true,
                message_id: Some(format!("{:?}", response)),
                error: None,
                timestamp,
            },
            Err(e) => SendResult {
                success: false,
                message_id: None,
                error: Some(e.to_string()),
                timestamp,
            },
        }
    }

    /// 创建 SMTP 传输
    #[cfg(feature = "email")]
    fn create_transport(&self) -> Result<AsyncSmtpTransport<Tokio1Executor>, EmailError> {
        let builder = if self.config.use_tls {
            // 使用 STARTTLS
            AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&self.config.smtp_host)
                .map_err(|e| EmailError::Connection(format!("Failed to create TLS relay: {}", e)))?
        } else {
            // 不使用 TLS（仅用于本地测试）
            AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&self.config.smtp_host)
        };

        let mut builder = builder.port(self.config.smtp_port);

        // 添加认证凭据
        if let (Some(username), Some(password)) = (&self.config.username, &self.config.password) {
            let credentials = Credentials::new(username.clone(), password.clone());
            builder = builder.credentials(credentials);
        }

        Ok(builder.build())
    }

    /// 格式化时间戳
    #[allow(dead_code)]
    fn format_timestamp() -> String {
        use time::OffsetDateTime;

        let now = OffsetDateTime::now_local().unwrap_or_else(|_| OffsetDateTime::now_utc());

        // 格式: YYYY-MM-DD HH:mm:ss
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            now.year(),
            now.month() as u8,
            now.day(),
            now.hour(),
            now.minute(),
            now.second()
        )
    }

    /// 测试 SMTP 连接
    #[cfg(feature = "email")]
    pub async fn test_connection(&self) -> Result<(), EmailError> {
        let mailer = self.create_transport()?;

        // 尝试测试连接
        mailer
            .test_connection()
            .await
            .map_err(|e| EmailError::Connection(format!("Connection test failed: {}", e)))?;

        Ok(())
    }

    /// 测试 SMTP 连接（无 email 功能时的占位实现）
    #[cfg(not(feature = "email"))]
    pub async fn test_connection(&self) -> Result<(), EmailError> {
        Err(EmailError::FeatureNotEnabled)
    }
}

// ============================================================================
// 从配置创建
// ============================================================================

impl TryFrom<EmailConfig> for EmailAlerter {
    type Error = EmailError;

    fn try_from(config: EmailConfig) -> Result<Self, Self::Error> {
        EmailAlerter::new(config)
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::level::Level;

    fn create_test_config() -> EmailConfig {
        EmailConfig {
            smtp_host: "smtp.example.com".to_string(),
            smtp_port: 587,
            from: "alerts@example.com".to_string(),
            to: vec!["admin@example.com".to_string()],
            username: Some("user".to_string()),
            password: Some("pass".to_string()),
            use_tls: true,
        }
    }

    fn create_test_alert() -> Alert {
        Alert {
            rule_name: "test_rule".to_string(),
            severity: AlertSeverity::Critical,
            channels: vec![],
            event_message: "Test error message".to_string(),
            event_level: Level::Error,
            event_target: "test::module".to_string(),
        }
    }

    // ========================================================================
    // EmailTemplate 测试
    // ========================================================================

    #[test]
    fn test_template_default() {
        let template = EmailTemplate::default();
        assert!(template.subject.contains("{severity}"));
        assert!(template.subject.contains("{rule_name}"));
        assert!(template.body_html.is_some());
    }

    #[test]
    fn test_template_render_subject() {
        let template = EmailTemplate::default();
        let alert = create_test_alert();
        let subject = template.render_subject(&alert, "2025-12-12 10:00:00");

        assert!(subject.contains("Critical"));
        assert!(subject.contains("test_rule"));
    }

    #[test]
    fn test_template_render_body() {
        let template = EmailTemplate::default();
        let alert = create_test_alert();
        let body = template.render_body_text(&alert, "2025-12-12 10:00:00");

        assert!(body.contains("test_rule"));
        assert!(body.contains("Critical"));
        assert!(body.contains("Test error message"));
        assert!(body.contains("test::module"));
    }

    #[test]
    fn test_template_custom() {
        let template = EmailTemplate::new("Alert: {rule_name}", "Message: {event_message}");
        let alert = create_test_alert();

        let subject = template.render_subject(&alert, "2025-12-12 10:00:00");
        assert_eq!(subject, "Alert: test_rule");

        let body = template.render_body_text(&alert, "2025-12-12 10:00:00");
        assert_eq!(body, "Message: Test error message");
    }

    #[test]
    fn test_template_with_html() {
        let template =
            EmailTemplate::new("Subject", "Text body").with_html("<html>{event_message}</html>");

        let alert = create_test_alert();
        let html = template.render_body_html(&alert, "2025-12-12 10:00:00");

        assert!(html.is_some());
        assert!(html.unwrap().contains("Test error message"));
    }

    // ========================================================================
    // RateLimiter 测试
    // ========================================================================

    #[test]
    fn test_rate_limiter_allows_within_limit() {
        let mut limiter = RateLimiter::new(3, Duration::from_secs(60));

        assert!(limiter.check("rule1"));
        assert!(limiter.check("rule1"));
        assert!(limiter.check("rule1"));
    }

    #[test]
    fn test_rate_limiter_blocks_over_limit() {
        let mut limiter = RateLimiter::new(2, Duration::from_secs(60));

        assert!(limiter.check("rule1"));
        assert!(limiter.check("rule1"));
        assert!(!limiter.check("rule1")); // 超过限制
    }

    #[test]
    fn test_rate_limiter_separate_rules() {
        let mut limiter = RateLimiter::new(1, Duration::from_secs(60));

        assert!(limiter.check("rule1"));
        assert!(limiter.check("rule2")); // 不同规则独立计数
        assert!(!limiter.check("rule1")); // rule1 超过限制
    }

    #[test]
    fn test_rate_limiter_reset() {
        let mut limiter = RateLimiter::new(1, Duration::from_secs(60));

        assert!(limiter.check("rule1"));
        assert!(!limiter.check("rule1"));

        limiter.reset("rule1");
        assert!(limiter.check("rule1")); // 重置后可以再次发送
    }

    #[test]
    fn test_rate_limiter_count() {
        let mut limiter = RateLimiter::new(10, Duration::from_secs(60));

        limiter.check("rule1");
        limiter.check("rule1");
        limiter.check("rule1");

        assert_eq!(limiter.count("rule1"), 3);
        assert_eq!(limiter.count("rule2"), 0);
    }

    // ========================================================================
    // EmailAlerter 测试
    // ========================================================================

    #[test]
    fn test_alerter_new_valid_config() {
        let config = create_test_config();
        let alerter = EmailAlerter::new(config);
        assert!(alerter.is_ok());
    }

    #[test]
    fn test_alerter_new_empty_host() {
        let mut config = create_test_config();
        config.smtp_host = String::new();

        let alerter = EmailAlerter::new(config);
        assert!(matches!(alerter, Err(EmailError::Config(_))));
    }

    #[test]
    fn test_alerter_new_empty_from() {
        let mut config = create_test_config();
        config.from = String::new();

        let alerter = EmailAlerter::new(config);
        assert!(matches!(alerter, Err(EmailError::Config(_))));
    }

    #[test]
    fn test_alerter_new_empty_to() {
        let mut config = create_test_config();
        config.to = vec![];

        let alerter = EmailAlerter::new(config);
        assert!(matches!(alerter, Err(EmailError::Config(_))));
    }

    #[test]
    fn test_alerter_enabled() {
        let config = create_test_config();
        let mut alerter = EmailAlerter::new(config).unwrap();

        assert!(alerter.is_enabled());

        alerter.set_enabled(false);
        assert!(!alerter.is_enabled());
    }

    #[test]
    fn test_alerter_with_template() {
        let config = create_test_config();
        let template = EmailTemplate::new("Custom Subject", "Custom Body");

        let alerter = EmailAlerter::new(config).unwrap().with_template(template);

        // 验证模板已设置
        let alert = create_test_alert();
        let subject = alerter
            .template
            .render_subject(&alert, "2025-12-12 10:00:00");
        assert_eq!(subject, "Custom Subject");
    }

    #[test]
    fn test_alerter_try_from() {
        let config = create_test_config();
        let alerter: Result<EmailAlerter, _> = config.try_into();
        assert!(alerter.is_ok());
    }

    #[tokio::test]
    async fn test_alerter_stats() {
        let config = create_test_config();
        let alerter = EmailAlerter::new(config).unwrap();

        let stats = alerter.stats().await;
        assert_eq!(stats.total_sent, 0);
        assert_eq!(stats.success_count, 0);
        assert_eq!(stats.failure_count, 0);
    }

    // ========================================================================
    // 时间戳格式化测试
    // ========================================================================

    #[test]
    fn test_format_timestamp() {
        let timestamp = EmailAlerter::format_timestamp();
        // 验证格式: YYYY-MM-DD HH:mm:ss
        assert!(timestamp.len() >= 19);
        assert!(timestamp.contains('-'));
        assert!(timestamp.contains(':'));
    }
}
