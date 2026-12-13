//! 应用主题：把 gpui-kit 的中性主色换成 Windows 11 的强调蓝。
//!
//! 颜色只在这里定义一次；界面代码继续读 `cx.theme()` 的语义角色。

use gpui_kit::component::theme::Theme;
use gpui_kit::*;

const ACCENT: u32 = 0x00_78_D4;
const ACCENT_HOVER: u32 = 0x10_6E_BE;
const ACCENT_ACTIVE: u32 = 0x00_5A_9E;

pub fn apply(cx: &mut App) {
    Theme::update(cx, |theme| {
        theme.primary = rgb(ACCENT).into();
        theme.primary_hover = rgb(ACCENT_HOVER).into();
        theme.primary_active = rgb(ACCENT_ACTIVE).into();
        theme.primary_foreground = rgb(0xFF_FF_FF).into();
        theme.ring = rgb(ACCENT).into();
    });
}
