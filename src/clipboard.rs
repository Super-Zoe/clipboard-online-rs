//! Windows 剪贴板服务（对应 Go utils/clipboard.go）。
//!
//! 使用 raw FFI 直接调用 Win32 API，与 Go 代码的 win 包调用一一对应。

use std::os::raw::{c_int, c_void};
use std::ptr;

use anyhow::{bail, Result};

// Win32 常量
const CF_UNICODETEXT: u32 = 13;
const CF_HDROP: u32 = 15;
const CF_DIBV5: u32 = 17;
const GMEM_MOVEABLE: u32 = 0x0002;
const GHND: u32 = 0x0042;

#[link(name = "user32")]
extern "system" {
    fn OpenClipboard(hwnd: *mut c_void) -> c_int;
    fn CloseClipboard() -> c_int;
    fn EmptyClipboard() -> c_int;
    fn GetClipboardData(uFormat: u32) -> *mut c_void;
    fn SetClipboardData(uFormat: u32, hMem: *mut c_void) -> *mut c_void;
    fn IsClipboardFormatAvailable(uFormat: u32) -> c_int;
}

#[link(name = "kernel32")]
extern "system" {
    fn GlobalAlloc(uFlags: u32, dwBytes: u32) -> *mut c_void;
    fn GlobalLock(hMem: *mut c_void) -> *mut c_void;
    fn GlobalUnlock(hMem: *mut c_void) -> c_int;
    fn GlobalFree(hMem: *mut c_void) -> *mut c_void;
}

#[link(name = "shell32")]
extern "system" {
    fn DragQueryFileW(hDrop: *mut c_void, iFile: u32, lpszFile: *const u16, cch: u32) -> u32;
}

/// 剪贴板内容类型。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ContentType {
    Text,
    File,
    Bitmap,
    Unknown,
}

impl ContentType {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::File => "file",
            Self::Bitmap => "bitmap",
            Self::Unknown => "unknown",
        }
    }
}

/// 检测剪贴板当前内容类型。
pub fn content_type() -> Result<ContentType> {
    let formats = [CF_HDROP, CF_DIBV5, CF_UNICODETEXT];
    for &f in formats.iter() {
        if unsafe { IsClipboardFormatAvailable(f) } != 0 {
            return Ok(match f {
                CF_HDROP => ContentType::File,
                CF_DIBV5 => ContentType::Bitmap,
                CF_UNICODETEXT => ContentType::Text,
                _ => ContentType::Unknown,
            });
        }
    }
    bail!("get content type of clipboard failed");
}

/// 读取剪贴板文本。
pub fn get_text() -> Result<String> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            bail!("OpenClipboard failed");
        }
        let h_mem = GetClipboardData(CF_UNICODETEXT);
        if h_mem.is_null() {
            CloseClipboard();
            bail!("GetClipboardData failed");
        }
        let locked = GlobalLock(h_mem);
        if locked.is_null() {
            CloseClipboard();
            bail!("GlobalLock failed");
        }
        let text = read_utf16(locked as *const u8);
        GlobalUnlock(h_mem);
        CloseClipboard();
        Ok(text)
    }
}

/// 读取剪贴板文件列表（CF_HDROP）。
pub fn get_files() -> Result<Vec<String>> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            bail!("OpenClipboard failed");
        }
        let h_mem = GetClipboardData(CF_HDROP);
        if h_mem.is_null() {
            CloseClipboard();
            bail!("GetClipboardData failed");
        }
        let locked = GlobalLock(h_mem);
        if locked.is_null() {
            CloseClipboard();
            bail!("GlobalLock failed");
        }
        let count = DragQueryFileW(locked, u32::MAX, ptr::null(), 0);
        let mut files = Vec::with_capacity(count as usize);
        let mut buf = [0u16; 260];
        for i in 0..count {
            let len = DragQueryFileW(locked, i, buf.as_mut_ptr(), buf.len() as u32);
            if len > 0 {
                let s: String = buf[..(len as usize)]
                    .iter()
                    .map(|&c| char::from_u32(c as u32).unwrap_or('?'))
                    .collect();
                files.push(s);
            }
        }
        GlobalUnlock(h_mem);
        CloseClipboard();
        Ok(files)
    }
}

/// 读取剪贴板位图（CF_DIBV5），返回 BMP 字节。
pub fn get_bitmap_bytes() -> Result<Vec<u8>> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            bail!("OpenClipboard failed");
        }
        let h_mem = GetClipboardData(CF_DIBV5);
        if h_mem.is_null() {
            CloseClipboard();
            bail!("GetClipboardData failed");
        }
        let locked = GlobalLock(h_mem);
        if locked.is_null() {
            CloseClipboard();
            bail!("GlobalLock failed");
        }

        // 解析 BITMAPV5HEADER（前 4 字节是 biSize）
        let header_size = *(locked as *const u32);
        let width = *(locked.add(4) as *const i32);
        let height = *(locked.add(8) as *const i32);
        let planes = *(locked.add(12) as *const u16);
        let bit_count = *(locked.add(14) as *const u16);
        let compression = *(locked.add(16) as *const u32);
        let size_image = *(locked.add(20) as *const u32);

        // BiSizeImage 为 0 时（腾讯 TIM）需计算
        let bi_size_image = if bit_count == 32 && size_image == 0 {
            4 * (width.unsigned_abs() as u32) * (height.unsigned_abs() as u32)
        } else {
            size_image
        };

        // 拷贝 DIB 数据
        let data_len = (header_size + bi_size_image) as usize;
        let mut data = Vec::with_capacity(data_len);
        ptr::copy_nonoverlapping(locked as *const u8, data.as_mut_ptr(), data_len);
        data.set_len(data_len);

        // 修正 alpha 通道（与 Go 行为一致）
        if compression == 3 {
            // 检查 masks
            let red_mask = *(locked.add(40) as *const u32);
            let green_mask = *(locked.add(44) as *const u32);
            let blue_mask = *(locked.add(48) as *const u32);
            if red_mask == 0xff0000 && green_mask == 0xff00 && blue_mask == 0xff {
                let pixel_start = header_size as usize;
                let mut i = pixel_start + 3;
                while i < data.len() {
                    data[i] = 0xff;
                    i += 4;
                }
            }
        }

        // 构造 BMP 文件（14 字节文件头 + DIB）
        let file_size = 14 + header_size + bi_size_image;
        let mut bmp = Vec::with_capacity(file_size as usize);
        bmp.extend_from_slice(&[0x42, 0x4d]); // 'BM'
        bmp.extend_from_slice(&(file_size as u32).to_le_bytes());
        bmp.extend_from_slice(&[0u8; 4]); // reserved
        bmp.extend_from_slice(&(14u32 + header_size).to_le_bytes()); // offset
        bmp.extend_from_slice(&data);

        GlobalUnlock(h_mem);
        CloseClipboard();
        Ok(bmp)
    }
}

/// 设置剪贴板文本。
pub fn set_text(text: &str) -> Result<()> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            bail!("OpenClipboard failed");
        }
        EmptyClipboard();
        let utf16: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let size = (utf16.len() * 2) as u32;
        let h_mem = GlobalAlloc(GMEM_MOVEABLE, size);
        if h_mem.is_null() {
            CloseClipboard();
            bail!("GlobalAlloc failed");
        }
        let locked = GlobalLock(h_mem);
        if locked.is_null() {
            CloseClipboard();
            bail!("GlobalLock failed");
        }
        ptr::copy_nonoverlapping(utf16.as_ptr() as *const u8, locked as *mut u8, size as usize);
        GlobalUnlock(h_mem);

        if SetClipboardData(CF_UNICODETEXT, h_mem).is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            bail!("SetClipboardData failed");
        }
        CloseClipboard();
        Ok(())
    }
}

/// DROPFILES 结构。
#[repr(C)]
struct DropFiles {
    p_files: u32,
    pt_x: i32,
    pt_y: i32,
    f_nc: i32,
    f_wide: i32,
}

/// 设置剪贴板文件列表（CF_HDROP）。
pub fn set_files(paths: &[String]) -> Result<()> {
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            bail!("OpenClipboard failed");
        }
        EmptyClipboard();

        let mut utf16: Vec<u16> = Vec::new();
        for path in paths {
            for c in path.encode_utf16() {
                utf16.push(c);
            }
            utf16.push(0);
        }
        utf16.push(0); // 双 null 终止

        let drop_files_size = std::mem::size_of::<DropFiles>() - 4;
        let total_size = (drop_files_size + utf16.len() * 2 + 2) as u32;
        let h_mem = GlobalAlloc(GHND, total_size);
        if h_mem.is_null() {
            CloseClipboard();
            bail!("GlobalAlloc failed");
        }
        let locked = GlobalLock(h_mem);
        if locked.is_null() {
            CloseClipboard();
            bail!("GlobalLock failed");
        }

        ptr::write_bytes(locked as *mut u8, 0, total_size as usize);

        let df = (locked as *mut u8 as *mut DropFiles);
        (*df).p_files = drop_files_size as u32;
        (*df).f_nc = 1;
        (*df).f_wide = 0;

        ptr::copy_nonoverlapping(
            utf16.as_ptr() as *const u8,
            (locked as *mut u8).add(drop_files_size),
            utf16.len() * 2,
        );
        GlobalUnlock(h_mem);

        if SetClipboardData(CF_HDROP, h_mem).is_null() {
            GlobalFree(h_mem);
            CloseClipboard();
            bail!("SetClipboardData failed");
        }
        CloseClipboard();
        Ok(())
    }
}

/// 读取 UTF-16LE 字符串（null 结尾）。
unsafe fn read_utf16(ptr: *const u8) -> String {
    let mut len = 0;
    while *ptr.add(len * 2) != 0 || *ptr.add(len * 2 + 1) != 0 {
        len += 1;
    }
    let slice = std::slice::from_raw_parts(ptr as *const u16, len);
    String::from_utf16_lossy(slice)
}
