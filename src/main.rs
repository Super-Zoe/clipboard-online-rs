//! clipboard-online-rs：入口。
//!
//! 对应 Go main.go：
//! 1. 加载配置/日志
//! 2. 创建应用
//! 3. 启动 HTTP 服务器
//! 4. 阻塞主线程（保持运行）

mod app;
mod clipboard;
mod config;
mod file;
mod notify;
mod server;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::Arc;

use tokio::net::TcpListener;

use crate::app::App;
use crate::config::Config;
use crate::server::AppState;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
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

    // 5. 启动 HTTP 服务器
    let state = Arc::new(AppState {
        config: Arc::new(config.clone()),
        exec_path: exec_path.clone(),
    });

    let app_router = server::build_app(state.clone());

    let addr: SocketAddr = format!("0.0.0.0:{}", config.port)
        .parse()
        .map_err(|e| anyhow::anyhow!("invalid port: {e}"))?;

    let listener = TcpListener::bind(addr).await?;
    tracing::info!("HTTP server listening on http://{addr}");

    // 启动 HTTP 服务器（后台）
    tokio::spawn(async move {
        axum::serve(listener, app_router.into_make_service())
            .await
            .unwrap_or_else(|e| tracing::error!("HTTP server error: {e}"));
    });

    // 6. 阻塞主线程（保持运行，对应 Go walk.MainWindow.Run()）
    tracing::info!("app running, press Ctrl+C to exit");
    loop {
        std::thread::park();
        // 被 Ctrl+C 唤醒时退出
        break;
    }

    Ok(())
}

/// 初始化日志（对应 Go init 中的日志配置）。
fn init_logging(level: crate::config::LogLevel, exec_path: &PathBuf) -> anyhow::Result<()> {
    use tracing_subscriber::filter::LevelFilter;
    use tracing_subscriber::fmt;

    let level_filter = match level {
        crate::config::LogLevel::Panic | crate::config::LogLevel::Fatal | crate::config::LogLevel::Error => LevelFilter::ERROR,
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
