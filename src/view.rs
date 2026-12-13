use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::button::{Button, ButtonVariant, ButtonVariants};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::component::link::Link;
use gpui_kit::component::menu::{DropdownMenu, PopupMenuItem};
use gpui_kit::component::scroll::ScrollableElement;
use gpui_kit::component::switch::Switch;
use gpui_kit::component::theme::ActiveTheme;
use gpui_kit::component::{Sizable, StyledExt, WindowExt};
use gpui_kit::*;

use crate::{data, i18n};
use i18n::{FailureOp, Lang};

gpui_kit::actions!(y_other_tray, [FocusSearch, RefreshTray, DismissSearch]);

pub const KEY_CONTEXT: &str = "YOtherTray";

const REPO_URL: &str = "https://github.com/ycub/yOtherTray";

pub struct TrayView {
    entries: Vec<data::TrayEntry>,
    search: Entity<InputState>,
    lang: Lang,
    _subscriptions: Vec<Subscription>,
    /// (出错的条目 key, 提示文案)。同一时刻只有一行处于失败态，
    /// 用 Option 而不是集合，避免留下随操作累积、永不清空的状态。
    failed: Option<(String, String)>,
    /// 读取失败与“没有条目”是两种状态；前者要给出原因和重试入口。
    load_error: Option<String>,
}

/// 长路径是不换行的单个 token，会撑开 flex 行并把右侧控件挤出可视区；
/// 这里按字符数截断，保证开关和菜单始终可见。
fn shrink(s: &str, max_chars: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max_chars {
        return s.to_string();
    }
    let head: String = chars[..max_chars].iter().collect();
    format!("{}…", head.trim_end())
}

/// 未记录路径的条目只能靠注册表子键定位；副标题若留空，用户既认不出也删不准。
pub fn subtitle(entry: &data::TrayEntry) -> String {
    if entry.path.is_empty() {
        format!(r"HKCU\Control Panel\NotifyIconSettings\{}", entry.key)
    } else {
        entry.path.clone()
    }
}

/// 搜索框的筛选条件：名称或路径任一命中即可，空串表示不过滤。
/// 大小写归一化在这里做，调用方直接传原始输入。
fn matches_query(entry: &data::TrayEntry, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return true;
    }
    entry.name.to_lowercase().contains(&query) || subtitle(entry).to_lowercase().contains(&query)
}

/// 取某一行应当显示的失败文案，只有出错的那一行才有。渲染直接用它，
/// 不再另写一遍筛选条件——否则测的是一套、跑的是另一套。
fn failure_for<'a>(failed: &'a Option<(String, String)>, key: &str) -> Option<&'a str> {
    match failed {
        Some((failed_key, msg)) if failed_key == key => Some(msg),
        _ => None,
    }
}

/// 可一键清理的条目：记录里的 exe 已不存在。未记录路径的条目不能算残留——
/// 迅雷这类应用运行时写不出路径，图标本身是活的。
fn stale_keys(entries: &[data::TrayEntry]) -> Vec<String> {
    entries
        .iter()
        .filter(|entry| entry.exe_state == data::ExeState::Missing)
        .map(|entry| entry.key.clone())
        .collect()
}

/// 用注册表子键名生成稳定 ElementId。行的顺序会因显示状态和筛选变化，
/// 不能用列表下标；子键名在条目生命周期内不变。
fn entry_id(prefix: &'static str, key: &str) -> ElementId {
    match key.parse::<u64>() {
        Ok(id) => ElementId::NamedInteger(prefix.into(), id),
        Err(_) => ElementId::Name(format!("{prefix}-{key}").into()),
    }
}

fn load_entries(lang: Lang) -> (Vec<data::TrayEntry>, Option<String>) {
    match data::list_entries() {
        Ok(entries) => (entries, None),
        Err(err) => (Vec::new(), Some(lang.load_error(&err))),
    }
}

/// 删除确认框需要展示的条目信息；重名条目靠路径区分。
#[derive(Clone)]
struct DeleteTarget {
    key: String,
    name: String,
    path_text: String,
}

/// 删除确认框由行内菜单触发；把路径带进正文，重名条目才分得清是哪一条。
fn confirm_delete(
    window: &mut Window,
    app: &mut App,
    entity: Entity<TrayView>,
    focus_after_close: FocusHandle,
    lang: Lang,
    target: DeleteTarget,
) {
    let DeleteTarget {
        key,
        name,
        path_text,
    } = target;
    let key = Rc::new(key);
    let name = Rc::new(name);
    let path_text = Rc::new(path_text);
    window.open_alert_dialog(app, move |alert, _window, cx| {
        let key = (*key).clone();
        let name = (*name).clone();
        let path_text = (*path_text).clone();
        let entity = entity.clone();
        let focus_after_close = focus_after_close.clone();
        let t = lang.text();
        let muted = cx.theme().muted_foreground;
        alert
            .confirm()
            .title(lang.delete_title(&name))
            .description(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(t.delete_body_first)
                    .child(div().text_xs().text_color(muted).child(path_text))
                    .child(t.delete_body_last),
            )
            .ok_text(t.delete)
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(t.cancel)
            .on_close(move |_event, window, cx| {
                focus_after_close.focus(window, cx);
            })
            .on_ok(move |_event, _window, app| {
                entity.update(app, |view, cx| view.delete_entry(key.clone(), cx));
                true
            })
    });
}

/// 批量清理属于不可撤销的注册表写入，先让用户看清要删哪些记录。
fn confirm_clean_stale(
    window: &mut Window,
    app: &mut App,
    entity: Entity<TrayView>,
    focus_after_close: FocusHandle,
    lang: Lang,
    names: Vec<String>,
) {
    let count = names.len();
    let preview = shrink(&lang.cleanup_preview(&names), 120);

    window.open_alert_dialog(app, move |alert, _window, cx| {
        let entity = entity.clone();
        let focus_after_close = focus_after_close.clone();
        let preview = preview.clone();
        let t = lang.text();
        let muted = cx.theme().muted_foreground;
        alert
            .confirm()
            .title(lang.cleanup_title(count))
            .description(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(t.cleanup_body_first)
                    .child(div().text_xs().text_color(muted).child(preview))
                    .child(t.cleanup_body_last),
            )
            .ok_text(t.cleanup)
            .ok_variant(ButtonVariant::Danger)
            .cancel_text(t.cancel)
            .on_close(move |_event, window, cx| {
                focus_after_close.focus(window, cx);
            })
            .on_ok(move |_event, _window, app| {
                entity.update(app, |view, cx| view.clean_stale(cx));
                true
            })
    });
}

/// 关于对话框只展示信息，不做决定，所以用普通 Dialog 而不是 AlertDialog。
fn open_about(window: &mut Window, app: &mut App, lang: Lang) {
    window.open_dialog(app, move |dialog, _window, cx| {
        let t = lang.text();
        let muted = cx.theme().muted_foreground;
        dialog.title(t.about_title).child(
            div()
                .flex()
                .flex_col()
                .gap_2()
                .child(
                    div()
                        .text_sm()
                        .child(lang.version(env!("CARGO_PKG_VERSION"))),
                )
                .child(div().text_sm().text_color(muted).child(t.about_description))
                .child(
                    Link::new("about-repository")
                        .href(REPO_URL)
                        .text_sm()
                        .child(t.repository),
                )
                .child(div().text_xs().text_color(muted).child(t.license)),
        )
    });
}

impl TrayView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>, lang: Lang) -> Self {
        let search =
            cx.new(|cx| InputState::new(window, cx).placeholder(lang.text().search_placeholder));
        // 打开窗口不抢焦点：用户先看到列表，需要筛选时按 Ctrl+F 或点输入框。

        let subscriptions = vec![cx.subscribe_in(
            &search,
            window,
            |this, _input, event: &InputEvent, _window, cx| {
                let _ = this;
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            },
        )];

        let (entries, load_error) = load_entries(lang);
        Self {
            entries,
            search,
            lang,
            _subscriptions: subscriptions,
            failed: None,
            load_error,
        }
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        let (entries, load_error) = load_entries(self.lang);
        self.entries = entries;
        self.load_error = load_error;
        self.failed = None;
        cx.notify();
    }

    fn set_lang(&mut self, lang: Lang, window: &mut Window, cx: &mut Context<Self>) {
        if self.lang == lang {
            return;
        }
        self.lang = lang;
        let placeholder = lang.text().search_placeholder;
        self.search.update(cx, |state, cx| {
            state.set_placeholder(placeholder, window, cx);
        });
        i18n::save(lang);
        cx.notify();
    }

    fn focus_search(&mut self, _: &FocusSearch, window: &mut Window, cx: &mut Context<Self>) {
        self.search.focus_handle(cx).focus(window, cx);
    }

    fn refresh_tray(&mut self, _: &RefreshTray, _window: &mut Window, cx: &mut Context<Self>) {
        self.reload(cx);
    }

    /// Escape 与点击列表空白处都退出搜索框焦点；输入内容保留。
    fn dismiss_search(&mut self, _: &DismissSearch, window: &mut Window, cx: &mut Context<Self>) {
        if self.search.focus_handle(cx).is_focused(window) {
            window.blur(cx);
        }
    }

    fn set_promoted(&mut self, key: String, on: bool, cx: &mut Context<Self>) {
        match data::set_promoted(&key, on) {
            Ok(()) => {
                if let Some(entry) = self.entries.iter_mut().find(|e| e.key == key) {
                    entry.promoted = on;
                }
                self.failed = None;
            }
            Err(err) => {
                self.failed = Some((key, self.lang.failure(FailureOp::Toggle, &err)));
            }
        }
        cx.notify();
    }

    fn delete_entry(&mut self, key: String, cx: &mut Context<Self>) {
        match data::delete_entry(&key) {
            Ok(()) => {
                self.entries.retain(|e| e.key != key);
                self.failed = None;
            }
            Err(err) => {
                self.failed = Some((key, self.lang.failure(FailureOp::Delete, &err)));
            }
        }
        cx.notify();
    }

    /// 逐条写入，失败不中断其余条目；只保留第一条失败提示，避免状态无限增长。
    fn set_all_promoted(&mut self, on: bool, cx: &mut Context<Self>) {
        let keys: Vec<String> = self.entries.iter().map(|e| e.key.clone()).collect();
        let mut first_failure = None;
        for key in keys {
            match data::set_promoted(&key, on) {
                Ok(()) => {
                    if let Some(entry) = self.entries.iter_mut().find(|e| e.key == key) {
                        entry.promoted = on;
                    }
                }
                Err(err) => {
                    if first_failure.is_none() {
                        first_failure = Some((key, self.lang.failure(FailureOp::Toggle, &err)));
                    }
                }
            }
        }
        self.failed = first_failure;
        cx.notify();
    }

    fn clean_stale(&mut self, cx: &mut Context<Self>) {
        let mut first_failure = None;
        for key in stale_keys(&self.entries) {
            match data::delete_entry(&key) {
                Ok(()) => self.entries.retain(|entry| entry.key != key),
                Err(err) => {
                    if first_failure.is_none() {
                        first_failure = Some((key, self.lang.failure(FailureOp::Delete, &err)));
                    }
                }
            }
        }
        self.failed = first_failure;
        cx.notify();
    }
}

impl Render for TrayView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let query = self.search.read(cx).value().to_string();
        let entity = cx.entity();
        let search_focus = self.search.focus_handle(cx);
        // 先取出来：下面 entries 的迭代持有对 self 的不可变借用。
        let failed = self.failed.clone();
        let load_error = self.load_error.clone();

        let border = cx.theme().border;
        let foreground = cx.theme().foreground;
        let muted_foreground = cx.theme().muted_foreground;
        let danger = cx.theme().danger;
        let background = cx.theme().background;
        let t = self.lang.text();

        let total = self.entries.len();
        let visible_count = self.entries.iter().filter(|e| e.promoted).count();
        let stale_names: Vec<String> = self
            .entries
            .iter()
            .filter(|e| e.exe_state == data::ExeState::Missing)
            .map(|e| e.name.clone())
            .collect();
        let stale_count = stale_names.len();
        let unrecorded_count = self
            .entries
            .iter()
            .filter(|e| e.exe_state == data::ExeState::Unrecorded)
            .count();

        let summary = match &load_error {
            Some(_) => t.load_failed.to_string(),
            None => self
                .lang
                .summary(total, visible_count, stale_count, unrecorded_count),
        };
        let summary_color = if load_error.is_some() {
            danger
        } else {
            muted_foreground
        };

        let rows: Vec<Div> = self
            .entries
            .iter()
            .filter(|entry| matches_query(entry, &query))
            .map(|entry| {
                let icon = match &entry.icon {
                    Some(image) => img(image.clone())
                        .size_5()
                        .flex_shrink_0()
                        .into_any_element(),
                    None => div()
                        .size_5()
                        .flex_shrink_0()
                        .bg(muted_foreground)
                        .into_any_element(),
                };

                let switch_entity = entity.clone();
                let switch_key = entry.key.clone();
                let toggle = Switch::new(entry_id("promote", &entry.key))
                    .checked(entry.promoted)
                    .small()
                    .accessibility_label(self.lang.switch_a11y(&entry.name))
                    .tooltip(self.lang.switch_tooltip(entry.promoted))
                    .on_change(move |on, _window, app| {
                        let on = *on;
                        let key = switch_key.clone();
                        switch_entity.update(app, |view, cx| view.set_promoted(key, on, cx));
                    });

                let menu_entity = entity.clone();
                let menu_focus = search_focus.clone();
                let menu_lang = self.lang;
                let menu_target = DeleteTarget {
                    key: entry.key.clone(),
                    name: entry.name.clone(),
                    path_text: subtitle(entry),
                };
                let menu_path = (entry.exe_state == data::ExeState::Present)
                    .then(|| PathBuf::from(&entry.path));
                let actions = div().flex().flex_shrink_0().child(
                    Button::new(entry_id("menu", &entry.key))
                        .ghost()
                        .small()
                        .icon(IconName::Ellipsis)
                        .tooltip(t.more_actions)
                        .accessibility_label(self.lang.more_actions_a11y(&entry.name))
                        .dropdown_menu_with_anchor(Anchor::TopRight, move |menu, _window, _cx| {
                            let mut menu = menu;
                            if let Some(path) = menu_path.clone() {
                                menu = menu.item(
                                    PopupMenuItem::new(t.open_location)
                                        .icon(IconName::FolderOpen)
                                        .on_click(move |_event, _window, app| {
                                            app.reveal_path(&path);
                                        }),
                                );
                            }
                            menu.item(
                                PopupMenuItem::new(t.delete)
                                    .icon(IconName::Trash)
                                    .danger()
                                    .on_click({
                                        let entity = menu_entity.clone();
                                        let focus = menu_focus.clone();
                                        let target = menu_target.clone();
                                        move |_event, window, app| {
                                            confirm_delete(
                                                window,
                                                app,
                                                entity.clone(),
                                                focus.clone(),
                                                menu_lang,
                                                target.clone(),
                                            );
                                        }
                                    }),
                            )
                        }),
                );

                // 「未记录」只是拿不到路径，不代表程序被卸载，所以用中性色，
                // 避免和真正的失效条目混成同一个红色告警。
                let meta = match entry.exe_state {
                    data::ExeState::Present => None,
                    data::ExeState::Missing => Some(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .border_1()
                            .border_color(danger)
                            .text_xs()
                            .text_color(danger)
                            .child(t.badge_missing),
                    ),
                    data::ExeState::Unrecorded => Some(
                        div()
                            .flex_shrink_0()
                            .px_2()
                            .border_1()
                            .border_color(muted_foreground)
                            .text_xs()
                            .text_color(muted_foreground)
                            .child(t.badge_unrecorded),
                    ),
                };

                // 失败提示与状态标签同处一行内，复用同一套 badge 样式。
                let failure = failure_for(&failed, &entry.key).map(|msg| {
                    div()
                        .flex_shrink_0()
                        .px_2()
                        .border_1()
                        .border_color(danger)
                        .text_xs()
                        .text_color(danger)
                        .child(msg.to_string())
                });

                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .gap_3()
                    .px_6()
                    .py_2()
                    .border_b_1()
                    .border_color(border)
                    .child(icon)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_2()
                                    .min_w_0()
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .text_base()
                                            .font_semibold()
                                            .text_color(foreground)
                                            .whitespace_nowrap()
                                            .overflow_hidden()
                                            .child(shrink(&entry.name, 40)),
                                    )
                                    .children(meta)
                                    .children(failure),
                            )
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted_foreground)
                                    .whitespace_nowrap()
                                    .overflow_hidden()
                                    .child(shrink(&subtitle(entry), 78)),
                            ),
                    )
                    .child(toggle)
                    .child(actions)
            })
            .collect();

        let empty_state = if rows.is_empty() {
            if let Some(error) = &load_error {
                Some(
                    div()
                        .w_full()
                        .py_12()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_2()
                        .child(div().text_sm().text_color(danger).child(error.clone()))
                        .child(Button::new("retry").label(t.retry).on_click({
                            let entity = entity.clone();
                            move |_event, _window, app| {
                                entity.update(app, |view, cx| view.reload(cx));
                            }
                        })),
                )
            } else {
                let (title, hint) = if total == 0 {
                    (t.empty_title.to_string(), t.empty_hint.to_string())
                } else {
                    (
                        self.lang.no_match_title(&query),
                        t.no_match_hint.to_string(),
                    )
                };
                Some(
                    div()
                        .w_full()
                        .py_12()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_1()
                        .child(div().text_sm().text_color(muted_foreground).child(title))
                        .child(div().text_xs().text_color(muted_foreground).child(hint)),
                )
            }
        } else {
            None
        };

        div()
            .key_context(KEY_CONTEXT)
            .on_action(cx.listener(Self::focus_search))
            .on_action(cx.listener(Self::refresh_tray))
            .on_action(cx.listener(Self::dismiss_search))
            // 点击空白处退出搜索框焦点。输入框、开关、按钮在按下时都会
            // prevent_default，冒泡到这里时据此跳过，避免刚聚焦就被取消。
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _event, window, cx| {
                    if window.default_prevented() {
                        return;
                    }
                    if this.search.focus_handle(cx).is_focused(window) {
                        window.blur(cx);
                    }
                }),
            )
            .size_full()
            .overflow_hidden()
            .flex()
            .flex_col()
            .bg(background)
            .text_color(foreground)
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .px_6()
                    .pt_5()
                    .pb_2()
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap_1()
                            .child(div().text_xl().font_semibold().child(t.heading))
                            .child(div().text_xs().text_color(summary_color).child(summary)),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_shrink_0()
                            .items_center()
                            .gap_2()
                            .child({
                                let lang_entity = entity.clone();
                                let current = self.lang;
                                Button::new("settings")
                                    .ghost()
                                    .small()
                                    .icon(IconName::Settings)
                                    .tooltip(t.settings)
                                    .accessibility_label(t.settings)
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        move |menu, window, cx| {
                                            let lang_entity = lang_entity.clone();
                                            menu.submenu_with_icon(
                                                Some(IconName::Globe.into()),
                                                current.text().language,
                                                window,
                                                cx,
                                                move |menu, _window, _cx| {
                                                    let zh_entity = lang_entity.clone();
                                                    let en_entity = lang_entity.clone();
                                                    menu.item(
                                                        PopupMenuItem::new("简体中文")
                                                            .checked(current == Lang::ZhCn)
                                                            .on_click(
                                                                move |_event, window, app| {
                                                                    zh_entity.update(
                                                                        app,
                                                                        |view, cx| {
                                                                            view.set_lang(
                                                                                Lang::ZhCn,
                                                                                window,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    );
                                                                },
                                                            ),
                                                    )
                                                    .item(
                                                        PopupMenuItem::new("English")
                                                            .checked(current == Lang::En)
                                                            .on_click(
                                                                move |_event, window, app| {
                                                                    en_entity.update(
                                                                        app,
                                                                        |view, cx| {
                                                                            view.set_lang(
                                                                                Lang::En,
                                                                                window,
                                                                                cx,
                                                                            )
                                                                        },
                                                                    );
                                                                },
                                                            ),
                                                    )
                                                },
                                            )
                                            .separator()
                                            .item(
                                                PopupMenuItem::new(current.text().about)
                                                    .icon(IconName::Info)
                                                    .on_click(move |_event, window, app| {
                                                        open_about(window, app, current)
                                                    }),
                                            )
                                        },
                                    )
                            })
                            .child({
                                let bulk_entity = entity.clone();
                                let bulk_focus = search_focus.clone();
                                let bulk_lang = self.lang;
                                Button::new("bulk-actions")
                                    .ghost()
                                    .small()
                                    .label(t.bulk_actions)
                                    .dropdown_menu_with_anchor(
                                        Anchor::TopRight,
                                        move |menu, _window, _cx| {
                                            let mut menu = menu;
                                            let show_entity = bulk_entity.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(t.show_all)
                                                    .icon(IconName::Eye)
                                                    .on_click(move |_event, _window, app| {
                                                        show_entity.update(app, |view, cx| {
                                                            view.set_all_promoted(true, cx)
                                                        });
                                                    }),
                                            );
                                            let hide_entity = bulk_entity.clone();
                                            menu = menu.item(
                                                PopupMenuItem::new(t.hide_all)
                                                    .icon(IconName::EyeOff)
                                                    .on_click(move |_event, _window, app| {
                                                        hide_entity.update(app, |view, cx| {
                                                            view.set_all_promoted(false, cx)
                                                        });
                                                    }),
                                            );
                                            menu = menu.separator();
                                            let clean_entity = bulk_entity.clone();
                                            let clean_focus = bulk_focus.clone();
                                            let clean_names = stale_names.clone();
                                            menu.item(
                                                PopupMenuItem::new(
                                                    bulk_lang.cleanup_label(stale_count),
                                                )
                                                .icon(IconName::Trash)
                                                .danger()
                                                .disabled(stale_count == 0)
                                                .on_click(move |_event, window, app| {
                                                    confirm_clean_stale(
                                                        window,
                                                        app,
                                                        clean_entity.clone(),
                                                        clean_focus.clone(),
                                                        bulk_lang,
                                                        clean_names.clone(),
                                                    );
                                                }),
                                            )
                                        },
                                    )
                            })
                            .child({
                                let refresh_entity = entity.clone();
                                Button::new("refresh")
                                    .ghost()
                                    .small()
                                    .icon(IconName::RefreshCw)
                                    .tooltip(t.refresh_tooltip)
                                    .accessibility_label(t.refresh_label)
                                    .on_click(move |_event, _window, app| {
                                        refresh_entity.update(app, |view, cx| view.reload(cx));
                                    })
                            }),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .px_6()
                    .py_3()
                    .child(Input::new(&self.search).cleanable(true)),
            )
            .child(
                div()
                    .id("tray-list")
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scrollbar()
                    .children(rows)
                    .children(empty_state),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{entry_id, failure_for, matches_query, stale_keys, subtitle};
    use crate::data::{ExeState, TrayEntry, UNRECOGNIZED_NAME};
    use crate::i18n::{FailureOp, Lang};
    use gpui_kit::ElementId;

    fn entry(name: &str, path: &str) -> TrayEntry {
        TrayEntry {
            key: "1".into(),
            name: name.into(),
            path: path.into(),
            promoted: true,
            exe_state: ExeState::Present,
            icon: None,
        }
    }

    /// Explorer 没写出 ExecutablePath 的条目（迅雷就是这种）。
    fn unrecorded() -> TrayEntry {
        TrayEntry {
            key: "2094552740223929751".into(),
            name: UNRECOGNIZED_NAME.into(),
            path: String::new(),
            promoted: true,
            exe_state: ExeState::Unrecorded,
            icon: None,
        }
    }

    #[test]
    fn empty_query_keeps_everything() {
        assert!(matches_query(&entry("QQ", r"C:\a\QQ.exe"), ""));
    }

    #[test]
    fn matches_by_name_case_insensitively() {
        let e = entry("Qoder CN", r"C:\IDE\Qoder CN\Qoder CN.exe");
        assert!(matches_query(&e, "qoder"));
        assert!(matches_query(&e, "CN"));
    }

    #[test]
    fn matches_by_path_when_name_misses() {
        let e = entry("白鲸加速器", r"C:\Apps\Whale.exe");
        assert!(matches_query(&e, "whale"));
        assert!(!matches_query(&e, "steam"));
    }

    #[test]
    fn unrecorded_entry_is_locatable_by_registry_key() {
        let e = unrecorded();
        assert_eq!(
            subtitle(&e),
            r"HKCU\Control Panel\NotifyIconSettings\2094552740223929751"
        );
        assert!(matches_query(&e, "2094552740223929751"));
    }

    #[test]
    fn summary_only_reports_broken_dimensions() {
        assert_eq!(
            Lang::ZhCn.summary(36, 19, 0, 0),
            "共 36 个 · 直接显示 19 个 · 隐藏 17 个"
        );
        assert_eq!(
            Lang::ZhCn.summary(36, 19, 0, 1),
            "共 36 个 · 直接显示 19 个 · 隐藏 17 个 · 未识别 1 个"
        );
        assert_eq!(
            Lang::ZhCn.summary(36, 19, 2, 1),
            "共 36 个 · 直接显示 19 个 · 隐藏 17 个 · 失效 2 个 · 未识别 1 个"
        );
    }

    #[test]
    fn failure_message_names_the_operation_and_the_cause() {
        let err = std::io::Error::new(std::io::ErrorKind::PermissionDenied, "拒绝访问");
        assert_eq!(
            Lang::ZhCn.failure(FailureOp::Toggle, &err),
            "切换失败：拒绝访问"
        );
    }

    #[test]
    fn failure_only_shows_on_the_row_that_failed() {
        let failed: Option<(String, String)> = Some(("7".into(), "切换失败：x".into()));
        assert_eq!(failure_for(&failed, "7"), Some("切换失败：x"));
        assert_eq!(failure_for(&failed, "9"), None);
        assert_eq!(failure_for(&None, "7"), None);
    }

    #[test]
    fn stale_keys_cover_only_missing_programs() {
        let mut present = entry("A", r"C:\a.exe");
        present.key = "11".into();
        let mut missing = entry("B", r"C:\b.exe");
        missing.key = "22".into();
        missing.exe_state = ExeState::Missing;
        let entries = vec![present, missing, unrecorded()];
        assert_eq!(stale_keys(&entries), vec!["22".to_string()]);
    }

    #[test]
    fn element_ids_follow_the_registry_key_not_list_position() {
        let a = entry_id("promote", "2094552740223929751");
        let b = entry_id("promote", "2094552740223929751");
        assert_eq!(a, b);
        assert_eq!(
            a,
            ElementId::NamedInteger("promote".into(), 2094552740223929751)
        );
        assert_ne!(a, entry_id("menu", "2094552740223929751"));
    }
}
