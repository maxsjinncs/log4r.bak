# log4r 配置模板

本目录包含 log4r 的配置模板文件，适用于不同的使用场景。

## 模板列表

| 模板文件 | 适用场景 | 特点 |
|---------|---------|------|
| `development.cfg` | 开发环境 | 详细日志、彩色输出、快速刷新 |
| `production.cfg` | 生产环境 | 适中日志级别、压缩归档、告警功能 |
| `high-performance.cfg` | 高性能场景 | 最小开销、大批量处理、高吞吐量 |

## 使用方法

### 1. 复制配置文件

将适合您场景的配置模板复制到应用程序的配置目录：

```bash
# 开发环境
cp config-templates/development.cfg config/my_app.cfg

# 生产环境
cp config-templates/production.cfg config/my_app.cfg

# 高性能场景
cp config-templates/high-performance.cfg config/my_app.cfg
```

### 2. 修改配置

根据您的具体需求修改配置文件中的参数。每个配置项都有详细的中文注释说明。

### 3. 环境变量覆盖

可以使用环境变量覆盖配置文件中的设置：

```bash
# 覆盖日志级别
export LOG4R_LEVEL=debug

# 覆盖日志文件路径
export LOG4R_FILE_PATH=/var/log/my_app.log

# 覆盖队列容量
export LOG4R_QUEUE_CAPACITY=20000
```

## 配置项说明

### 日志级别

| 级别 | 说明 | 适用场景 |
|-----|------|---------|
| `trace` | 最详细的跟踪信息 | 深度调试 |
| `debug` | 调试信息 | 开发调试 |
| `info` | 一般信息 | 生产环境 |
| `warn` | 警告信息 | 高性能场景 |
| `error` | 错误信息 | 最小日志 |
| `fatal` | 致命错误 | 仅记录崩溃 |

### 背压策略

| 策略 | 说明 | 适用场景 |
|-----|------|---------|
| `block` | 阻塞等待队列有空间 | 零日志丢失（默认） |
| `synchronous` | 队列满时同步写入 | 不丢失但可能乱序 |
| `discard_by_level` | 按级别丢弃低优先级日志 | 高性能场景 |

### 压缩格式

| 格式 | 说明 | 适用场景 |
|-----|------|---------|
| `none` | 不压缩 | 开发环境、需要直接查看 |
| `gzip` | Gzip 压缩 | 兼容性好 |
| `zstd` | Zstd 压缩 | 高压缩率、高性能 |

## 场景选择指南

### 开发环境 (`development.cfg`)

适用于：
- 本地开发和调试
- 功能测试
- 问题排查

特点：
- DEBUG 级别，输出详细信息
- 彩色控制台输出
- 小批量快速刷新
- 不压缩日志文件

### 生产环境 (`production.cfg`)

适用于：
- 线上服务
- 需要审计日志
- 需要告警通知

特点：
- INFO 级别，平衡日志量和信息量
- JSON 格式，便于日志分析
- Gzip 压缩，节省磁盘空间
- 90 天日志保留
- 启用邮件告警

### 高性能场景 (`high-performance.cfg`)

适用于：
- 高频交易系统
- 实时数据处理
- 游戏服务器
- 高并发 API 服务

特点：
- WARN 级别，最小化日志量
- 大队列、大批量处理
- Zstd 压缩，最佳性能
- 按级别丢弃低优先级日志，高优先级日志不丢失

## 注意事项

1. **敏感信息**：生产环境配置中的敏感信息（如 SMTP 密码、API 密钥）建议通过环境变量配置，不要直接写在配置文件中。

2. **日志保留**：最小日志保留期限为 30 天，无法设置更短的保留期限。

3. **热加载**：配置文件修改后会自动热加载，无需重启应用程序。

4. **配置验证**：log4r 会在加载配置时进行验证，如果配置无效会使用上一个有效配置。

## log4j 配置转换

如果您正在从 log4j 迁移到 log4r，可以使用 CLI 工具自动转换配置文件。

### 支持的输入格式

- log4j 2.x XML 配置文件 (`log4j2.xml`)
- log4j 1.x properties 配置文件 (`log4j.properties`)

### 转换命令

```bash
# 转换 log4j XML 配置
log4r-cli convert --input log4j2.xml --output log4r.cfg

# 转换 log4j properties 配置
log4r-cli convert --input log4j.properties --output log4r.cfg

# 输出为 JSON 格式
log4r-cli convert --input log4j2.xml --format json

# 详细模式
log4r-cli convert --input log4j2.xml --output log4r.cfg -v
```

### 转换规则

| log4j 概念 | log4r 概念 |
|-----------|-----------|
| Logger | 模块级别配置 (Filter) |
| ConsoleAppender | Console Appender |
| FileAppender | File Appender |
| RollingFileAppender | File Appender + Rolling |
| DailyRollingFileAppender | File Appender + Rolling (time-based) |
| PatternLayout | Text Format |
| JsonLayout | JSON Format |
| Level | Level |

### 示例配置文件

本目录包含两个 log4j 示例配置文件，可用于测试转换功能：

- `log4j-example.properties` - log4j 1.x properties 格式示例
- `log4j2-example.xml` - log4j 2.x XML 格式示例

## 相关文档

- [log4r 使用指南](../README.md)
- [API 文档](../docs/api.md)
- [性能优化指南](../docs/performance.md)
