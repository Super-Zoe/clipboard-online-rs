//! clipboard-online-rs：入口。
//!
//! 对应 Go main.go：
//! 1. 加载配置/日志
//! 2. 后台线程启动 HTTP 服务器
//! 3. 主线程：系统托盘图标 + 事件循环

mod app;
mod clipboard;
mod config;
mod file;
mod notify;
mod server;
mod tray;

use std::path::PathBuf;
use std::sync::Arc;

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

    // 5. 绑定端口（主线程，冲突时给出清晰提示而非 panic）
    let addr = format!("0.0.0.0:{}", config.port);
    // 用临时 tokio runtime 完成异步绑定
    let bind_rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
    let listener = match bind_rt.block_on(tokio::net::TcpListener::bind(&addr)) {
       Ok(l) => l,
        Err(e) if e.kind() == std::io::ErrorKind::AddrInUse => {
            eprintln!("错误: 端口 {} 已被占用（可能已有一个实例在运行）。", config.port);
            eprintln!("请先关闭旧实例，或修改 config.json 中的 port。");
            std::process::exit(1);
        }
        Err(e) => {
            eprintln!("错误: 无法绑定端口 {} — {}", config.port, e);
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
            axum::serve(listener, app_router.into_make_service())
                .await
                .expect("HTTP server error");
        });
    });

    // 6. 创建系统托盘
    let app_tray = tray::AppTray::new(&exec_path, &config.port)?;

    // 7. 阻塞主线程（保持托盘运行，对应 Go walk.MainWindow.Run()）
    tracing::info!("app running with tray icon, close via tray menu");
    loop {
        std::thread::park();
        // Ctrl+C 或托盘"退出"菜单触发 exit
    }
}

/// 初始化日志（对应 Go init 中的日志配置）。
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
