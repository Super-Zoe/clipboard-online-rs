//! 应用程序（对应 Go app.go + action/autorun.go + action/exit.go）。

use std::path::PathBuf;

use anyhow::Result;

use crate::config::Config;

/// 应用程序状态。
pub struct App {
    pub config: Config,
    pub exec_path: PathBuf,
}

impl App {
    pub fn new(config: Config, exec_path: PathBuf) -> Self {
        Self { config, exec_path }
    }
}

// ---------- 开机自启（注册表） ----------

const REG_KEY: &str = "ClipboardOnline";

/// 查询是否已设置开机自启。
pub fn query_autorun() -> Result<bool> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy().to_string();
    // HKEY_CURRENT_USER = 0x80000001
    let key = winreg::RegKey::predef(0x80000001u32 as isize);
    let run_key = key.open_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run")?;
    match run_key.get_value::<String, _>(REG_KEY) {
        Ok(val) => Ok(val == exe_str),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(anyhow::anyhow!("failed to query registry: {e}")),
    }
}

/// 启用开机自启。
pub fn enable_autorun() -> Result<()> {
    let exe = std::env::current_exe()?;
    let exe_str = exe.to_string_lossy().to_string();
    let key = winreg::RegKey::predef(0x80000001u32 as isize);
    let (run_key, _) = key.create_subkey("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run")?;
    run_key.set_value(REG_KEY, &exe_str)?;
    Ok(())
}

/// 禁用开机自启。
pub fn disable_autorun() -> Result<()> {
    use winreg::enums::{KEY_READ, KEY_WRITE};
    let key = winreg::RegKey::predef(0x80000001u32 as isize);
    // open_subkey 默认只读，删除值需要写权限（否则 os error 5 拒绝访问）
    let run_key = key.open_subkey_with_flags(
        "SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\Run",
        KEY_READ | KEY_WRITE,
    )?;
    run_key.delete_value(REG_KEY)?;
    Ok(())
}
