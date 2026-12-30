//! 配置加载与默认值（对应 Go config.go）。
//!
//! 运行时在 exe 同目录创建/读取 `config.json`。

use std::path::Path;

use serde::{Deserialize, Serialize};

pub const CONFIG_FILE: &str = "config.json";
pub const LOG_FILE: &str = "log.txt";

/// 日志级别（对应 logrus.Level）。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LogLevel {
    Panic,
    Fatal,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Default for LogLevel {
    fn default() -> Self {
        LogLevel::Warn
    }
}

impl LogLevel {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Fatal => "fatal",
            Self::Error => "error",
            Self::Warn => "warning",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }
}

/// 通知配置。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NotifyConfig {
    #[serde(default)]
    pub copy: bool,
    #[serde(default)]
    pub paste: bool,
}

impl Default for NotifyConfig {
    fn default() -> Self {
        Self { copy: false, paste: false }
    }
}

/// 应用配置（对应 Go Config 结构体）。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Config {
    #[serde(default = "default_port")]
    pub port: String,
    #[serde(default)]
    pub authkey: String,
    #[serde(default = "default_timeout")]
    pub authkey_expired_timeout: i64,
    #[serde(default)]
    pub log_level: LogLevel,
    #[serde(default = "default_temp_dir")]
    pub temp_dir: String,
    #[serde(default)]
    pub reserve_history: bool,
    #[serde(default)]
    pub notify: NotifyConfig,
}

fn default_port() -> String {
    "8086".into()
}
fn default_timeout() -> i64 {
    30
}
fn default_temp_dir() -> String {
    "./temp".into()
}

impl Default for Config {
    fn default() -> Self {
        Self {
            port: default_port(),
            authkey: String::new(),
            authkey_expired_timeout: default_timeout(),
            log_level: LogLevel::Warn,
            temp_dir: default_temp_dir(),
            reserve_history: false,
            notify: NotifyConfig::default(),
        }
    }
}

/// 加载配置：文件存在则读取，否则创建默认配置文件。
pub fn load_config(exec_path: &Path) -> anyhow::Result<Config> {
    let config_path = exec_path.join(CONFIG_FILE);
    if config_path.exists() {
        let text = std::fs::read_to_string(&config_path)?;
        let mut cfg: Config = serde_json::from_str(&text)?;
        if cfg.temp_dir.is_empty() {
            cfg.temp_dir = default_temp_dir();
        }
        Ok(cfg)
    } else {
        let cfg = Config::default();
        create_config_file(&config_path, &cfg)?;
        Ok(cfg)
    }
}

/// 创建默认配置文件（2 空格缩进，与 Go 一致）。
pub fn create_config_file(path: &Path, cfg: &Config) -> anyhow::Result<()> {
    let json = serde_json::to_string_pretty(cfg)?;
    std::fs::write(path, json)?;
    Ok(())
}
