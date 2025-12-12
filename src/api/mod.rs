//! HTTP API 模块
//!
//! 实现 HTTP 管理 API，提供 RESTful 接口用于日志系统管理。
//!
//! # 功能
//!
//! - 健康检查端点
//! - 指标查询端点
//! - 配置管理端点
//! - 日志级别调整端点
//!
//! # 模块结构
//!
//! - [`auth`] - API 认证模块，实现 Token 认证和权限分级
//!
//! # 示例
//!
//! ```rust,ignore
//! use log4r::api::{ApiServer, ApiConfig};
//!
//! // 创建 API 服务器
//! let config = ApiConfig {
//!     host: "127.0.0.1".to_string(),
//!     port: 9090,
//!     auth_enabled: true,
//!     api_token: Some("your-secret-token".to_string()),
//! };
//!
//! let server = ApiServer::new(config);
//! server.start().await?;
//! ```
//!
//! # API 端点
//!
//! | 端点 | 方法 | 描述 |
//! |------|------|------|
//! | `/health` | GET | 健康检查 |
//! | `/metrics` | GET | 获取性能指标 |
//! | `/config` | GET | 获取当前配置 |
//! | `/config` | PUT | 更新配置 |
//! | `/level` | GET | 获取当前日志级别 |
//! | `/level` | PUT | 调整日志级别 |
//!
//! # Requirements
//!
//! 此模块满足以下需求：
//! - F051: HTTP 管理 API
//! - F057: API 认证
//!
//! # 注意
//!
//! 此模块为低优先级功能，将在后续任务中完整实现。

pub mod auth;
