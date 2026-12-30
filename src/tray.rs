//! 系统托盘（对应 Go lxn/walk NotifyIcon + 菜单）。
//!
//! - 托盘图标：exe 编译期内嵌（include_bytes!）→ 释放到临时目录加载 → 内存默认图标
//! - 右键菜单：「开机启动」（可勾选）、「退出」

use anyhow::Result;
use tray_icon::{menu::Menu, menu::CheckMenuItem, menu::MenuItem, Icon, TrayIconBuilder, TrayIconEvent};

use crate::app;

/// 编译期内嵌的 app.ico（随 exe 走，无需外部文件）
const ICO_BYTES: &[u8] = include_bytes!("../app.ico");

pub struct AppTray {
    tray: tray_icon::TrayIcon,
}

/// 加载托盘图标：内嵌资源释放 → exe 同目录文件 → 内存默认图标（永不失败）
fn load_icon() -> Icon {
    // 1. 内嵌图标释放到临时目录并加载（exe 自包含）
    let temp_icon = std::env::temp_dir().join("clipboard-online-rs-icon.ico");
    if std::fs::write(&temp_icon, ICO_BYTES).is_ok() {
        if let Ok(icon) = Icon::from_path(&temp_icon, Some((32, 32))) {
            return icon;
        }
    }
    // 2. exe 同目录 app.ico（用户自定义覆盖）
    if let Ok(exec_path) = std::env::current_exe() {
        if let Some(dir) = exec_path.parent() {
            if let Ok(icon) = Icon::from_path(dir.join("app.ico"), Some((32, 32))) {
                return icon;
            }
        }
    }
    // 3. 内存生成默认图标（32x32 蓝色方块，最终兜底）
    tracing::warn!("icon load failed, using generated default icon");
    let size = 32u32;
    let mut rgba = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let i = ((y * size + x) * 4) as usize;
            rgba[i] = 30;
            rgba[i + 1] = 120;
            rgba[i + 2] = 220;
            rgba[i + 3] = 255;
        }
    }
    Icon::from_rgba(rgba, size, size).expect("failed to create default icon")
}

impl AppTray {
    pub fn new(_exec_path: &std::path::Path, port: &str) -> Result<Self> {
        let icon = load_icon();

        // 菜单（对应 Go autorun/exit actions）
        // 「开机启动」为可勾选项（对应 Go action.SetCheckable(true) + SetChecked）
        let is_autorun = app::query_autorun().unwrap_or(false);
        let autorun_item = CheckMenuItem::new("开机启动", true, is_autorun, None);
        let exit_item = MenuItem::new("退出", false, None);
        let menu = Menu::new();
        menu.append(&autorun_item)?;
        menu.append(&exit_item)?;

        // 创建托盘
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_tooltip(&format!("clipboard-online-rs :{port}"))
            .with_menu_on_left_click(false)
            .build()?;

        // 菜单事件（对应 Go action.Triggered）
        // muda 菜单项含 Rc（非 Send），回调中无法直接 set_checked；
        // 点击后切换注册表状态，勾选标记在下次启动时按注册表状态刷新。
        let autorun_item_id = autorun_item.id().clone();
        let exit_item_id = exit_item.id().clone();
        tray_icon::menu::MenuEvent::set_event_handler(Some(move |event: tray_icon::menu::MenuEvent| {
            if event.id() == &exit_item_id {
                std::process::exit(0);
            } else if event.id() == &autorun_item_id {
                // 切换开机启动（注册表）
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
