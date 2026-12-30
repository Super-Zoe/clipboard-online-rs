//! 系统托盘（对应 Go lxn/walk NotifyIcon + 菜单）。
//!
//! - 托盘图标：内嵌 exe → app.ico 文件 → 内存默认图标
//! - 右键菜单：「开机启动」（可勾选）、「退出」
//! - 菜单事件由 main.rs 的 tao 事件循环轮询 MenuEvent::receiver() 处理
//!   （set_event_handler 与 receiver 通道互斥，且 handler 依赖消息循环派发，
//!    tao 循环中不派发，故采用轮询模式）

use anyhow::Result;
use tray_icon::menu::Menu;
use tray_icon::menu::CheckMenuItem;
use tray_icon::menu::MenuItem;
use tray_icon::menu::MenuId;
use tray_icon::{Icon, TrayIconBuilder};

use crate::app;

/// 编译期内嵌的 app.ico（随 exe 走）
const ICO_BYTES: &[u8] = include_bytes!("../app.ico");

pub struct AppTray {
    // 必须保持 TrayIcon 存活：drop 时会从任务栏移除图标
    _tray: tray_icon::TrayIcon,
    autorun_item_id: MenuId,
    exit_item_id: MenuId,
}

/// 加载托盘图标：内嵌 → 文件 → 内存默认（永不失败）
fn load_icon() -> Icon {
    // 1. 内嵌图标释放到临时目录并加载（exe 自包含）
    //    仅在文件不存在时写入，避免每次启动都写磁盘
    let temp_icon = std::env::temp_dir().join("clipboard-online-rs-icon.ico");
    if !temp_icon.exists() {
        let _ = std::fs::write(&temp_icon, ICO_BYTES);
    }
    if let Ok(icon) = Icon::from_path(&temp_icon, Some((32, 32))) {
        return icon;
    }
    // 2. exe 同目录 app.ico（用户自定义覆盖）
    if let Ok(exec_path) = std::env::current_exe() {
        if let Some(dir) = exec_path.parent() {
            if let Ok(icon) = Icon::from_path(dir.join("app.ico"), Some((32, 32))) {
                return icon;
            }
        }
    }
    // 3. 内存生成默认图标（32x32 蓝色方块，兜底）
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
        let is_autorun = app::query_autorun().unwrap_or(false);
        let autorun_item = CheckMenuItem::new("开机启动", true, is_autorun, None);
        let exit_item = MenuItem::new("退出", true, None);
        let menu = Menu::new();
        menu.append(&autorun_item)?;
        menu.append(&exit_item)?;

        // 创建托盘（存入 struct 保持存活，drop 会从任务栏移除图标）
        let tray = TrayIconBuilder::new()
            .with_icon(icon)
            .with_menu(Box::new(menu))
            .with_tooltip(&format!("clipboard-online-rs :{port}"))
            .with_menu_on_left_click(false)
            .build()?;

        Ok(Self {
            _tray: tray,
            autorun_item_id: autorun_item.id().clone(),
            exit_item_id: exit_item.id().clone(),
        })
    }

    /// 处理菜单事件（由 main.rs 的 tao 事件循环轮询调用）。
    pub fn handle_menu_event(&self, event: &tray_icon::menu::MenuEvent) {
        if event.id() == &self.exit_item_id {
            // 「退出」：关闭应用（对应 Go exitHandler）
            std::process::exit(0);
        } else if event.id() == &self.autorun_item_id {
            // 「开机启动」：切换注册表（对应 Go AutoRunAction）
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
    }
}
