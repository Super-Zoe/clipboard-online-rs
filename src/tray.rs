//! 系统托盘（对应 Go lxn/walk NotifyIcon + 菜单）。
//!
//! - 托盘图标
//! - 右键菜单：开机启动、退出（muda 0.15 MenuItem 不支持勾选态，点击切换）
//! - 通知（记录日志）

use anyhow::Result;
use tray_icon::{menu::Menu, menu::MenuItem, Icon, TrayIconBuilder, TrayIconEvent};

use crate::app;

pub struct AppTray {
    tray: tray_icon::TrayIcon,
}

impl AppTray {
    pub fn new(exec_path: &std::path::Path, port: &str) -> Result<Self> {
        // 加载图标（32x32）
        let icon = Icon::from_path(exec_path.join("app.ico"), Some((32, 32)))
            .or_else(|_| Icon::from_path("app.ico", Some((32, 32))))
            .map_err(|e| anyhow::anyhow!("failed to load icon: {e}"))?;

        // 菜单（对应 Go autorun/exit actions）
        // muda 0.15 MenuItem 不支持 checked 状态，用文本项点击切换
        let autorun_state = app::query_autorun().unwrap_or(false);
        let autorun_text = if autorun_state { "开机启动（已开启）" } else { "开机启动（未开启）" };
        let autorun_item = MenuItem::new(autorun_text, true, None);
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
        // tray-icon 0.19 通过全局 MenuEvent handler 分发
        // 注意：muda MenuItem 含 Rc（非 Send），不能在 handler 闭包中捕获，
        // 因此菜单项文本不随状态更新，点击仅切换注册表状态。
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
