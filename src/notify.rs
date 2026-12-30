//! 通知服务（对应 Go server.go 的 sendCopyNotification / sendPasteNotification）。
//!
//! Rust 版用日志记录通知（Windows 托盘通知需 GUI 线程，由调用方处理）。

use crate::server::AppState;

/// 发送复制通知。
pub fn send_copy_notification(_state: &AppState, notify: &str) {
    tracing::info!("[复制通知] {}", notify);
}

/// 发送粘贴通知。
pub fn send_paste_notification(_state: &AppState, notify: &str) {
    tracing::info!("[粘贴通知] {}", notify);
}
