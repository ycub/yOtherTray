//! Windows「其他系统托盘图标」数据层：枚举 / 切换 / 删除
//! `HKCU\Control Panel\NotifyIconSettings` 下的条目。
//!
//! 该键是 Windows 11「设置 > 个性化 > 任务栏 > 其他系统托盘图标」背后的
//! 唯一数据源：每个子键名是一个 64 位生命周期 ID，`IsPromoted` 决定图标是否
//! 直接显示在任务栏上。

use std::ffi::c_void;
use std::io;
use std::path::Path;
use std::sync::Arc;

use gpui_kit::{Image, ImageFormat};
use winreg::RegKey;
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_READ, KEY_WOW64_64KEY};

const NOTIFY_ROOT: &str = r"Control Panel\NotifyIconSettings";

/// `ExecutablePath` 的三种状态。空值不等于程序被删：Explorer 在提权进程或
/// 某些第三方应用（迅雷即如此）注册图标时写不出路径，但图标本身是活的。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExeState {
    Present,
    Missing,
    Unrecorded,
}

#[derive(Clone, Debug)]
pub struct TrayEntry {
    /// 注册表子键名，同时也是删除/切换时要操作的标识。
    pub key: String,
    pub name: String,
    /// 已展开 KnownFolder GUID 的可执行文件路径；`Unrecorded` 时为空串。
    pub path: String,
    pub promoted: bool,
    pub exe_state: ExeState,
    /// 行图标：优先 Explorer 缓存的托盘图标快照（与设置页一致），快照太小
    /// 或缺失时退回 exe 图标资源；读取时解码一次，渲染直接复用。
    pub icon: Option<Arc<Image>>,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Guid {
    data1: u32,
    data2: u16,
    data3: u16,
    data4: [u8; 8],
}

#[link(name = "shell32")]
unsafe extern "system" {
    fn SHGetKnownFolderPath(
        rfid: *const Guid,
        dw_flags: u32,
        h_token: *mut c_void,
        ppsz_path: *mut *mut u16,
    ) -> i32;
}

#[link(name = "ole32")]
unsafe extern "system" {
    fn CoTaskMemFree(pv: *mut c_void);
}

#[link(name = "version")]
unsafe extern "system" {
    fn GetFileVersionInfoSizeW(file: *const u16, handle: *mut u32) -> u32;
    fn GetFileVersionInfoW(file: *const u16, handle: u32, len: u32, data: *mut c_void) -> i32;
    fn VerQueryValueW(
        block: *const c_void,
        sub_block: *const u16,
        buffer: *mut *const c_void,
        len: *mut u32,
    ) -> i32;
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(file: *const u16, file_handle: *mut c_void, flags: u32) -> *mut c_void;
    fn FreeLibrary(module: *mut c_void) -> i32;
    fn EnumResourceNamesW(
        module: *mut c_void,
        ty: *const u16,
        callback: EnumResNameProc,
        lparam: isize,
    ) -> i32;
    fn FindResourceW(module: *mut c_void, name: *const u16, ty: *const u16) -> *mut c_void;
    fn LoadResource(module: *mut c_void, resource: *mut c_void) -> *mut c_void;
    fn LockResource(resource: *mut c_void) -> *mut c_void;
    fn SizeofResource(module: *mut c_void, resource: *mut c_void) -> u32;
}

type EnumResNameProc = unsafe extern "system" fn(*mut c_void, *const u16, *const u16, isize) -> i32;

const RT_ICON: usize = 3;
const RT_GROUP_ICON: usize = 14;
const LOAD_LIBRARY_AS_DATAFILE: u32 = 0x0000_0002;
const LOAD_LIBRARY_AS_IMAGE_RESOURCE: u32 = 0x0000_0020;

fn parse_guid(s: &str) -> Option<Guid> {
    let trimmed = s.trim().trim_start_matches('{').trim_end_matches('}');
    let hex: String = trimmed.chars().filter(|c| *c != '-').collect();
    if hex.len() != 32 {
        return None;
    }
    let bytes: Vec<u8> = (0..16)
        .map(|i| u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).ok())
        .collect::<Option<_>>()?;
    let be16 = |a: usize, b: usize| -> u16 { ((bytes[a] as u16) << 8) | bytes[b] as u16 };
    Some(Guid {
        data1: ((bytes[0] as u32) << 24)
            | ((bytes[1] as u32) << 16)
            | ((bytes[2] as u32) << 8)
            | bytes[3] as u32,
        data2: be16(4, 5),
        data3: be16(6, 7),
        data4: bytes[8..16].try_into().ok()?,
    })
}

/// 解析宽度字符串，遇到内部 NUL 截断（KnownFolder 路径不含合法 NUL）。
unsafe fn wide_to_string(wide: *const u16) -> String {
    let mut chars = Vec::new();
    let mut cursor = wide;
    loop {
        let unit = unsafe { *cursor };
        if unit == 0 {
            break;
        }
        chars.push(unit);
        cursor = unsafe { cursor.add(1) };
    }
    String::from_utf16_lossy(&chars)
}

fn known_folder(guid_str: &str) -> Option<String> {
    let guid = parse_guid(guid_str)?;
    let mut buf: *mut u16 = std::ptr::null_mut();
    let hr = unsafe {
        SHGetKnownFolderPath(
            &guid,
            0x00001000, // KF_FLAG_DONT_VERIFY：exe 已删除时也要能还原路径
            std::ptr::null_mut(),
            &mut buf,
        )
    };
    if hr != 0 || buf.is_null() {
        return None;
    }
    let out = unsafe { wide_to_string(buf) };
    unsafe { CoTaskMemFree(buf as *mut c_void) };
    Some(out)
}

/// 托盘条目里的路径可能以 KnownFolder GUID 开头，例如
/// `{1AC14E77-...}\Taskmgr.exe` 实际是 `C:\Windows\System32\Taskmgr.exe`。
fn expand_known_folder_path(raw: &str) -> String {
    let bytes = raw.as_bytes();
    if bytes.len() > 38
        && bytes[0] == b'{'
        && let Some(end) = raw.find('}')
    {
        let guid = &raw[..end + 1];
        let rest = &raw[end + 1..];
        if let Some(base) = known_folder(guid) {
            let joined = if rest.is_empty() {
                base
            } else {
                format!(
                    "{}\\{}",
                    base.trim_end_matches('\\'),
                    rest.trim_start_matches('\\')
                )
            };
            return joined;
        }
    }
    raw.to_string()
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 读取 exe 的 FileDescription，用于像系统设置那样显示「Qoder CN」而不是
/// 「Qoder CN.exe」。
fn file_description(path: &str) -> Option<String> {
    let wide = to_wide(path);
    let size = unsafe { GetFileVersionInfoSizeW(wide.as_ptr(), std::ptr::null_mut()) };
    if size == 0 {
        return None;
    }
    let mut block = vec![0u8; size as usize];
    let ok =
        unsafe { GetFileVersionInfoW(wide.as_ptr(), 0, size, block.as_mut_ptr() as *mut c_void) };
    if ok == 0 {
        return None;
    }

    let mut ptr: *const c_void = std::ptr::null();
    let mut len = 0u32;
    let translation = to_wide("\\VarFileInfo\\Translation");
    if unsafe {
        VerQueryValueW(
            block.as_ptr() as *const c_void,
            translation.as_ptr(),
            &mut ptr,
            &mut len,
        )
    } == 0
        || len < 4
    {
        return None;
    }
    let pair = unsafe { std::slice::from_raw_parts(ptr as *const u8, 4) };
    // Translation 是小端 (lang, codepage)，需按 little-endian 打印成 8 位十六进制。
    let lang = u16::from_le_bytes([pair[0], pair[1]]);
    let cp = u16::from_le_bytes([pair[2], pair[3]]);
    let key = to_wide(&format!(
        "\\StringFileInfo\\{:04x}{:04x}\\FileDescription",
        lang, cp
    ));
    let mut out: *const c_void = std::ptr::null();
    let mut out_len = 0u32;
    if unsafe {
        VerQueryValueW(
            block.as_ptr() as *const c_void,
            key.as_ptr(),
            &mut out,
            &mut out_len,
        )
    } == 0
        || out.is_null()
    {
        return None;
    }
    let slice = unsafe { std::slice::from_raw_parts(out as *const u16, out_len as usize) };
    let text: String = slice
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| c as u32)
        .filter_map(char::from_u32)
        .collect();
    let text = text.trim().to_string();
    if text.is_empty() { None } else { Some(text) }
}

/// Explorer 只写 PNG；其他字节直接忽略，避免把垃圾交给解码器。
fn snapshot_icon(snapshot: &[u8]) -> Option<Arc<Image>> {
    snapshot
        .starts_with(&[0x89, b'P', b'N', b'G'])
        .then(|| Arc::new(Image::from_bytes(ImageFormat::Png, snapshot.to_vec())))
}

/// 快照就是 Explorer 缓存的那张托盘图标，和设置页一致；低于这个宽度
/// 通常是 16×16 的占位图，放大后会糊成一块灰。
const MIN_SNAPSHOT_WIDTH: u32 = 24;

fn snapshot_width(snapshot: &[u8]) -> Option<u32> {
    (snapshot.len() >= 24 && snapshot.starts_with(&[0x89, b'P', b'N', b'G']))
        .then(|| u32::from_be_bytes([snapshot[16], snapshot[17], snapshot[18], snapshot[19]]))
}

/// 有些应用的快照是整张透明的空白图（Watt Toolkit、tcc-g15 就是），
/// 这种快照视为无效，改取 exe 图标。
fn snapshot_is_blank(snapshot: &[u8]) -> bool {
    let Ok(decoder) = image::codecs::png::PngDecoder::new(std::io::Cursor::new(snapshot)) else {
        return true;
    };
    let Ok(image) = image::DynamicImage::from_decoder(decoder) else {
        return true;
    };
    image.to_rgba8().pixels().all(|pixel| pixel[3] == 0)
}

/// 图标优先用注册表快照（应用注册的托盘图标，与设置页一致）；快照分辨率
/// 不足、整张透明或缺失时，退回 exe 自身的图标资源。explorer.exe 必须保留
/// 快照：它代表的是 shell 图标（蓝牙、安全删除硬件等），exe 图标只是文件夹。
fn entry_icon(path: &str, snapshot: &[u8]) -> Option<Arc<Image>> {
    let snapshot_icon = snapshot_icon(snapshot);
    let usable = snapshot_width(snapshot).is_some_and(|width| width >= MIN_SNAPSHOT_WIDTH)
        && !snapshot_is_blank(snapshot);
    if usable {
        return snapshot_icon;
    }
    let is_shell = Path::new(path)
        .file_name()
        .is_some_and(|name| name.eq_ignore_ascii_case("explorer.exe"));
    if !path.is_empty()
        && !is_shell
        && let Some(icon) = exe_icon(path)
    {
        return Some(icon);
    }
    snapshot_icon
}

fn exe_icon(path: &str) -> Option<Arc<Image>> {
    let ico = icon_ico_bytes(path)?;
    Some(Arc::new(Image::from_bytes(ImageFormat::Ico, ico)))
}

/// 把 exe 的 RT_GROUP_ICON / RT_ICON 资源重新拼成一份 .ico，交给 GPUI 解码。
fn icon_ico_bytes(path: &str) -> Option<Vec<u8>> {
    let wide = to_wide(path);
    let module = unsafe {
        LoadLibraryExW(
            wide.as_ptr(),
            std::ptr::null_mut(),
            LOAD_LIBRARY_AS_DATAFILE | LOAD_LIBRARY_AS_IMAGE_RESOURCE,
        )
    };
    if module.is_null() {
        return None;
    }
    let ico = unsafe { build_ico(module) };
    unsafe { FreeLibrary(module) };
    ico
}

unsafe extern "system" fn collect_group_icon(
    _module: *mut c_void,
    _ty: *const u16,
    name: *const u16,
    lparam: isize,
) -> i32 {
    // 字符串资源名的指针高位非零；这里只收整数 ID。
    if (name as usize) >> 16 == 0 {
        let ids = unsafe { &mut *(lparam as *mut Vec<usize>) };
        ids.push(name as usize);
    }
    1
}

unsafe fn build_ico(module: *mut c_void) -> Option<Vec<u8>> {
    let mut ids: Vec<usize> = Vec::new();
    unsafe {
        EnumResourceNamesW(
            module,
            RT_GROUP_ICON as *const u16,
            collect_group_icon,
            &mut ids as *mut _ as isize,
        );
    }
    let group_id = *ids.iter().min()?;

    let group_res =
        unsafe { FindResourceW(module, group_id as *const u16, RT_GROUP_ICON as *const u16) };
    if group_res.is_null() {
        return None;
    }
    let group_len = unsafe { SizeofResource(module, group_res) } as usize;
    let group_ptr = unsafe { LockResource(LoadResource(module, group_res)) };
    if group_ptr.is_null() || group_len < 6 {
        return None;
    }
    let group = unsafe { std::slice::from_raw_parts(group_ptr as *const u8, group_len) };
    let count = u16::from_le_bytes([group[4], group[5]]) as usize;
    if count == 0 || group_len < 6 + count * 14 {
        return None;
    }

    struct Entry {
        header: [u8; 14],
        id: usize,
    }

    let mut entries = Vec::with_capacity(count);
    for index in 0..count {
        let raw = &group[6 + index * 14..6 + (index + 1) * 14];
        let mut header = [0u8; 14];
        header.copy_from_slice(raw);
        entries.push(Entry {
            header,
            id: u16::from_le_bytes([raw[12], raw[13]]) as usize,
        });
    }

    let mut images: Vec<&[u8]> = Vec::with_capacity(count);
    for entry in &entries {
        let res = unsafe { FindResourceW(module, entry.id as *const u16, RT_ICON as *const u16) };
        if res.is_null() {
            return None;
        }
        let len = unsafe { SizeofResource(module, res) } as usize;
        let ptr = unsafe { LockResource(LoadResource(module, res)) };
        if ptr.is_null() || len == 0 {
            return None;
        }
        images.push(unsafe { std::slice::from_raw_parts(ptr as *const u8, len) });
    }

    // ICONDIR + ICONDIRENTRY + 图像数据；目录项尺寸用实际资源长度。
    let mut out = Vec::new();
    out.extend_from_slice(&0u16.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes());
    out.extend_from_slice(&(count as u16).to_le_bytes());
    let mut offset = 6 + count * 16;
    for (entry, image) in entries.iter().zip(&images) {
        out.extend_from_slice(&entry.header[..8]);
        out.extend_from_slice(&(image.len() as u32).to_le_bytes());
        out.extend_from_slice(&(offset as u32).to_le_bytes());
        offset += image.len();
    }
    for image in &images {
        out.extend_from_slice(image);
    }
    Some(out)
}

/// Windows 内置托盘图标的显示名编译在 shell 的本地化资源里，注册表里查不到
/// （`reg query HKLM\...\CurrentVersion /s /f 6DA68F06` 零命中），只能按 IconGuid 对照。
/// 命中条件很窄：Publisher 为 Microsoft Windows、带 IconGuid、且没有缓存 tooltip ——
/// 也就是 FileDescription 会给出错误名字的那几条。
const SHELL_ICON_NAMES: &[(&str, &str)] = &[
    ("{6DA68F06-00F1-4E6E-8158-7F1FFD4F9DB9}", "蓝牙设备"),
    ("{7820AE81-23E3-4229-82C1-E41CB67D5B9C}", "Windows 更新状态"),
    (
        "{7820AE78-23E3-4229-82C1-E41CB67D5B9C}",
        "安全删除硬件并弹出媒体",
    ),
    // 打印机图标的 exe 也是 explorer.exe，不查表会被 FileDescription 误写成
    // 「Windows 资源管理器」。
    ("{16D5471A-2359-44B0-9585-E95E189DBB3F}", "打印机设备"),
];

/// 名称来源与系统设置保持一致：内置 shell 图标查表，其余用 exe 版本信息里的
/// FileDescription，取不到就退回带扩展名的文件名。
/// 注意不要用 `InitialTooltip`——那是首次注册时缓存的提示，会带着状态尾巴
/// （"Steam - 正在同步"）或本地化漂移（"NVIDIA 设置" vs 设置里的 "NVIDIA Container"）。
fn display_name(child: &RegKey, path: &str, fallback: &str) -> String {
    let guid = read_string(child, "IconGuid");
    let publisher = read_string(child, "Publisher");
    let has_tooltip = !read_string(child, "InitialTooltip").trim().is_empty();
    if !guid.is_empty()
        && !has_tooltip
        && publisher.eq_ignore_ascii_case("Microsoft Windows")
        && let Some((_, name)) = SHELL_ICON_NAMES
            .iter()
            .find(|(g, _)| g.eq_ignore_ascii_case(guid.trim()))
    {
        return (*name).to_string();
    }
    if let Some(desc) = file_description(path) {
        return sanitize_name(&desc);
    }
    Path::new(path)
        .file_name()
        .map(|s| sanitize_name(&s.to_string_lossy()))
        .unwrap_or_else(|| fallback.to_string())
}

/// 有些 tooltip/版本信息串里混着零宽与双向控制字符，会让界面上名字开头莫名缩进。
fn sanitize_name(raw: &str) -> String {
    raw.chars()
        .filter(|c| {
            !matches!(
                c,
                '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
            )
        })
        .collect::<String>()
        .trim()
        .to_string()
}

fn open_root(read_only: bool) -> io::Result<RegKey> {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    // 删除子键需要 DELETE 权限，创建子键需要 KEY_CREATE_SUB_KEY；
    // KEY_ALL_ACCESS 覆盖二者，作用域仍限制在当前用户的这个键上。
    let flags = if read_only { KEY_READ } else { KEY_ALL_ACCESS };
    hkcu.open_subkey_with_flags(NOTIFY_ROOT, flags | KEY_WOW64_64KEY)
}

/// 键不存在说明这台机器还没有任何托盘记录，是合法的空状态；
/// 其他错误（例如拒绝访问）必须上抛，不能伪装成“没有条目”。
fn read_root() -> io::Result<Option<RegKey>> {
    match open_root(true) {
        Ok(root) => Ok(Some(root)),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(err),
    }
}

fn read_string(key: &RegKey, name: &str) -> String {
    key.get_value::<String, _>(name).unwrap_or_default()
}

fn read_promoted(key: &RegKey) -> bool {
    match key.get_value::<u32, _>("IsPromoted") {
        Ok(v) => v != 0,
        Err(_) => false,
    }
}

fn exe_state(path: &str) -> ExeState {
    if path.is_empty() {
        ExeState::Unrecorded
    } else if Path::new(path).exists() {
        ExeState::Present
    } else {
        ExeState::Missing
    }
}

/// 未识别条目的显示名：数字子键名对用户没有信息量，真正的标识放在副标题里。
pub const UNRECOGNIZED_NAME: &str = "未识别的托盘图标";

pub fn list_entries() -> io::Result<Vec<TrayEntry>> {
    let Some(root) = read_root()? else {
        return Ok(Vec::new());
    };
    let mut entries = Vec::new();
    for child_name in root.enum_keys().flatten() {
        let Ok(child) = root.open_subkey_with_flags(&child_name, KEY_READ | KEY_WOW64_64KEY) else {
            continue;
        };
        let raw_path = read_string(&child, "ExecutablePath");
        let path = expand_known_folder_path(&raw_path);
        let state = exe_state(&path);
        let name = if state == ExeState::Unrecorded {
            UNRECOGNIZED_NAME.to_string()
        } else {
            display_name(&child, &path, &child_name)
        };

        let snapshot = child
            .get_raw_value("IconSnapshot")
            .map(|v| v.bytes.clone())
            .unwrap_or_default();
        let icon = entry_icon(&path, &snapshot);

        entries.push(TrayEntry {
            key: child_name,
            name,
            promoted: read_promoted(&child),
            exe_state: state,
            icon,
            path,
        });
    }
    // 与系统设置一致：直接显示的排在前面。
    entries.sort_by(|a, b| {
        b.promoted
            .cmp(&a.promoted)
            .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
    });
    Ok(entries)
}

/// 诊断用：把三种候选名称并排打出来，便于和系统设置对照。
pub fn name_report() -> io::Result<Vec<String>> {
    let Some(root) = read_root()? else {
        return Ok(Vec::new());
    };
    let mut out = Vec::new();
    for child_name in root.enum_keys().flatten() {
        let Ok(child) = root.open_subkey_with_flags(&child_name, KEY_READ | KEY_WOW64_64KEY) else {
            continue;
        };
        let raw = read_string(&child, "ExecutablePath");
        let path = expand_known_folder_path(&raw);
        let tip = read_string(&child, "InitialTooltip");
        let fd = file_description(&path).unwrap_or_default();
        let leaf = Path::new(&path)
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        out.push(format!("tooltip=[{tip}]  filedesc=[{fd}]  file=[{leaf}]"));
    }
    Ok(out)
}

/// 写回可见性。关闭时显式写 0（而不是删值），避免 Explorer 把它当成
/// 「未设置」重新自动显示。
pub fn set_promoted(key: &str, on: bool) -> io::Result<()> {
    let entry_key = validate_key(key)?;
    let root = open_root(false)?;
    let child = root.create_subkey(&entry_key)?.0;
    child
        .set_value::<u32, _>("IsPromoted", if on { &1 } else { &0 })
        .map_err(|e| io::Error::other(format!("写入 IsPromoted 失败: {e}")))
}

pub fn delete_entry(key: &str) -> io::Result<()> {
    let entry_key = validate_key(key)?;
    let root = open_root(false)?;
    root.delete_subkey_all(&entry_key)
        .map_err(|e| io::Error::other(format!("删除失败: {e}")))
}

/// 子键名只可能是十进制数字，非数字一律拒绝，避免误操作到别的键。
fn validate_key(key: &str) -> io::Result<String> {
    if key.is_empty() || !key.chars().all(|c| c.is_ascii_digit()) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "非法的托盘条目标识，已拒绝操作",
        ));
    }
    Ok(key.to_string())
}

#[cfg(test)]
mod tests {
    use super::{ExeState, exe_state, icon_ico_bytes, snapshot_is_blank, snapshot_width};

    #[test]
    fn blank_path_is_unrecorded_not_missing() {
        assert_eq!(exe_state(""), ExeState::Unrecorded);
    }

    #[test]
    fn existing_and_absent_paths_are_distinguished() {
        let me = std::env::current_exe().unwrap();
        assert_eq!(exe_state(me.to_str().unwrap()), ExeState::Present);
        assert_eq!(exe_state(r"C:\no-such-dir\ghost.exe"), ExeState::Missing);
    }

    #[test]
    fn exe_icon_can_be_rebuilt_as_ico() {
        let path = r"C:\Windows\System32\Taskmgr.exe";
        if !std::path::Path::new(path).exists() {
            return;
        }
        let ico = icon_ico_bytes(path).expect("taskmgr icon resources");
        assert_eq!(&ico[..4], &[0, 0, 1, 0]);
    }

    #[test]
    fn snapshot_width_reads_the_png_header() {
        let mut png = vec![0u8; 24];
        png[..8].copy_from_slice(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        png[16..20].copy_from_slice(&32u32.to_be_bytes());
        assert_eq!(snapshot_width(&png), Some(32));
        assert_eq!(snapshot_width(b"not a png"), None);
    }

    #[test]
    fn transparent_snapshot_is_treated_as_blank() {
        let encode = |image: image::RgbaImage| {
            let mut png = Vec::new();
            image::DynamicImage::ImageRgba8(image)
                .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
                .unwrap();
            png
        };

        let transparent = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 0]));
        assert!(snapshot_is_blank(&encode(transparent)));

        let mut opaque = image::RgbaImage::from_pixel(4, 4, image::Rgba([0, 0, 0, 0]));
        opaque.put_pixel(0, 0, image::Rgba([255, 255, 255, 255]));
        assert!(!snapshot_is_blank(&encode(opaque)));
    }
}
