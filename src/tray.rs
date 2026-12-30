//! 系统托盘（对应 Go lxn/walk NotifyIcon + 菜单）。
//!
//! - 托盘图标：优先 app.ico 文件，失败时用内存生成的默认图标（exe 自包含）
//! - 右键菜单：开机启动、退出
//! - 通知（记录日志）

use anyhow::Result;
use tray_icon::{menu::Menu, menu::MenuItem, Icon, TrayIconBuilder, TrayIconEvent};

use crate::app;

pub struct AppTray {
    tray: tray_icon::TrayIcon,
}

/// 加载托盘图标：app.ico → 内存生成默认图标（永不失败，exe 自包含）
fn load_icon(exec_path: &std::path::Path) -> Icon {
    // 1. exe 同目录 app.ico
    if let Ok(icon) = Icon::from_path(exec_path.join("app.ico"), Some((32, 32))) {
        return icon;
    }
    // 2. 当前目录 app.ico
    if let Ok(icon) = Icon::from_path("app.ico", Some((32, 32))) {
        return icon;
    }
    // 3. 内存生成默认图标（32x32 蓝色方块，exe 自包含无需外部文件）
    tracing::warn!("app.ico not found, using generated default icon");
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            // 蓝色渐变方块
            rgba[i] = 30;      // R
            rgba[i + 1] = 120;  // G
            rgba[i + 2] = 220;  // B
            rgba[i + 3] = 255;  // A
        }
    }
    Icon::from_rgba(rgba, size, size).expect("failed to create default icon")
}

impl AppTray {
    pub fn new(exec_path: &std::path::Path, port: &str) -> Result<Self> {
        let icon = load_icon(exec_path);

        // 菜单（对应 Go autorun/exit actions）
        let autorun_item = MenuItem::new("开机启动", true, None);
        let exit_item = MenuItem::new("退出", false, None);
        let menu = Menu::new();
        menu.append(&autorun_item)?;
        menu.append(&exit_item)?;

        // 创建托盘
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_tooltip(&format!("clipboard-online-rs :{port}"))
            .with_menu_on_left_click(true)
            .build()?;

        // 菜单事件（对应 Go action.Triggered）
        let autorun_item_id = autorun_item.id().clone();
        let exit_item_id = exit_item.id().clone();
        tray_icon::menu::MenuEvent::set_event_handler(Some(move |event: tray_icon::menu::MenuEvent| {
            if event.id() == &exit_item_id {
                std::process::exit(0);
            } else if event.id() == &autorun_item_id {
                // 切换开机启动
                if app::query_autorun().unwrap_or(false) {
                    if let Err(e) = app::disable_autorun() {
                        tracing::warn!("failed to disable autorun: {e}");
                    }
                } else {
                    if let Err(e) = app::enable_autorun() {
                        tracing::warn!("failed to enable autorun: {e}");
                    }
                }
            }
        }));

        Ok(Self { tray })
    }

    /// 显示通知（对应 Go NotifyIcon.ShowInfo）。
    pub fn show_notification(&self, title: &str, message: &str) {
        tracing::info!("[{title}] {message}");
    }
}
