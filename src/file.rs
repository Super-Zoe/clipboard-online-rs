//! 文件工具（对应 Go utils/file.go）。
//!
//! - IsExistFile：文件是否存在
//! - CreateDirectory：创建目录
//! - AppendOrderToFilename：文件名加序号（bar.png → bar(1).png → bar(2).png）
//! - LatestFilename：递归找到最新序号文件名

use std::path::{Path, PathBuf};

/// 文件是否存在。
pub fn is_exist_file(path: &Path) -> bool {
    path.exists()
}

/// 创建目录（不存在时创建）。
pub fn create_directory(path: &Path) -> anyhow::Result<()> {
    if !path.exists() {
        std::fs::create_dir_all(path)?;
    }
    Ok(())
}

/// 给文件名加序号：`bar.png` → `bar(1).png`，`bar(1).png` → `bar(2).png`。
pub fn append_order_to_filename(path: &Path) -> PathBuf {
    let dir = path.parent().unwrap_or(Path::new("."));
    let basename = path
        .file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let stem = Path::new(&basename)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let ext = path.extension().map(|s| s.to_string_lossy().into_owned());

    // 匹配 `name(N)` 格式
    if let Some(stem_str) = stem.strip_suffix(')') {
        if let Some(open) = stem_str.rfind('(') {
            let name_part = &stem_str[..open];
            let order_str = &stem_str[open + 1..];
            if let Ok(order) = order_str.parse::<u32>() {
                if let Some(ext_str) = &ext {
                    let new_name = format!("{}({}){}", name_part, order + 1, ext_str);
                    return dir.join(new_name);
                }
            }
        }
    }

    // 无序号：追加 (1)
    let new_name = match &ext {
        Some(e) => format!("{}(1).{}", stem, e),
        None => format!("{}(1)", stem),
    };
    dir.join(new_name)
}

/// 递归找到最新序号的文件名。
/// 若 `path` 已存在，返回 `LatestFilename(append_order_to_filename(path))`；
/// 否则返回 `path`。
pub fn latest_filename(path: &Path) -> PathBuf {
    if is_exist_file(path) {
        let next = append_order_to_filename(path);
        latest_filename(&next)
    } else {
        path.to_path_buf()
    }
}
