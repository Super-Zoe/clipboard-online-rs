//! clipboard-online-rs：入口。
//!
//! 1. 加载配置/日志
//! 2. 后台线程启动 HTTP 服务器
//! 3. 主线程：tao 事件循环（Windows 消息循环，托盘菜单事件依赖它）

#![windows_subsystem = "windows"]

mod app;
mod clipboard;
mod config;
mod file;
mod notify;
mod server;
mod tray;

use std::path::PathBuf;
use std::sync::Arc;

use tao::event::{Event, WindowEvent};
use tao::event_loop::ControlFlow;

use crate::app::App;
use crate::config::Config;
use crate::server::AppState;

fn main() -> anyhow::Result<()> {
    // 1. 加载配置
    let exec_path = std::env::current_exe()?
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."));
    let config = config::load_config(&exec_path)?;

    // 2. 初始化日志
    init_logging(config.log_level, &exec_path)?;

    tracing::info!("clipboard-online-rs starting on port {}", config.port);

    // 3. 创建临时目录
    let temp_path = exec_path.join(&config.temp_dir);
    file::create_directory(&temp_path)?;

    // 4. 创建应用
    let _app = App::new(config.clone(), exec_path.clone());

    // 5. 绑定端口（同步绑定，避免额外创建 tokio runtime）
    let addr = format!("0.0.0.0:{}", config.port);
    let listener = match std::net::TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            show_error_box(&format!(
                "端口 {} 已被占用（可能已有一个实例在运行）。\n请先关闭旧实例，或修改 config.json 中的 port。",
                config.port
            ));
            std::process::exit(1);
        }
        Err(e) => {
            show_error_box(&format!("无法绑定端口 {} — {}", config.port, e));
            std::process::exit(1);
        }
    };
    tracing::info!("HTTP server listening on http://{addr}");

    // 6. 启动 HTTP 服务器（后台线程 + tokio）
    let http_config = config.clone();
    let http_exec_path = exec_path.clone();
    std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
        rt.block_on(async move {
            let state = Arc::new(AppState {
                config: Arc::new(http_config),
                exec_path: http_exec_path,
            });
            let app_router = server::build_app(state);
            // 将 std TcpListener 转为 tokio TcpListener（零成本，兼容 std listener）
            let tokio_listener = tokio::net::TcpListener::from_std(listener).expect("from_std");
            axum::serve(tokio_listener, app_router.into_make_service())
                .await
                .expect("HTTP server error");
        });
    });

    // 7. 创建系统托盘
    let app_tray = tray::AppTray::new(&exec_path, &config.port)?;

    // 8. tao 事件循环（Windows 消息循环）
    //    每帧轮询 MenuEvent 通道（tray-icon 官方推荐集成模式：
    //    set_event_handler 与 receiver 通道互斥，且 handler 依赖消息循环派发，
    //    tao 循环中不派发，故轮询通道）
    tracing::info!("app running with tray icon");
    let event_loop = tao::event_loop::EventLoop::new();
    event_loop.run(move |event, _, control_flow| {
        // 轮询托盘菜单事件（右键菜单「开机启动」「退出」）
        while let Ok(menu_event) = tray_icon::menu::MenuEvent::receiver().try_recv() {
            app_tray.handle_menu_event(&menu_event);
        }
        match event {
            Event::WindowEvent {
                event: WindowEvent::CloseRequested,
                ..
            } => *control_flow = ControlFlow::Exit,
            Event::WindowEvent {
                event: WindowEvent::Destroyed,
                ..
            } => *control_flow = ControlFlow::Exit,
            _ => {}
        }
    });

    Ok(())
}

/// 初始化日志。
fn init_logging(level: crate::config::LogLevel, exec_path: &PathBuf) -> anyhow::Result<()> {
    use tracing_subscriber::filter::LevelFilter;
    use tracing_subscriber::fmt;

    let level_filter = match level {
        crate::config::LogLevel::Panic
        | crate::config::LogLevel::Fatal
        | crate::config::LogLevel::Error => LevelFilter::ERROR,
        crate::config::LogLevel::Warn => LevelFilter::WARN,
        crate::config::LogLevel::Info => LevelFilter::INFO,
        crate::config::LogLevel::Debug => LevelFilter::DEBUG,
        crate::config::LogLevel::Trace => LevelFilter::TRACE,
    };

    let log_path = exec_path.join(config::LOG_FILE);
    let file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&log_path)
        .map_err(|e| anyhow::anyhow!("failed to open log file: {e}"))?;

    fmt()
        .with_max_level(level_filter)
        .with_writer(std::sync::Mutex::new(file))
        .init();
    Ok(())
}

/// Windows 弹窗提示。
fn show_error_box(message: &str) {
    #[link(name = "user32")]
    extern "system" {
        fn MessageBoxW(
            hWnd: *const std::ffi::c_void,
            text: *const u16,
            caption: *const u16,
            typ: u32,
        ) -> i32;
    }
    let text: Vec<u16> = message.encode_utf16().chain(std::iter::once(0)).collect();
    let caption: Vec<u16> = "clipboard-online-rs".encode_utf16().chain(std::iter::once(0)).collect();
    const MB_ICONERROR: u32 = 0x0000_0010;
    const MB_OK: u32 = 0x0000_0000;
    unsafe {
        MessageBoxW(
            std::ptr::null(),
            text.as_ptr(),
            caption.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}
