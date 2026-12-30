# clipboard-online-rs

> Rust 重构版 clipboard-online：Windows 剪贴板桥接工具，供 iOS/Android 快捷指令访问。

## 功能

- GET `/`：获取 Windows 剪贴板内容（text / file）
- POST `/`：设置 Windows 剪贴板内容（text / file / media）
- API 版本检查（X-API-Version: 1）
- Authkey 认证（md5(authkey.timeKey)）
- 临时文件管理（reserveHistory 配置）
- 系统托盘图标：右键菜单「开机启动」切换开机自启、「退出」关闭应用
- 开机自启（注册表）
- 自定义托盘图标：把 `app.ico` 放到 exe 同目录即可（缺失时用内置默认图标）

## 构建

```bash
cargo build --release
```

## 配置

运行时在 exe 同目录创建 `config.json`：

```json
{
  "port": "8086",
  "authkey": "",
  "authkeyExpiredTimeout": 30,
  "logLevel": "warning",
  "tempDir": "./temp",
  "reserveHistory": false,
  "notify": { "copy": false, "paste": false }
}
```

## API

### Headers

| 名称 | 必选 | 说明 |
|---|---|---|
| `X-API-Version` | 是 | API 版本（当前 "1"） |
| `X-Client-Name` | 否 | 设备名 |
| `X-Auth` | 否 | md5(authkey.timeKey) |
| `X-Content-Type` | 否 | POST 时指定内容类型（text/file/media） |

### GET /

获取剪贴板内容：

```json
// 文本
{ "type": "text", "data": "clipboard text" }

// 文件
{ "type": "file", "data": [{ "name": "file.txt", "content": "base64..." }] }
```

### POST /

设置剪贴板内容：

```json
// 文本
{ "data": "text to set" }

// 文件
{ "data": [{ "name": "file.txt", "base64": "base64..." }] }
```

## 模块结构

```
src/
├── main.rs        # 入口：加载配置、初始化日志、启动 HTTP 服务
├── config.rs      # 配置加载（对应 Go config.go）
├── app.rs         # 应用 + 开机自启注册表（对应 Go app.go + action/）
├── server.rs      # HTTP 路由 + 中间件 + handler（对应 Go server.go）
├── clipboard.rs   # Windows 剪贴板 Win32 API（对应 Go utils/clipboard.go）
├── file.rs        # 文件工具（对应 Go utils/file.go）
└── notify.rs      # 通知服务（对应 Go server.go 通知函数）
```

## 功能映射

| Go 源文件 | Rust 模块 | 说明 |
|---|---|---|
| `main.go` | `main.rs` | 入口：配置/日志/启动 |
| `app.go` | `app.rs` | 应用 + 临时路径 + 开机自启 |
| `config.go` | `config.rs` | Config 结构 + 加载/创建 |
| `server.go` | `server.rs` | HTTP 路由 + 中间件 + handler |
| `action/autorun.go` | `app.rs` | 注册表开机自启 |
| `action/exit.go` | — | 退出功能由 main loop 实现 |
| `utils/clipboard.go` | `clipboard.rs` | Win32 剪贴板 API（raw FFI） |
| `utils/file.go` | `file.rs` | 文件名序号 + 临时文件管理 |
| `utils/string.go` | — | RandStringBytes（未使用，已移除） |
| `utils/file_test.go` | — | 测试（待补充） |
