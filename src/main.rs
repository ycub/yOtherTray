#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod data;
mod i18n;
mod theme;
mod view;

use std::ffi::c_void;

use gpui_kit::assets::Assets;
use gpui_kit::*;

use view::{DismissSearch, FocusSearch, RefreshTray, TrayView};

const PREFERRED_WIDTH: f32 = 880.0;
const PREFERRED_HEIGHT: f32 = 680.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 420.0;
/// 两侧各留一点边距，窗口不贴屏幕边缘。
const WINDOW_MARGIN: f32 = 32.0;

#[link(name = "kernel32")]
unsafe extern "system" {
    fn CreateMutexW(attrs: *mut c_void, initial_owner: i32, name: *const u16) -> *mut c_void;
    fn CloseHandle(handle: *mut c_void) -> i32;
    fn GetLastError() -> u32;
}

#[link(name = "user32")]
unsafe extern "system" {
    fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
    fn ShowWindow(hwnd: *mut c_void, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
}

const ERROR_ALREADY_EXISTS: u32 = 183;
const SW_RESTORE: i32 = 9;

enum Instance {
    /// 本进程是唯一实例；句柄需要活到进程退出。
    Primary(*mut c_void),
    AlreadyRunning,
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// 命名互斥量保证只有一个界面实例；重复启动时把已有窗口提到前台再退出。
fn acquire_single_instance() -> Instance {
    let name = to_wide(r"Local\yOtherTray.SingleInstance");
    let handle = unsafe { CreateMutexW(std::ptr::null_mut(), 0, name.as_ptr()) };
    if handle.is_null() {
        // 创建失败时不阻止启动，避免因为系统限制把用户挡在门外。
        return Instance::Primary(std::ptr::null_mut());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe { CloseHandle(handle) };
        activate_existing_window();
        Instance::AlreadyRunning
    } else {
        Instance::Primary(handle)
    }
}

fn activate_existing_window() {
    let title = to_wide("yOtherTray");
    let hwnd = unsafe { FindWindowW(std::ptr::null(), title.as_ptr()) };
    if hwnd.is_null() {
        return;
    }
    unsafe {
        ShowWindow(hwnd, SW_RESTORE);
        SetForegroundWindow(hwnd);
    }
}

/// 小屏或高缩放下按主屏工作区收缩，避免窗口超出屏幕。
fn initial_window_size(cx: &App) -> (f32, f32) {
    let available = cx.primary_display().map(|display| {
        let size = display.visible_bounds().size;
        (size.width.as_f32(), size.height.as_f32())
    });
    fit_window_size(available)
}

fn fit_window_size(available: Option<(f32, f32)>) -> (f32, f32) {
    let mut width = PREFERRED_WIDTH;
    let mut height = PREFERRED_HEIGHT;
    if let Some((available_width, available_height)) = available {
        width = width.min(available_width - WINDOW_MARGIN * 2.0);
        height = height.min(available_height - WINDOW_MARGIN * 2.0);
    }
    (width.max(320.0), height.max(240.0))
}

// 默认图标包只含组件自身用到的图标；应用额外用到的这两个需要显式嵌入。
gpui_kit::assets::icon_assets!(ExtraAssets, [Trash]);

/// 先查应用补充的图标，再回落到默认组件图标包。
struct AppAssets;

impl AssetSource for AppAssets {
    fn load(&self, path: &str) -> Result<Option<std::borrow::Cow<'static, [u8]>>> {
        match ExtraAssets.load(path) {
            Ok(Some(bytes)) => Ok(Some(bytes)),
            _ => Assets.load(path),
        }
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        let mut paths = Assets.list(path)?;
        paths.extend(ExtraAssets.list(path)?);
        Ok(paths)
    }
}

/// 解析命令行。返回 `Some(code)` 表示已进入非界面模式，`main` 直接以该码退出。
/// 只保留只读诊断命令；写入注册表的操作只由界面里的显式操作触发。
fn dispatch(args: &[String]) -> Option<i32> {
    match args.get(1).map(String::as_str) {
        Some("--dump") => match data::list_entries() {
            Ok(entries) => {
                for entry in entries {
                    let flag = match entry.exe_state {
                        data::ExeState::Present => "",
                        data::ExeState::Missing => "已失效",
                        data::ExeState::Unrecorded => "未记录",
                    };
                    println!(
                        "[{}] {:<28} {:<8} {}",
                        if entry.promoted { "显示" } else { "隐藏" },
                        entry.name,
                        flag,
                        view::subtitle(&entry)
                    );
                }
                Some(0)
            }
            Err(err) => {
                eprintln!("读取托盘设置失败：{err}");
                Some(1)
            }
        },
        Some("--names") => match data::name_report() {
            Ok(lines) => {
                for line in lines {
                    println!("{line}");
                }
                Some(0)
            }
            Err(err) => {
                eprintln!("读取托盘设置失败：{err}");
                Some(1)
            }
        },
        Some("--help" | "-h") => {
            print_help();
            Some(0)
        }
        _ => None,
    }
}

fn print_help() {
    println!("yOtherTray — Windows 11 其他系统托盘图标管理工具");
    println!("用法：yOtherTray [--dump | --names | --help]");
    println!("  --dump   按名称、可见性、路径列出全部托盘条目");
    println!("  --names  列出每个条目的候选名称来源，便于与系统设置对照");
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = dispatch(&args) {
        std::process::exit(code);
    }

    let Instance::Primary(_instance) = acquire_single_instance() else {
        return;
    };

    application().with_assets(AppAssets).run(|cx| {
        init(cx);
        theme::apply(cx);
        let lang = i18n::load();
        cx.bind_keys([
            KeyBinding::new("ctrl-f", FocusSearch, Some(view::KEY_CONTEXT)),
            KeyBinding::new("f5", RefreshTray, Some(view::KEY_CONTEXT)),
            // 搜索框自己只消费有弹层时的 Escape；无弹层时冒泡到这里退出焦点。
            KeyBinding::new("escape", DismissSearch, Some(view::KEY_CONTEXT)),
        ]);

        let (width, height) = initial_window_size(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(width), px(height)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions {
                title: Some("yOtherTray".into()),
                ..Default::default()
            }),
            window_min_size: Some(Size {
                width: px(MIN_WIDTH.min(width)),
                height: px(MIN_HEIGHT.min(height)),
            }),
            ..Default::default()
        };

        open_window(options, cx, move |window, cx| {
            cx.new(|cx| TrayView::new(window, cx, lang))
        })
        .detach_and_log_err(cx);
    });
}

#[cfg(test)]
mod cli_tests {
    use super::dispatch;

    fn v(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn no_args_opens_the_window() {
        assert_eq!(dispatch(&v(&["yOtherTray"])), None);
    }

    #[test]
    fn unknown_arg_opens_the_window() {
        assert_eq!(dispatch(&v(&["yOtherTray", "--bogus"])), None);
    }

    #[test]
    fn help_exits_zero() {
        assert_eq!(dispatch(&v(&["yOtherTray", "--help"])), Some(0));
    }

    #[test]
    fn dump_reads_registry_and_exits_zero() {
        assert_eq!(dispatch(&v(&["yOtherTray", "--dump"])), Some(0));
    }
}

#[cfg(test)]
mod window_tests {
    use super::fit_window_size;

    #[test]
    fn keeps_preferred_size_when_it_fits() {
        assert_eq!(fit_window_size(None), (880.0, 680.0));
        assert_eq!(fit_window_size(Some((1920.0, 1040.0))), (880.0, 680.0));
    }

    #[test]
    fn shrinks_to_the_work_area() {
        assert_eq!(fit_window_size(Some((1024.0, 728.0))), (880.0, 664.0));
        assert_eq!(fit_window_size(Some((800.0, 560.0))), (736.0, 496.0));
    }

    #[test]
    fn keeps_a_usable_floor_on_tiny_screens() {
        assert_eq!(fit_window_size(Some((300.0, 200.0))), (320.0, 240.0));
    }
}
