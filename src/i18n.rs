//! 界面语言：简体中文 / English。
//! 首次启动跟随系统 UI 语言，之后记住用户的选择（HKCU\Software\yOtherTray）。

use winreg::RegKey;
use winreg::enums::HKEY_CURRENT_USER;

const SETTINGS_KEY: &str = r"Software\yOtherTray";

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    ZhCn,
    En,
}

/// 参数化文案里会变的部分，避免在调用点拼语言分支。
#[derive(Clone, Copy)]
pub enum FailureOp {
    Toggle,
    Delete,
}

impl Lang {
    pub fn text(self) -> &'static Text {
        match self {
            Lang::ZhCn => &ZH_CN,
            Lang::En => &EN,
        }
    }

    pub fn summary(self, total: usize, visible: usize, stale: usize, unrecorded: usize) -> String {
        let hidden = total - visible;
        match self {
            Lang::ZhCn => {
                let mut text = format!("共 {total} 个 · 直接显示 {visible} 个 · 隐藏 {hidden} 个");
                if stale > 0 {
                    text.push_str(&format!(" · 失效 {stale} 个"));
                }
                if unrecorded > 0 {
                    text.push_str(&format!(" · 未识别 {unrecorded} 个"));
                }
                text
            }
            Lang::En => {
                let mut text = format!("Total {total} · Shown {visible} · Hidden {hidden}");
                if stale > 0 {
                    text.push_str(&format!(" · Stale {stale}"));
                }
                if unrecorded > 0 {
                    text.push_str(&format!(" · Unidentified {unrecorded}"));
                }
                text
            }
        }
    }

    pub fn switch_tooltip(self, promoted: bool) -> &'static str {
        match (self, promoted) {
            (Lang::ZhCn, true) => "已显示在任务栏上",
            (Lang::ZhCn, false) => "隐藏在溢出菜单里",
            (Lang::En, true) => "Shown on the taskbar",
            (Lang::En, false) => "Hidden in the overflow menu",
        }
    }

    pub fn switch_a11y(self, name: &str) -> String {
        match self {
            Lang::ZhCn => format!("在任务栏上显示 {name}"),
            Lang::En => format!("Show {name} on the taskbar"),
        }
    }

    pub fn more_actions_a11y(self, name: &str) -> String {
        match self {
            Lang::ZhCn => format!("{name} 的更多操作"),
            Lang::En => format!("More actions for {name}"),
        }
    }

    pub fn delete_title(self, name: &str) -> String {
        match self {
            Lang::ZhCn => format!("删除「{name}」"),
            Lang::En => format!("Delete “{name}”"),
        }
    }

    pub fn failure(self, op: FailureOp, err: &std::io::Error) -> String {
        match self {
            Lang::ZhCn => {
                let verb = match op {
                    FailureOp::Toggle => "切换",
                    FailureOp::Delete => "删除",
                };
                format!("{verb}失败：{err}")
            }
            Lang::En => {
                let verb = match op {
                    FailureOp::Toggle => "switch",
                    FailureOp::Delete => "delete",
                };
                format!("Couldn't {verb}: {err}")
            }
        }
    }

    pub fn load_error(self, err: &std::io::Error) -> String {
        match self {
            Lang::ZhCn => format!("无法读取托盘设置：{err}"),
            Lang::En => format!("Couldn't read tray settings: {err}"),
        }
    }

    pub fn cleanup_label(self, count: usize) -> String {
        match self {
            Lang::ZhCn => format!("清理失效记录（{count} 条）"),
            Lang::En => format!("Clean up {count} stale records"),
        }
    }

    pub fn cleanup_title(self, count: usize) -> String {
        match self {
            Lang::ZhCn => format!("清理 {count} 条失效记录"),
            Lang::En => format!("Clean up {count} stale records"),
        }
    }

    pub fn cleanup_preview(self, names: &[String]) -> String {
        let shown: Vec<String> = names.iter().take(5).cloned().collect();
        match self {
            Lang::ZhCn => {
                let mut text = shown.join("、");
                if names.len() > 5 {
                    text.push_str(&format!(" 等 {} 条", names.len()));
                }
                text
            }
            Lang::En => {
                let mut text = shown.join(", ");
                if names.len() > 5 {
                    text.push_str(&format!(" and {} more", names.len() - 5));
                }
                text
            }
        }
    }

    pub fn no_match_title(self, query: &str) -> String {
        match self {
            Lang::ZhCn => format!("没有匹配「{query}」的条目。"),
            Lang::En => format!("No entries match “{query}”."),
        }
    }

    pub fn version(self, version: &str) -> String {
        match self {
            Lang::ZhCn => format!("版本 {version}"),
            Lang::En => format!("Version {version}"),
        }
    }
}

/// 无需拼接的固定文案。两个实例必须字段齐全，漏字段会在编译期报错。
pub struct Text {
    pub heading: &'static str,
    pub search_placeholder: &'static str,
    pub bulk_actions: &'static str,
    pub show_all: &'static str,
    pub hide_all: &'static str,
    pub open_location: &'static str,
    pub delete: &'static str,
    pub cleanup: &'static str,
    pub cancel: &'static str,
    pub retry: &'static str,
    pub more_actions: &'static str,
    pub refresh_tooltip: &'static str,
    pub refresh_label: &'static str,
    pub badge_missing: &'static str,
    pub badge_unrecorded: &'static str,
    pub load_failed: &'static str,
    pub language: &'static str,
    pub settings: &'static str,
    pub about: &'static str,
    pub about_title: &'static str,
    pub about_description: &'static str,
    pub repository: &'static str,
    pub license: &'static str,
    pub empty_title: &'static str,
    pub empty_hint: &'static str,
    pub no_match_hint: &'static str,
    pub delete_body_first: &'static str,
    pub delete_body_last: &'static str,
    pub cleanup_body_first: &'static str,
    pub cleanup_body_last: &'static str,
}

static ZH_CN: Text = Text {
    heading: "其他系统托盘图标",
    search_placeholder: "按名称或路径筛选…",
    bulk_actions: "批量操作",
    show_all: "全部显示在任务栏",
    hide_all: "全部收进溢出菜单",
    open_location: "打开文件所在位置",
    delete: "删除",
    cleanup: "清理",
    cancel: "取消",
    retry: "重试",
    more_actions: "更多操作",
    refresh_tooltip: "重新读取 (F5)",
    refresh_label: "重新读取",
    badge_missing: "程序已不存在",
    badge_unrecorded: "未记录程序路径",
    load_failed: "无法读取托盘设置",
    language: "语言",
    settings: "设置",
    about: "关于",
    about_title: "关于",
    about_description: "Windows 11 其他系统托盘图标管理工具",
    repository: "GitHub 仓库",
    license: "MIT 许可证",
    empty_title: "没有找到其他系统托盘图标。",
    empty_hint: "Windows 还没有记录任何条目；等应用注册托盘图标后再刷新。",
    no_match_hint: "清除筛选条件后再试。",
    delete_body_first: "将从注册表删除这条托盘图标记录。",
    delete_body_last: "该应用下次注册托盘图标时记录会重新生成。",
    cleanup_body_first: "这些记录指向的程序已不存在。",
    cleanup_body_last: "对应程序再次注册托盘图标时会重新生成记录。",
};

static EN: Text = Text {
    heading: "Other system tray icons",
    search_placeholder: "Filter by name or path…",
    bulk_actions: "Bulk actions",
    show_all: "Show all on taskbar",
    hide_all: "Hide all in overflow menu",
    open_location: "Open file location",
    delete: "Delete",
    cleanup: "Clean up",
    cancel: "Cancel",
    retry: "Retry",
    more_actions: "More actions",
    refresh_tooltip: "Reload (F5)",
    refresh_label: "Reload",
    badge_missing: "Program not found",
    badge_unrecorded: "Path not recorded",
    load_failed: "Couldn't read tray settings",
    language: "Language",
    settings: "Settings",
    about: "About",
    about_title: "About",
    about_description: "Windows 11 other system tray icon manager",
    repository: "GitHub repository",
    license: "MIT License",
    empty_title: "No other system tray icons found.",
    empty_hint: "Windows hasn't recorded any entries yet. Refresh after an app registers a tray icon.",
    no_match_hint: "Clear the filter and try again.",
    delete_body_first: "This removes this tray icon record from the registry.",
    delete_body_last: "The record is recreated the next time the app registers a tray icon.",
    cleanup_body_first: "These records point to programs that no longer exist.",
    cleanup_body_last: "The records are recreated when those programs register a tray icon again.",
};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetUserDefaultUILanguage() -> u16;
}

/// 没有保存过选择时跟随系统：0x04 是中文主语言 ID。
fn system_lang() -> Lang {
    let id = unsafe { GetUserDefaultUILanguage() };
    if id & 0x3ff == 0x04 {
        Lang::ZhCn
    } else {
        Lang::En
    }
}

pub fn load() -> Lang {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(key) = hkcu.open_subkey(SETTINGS_KEY) else {
        return system_lang();
    };
    match key.get_value::<String, _>("Language").as_deref() {
        Ok("zh-CN") => Lang::ZhCn,
        Ok("en") => Lang::En,
        _ => system_lang(),
    }
}

pub fn save(lang: Lang) {
    let hkcu = RegKey::predef(HKEY_CURRENT_USER);
    if let Ok((key, _)) = hkcu.create_subkey(SETTINGS_KEY) {
        let value = match lang {
            Lang::ZhCn => "zh-CN",
            Lang::En => "en",
        };
        let _ = key.set_value("Language", &value);
    }
}

#[cfg(test)]
mod tests {
    use super::{FailureOp, Lang};

    #[test]
    fn english_summary_omits_empty_dimensions() {
        assert_eq!(
            Lang::En.summary(36, 19, 0, 0),
            "Total 36 · Shown 19 · Hidden 17"
        );
        assert_eq!(
            Lang::En.summary(36, 19, 2, 1),
            "Total 36 · Shown 19 · Hidden 17 · Stale 2 · Unidentified 1"
        );
    }

    #[test]
    fn failure_message_follows_the_language() {
        let err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied");
        assert_eq!(
            Lang::ZhCn.failure(FailureOp::Delete, &err),
            "删除失败：denied"
        );
        assert_eq!(
            Lang::En.failure(FailureOp::Toggle, &err),
            "Couldn't switch: denied"
        );
    }

    #[test]
    fn version_label_follows_the_language() {
        assert_eq!(Lang::ZhCn.version("0.1.0"), "版本 0.1.0");
        assert_eq!(Lang::En.version("0.1.0"), "Version 0.1.0");
    }

    #[test]
    fn cleanup_preview_counts_the_remainder() {
        let names: Vec<String> = (1..=7).map(|n| format!("App {n}")).collect();
        assert_eq!(
            Lang::ZhCn.cleanup_preview(&names),
            "App 1、App 2、App 3、App 4、App 5 等 7 条"
        );
        assert_eq!(
            Lang::En.cleanup_preview(&names),
            "App 1, App 2, App 3, App 4, App 5 and 2 more"
        );
    }
}
