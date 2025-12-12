//! 结构化日志示例
//!
//! 演示结构化日志和 JSON 输出功能，包括：
//! - 使用键值对记录结构化字段
//! - JSON 格式输出
//! - 自定义字段类型
//! - 日志事件构建器
//!
//! # 运行方式
//!
//! ```bash
//! cargo run --example structured
//! ```

use log4r::config::{AppenderConfig, ConsoleConfig, ConsoleTarget, FormatType, LogConfig};
use log4r::{debug, error, info, trace, warn, Level, Log4r, LogEvent, Value};
use std::collections::HashMap;

#[tokio::main]
async fn main() {
    println!("=== log4r 结构化日志示例 ===\n");

    // ========================================================================
    // 初始化日志系统（使用文本格式）
    // ========================================================================
    let config =
        LogConfig::with_level(Level::Trace).add_appender(AppenderConfig::Console(ConsoleConfig {
            name: "console".to_string(),
            target: ConsoleTarget::Stdout,
            level: Level::Trace,
            color: true,
            format: FormatType::Text, // 也可以使用 FormatType::Json
        }));

    Log4r::with_config(config).expect("初始化日志系统失败");

    info!("结构化日志系统已初始化");

    // ========================================================================
    // 基本结构化日志
    // ========================================================================
    println!("\n--- 基本结构化日志 ---");

    // 使用键值对语法记录结构化字段
    // 语法: key = value, key2 = value2; "消息"
    info!(user_id = 12345i64, action = "login"; "用户登录成功");

    debug!(
        request_id = "req-abc-123",
        method = "GET",
        path = "/api/users";
        "收到 API 请求"
    );

    warn!(
        latency_ms = 1500i64,
        threshold_ms = 1000i64;
        "请求延迟超过阈值"
    );

    error!(
        error_code = 500i64,
        error_type = "DatabaseError",
        retry_count = 3i64;
        "数据库操作失败"
    );

    // ========================================================================
    // 带格式化参数的结构化日志
    // ========================================================================
    println!("\n--- 带格式化参数的结构化日志 ---");

    let user_name = "Alice";
    let order_id = "ORD-2024-001";
    let amount = 99.99;

    info!(
        user = user_name,
        order_id = order_id,
        amount = amount;
        "用户 {} 创建了订单 {}", user_name, order_id
    );

    // ========================================================================
    // 不同类型的字段值
    // ========================================================================
    println!("\n--- 不同类型的字段值 ---");

    // 字符串类型
    info!(name = "log4r", version = "0.1.0"; "应用信息");

    // 整数类型
    debug!(count = 42i64, max = 100i64; "计数器状态");

    // 浮点数类型
    trace!(temperature = 36.5, humidity = 65.0; "环境数据");

    // 布尔类型
    info!(enabled = true, debug_mode = false; "功能开关状态");

    // ========================================================================
    // 使用 LogEvent 构建器
    // ========================================================================
    println!("\n--- 使用 LogEvent 构建器 ---");

    // 创建自定义字段
    let mut fields = HashMap::new();
    fields.insert("service".to_string(), Value::String("payment".to_string()));
    fields.insert(
        "transaction_id".to_string(),
        Value::String("txn-123456".to_string()),
    );
    fields.insert("amount".to_string(), Value::Float(199.99));
    fields.insert("currency".to_string(), Value::String("CNY".to_string()));
    fields.insert("success".to_string(), Value::Bool(true));

    // 使用构建器创建日志事件
    let event = LogEvent::builder()
        .level(Level::Info)
        .target("payment::processor")
        .message("支付处理完成")
        .fields(fields)
        .build();

    // 发送日志事件
    Log4r::log(event).expect("发送日志失败");

    // ========================================================================
    // 链式添加字段
    // ========================================================================
    println!("\n--- 链式添加字段 ---");

    let event = LogEvent::new(Level::Debug, "inventory::manager", "库存更新")
        .with_field("product_id", Value::String("SKU-001".to_string()))
        .with_field("quantity", Value::Int(50))
        .with_field("warehouse", Value::String("WH-BEIJING".to_string()));

    Log4r::log(event).expect("发送日志失败");

    // ========================================================================
    // Value 类型演示
    // ========================================================================
    println!("\n--- Value 类型演示 ---");

    // Value 支持多种类型
    let string_val: Value = "hello".into();
    let int_val: Value = 42i64.into();
    let float_val: Value = 1.5f64.into();
    let bool_val: Value = true.into();
    let null_val: Value = Option::<i64>::None.into();

    debug!(
        string_type = string_val.type_name(),
        int_type = int_val.type_name(),
        float_type = float_val.type_name(),
        bool_type = bool_val.type_name(),
        null_type = null_val.type_name();
        "Value 类型示例"
    );

    // ========================================================================
    // 实际应用场景示例
    // ========================================================================
    println!("\n--- 实际应用场景示例 ---");

    // 场景 1: HTTP 请求日志
    simulate_http_request();

    // 场景 2: 数据库操作日志
    simulate_database_operation();

    // 场景 3: 业务事件日志
    simulate_business_event();

    // ========================================================================
    // JSON 格式说明
    // ========================================================================
    println!("\n--- JSON 格式说明 ---");
    print_json_format_help();

    // ========================================================================
    // 优雅关闭
    // ========================================================================
    info!("示例即将结束");
    Log4r::shutdown_async().await.expect("关闭日志系统失败");

    println!("\n=== 示例结束 ===");
}

/// 模拟 HTTP 请求日志
fn simulate_http_request() {
    info!(
        request_id = "req-001",
        method = "POST",
        path = "/api/orders",
        client_ip = "192.168.1.100",
        user_agent = "Mozilla/5.0";
        "收到 HTTP 请求"
    );

    // 模拟处理时间
    std::thread::sleep(std::time::Duration::from_millis(50));

    info!(
        request_id = "req-001",
        status_code = 201i64,
        latency_ms = 50i64,
        response_size = 256i64;
        "HTTP 请求处理完成"
    );
}

/// 模拟数据库操作日志
fn simulate_database_operation() {
    debug!(
        operation = "SELECT",
        table = "users",
        conditions = "id = 123";
        "执行数据库查询"
    );

    debug!(
        operation = "SELECT",
        rows_affected = 1i64,
        duration_ms = 5i64;
        "数据库查询完成"
    );

    debug!(
        operation = "INSERT",
        table = "orders",
        rows_affected = 1i64,
        duration_ms = 12i64;
        "数据库插入完成"
    );
}

/// 模拟业务事件日志
fn simulate_business_event() {
    info!(
        event_type = "ORDER_CREATED",
        order_id = "ORD-2024-001",
        user_id = 12345i64,
        total_amount = 299.99,
        items_count = 3i64;
        "订单创建事件"
    );

    info!(
        event_type = "PAYMENT_RECEIVED",
        order_id = "ORD-2024-001",
        payment_method = "ALIPAY",
        amount = 299.99;
        "支付完成事件"
    );

    info!(
        event_type = "ORDER_SHIPPED",
        order_id = "ORD-2024-001",
        tracking_number = "SF1234567890",
        carrier = "顺丰速运";
        "订单发货事件"
    );
}

/// 打印 JSON 格式帮助
fn print_json_format_help() {
    println!(
        r#"
JSON 格式输出示例:

{{
  "timestamp": "2024-12-11T14:30:45.123+08:00",
  "level": "INFO",
  "thread_id": "main",
  "target": "my_app::api",
  "message": "用户登录成功",
  "fields": {{
    "user_id": 12345,
    "action": "login",
    "ip": "192.168.1.100"
  }},
  "location": {{
    "file": "src/api/auth.rs",
    "line": 42
  }}
}}

要启用 JSON 格式输出，在配置中设置:

[[logging.appenders]]
type = "console"
name = "json_console"
format = "json"

或在程序中:

ConsoleConfig {{
    format: FormatType::Json,
    ...
}}
"#
    );
}
