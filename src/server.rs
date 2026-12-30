//! HTTP 服务器（对应 Go server.go）。
//!
//! 路由：
//! - GET `/`   获取 Windows 剪贴板（text / file）
//! - POST `/` 设置 Windows 剪贴板（text / file / media）
//!
//! 中间件：
//! - clientName：从 X-Client-Name 提取设备名
//! - apiVersionChecker：X-API-Version 必须匹配
//! - auth：md5(authkey.timeKey) 验证
//! - logger：请求日志

use std::sync::Arc;

use axum::{
    extract::{Request, State},
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use base64::Engine;
use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};
use tower_http::trace::TraceLayer;

use crate::clipboard;
use crate::config::Config;
use crate::notify;

const API_VERSION: &str = "1";

/// 应用共享状态。
pub struct AppState {
    pub config: Arc<Config>,
    pub exec_path: std::path::PathBuf,
}

impl AppState {
    /// 获取临时文件路径（对应 Go GetTempFilePath）。
    pub fn get_temp_path(&self, filename: &str) -> std::path::PathBuf {
        let temp_dir = &self.config.temp_dir;
        let temp_path = std::path::Path::new(temp_dir);
        if !temp_path.is_absolute() {
            self.exec_path.join(temp_dir).join(filename)
        } else {
            temp_path.join(filename)
        }
    }
}

/// 构建路由。
pub fn build_app(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/", get(get_handler).post(set_handler))
        .fallback(not_found_handler)
        .layer(TraceLayer::new_for_http())
        .layer(middleware::from_fn_with_state(state.clone(), api_version_middleware))
        .layer(middleware::from_fn_with_state(state.clone(), auth_middleware))
        .with_state(state)
}

/// API 版本检查中间件。
async fn api_version_middleware(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    request: Request,
    next: middleware::Next,
) -> Response {
    if !check_api_version(&headers) {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({
                "error": "接口版本不匹配，请升级您的捷径"
            })),
        )
            .into_response();
    }
    next.run(request).await
}

/// 认证中间件。
async fn auth_middleware(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    request: Request,
    next: middleware::Next,
) -> Response {
    if !check_auth(&state, &headers) {
        return (
            StatusCode::FORBIDDEN,
            Json(serde_json::json!({
                "error": "操作被拒绝：Authkey 验证失败"
            })),
        )
            .into_response();
    }
    next.run(request).await
}

// ---------- 请求/响应 DTO ----------

/// GET 响应：文本。
#[derive(Serialize)]
struct TextResponse {
    #[serde(rename = "type")]
    typ: String,
    data: String,
}

/// GET 响应：文件。
#[derive(Serialize)]
struct FileResponse {
    #[serde(rename = "type")]
    typ: String,
    data: Vec<ResponseFile>,
}

/// GET 响应文件项。
#[derive(Serialize)]
struct ResponseFile {
    name: String,
    content: String,
}

/// POST 请求：文本。
#[derive(Deserialize)]
struct TextBody {
    data: String,
}

/// POST 请求：文件。
#[derive(Deserialize)]
struct FileBody {
    #[serde(default)]
    data: Vec<RequestFile>,
}

/// POST 请求文件项。
#[derive(Deserialize)]
struct RequestFile {
    name: String,
    #[serde(default)]
    base64: String,
}

// ---------- GET handler ----------

async fn get_handler(State(state): State<Arc<AppState>>) -> Response {
    let content_type = match clipboard::content_type() {
        Ok(t) => t,
        Err(e) => {
            tracing::info!("failed to get content type of clipboard: {e}");
            return StatusCode::BAD_REQUEST.into_response();
        }
    };

    match content_type {
        clipboard::ContentType::Text => {
            match clipboard::get_text() {
                Ok(text) => {
                    tracing::info!("get clipboard text");
                    let body = TextResponse {
                        typ: "text".into(),
                        data: text.clone(),
                    };
                    let resp = Json(body).into_response();
                    // 复制通知
                    if state.config.notify.copy {
                        notify::send_copy_notification(&state, &text);
                    }
                    resp
                }
                Err(e) => {
                    tracing::warn!("failed to get clipboard: {e}");
                    StatusCode::BAD_REQUEST.into_response()
                }
            }
        }
        clipboard::ContentType::Bitmap => {
            let bmp_bytes = match clipboard::get_bitmap_bytes() {
                Ok(b) => b,
                Err(e) => {
                    tracing::warn!("failed to get bmp bytes from clipboard: {e}");
                    return StatusCode::BAD_REQUEST.into_response();
                }
            };
            // BMP → PNG
            let png_bytes = match image::load_from_memory(&bmp_bytes) {
                Ok(img) => {
                    let mut buf = std::io::Cursor::new(Vec::new());
                    match img.write_to(&mut buf, image::ImageFormat::Png) {
                        Ok(_) => buf.into_inner(),
                        Err(e) => {
                            tracing::warn!("failed to encode bmp as png: {e}");
                            return (StatusCode::BAD_REQUEST, Json(serde_json::json!({
                                "error": "无法获取剪切板内容"
                            }))).into_response();
                        }
                    }
                }
                Err(e) => {
                    tracing::warn!("failed to decode bmp: {e}");
                    return (StatusCode::BAD_REQUEST, Json(serde_json::json!({
                        "error": "无法获取剪切板内容"
                    }))).into_response();
                }
            };
            let b64 = base64::engine::general_purpose::STANDARD.encode(&png_bytes);
            let files = vec![ResponseFile {
                name: "clipboard.png".into(),
                content: b64,
            }];
            let body = FileResponse {
                typ: "file".into(),
                data: files,
            };
            let resp = Json(body).into_response();
            if state.config.notify.copy {
                notify::send_copy_notification(&state, "[图片媒体] 被复制");
            }
            resp
        }
        clipboard::ContentType::File => {
            let filenames = match clipboard::get_files() {
                Ok(f) => f,
                Err(e) => {
                    tracing::warn!("failed to get path of files from clipboard: {e}");
                    return StatusCode::BAD_REQUEST.into_response();
                }
            };
            let mut files = Vec::new();
            for path in &filenames {
                match std::fs::read(path) {
                    Ok(bytes) => {
                        let b64 = base64::engine::general_purpose::STANDARD.encode(&bytes);
                        let name = std::path::Path::new(path)
                            .file_name()
                            .map(|s| s.to_string_lossy().into_owned())
                            .unwrap_or_default();
                        files.push(ResponseFile { name, content: b64 });
                    }
                    Err(e) => {
                        tracing::warn!("read base64 from file {} failed: {e}", path);
                    }
                }
            }
            tracing::info!("get clipboard files");
            let body = FileResponse {
                typ: "file".into(),
                data: files,
            };
            let resp = Json(body).into_response();
            if state.config.notify.copy {
                notify::send_copy_notification(&state, "[文件] 被复制");
            }
            resp
        }
        clipboard::ContentType::Unknown => {
            (StatusCode::BAD_REQUEST, Json(serde_json::json!({
                "error": "无法识别剪切板内容"
            }))).into_response()
        }
    }
}

// ---------- POST handler ----------

async fn set_handler(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    // 非保留历史时清理临时文件
    if !state.config.reserve_history {
        clean_temp_files(&state);
    }

    let content_type = get_header(&headers, "x-content-type").unwrap_or_default();
    if content_type == "text" {
        return set_text_handler(&state, body).await;
    }
    set_file_handler(&state, headers, body).await
}

async fn set_text_handler(state: &Arc<AppState>, body: axum::body::Bytes) -> Response {
    let text_body: TextBody = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("failed to bind text body: {e}");
            return StatusCode::BAD_REQUEST.into_response();
        }
    };

    if let Err(e) = clipboard::set_text(&text_body.data) {
        tracing::warn!("failed to set clipboard: {e}");
        return StatusCode::BAD_REQUEST.into_response();
    }

    let notify = if text_body.data.is_empty() {
        "粘贴内容为空".into()
    } else {
        text_body.data.clone()
    };
    if state.config.notify.paste {
        notify::send_paste_notification(state, &notify);
    }
    tracing::info!("set clipboard text");
    StatusCode::OK.into_response()
}

async fn set_file_handler(
    state: &Arc<AppState>,
    headers: HeaderMap,
    body: axum::body::Bytes,
) -> Response {
    let content_type = get_header(&headers, "x-content-type").unwrap_or_default();
    let file_body: FileBody = match serde_json::from_slice(&body) {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!("failed to bind file body: {e}");
            return StatusCode::BAD_REQUEST.into_response();
        }
    };

    let mut paths = Vec::new();
    for file in &file_body.data {
        // 跳过 "-" 占位
        if file.name == "-" && file.base64 == "-" {
            continue;
        }
        let path = crate::file::latest_filename(&state.get_temp_path(&file.name));
        let bytes = match base64::engine::general_purpose::STANDARD.decode(&file.base64) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("failed to read file bytes {}: {e}", file.name);
                continue;
            }
        };
        if let Err(e) = std::fs::write(&path, &bytes) {
            tracing::warn!("failed to create file {}: {e}", path.display());
            continue;
        }
        paths.push(path.to_string_lossy().into_owned());
    }

    if state.config.reserve_history {
        // 清空 _filename.txt
        let _ = std::fs::write(state.get_temp_path("_filename.txt"), "");
    } else {
        // 写入路径列表
        let content = paths.join("\n");
        let _ = std::fs::write(state.get_temp_path("_filename.txt"), content);
    }

    if let Err(e) = clipboard::set_files(&paths) {
        tracing::warn!("failed to set clipboard: {e}");
        return StatusCode::BAD_REQUEST.into_response();
    }

    let notify = if content_type == "media" {
        "[图片媒体] 已复制到剪贴板".to_string()
    } else {
        "[文件] 已复制到剪贴板".to_string()
    };
    if state.config.notify.paste {
        notify::send_paste_notification(state, &notify);
    }
    tracing::info!("set clipboard file");
    StatusCode::OK.into_response()
}

// ---------- 中间件辅助 ----------

fn get_header(headers: &HeaderMap, name: &str) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

async fn not_found_handler() -> Response {
    tracing::info!("404 not found");
    StatusCode::NOT_FOUND.into_response()
}

/// 清理临时文件（读取 _filename.txt 中记录的路径并删除）。
fn clean_temp_files(state: &Arc<AppState>) {
    let path = state.get_temp_path("_filename.txt");
    if crate::file::is_exist_file(&path) {
        if let Ok(content) = std::fs::read_to_string(&path) {
            for del_path in content.lines() {
                if let Err(e) = std::fs::remove_file(del_path) {
                    tracing::warn!("failed to delete {del_path}: {e}");
                }
            }
        }
    }
}

/// 验证 auth（md5(authkey.timeKey)）。
pub fn check_auth(state: &AppState, headers: &HeaderMap) -> bool {
    if state.config.authkey.is_empty() {
        return true;
    }
    let req_auth = match get_header(headers, "x-auth") {
        Some(a) => a,
        None => return false,
    };
    let timestamp = chrono::Utc::now().timestamp();
    let time_key = timestamp / state.config.authkey_expired_timeout.max(1);
    let auth_code_raw = format!("{}.{}", state.config.authkey, time_key);
    let mut hasher = Md5::new();
    hasher.update(auth_code_raw.as_bytes());
    let auth_code = hex::encode(hasher.finalize());
    auth_code == req_auth
}

/// 验证 API 版本。
pub fn check_api_version(headers: &HeaderMap) -> bool {
    get_header(headers, "x-api-version").as_deref() == Some(API_VERSION)
}
