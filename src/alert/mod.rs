//! 告警模块
//!
//! 实现告警规则引擎和通知功能。
//!
//! # 功能
//!
//! - 规则表达式解析
//! - 多条件组合（AND/OR 逻辑）
//! - 告警级别分类
//! - 规则优先级排序
//!
//! # 示例
//!
//! ```rust
//! use log4r::alert::{AlertEngine, AlertRule, Condition};
//! use log4r::config::AlertSeverity;
//! use log4r::event::LogEvent;
//! use log4r::level::Level;
//!
//! // 创建告警引擎
//! let mut engine = AlertEngine::new();
//!
//! // 添加规则：当日志级别为 ERROR 或 FATAL 时触发告警
//! let rule = AlertRule::new("error_alert")
//!     .condition(Condition::level_gte(Level::Error))
//!     .severity(AlertSeverity::Critical)
//!     .priority(10);
//! engine.add_rule(rule);
//!
//! // 检查日志事件是否触发告警
//! let event = LogEvent::new(Level::Error, "my_app", "Database connection failed");
//! let alerts = engine.evaluate(&event);
//! ```

pub mod email;
pub mod sms;
pub mod wechat;

use crate::config::AlertSeverity;
use crate::event::LogEvent;
use crate::level::Level;
use regex::Regex;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

// ============================================================================
// 告警规则引擎
// ============================================================================

/// 告警规则引擎
///
/// 管理告警规则，评估日志事件是否触发告警。
#[derive(Debug)]
pub struct AlertEngine {
    /// 告警规则列表（按优先级排序）
    rules: Vec<AlertRule>,
    /// 规则冷却状态（规则名 -> 上次触发时间）
    cooldowns: HashMap<String, Instant>,
}

impl Default for AlertEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl AlertEngine {
    /// 创建新的告警引擎
    pub fn new() -> Self {
        Self {
            rules: Vec::new(),
            cooldowns: HashMap::new(),
        }
    }

    /// 添加告警规则
    ///
    /// 规则会按优先级自动排序（优先级高的先评估）。
    pub fn add_rule(&mut self, rule: AlertRule) {
        self.rules.push(rule);
        // 按优先级降序排序
        self.rules.sort_by(|a, b| b.priority.cmp(&a.priority));
    }

    /// 移除指定名称的规则
    pub fn remove_rule(&mut self, name: &str) -> Option<AlertRule> {
        if let Some(pos) = self.rules.iter().position(|r| r.name == name) {
            Some(self.rules.remove(pos))
        } else {
            None
        }
    }

    /// 获取所有规则
    pub fn rules(&self) -> &[AlertRule] {
        &self.rules
    }

    /// 清空所有规则
    pub fn clear_rules(&mut self) {
        self.rules.clear();
        self.cooldowns.clear();
    }

    /// 评估日志事件，返回触发的告警列表
    ///
    /// 按规则优先级顺序评估，返回所有匹配的告警。
    /// 考虑冷却时间，在冷却期内的规则不会重复触发。
    pub fn evaluate(&mut self, event: &LogEvent) -> Vec<Alert> {
        let mut alerts = Vec::new();
        let now = Instant::now();

        for rule in &self.rules {
            // 检查冷却时间
            if let Some(last_trigger) = self.cooldowns.get(&rule.name) {
                if now.duration_since(*last_trigger) < rule.cooldown {
                    continue;
                }
            }

            // 评估条件
            if rule.condition.evaluate(event) {
                alerts.push(Alert {
                    rule_name: rule.name.clone(),
                    severity: rule.severity,
                    channels: rule.channels.clone(),
                    event_message: event.message.clone(),
                    event_level: event.level,
                    event_target: event.target.clone(),
                });

                // 更新冷却时间
                self.cooldowns.insert(rule.name.clone(), now);
            }
        }

        alerts
    }

    /// 重置指定规则的冷却时间
    pub fn reset_cooldown(&mut self, rule_name: &str) {
        self.cooldowns.remove(rule_name);
    }

    /// 重置所有规则的冷却时间
    pub fn reset_all_cooldowns(&mut self) {
        self.cooldowns.clear();
    }
}

// ============================================================================
// 告警规则
// ============================================================================

/// 告警规则
///
/// 定义触发告警的条件、严重程度和通知渠道。
#[derive(Debug, Clone)]
pub struct AlertRule {
    /// 规则名称（唯一标识）
    pub name: String,
    /// 触发条件
    pub condition: Condition,
    /// 告警严重程度
    pub severity: AlertSeverity,
    /// 通知渠道列表
    pub channels: Vec<AlertChannel>,
    /// 规则优先级（数值越大优先级越高）
    pub priority: u32,
    /// 冷却时间（防止告警风暴）
    pub cooldown: Duration,
}

impl AlertRule {
    /// 创建新的告警规则
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            condition: Condition::Always,
            severity: AlertSeverity::Info,
            channels: Vec::new(),
            priority: 0,
            cooldown: Duration::from_secs(300), // 默认 5 分钟冷却
        }
    }

    /// 设置触发条件
    pub fn condition(mut self, condition: Condition) -> Self {
        self.condition = condition;
        self
    }

    /// 设置告警严重程度
    pub fn severity(mut self, severity: AlertSeverity) -> Self {
        self.severity = severity;
        self
    }

    /// 添加通知渠道
    pub fn channel(mut self, channel: AlertChannel) -> Self {
        self.channels.push(channel);
        self
    }

    /// 设置多个通知渠道
    pub fn channels(mut self, channels: Vec<AlertChannel>) -> Self {
        self.channels = channels;
        self
    }

    /// 设置规则优先级
    pub fn priority(mut self, priority: u32) -> Self {
        self.priority = priority;
        self
    }

    /// 设置冷却时间（秒）
    pub fn cooldown_seconds(mut self, seconds: u64) -> Self {
        self.cooldown = Duration::from_secs(seconds);
        self
    }

    /// 设置冷却时间
    pub fn cooldown(mut self, duration: Duration) -> Self {
        self.cooldown = duration;
        self
    }
}

// ============================================================================
// 条件表达式
// ============================================================================

/// 告警条件
///
/// 支持多种条件类型和逻辑组合。
#[derive(Debug, Clone)]
pub enum Condition {
    /// 始终为真
    Always,
    /// 始终为假
    Never,
    /// 日志级别等于指定级别
    LevelEq(Level),
    /// 日志级别大于等于指定级别
    LevelGte(Level),
    /// 日志级别小于等于指定级别
    LevelLte(Level),
    /// 目标模块匹配（前缀匹配）
    TargetPrefix(String),
    /// 目标模块精确匹配
    TargetExact(String),
    /// 消息包含指定文本
    MessageContains(String),
    /// 消息匹配正则表达式
    MessageRegex(Arc<Regex>),
    /// 字段存在
    FieldExists(String),
    /// 字段值等于指定值
    FieldEq(String, FieldValue),
    /// AND 组合（所有条件都满足）
    And(Vec<Condition>),
    /// OR 组合（任一条件满足）
    Or(Vec<Condition>),
    /// NOT 取反
    Not(Box<Condition>),
}

impl Condition {
    // ========================================================================
    // 便捷构造方法
    // ========================================================================

    /// 创建日志级别等于条件
    pub fn level_eq(level: Level) -> Self {
        Condition::LevelEq(level)
    }

    /// 创建日志级别大于等于条件
    pub fn level_gte(level: Level) -> Self {
        Condition::LevelGte(level)
    }

    /// 创建日志级别小于等于条件
    pub fn level_lte(level: Level) -> Self {
        Condition::LevelLte(level)
    }

    /// 创建目标模块前缀匹配条件
    pub fn target_prefix(prefix: impl Into<String>) -> Self {
        Condition::TargetPrefix(prefix.into())
    }

    /// 创建目标模块精确匹配条件
    pub fn target_exact(target: impl Into<String>) -> Self {
        Condition::TargetExact(target.into())
    }

    /// 创建消息包含条件
    pub fn message_contains(text: impl Into<String>) -> Self {
        Condition::MessageContains(text.into())
    }

    /// 创建消息正则匹配条件
    pub fn message_regex(pattern: &str) -> Result<Self, regex::Error> {
        let regex = Regex::new(pattern)?;
        Ok(Condition::MessageRegex(Arc::new(regex)))
    }

    /// 创建字段存在条件
    pub fn field_exists(field: impl Into<String>) -> Self {
        Condition::FieldExists(field.into())
    }

    /// 创建字段值等于条件
    pub fn field_eq(field: impl Into<String>, value: FieldValue) -> Self {
        Condition::FieldEq(field.into(), value)
    }

    /// 创建 AND 组合条件
    pub fn and(conditions: Vec<Condition>) -> Self {
        Condition::And(conditions)
    }

    /// 创建 OR 组合条件
    pub fn or(conditions: Vec<Condition>) -> Self {
        Condition::Or(conditions)
    }

    /// 创建 NOT 取反条件
    pub fn not(condition: Condition) -> Self {
        Condition::Not(Box::new(condition))
    }

    // ========================================================================
    // 条件评估
    // ========================================================================

    /// 评估条件是否满足
    pub fn evaluate(&self, event: &LogEvent) -> bool {
        match self {
            Condition::Always => true,
            Condition::Never => false,
            Condition::LevelEq(level) => event.level == *level,
            Condition::LevelGte(level) => event.level >= *level,
            Condition::LevelLte(level) => event.level <= *level,
            Condition::TargetPrefix(prefix) => event.target.starts_with(prefix),
            Condition::TargetExact(target) => event.target == *target,
            Condition::MessageContains(text) => event.message.contains(text),
            Condition::MessageRegex(regex) => regex.is_match(&event.message),
            Condition::FieldExists(field) => event.fields.contains_key(field),
            Condition::FieldEq(field, value) => {
                event.fields.get(field).map_or(false, |v| value.matches(v))
            }
            Condition::And(conditions) => conditions.iter().all(|c| c.evaluate(event)),
            Condition::Or(conditions) => conditions.iter().any(|c| c.evaluate(event)),
            Condition::Not(condition) => !condition.evaluate(event),
        }
    }
}

// ============================================================================
// 字段值匹配
// ============================================================================

/// 字段值（用于条件匹配）
#[derive(Debug, Clone, PartialEq)]
pub enum FieldValue {
    /// 字符串值
    String(String),
    /// 整数值
    Int(i64),
    /// 浮点数值
    Float(f64),
    /// 布尔值
    Bool(bool),
}

impl FieldValue {
    /// 检查是否与事件字段值匹配
    pub fn matches(&self, event_value: &crate::event::Value) -> bool {
        match (self, event_value) {
            (FieldValue::String(s), crate::event::Value::String(v)) => s == v,
            (FieldValue::Int(i), crate::event::Value::Int(v)) => i == v,
            (FieldValue::Float(f), crate::event::Value::Float(v)) => {
                // 浮点数比较使用近似相等
                (f - v).abs() < f64::EPSILON
            }
            (FieldValue::Bool(b), crate::event::Value::Bool(v)) => b == v,
            _ => false,
        }
    }
}

impl From<String> for FieldValue {
    fn from(s: String) -> Self {
        FieldValue::String(s)
    }
}

impl From<&str> for FieldValue {
    fn from(s: &str) -> Self {
        FieldValue::String(s.to_string())
    }
}

impl From<i64> for FieldValue {
    fn from(i: i64) -> Self {
        FieldValue::Int(i)
    }
}

impl From<f64> for FieldValue {
    fn from(f: f64) -> Self {
        FieldValue::Float(f)
    }
}

impl From<bool> for FieldValue {
    fn from(b: bool) -> Self {
        FieldValue::Bool(b)
    }
}

// ============================================================================
// 告警通道
// ============================================================================

/// 告警通知渠道
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AlertChannel {
    /// 邮件通知
    Email,
    /// 短信通知
    Sms,
    /// 微信通知
    Wechat,
    /// 自定义渠道
    Custom(String),
}

impl AlertChannel {
    /// 从字符串解析通知渠道
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "email" => Some(AlertChannel::Email),
            "sms" => Some(AlertChannel::Sms),
            "wechat" => Some(AlertChannel::Wechat),
            _ => Some(AlertChannel::Custom(s.to_string())),
        }
    }

    /// 转换为字符串
    pub fn as_str(&self) -> &str {
        match self {
            AlertChannel::Email => "email",
            AlertChannel::Sms => "sms",
            AlertChannel::Wechat => "wechat",
            AlertChannel::Custom(s) => s,
        }
    }
}

// ============================================================================
// 告警结果
// ============================================================================

/// 告警结果
///
/// 当日志事件触发告警规则时生成。
#[derive(Debug, Clone)]
pub struct Alert {
    /// 触发的规则名称
    pub rule_name: String,
    /// 告警严重程度
    pub severity: AlertSeverity,
    /// 通知渠道列表
    pub channels: Vec<AlertChannel>,
    /// 触发事件的消息
    pub event_message: String,
    /// 触发事件的日志级别
    pub event_level: Level,
    /// 触发事件的目标模块
    pub event_target: String,
}

// ============================================================================
// 条件表达式解析器
// ============================================================================

/// 条件表达式解析错误
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParseError {
    /// 无效的表达式语法
    InvalidSyntax(String),
    /// 未知的操作符
    UnknownOperator(String),
    /// 无效的日志级别
    InvalidLevel(String),
    /// 无效的正则表达式
    InvalidRegex(String),
    /// 缺少参数
    MissingArgument(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::InvalidSyntax(msg) => write!(f, "Invalid syntax: {}", msg),
            ParseError::UnknownOperator(op) => write!(f, "Unknown operator: {}", op),
            ParseError::InvalidLevel(level) => write!(f, "Invalid log level: {}", level),
            ParseError::InvalidRegex(pattern) => write!(f, "Invalid regex pattern: {}", pattern),
            ParseError::MissingArgument(arg) => write!(f, "Missing argument: {}", arg),
        }
    }
}

impl std::error::Error for ParseError {}

/// 条件表达式解析器
///
/// 支持的表达式语法：
/// - `level == ERROR` - 日志级别等于
/// - `level >= WARN` - 日志级别大于等于
/// - `level <= INFO` - 日志级别小于等于
/// - `target starts_with "my_app"` - 目标模块前缀匹配
/// - `target == "my_app::core"` - 目标模块精确匹配
/// - `message contains "error"` - 消息包含文本
/// - `message matches "error.*"` - 消息正则匹配
/// - `field.user_id exists` - 字段存在
/// - `field.user_id == 123` - 字段值等于
/// - `(expr1) AND (expr2)` - AND 组合
/// - `(expr1) OR (expr2)` - OR 组合
/// - `NOT (expr)` - NOT 取反
pub struct ConditionParser;

impl ConditionParser {
    /// 解析条件表达式
    pub fn parse(expr: &str) -> Result<Condition, ParseError> {
        let expr = expr.trim();

        if expr.is_empty() {
            return Ok(Condition::Always);
        }

        // 处理 NOT 表达式
        if expr.to_uppercase().starts_with("NOT ") {
            let inner = &expr[4..].trim();
            let inner_condition = Self::parse(inner)?;
            return Ok(Condition::not(inner_condition));
        }

        // 处理括号和逻辑组合
        if let Some(result) = Self::parse_logical(expr)? {
            return Ok(result);
        }

        // 解析简单条件
        Self::parse_simple(expr)
    }

    /// 解析逻辑组合表达式
    fn parse_logical(expr: &str) -> Result<Option<Condition>, ParseError> {
        // 查找顶层的 AND 或 OR
        let mut depth = 0;
        let upper = expr.to_uppercase();
        let chars: Vec<char> = expr.chars().collect();

        for i in 0..chars.len() {
            match chars[i] {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }

            if depth == 0 {
                // 检查 AND
                if i + 5 <= chars.len() && &upper[i..i + 5] == " AND " {
                    let left = Self::parse(&expr[..i])?;
                    let right = Self::parse(&expr[i + 5..])?;
                    return Ok(Some(Condition::and(vec![left, right])));
                }
                // 检查 OR
                if i + 4 <= chars.len() && &upper[i..i + 4] == " OR " {
                    let left = Self::parse(&expr[..i])?;
                    let right = Self::parse(&expr[i + 4..])?;
                    return Ok(Some(Condition::or(vec![left, right])));
                }
            }
        }

        // 处理括号包裹的表达式
        if expr.starts_with('(') && expr.ends_with(')') {
            let inner = &expr[1..expr.len() - 1];
            return Ok(Some(Self::parse(inner)?));
        }

        Ok(None)
    }

    /// 解析简单条件表达式
    fn parse_simple(expr: &str) -> Result<Condition, ParseError> {
        let parts: Vec<&str> = expr.splitn(3, ' ').collect();

        if parts.is_empty() {
            return Err(ParseError::InvalidSyntax("Empty expression".to_string()));
        }

        let subject = parts[0].to_lowercase();

        match subject.as_str() {
            "level" => Self::parse_level_condition(&parts[1..]),
            "target" => Self::parse_target_condition(&parts[1..]),
            "message" => Self::parse_message_condition(&parts[1..]),
            s if s.starts_with("field.") => {
                let field_name = &s[6..];
                Self::parse_field_condition(field_name, &parts[1..])
            }
            _ => Err(ParseError::UnknownOperator(subject)),
        }
    }

    /// 解析日志级别条件
    fn parse_level_condition(parts: &[&str]) -> Result<Condition, ParseError> {
        if parts.is_empty() {
            return Err(ParseError::MissingArgument("operator".to_string()));
        }
        if parts.len() < 2 {
            return Err(ParseError::MissingArgument("level value".to_string()));
        }

        let op = parts[0];
        let level_str = parts[1].trim_matches('"');
        let level = Self::parse_level(level_str)?;

        match op {
            "==" | "=" => Ok(Condition::level_eq(level)),
            ">=" | "gte" => Ok(Condition::level_gte(level)),
            "<=" | "lte" => Ok(Condition::level_lte(level)),
            _ => Err(ParseError::UnknownOperator(op.to_string())),
        }
    }

    /// 解析目标模块条件
    fn parse_target_condition(parts: &[&str]) -> Result<Condition, ParseError> {
        if parts.is_empty() {
            return Err(ParseError::MissingArgument("operator".to_string()));
        }
        if parts.len() < 2 {
            return Err(ParseError::MissingArgument("target value".to_string()));
        }

        let op = parts[0].to_lowercase();
        let value = parts[1].trim_matches('"');

        match op.as_str() {
            "==" | "=" => Ok(Condition::target_exact(value)),
            "starts_with" | "prefix" => Ok(Condition::target_prefix(value)),
            _ => Err(ParseError::UnknownOperator(op)),
        }
    }

    /// 解析消息条件
    fn parse_message_condition(parts: &[&str]) -> Result<Condition, ParseError> {
        if parts.is_empty() {
            return Err(ParseError::MissingArgument("operator".to_string()));
        }
        if parts.len() < 2 {
            return Err(ParseError::MissingArgument("message value".to_string()));
        }

        let op = parts[0].to_lowercase();
        let value = parts[1].trim_matches('"');

        match op.as_str() {
            "contains" => Ok(Condition::message_contains(value)),
            "matches" | "regex" => {
                Condition::message_regex(value).map_err(|e| ParseError::InvalidRegex(e.to_string()))
            }
            _ => Err(ParseError::UnknownOperator(op)),
        }
    }

    /// 解析字段条件
    fn parse_field_condition(field_name: &str, parts: &[&str]) -> Result<Condition, ParseError> {
        if parts.is_empty() {
            return Err(ParseError::MissingArgument("operator".to_string()));
        }

        let op = parts[0].to_lowercase();

        match op.as_str() {
            "exists" => Ok(Condition::field_exists(field_name)),
            "==" | "=" => {
                if parts.len() < 2 {
                    return Err(ParseError::MissingArgument("field value".to_string()));
                }
                let value = Self::parse_field_value(parts[1])?;
                Ok(Condition::field_eq(field_name, value))
            }
            _ => Err(ParseError::UnknownOperator(op)),
        }
    }

    /// 解析日志级别
    fn parse_level(s: &str) -> Result<Level, ParseError> {
        match s.to_uppercase().as_str() {
            "TRACE" => Ok(Level::Trace),
            "DEBUG" => Ok(Level::Debug),
            "INFO" => Ok(Level::Info),
            "WARN" | "WARNING" => Ok(Level::Warn),
            "ERROR" => Ok(Level::Error),
            "FATAL" => Ok(Level::Fatal),
            _ => Err(ParseError::InvalidLevel(s.to_string())),
        }
    }

    /// 解析字段值
    fn parse_field_value(s: &str) -> Result<FieldValue, ParseError> {
        let s = s.trim();

        // 字符串（带引号）
        if (s.starts_with('"') && s.ends_with('"')) || (s.starts_with('\'') && s.ends_with('\'')) {
            return Ok(FieldValue::String(s[1..s.len() - 1].to_string()));
        }

        // 布尔值
        if s.eq_ignore_ascii_case("true") {
            return Ok(FieldValue::Bool(true));
        }
        if s.eq_ignore_ascii_case("false") {
            return Ok(FieldValue::Bool(false));
        }

        // 整数
        if let Ok(i) = s.parse::<i64>() {
            return Ok(FieldValue::Int(i));
        }

        // 浮点数
        if let Ok(f) = s.parse::<f64>() {
            return Ok(FieldValue::Float(f));
        }

        // 默认作为字符串处理
        Ok(FieldValue::String(s.to_string()))
    }
}

// ============================================================================
// 从配置创建规则
// ============================================================================

impl AlertRule {
    /// 从配置创建告警规则
    pub fn from_config(config: &crate::config::AlertRule) -> Result<Self, ParseError> {
        let condition = ConditionParser::parse(&config.condition)?;

        let channels: Vec<AlertChannel> = config
            .channels
            .iter()
            .filter_map(|s| AlertChannel::from_str(s))
            .collect();

        Ok(AlertRule {
            name: config.name.clone(),
            condition,
            severity: config.severity,
            channels,
            priority: 0, // 配置中暂不支持优先级，使用默认值
            cooldown: Duration::from_secs(config.cooldown_seconds),
        })
    }
}

// ============================================================================
// 单元测试
// ============================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::Value;
    use std::collections::HashMap;

    fn create_test_event(level: Level, target: &str, message: &str) -> LogEvent {
        LogEvent::new(level, target, message)
    }

    fn create_event_with_fields(
        level: Level,
        target: &str,
        message: &str,
        fields: HashMap<String, Value>,
    ) -> LogEvent {
        LogEvent::builder()
            .level(level)
            .target(target)
            .message(message)
            .fields(fields)
            .build()
    }

    // ========================================================================
    // 条件评估测试
    // ========================================================================

    #[test]
    fn test_condition_always() {
        let event = create_test_event(Level::Info, "test", "message");
        assert!(Condition::Always.evaluate(&event));
    }

    #[test]
    fn test_condition_never() {
        let event = create_test_event(Level::Info, "test", "message");
        assert!(!Condition::Never.evaluate(&event));
    }

    #[test]
    fn test_condition_level_eq() {
        let event = create_test_event(Level::Error, "test", "message");
        assert!(Condition::level_eq(Level::Error).evaluate(&event));
        assert!(!Condition::level_eq(Level::Warn).evaluate(&event));
    }

    #[test]
    fn test_condition_level_gte() {
        let event = create_test_event(Level::Warn, "test", "message");
        assert!(Condition::level_gte(Level::Info).evaluate(&event));
        assert!(Condition::level_gte(Level::Warn).evaluate(&event));
        assert!(!Condition::level_gte(Level::Error).evaluate(&event));
    }

    #[test]
    fn test_condition_level_lte() {
        let event = create_test_event(Level::Warn, "test", "message");
        assert!(Condition::level_lte(Level::Error).evaluate(&event));
        assert!(Condition::level_lte(Level::Warn).evaluate(&event));
        assert!(!Condition::level_lte(Level::Info).evaluate(&event));
    }

    #[test]
    fn test_condition_target_prefix() {
        let event = create_test_event(Level::Info, "my_app::core::auth", "message");
        assert!(Condition::target_prefix("my_app").evaluate(&event));
        assert!(Condition::target_prefix("my_app::core").evaluate(&event));
        assert!(!Condition::target_prefix("other_app").evaluate(&event));
    }

    #[test]
    fn test_condition_target_exact() {
        let event = create_test_event(Level::Info, "my_app::core", "message");
        assert!(Condition::target_exact("my_app::core").evaluate(&event));
        assert!(!Condition::target_exact("my_app").evaluate(&event));
    }

    #[test]
    fn test_condition_message_contains() {
        let event = create_test_event(Level::Error, "test", "Database connection failed");
        assert!(Condition::message_contains("connection").evaluate(&event));
        assert!(Condition::message_contains("failed").evaluate(&event));
        assert!(!Condition::message_contains("success").evaluate(&event));
    }

    #[test]
    fn test_condition_message_regex() {
        let event = create_test_event(Level::Error, "test", "Error code: 500");
        let regex_cond = Condition::message_regex(r"Error code: \d+").unwrap();
        assert!(regex_cond.evaluate(&event));

        let regex_cond2 = Condition::message_regex(r"Warning").unwrap();
        assert!(!regex_cond2.evaluate(&event));
    }

    #[test]
    fn test_condition_field_exists() {
        let mut fields = HashMap::new();
        fields.insert("user_id".to_string(), Value::Int(123));
        let event = create_event_with_fields(Level::Info, "test", "msg", fields);

        assert!(Condition::field_exists("user_id").evaluate(&event));
        assert!(!Condition::field_exists("session_id").evaluate(&event));
    }

    #[test]
    fn test_condition_field_eq() {
        let mut fields = HashMap::new();
        fields.insert("user_id".to_string(), Value::Int(123));
        fields.insert("name".to_string(), Value::String("Alice".to_string()));
        let event = create_event_with_fields(Level::Info, "test", "msg", fields);

        assert!(Condition::field_eq("user_id", FieldValue::Int(123)).evaluate(&event));
        assert!(!Condition::field_eq("user_id", FieldValue::Int(456)).evaluate(&event));
        assert!(
            Condition::field_eq("name", FieldValue::String("Alice".to_string())).evaluate(&event)
        );
    }

    #[test]
    fn test_condition_and() {
        let event = create_test_event(Level::Error, "my_app::core", "Database error");

        let cond = Condition::and(vec![
            Condition::level_gte(Level::Error),
            Condition::target_prefix("my_app"),
        ]);
        assert!(cond.evaluate(&event));

        let cond2 = Condition::and(vec![
            Condition::level_gte(Level::Fatal),
            Condition::target_prefix("my_app"),
        ]);
        assert!(!cond2.evaluate(&event));
    }

    #[test]
    fn test_condition_or() {
        let event = create_test_event(Level::Warn, "my_app::core", "Warning message");

        let cond = Condition::or(vec![
            Condition::level_eq(Level::Error),
            Condition::level_eq(Level::Warn),
        ]);
        assert!(cond.evaluate(&event));

        let cond2 = Condition::or(vec![
            Condition::level_eq(Level::Error),
            Condition::level_eq(Level::Fatal),
        ]);
        assert!(!cond2.evaluate(&event));
    }

    #[test]
    fn test_condition_not() {
        let event = create_test_event(Level::Info, "test", "message");

        let cond = Condition::not(Condition::level_eq(Level::Error));
        assert!(cond.evaluate(&event));

        let cond2 = Condition::not(Condition::level_eq(Level::Info));
        assert!(!cond2.evaluate(&event));
    }

    // ========================================================================
    // 表达式解析测试
    // ========================================================================

    #[test]
    fn test_parse_level_eq() {
        let cond = ConditionParser::parse("level == ERROR").unwrap();
        let event = create_test_event(Level::Error, "test", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_level_gte() {
        let cond = ConditionParser::parse("level >= WARN").unwrap();
        let event = create_test_event(Level::Error, "test", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_target_prefix() {
        let cond = ConditionParser::parse("target starts_with \"my_app\"").unwrap();
        let event = create_test_event(Level::Info, "my_app::core", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_message_contains() {
        let cond = ConditionParser::parse("message contains \"error\"").unwrap();
        let event = create_test_event(Level::Info, "test", "An error occurred");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_message_regex() {
        let cond = ConditionParser::parse("message matches \"error.*\"").unwrap();
        let event = create_test_event(Level::Info, "test", "error: something went wrong");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_field_exists() {
        let cond = ConditionParser::parse("field.user_id exists").unwrap();
        let mut fields = HashMap::new();
        fields.insert("user_id".to_string(), Value::Int(123));
        let event = create_event_with_fields(Level::Info, "test", "msg", fields);
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_field_eq_int() {
        let cond = ConditionParser::parse("field.user_id == 123").unwrap();
        let mut fields = HashMap::new();
        fields.insert("user_id".to_string(), Value::Int(123));
        let event = create_event_with_fields(Level::Info, "test", "msg", fields);
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_field_eq_string() {
        let cond = ConditionParser::parse("field.name == \"Alice\"").unwrap();
        let mut fields = HashMap::new();
        fields.insert("name".to_string(), Value::String("Alice".to_string()));
        let event = create_event_with_fields(Level::Info, "test", "msg", fields);
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_and() {
        let cond =
            ConditionParser::parse("(level >= ERROR) AND (target starts_with \"my_app\")").unwrap();
        let event = create_test_event(Level::Error, "my_app::core", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_or() {
        let cond = ConditionParser::parse("(level == ERROR) OR (level == FATAL)").unwrap();
        let event = create_test_event(Level::Fatal, "test", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_not() {
        let cond = ConditionParser::parse("NOT (level == DEBUG)").unwrap();
        let event = create_test_event(Level::Info, "test", "msg");
        assert!(cond.evaluate(&event));
    }

    #[test]
    fn test_parse_empty() {
        let cond = ConditionParser::parse("").unwrap();
        let event = create_test_event(Level::Info, "test", "msg");
        assert!(cond.evaluate(&event)); // 空表达式返回 Always
    }

    #[test]
    fn test_parse_invalid_level() {
        let result = ConditionParser::parse("level == INVALID");
        assert!(matches!(result, Err(ParseError::InvalidLevel(_))));
    }

    #[test]
    fn test_parse_unknown_operator() {
        let result = ConditionParser::parse("unknown_field == value");
        assert!(matches!(result, Err(ParseError::UnknownOperator(_))));
    }

    // ========================================================================
    // 告警引擎测试
    // ========================================================================

    #[test]
    fn test_alert_engine_add_rule() {
        let mut engine = AlertEngine::new();

        let rule = AlertRule::new("test_rule")
            .condition(Condition::level_gte(Level::Error))
            .severity(AlertSeverity::Critical)
            .priority(10);

        engine.add_rule(rule);
        assert_eq!(engine.rules().len(), 1);
    }

    #[test]
    fn test_alert_engine_priority_ordering() {
        let mut engine = AlertEngine::new();

        engine.add_rule(AlertRule::new("low").priority(1));
        engine.add_rule(AlertRule::new("high").priority(10));
        engine.add_rule(AlertRule::new("medium").priority(5));

        assert_eq!(engine.rules()[0].name, "high");
        assert_eq!(engine.rules()[1].name, "medium");
        assert_eq!(engine.rules()[2].name, "low");
    }

    #[test]
    fn test_alert_engine_evaluate() {
        let mut engine = AlertEngine::new();

        let rule = AlertRule::new("error_alert")
            .condition(Condition::level_gte(Level::Error))
            .severity(AlertSeverity::Critical)
            .channel(AlertChannel::Email)
            .cooldown_seconds(0); // 禁用冷却以便测试

        engine.add_rule(rule);

        let event = create_test_event(Level::Error, "test", "Error occurred");
        let alerts = engine.evaluate(&event);

        assert_eq!(alerts.len(), 1);
        assert_eq!(alerts[0].rule_name, "error_alert");
        assert_eq!(alerts[0].severity, AlertSeverity::Critical);
    }

    #[test]
    fn test_alert_engine_no_match() {
        let mut engine = AlertEngine::new();

        let rule = AlertRule::new("error_alert")
            .condition(Condition::level_gte(Level::Error))
            .cooldown_seconds(0);

        engine.add_rule(rule);

        let event = create_test_event(Level::Info, "test", "Info message");
        let alerts = engine.evaluate(&event);

        assert!(alerts.is_empty());
    }

    #[test]
    fn test_alert_engine_cooldown() {
        let mut engine = AlertEngine::new();

        let rule = AlertRule::new("test_rule")
            .condition(Condition::Always)
            .cooldown(Duration::from_secs(60));

        engine.add_rule(rule);

        let event = create_test_event(Level::Info, "test", "msg");

        // 第一次应该触发
        let alerts1 = engine.evaluate(&event);
        assert_eq!(alerts1.len(), 1);

        // 冷却期内不应该触发
        let alerts2 = engine.evaluate(&event);
        assert!(alerts2.is_empty());
    }

    #[test]
    fn test_alert_engine_reset_cooldown() {
        let mut engine = AlertEngine::new();

        let rule = AlertRule::new("test_rule")
            .condition(Condition::Always)
            .cooldown(Duration::from_secs(60));

        engine.add_rule(rule);

        let event = create_test_event(Level::Info, "test", "msg");

        // 第一次触发
        engine.evaluate(&event);

        // 重置冷却
        engine.reset_cooldown("test_rule");

        // 应该再次触发
        let alerts = engine.evaluate(&event);
        assert_eq!(alerts.len(), 1);
    }

    #[test]
    fn test_alert_engine_remove_rule() {
        let mut engine = AlertEngine::new();

        engine.add_rule(AlertRule::new("rule1"));
        engine.add_rule(AlertRule::new("rule2"));

        assert_eq!(engine.rules().len(), 2);

        let removed = engine.remove_rule("rule1");
        assert!(removed.is_some());
        assert_eq!(engine.rules().len(), 1);
        assert_eq!(engine.rules()[0].name, "rule2");
    }

    // ========================================================================
    // AlertChannel 测试
    // ========================================================================

    #[test]
    fn test_alert_channel_from_str() {
        assert_eq!(AlertChannel::from_str("email"), Some(AlertChannel::Email));
        assert_eq!(AlertChannel::from_str("EMAIL"), Some(AlertChannel::Email));
        assert_eq!(AlertChannel::from_str("sms"), Some(AlertChannel::Sms));
        assert_eq!(AlertChannel::from_str("wechat"), Some(AlertChannel::Wechat));
        assert_eq!(
            AlertChannel::from_str("custom_channel"),
            Some(AlertChannel::Custom("custom_channel".to_string()))
        );
    }

    #[test]
    fn test_alert_channel_as_str() {
        assert_eq!(AlertChannel::Email.as_str(), "email");
        assert_eq!(AlertChannel::Sms.as_str(), "sms");
        assert_eq!(AlertChannel::Wechat.as_str(), "wechat");
        assert_eq!(AlertChannel::Custom("test".to_string()).as_str(), "test");
    }

    // ========================================================================
    // FieldValue 测试
    // ========================================================================

    #[test]
    fn test_field_value_matches() {
        assert!(FieldValue::String("test".to_string()).matches(&Value::String("test".to_string())));
        assert!(
            !FieldValue::String("test".to_string()).matches(&Value::String("other".to_string()))
        );

        assert!(FieldValue::Int(42).matches(&Value::Int(42)));
        assert!(!FieldValue::Int(42).matches(&Value::Int(43)));

        assert!(FieldValue::Bool(true).matches(&Value::Bool(true)));
        assert!(!FieldValue::Bool(true).matches(&Value::Bool(false)));

        // 类型不匹配
        assert!(!FieldValue::Int(42).matches(&Value::String("42".to_string())));
    }

    // ========================================================================
    // AlertRule 构建器测试
    // ========================================================================

    #[test]
    fn test_alert_rule_builder() {
        let rule = AlertRule::new("test")
            .condition(Condition::level_gte(Level::Error))
            .severity(AlertSeverity::Warning)
            .channel(AlertChannel::Email)
            .channel(AlertChannel::Sms)
            .priority(5)
            .cooldown_seconds(120);

        assert_eq!(rule.name, "test");
        assert_eq!(rule.severity, AlertSeverity::Warning);
        assert_eq!(rule.channels.len(), 2);
        assert_eq!(rule.priority, 5);
        assert_eq!(rule.cooldown, Duration::from_secs(120));
    }

    #[test]
    fn test_alert_rule_from_config() {
        let config = crate::config::AlertRule {
            name: "config_rule".to_string(),
            condition: "level >= ERROR".to_string(),
            severity: AlertSeverity::Critical,
            channels: vec!["email".to_string(), "wechat".to_string()],
            cooldown_seconds: 300,
        };

        let rule = AlertRule::from_config(&config).unwrap();

        assert_eq!(rule.name, "config_rule");
        assert_eq!(rule.severity, AlertSeverity::Critical);
        assert_eq!(rule.channels.len(), 2);
        assert_eq!(rule.cooldown, Duration::from_secs(300));
    }
}
