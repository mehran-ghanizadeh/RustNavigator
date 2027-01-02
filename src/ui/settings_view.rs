use crate::core::backup::BookmarkImportMode;
use crate::core::downloads::{
    aggregate_progress, download_file_name, eta_seconds, format_bytes, format_eta, format_speed,
    progress_fraction,
};
use crate::core::models::{
    DownloadState, IpProxyType, ProxyMode, StartupBehavior, TabLayout, ThemeMode, UiDensity,
};
use crate::core::web_fonts::{normalize_host, BUNDLED_FONTS};
use crate::platform::theme::{ThemePalette, ACCENT_SWATCHES};
use crate::ui::browser_view::{BrowserView, SettingsSection};
use crate::ui::icons::{
    svg_icon, ICON_ARROW_LEFT, ICON_CHECK, ICON_CHEVRON_DOWN, ICON_CLOCK, ICON_DOWNLOAD,
    ICON_PALETTE, ICON_SHIELD, ICON_SLIDERS, ICON_TYPE,
};
use gpui::prelude::*;
use gpui::{div, px, rgb, rgba, Context, MouseButton, ScrollDelta, ScrollEvent, SharedString};

fn section_label(s: SettingsSection) -> &'static str {
    match s {
        SettingsSection::General => "General",
        SettingsSection::Appearance => "Appearance",
        SettingsSection::Fonts => "Fonts",
        SettingsSection::Proxy => "Proxy",
        SettingsSection::Downloads => "Downloads",
        SettingsSection::History => "History",
    }
}

fn section_icon(s: SettingsSection) -> &'static str {
    match s {
        SettingsSection::General => ICON_SLIDERS,
        SettingsSection::Appearance => ICON_PALETTE,
        SettingsSection::Fonts => ICON_TYPE,
        SettingsSection::Proxy => ICON_SHIELD,
        SettingsSection::Downloads => ICON_DOWNLOAD,
        SettingsSection::History => ICON_CLOCK,
    }
}

fn card(p: ThemePalette) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.0))
        .p(px(16.0))
        .bg(p.panel_bg)
        .border_1()
        .border_color(p.border)
        .rounded(px(8.0))
}

fn checkbox_row(
    id: &'static str,
    label: &'static str,
    desc: &'static str,
    checked: bool,
    p: ThemePalette,
    on_toggle: impl Fn(&mut BrowserView, &mut Context<BrowserView>) + 'static,
    cx: &mut Context<BrowserView>,
) -> impl IntoElement {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.0))
        .py(px(4.0))
        .cursor_pointer()
        .on_click(cx.listener(move |this, _, _window, cx| {
            on_toggle(this, cx);
        }))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.chrome_fg)
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted_fg)
                        .child(desc),
                ),
        )
        .child(
            div()
                .w(px(18.0))
                .h(px(18.0))
                .rounded(px(4.0))
                .border_1()
                .border_color(if checked { p.accent } else { p.field_border })
                .bg(if checked { p.accent } else { p.field_bg })
                .flex()
                .items_center()
                .justify_center()
                .when(checked, |this| {
                    this.child(svg_icon(ICON_CHECK, 13.0, p.tab_selected_fg))
                }),
        )
}

fn pill_button(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    active: bool,
    p: ThemePalette,
    on_click: impl Fn(&mut BrowserView, &mut Context<BrowserView>) + 'static,
    cx: &mut Context<BrowserView>,
) -> gpui::AnyElement {
    let id_s: SharedString = id.into();
    let label_s: SharedString = label.into();
    div()
        .id(id_s)
        .px(px(12.0))
        .py(px(5.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(if active { p.accent } else { p.border })
        .bg(if active { p.accent } else { p.field_bg })
        .text_color(if active {
            p.tab_selected_fg
        } else {
            p.chrome_fg
        })
        .text_size(px(12.0))
        .cursor_pointer()
        .hover(move |s| {
            if active {
                s
            } else {
                s.bg(p.title_hover)
            }
        })
        .on_click(cx.listener(move |this, _, _window, cx| {
            on_click(this, cx);
        }))
        .child(label_s)
        .into_any_element()
}

pub fn render_settings_page(
    view: &BrowserView,
    cx: &mut Context<BrowserView>,
) -> impl IntoElement {
    let p = view.palette;
    let sections = [
        SettingsSection::General,
        SettingsSection::Appearance,
        SettingsSection::Fonts,
        SettingsSection::Proxy,
        SettingsSection::Downloads,
        SettingsSection::History,
    ];

    let sidebar = div()
        .w(px(196.0))
        .h_full()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .bg(p.panel_bg)
        .border_r_1()
        .border_color(p.border)
        .p(px(10.0))
        .gap(px(4.0))
        .when(!view.settings.tabs_enabled, |this| {
            this.child(
                div()
                    .id("settings_back_btn")
                    .flex()
                    .items_center()
                    .gap(px(6.0))
                    .px(px(10.0))
                    .py(px(6.0))
                    .mb(px(6.0))
                    .rounded(px(5.0))
                    .bg(p.field_bg)
                    .border_1()
                    .border_color(p.border)
                    .text_size(px(12.0))
                    .text_color(p.chrome_fg)
                    .cursor_pointer()
                    .hover(move |s| s.bg(p.title_hover))
                    .on_click(cx.listener(|this, _, _w, cx| {
                        this.close_settings(cx);
                    }))
                    .child(svg_icon(ICON_ARROW_LEFT, 14.0, p.chrome_fg))
                    .child("Back"),
            )
        })
        .child(
            div()
                .px(px(10.0))
                .py(px(6.0))
                .text_size(px(11.0))
                .text_color(p.muted_fg)
                .child("SETTINGS"),
        )
        .children(sections.into_iter().map(|sec| {
            let active = view.settings_section == sec;
            div()
                .id(SharedString::from(format!("sec_{:?}", sec)))
                .flex()
                .items_center()
                .gap(px(9.0))
                .px(px(10.0))
                .py(px(7.0))
                .rounded(px(6.0))
                .cursor_pointer()
                .bg(if active { p.accent } else { gpui::rgba(0x00000000) })
                .text_color(if active {
                    p.tab_selected_fg
                } else {
                    p.chrome_fg
                })
                .text_size(px(12.5))
                .hover(move |s| if active { s } else { s.bg(p.title_hover) })
                .on_click(cx.listener(move |this, _, _w, cx| {
                    this.settings_section = sec;
                    cx.notify();
                }))
                .child(svg_icon(
                    section_icon(sec),
                    16.0,
                    if active { p.tab_selected_fg } else { p.chrome_fg },
                ))
                .child(section_label(sec))
        }));

    let body = match view.settings_section {
        SettingsSection::General => render_general(view, cx).into_any_element(),
        SettingsSection::Appearance => render_appearance(view, cx).into_any_element(),
        SettingsSection::Fonts => render_fonts(view, cx).into_any_element(),
        SettingsSection::Proxy => render_proxy(view, cx).into_any_element(),
        SettingsSection::Downloads => render_downloads(view, cx).into_any_element(),
        SettingsSection::History => render_history(view, cx).into_any_element(),
    };

    div()
        .flex()
        .size_full()
        .bg(p.window_bg)
        .child(sidebar)
        .child(
            div()
                .id("settings_scroll_area")
                .flex_1()
                .h_full()
                .overflow_y_scroll()
                .p(px(26.0))
                .child(
                    div()
                        .max_w(px(680.0))
                        .flex()
                        .flex_col()
                        .gap(px(16.0))
                        .child(body),
                ),
        )
}

fn render_general(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    let startup = view.settings.startup_behavior;
    let is_embedded = view.is_embedded();
    let update_status = view.update_status.clone();
    let checking = view.update_checking;
    let downloading = view.update_downloading;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(16.0))
                .text_color(p.chrome_fg)
                .child("General"),
        )
        .child(
            card(p)
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.chrome_fg)
                        .child("On startup"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted_fg)
                        .child("Choose whether to restore tabs from your previous session or open the home page"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(pill_button(
                            "startup_restore",
                            "Restore previous session",
                            startup == StartupBehavior::Restore,
                            p,
                            |this, cx| {
                                this.settings.startup_behavior = StartupBehavior::Restore;
                                this.save_and_apply_settings(cx);
                            },
                            cx,
                        ))
                        .child(pill_button(
                            "startup_home",
                            "Open home page",
                            startup == StartupBehavior::Home,
                            p,
                            |this, cx| {
                                this.settings.startup_behavior = StartupBehavior::Home;
                                this.save_and_apply_settings(cx);
                            },
                            cx,
                        )),
                ),
        )
        .child(card(p).child(checkbox_row(
            "chk_mobile_view",
            "Mobile view (responsive)",
            "Use Android Pixel 7 user-agent and mobile touch emulation on pages",
            view.settings.mobile_view,
            p,
            |this, cx| {
                this.settings.mobile_view = !this.settings.mobile_view;
                this.save_and_apply_settings(cx);
            },
            cx,
        )))
        .when(!is_embedded, |this| {
            this.child(
                card(p)
                    .child(
                        div()
                            .text_size(px(13.0))
                            .text_color(p.chrome_fg)
                            .child(format!(
                                "Updates (v{})",
                                crate::core::updater::CURRENT_VERSION
                            )),
                    )
                    .child(checkbox_row(
                        "chk_auto_updates",
                        "Check for updates automatically",
                        "Check GitHub Releases once a day on startup",
                        view.settings.auto_check_updates,
                        p,
                        |this, cx| {
                            this.settings.auto_check_updates = !this.settings.auto_check_updates;
                            this.save_and_apply_settings(cx);
                        },
                        cx,
                    ))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.0))
                            .pt(px(4.0))
                            .child(pill_button(
                                "btn_check_updates",
                                if checking {
                                    "Checking..."
                                } else if downloading {
                                    "Updating..."
                                } else {
                                    "Check for updates"
                                },
                                false,
                                p,
                                |this, cx| {
                                    this.trigger_update_check(true, cx);
                                },
                                cx,
                            ))
                            .when(!update_status.is_empty(), |d| {
                                d.child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.muted_fg)
                                        .child(update_status),
                                )
                            }),
                    ),
            )
        })
        .child(
            card(p)
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.chrome_fg)
                        .child("Export and import"),
                )
                .child(
                    div()
                        .text_size(px(11.0))
                        .text_color(p.muted_fg)
                        .child("Move settings, bookmarks and per-site zoom to another system. Saved proxy passwords are never exported."),
                )
                .child(checkbox_row(
                    "chk_backup_history",
                    "Include browsing history",
                    "Also write the browsing history into the backup file",
                    view.backup_include_history,
                    p,
                    |this, cx| {
                        this.backup_include_history = !this.backup_include_history;
                        cx.notify();
                    },
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(8.0))
                        .pt(px(4.0))
                        .child(pill_button("btn_export_backup", "Export\u{2026}", false, p, |this, cx| {
                            this.export_backup(cx);
                        }, cx))
                        .child(pill_button("btn_import_backup", "Import\u{2026}", false, p, |this, cx| {
                            this.import_backup(cx);
                        }, cx))
                        .child(div().w(px(8.0)))
                        .child(pill_button("btn_export_bm_html", "Export bookmarks", false, p, |this, cx| {
                            this.export_bookmarks_html(cx);
                        }, cx))
                        .child(pill_button("btn_import_bm_html", "Import bookmarks", false, p, |this, cx| {
                            this.import_bookmarks_html(cx);
                        }, cx)),
                )
                .when_some(view.pending_import.as_ref(), |this, b| {
                    let mut lines = vec![
                        format!("Backup from RustNavigator {}", if b.app_version.is_empty() { "(unknown version)".to_string() } else { b.app_version.clone() }),
                        format!("Bookmarks: {}", b.bookmarks.len()),
                        format!("Per-site zoom entries: {}", b.site_zoom.len()),
                        format!("Settings: {}", if b.settings.is_some() { "included" } else { "not included" }),
                    ];
                    if let Some(h) = &b.history {
                        lines.push(format!("History entries: {}", h.len()));
                    }
                    this.child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(4.0))
                            .p(px(10.0))
                            .rounded(px(6.0))
                            .bg(p.field_bg)
                            .border_1()
                            .border_color(p.border)
                            .children(lines.into_iter().enumerate().map(|(i, l)| {
                                div()
                                    .text_size(px(if i == 0 { 12.5 } else { 11.5 }))
                                    .text_color(if i == 0 { p.chrome_fg } else { p.muted_fg })
                                    .child(l)
                            }))
                            .child(
                                div()
                                    .flex()
                                    .flex_wrap()
                                    .gap(px(8.0))
                                    .pt(px(6.0))
                                    .child(pill_button("btn_import_merge", "Merge bookmarks", true, p, |this, cx| {
                                        this.apply_pending_import(BookmarkImportMode::Merge, cx);
                                    }, cx))
                                    .child(pill_button("btn_import_replace", "Replace bookmarks", false, p, |this, cx| {
                                        this.apply_pending_import(BookmarkImportMode::Replace, cx);
                                    }, cx))
                                    .child(pill_button("btn_import_cancel", "Cancel", false, p, |this, cx| {
                                        this.cancel_pending_import(cx);
                                    }, cx)),
                            ),
                    )
                })
                .when(!view.backup_status.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.muted_fg)
                            .child(view.backup_status.clone()),
                    )
                }),
        )
}

fn render_appearance(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    let theme_mode = view.settings.theme_mode();
    let tab_layout = view.settings.tab_layout_enum();
    let ui_density = view.settings.ui_density;
    let zoom_pct = (view.settings.default_zoom * 100.0).round() as i32;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(16.0))
                .text_color(p.chrome_fg)
                .child("Appearance"),
        )
        .child(
            card(p)
                .when(!view.is_embedded(), |this| {
                    this.child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.chrome_fg)
                                    .child("Theme"),
                            )
                            .child(
                                div()
                                    .flex()
                                    .gap(px(6.0))
                                    .child(pill_button(
                                        "theme_sys",
                                        "System",
                                        theme_mode == ThemeMode::System,
                                        p,
                                        |this, cx| this.set_theme_mode(ThemeMode::System, cx),
                                        cx,
                                    ))
                                    .child(pill_button(
                                        "theme_light",
                                        "Light",
                                        theme_mode == ThemeMode::Light,
                                        p,
                                        |this, cx| this.set_theme_mode(ThemeMode::Light, cx),
                                        cx,
                                    ))
                                    .child(pill_button(
                                        "theme_dark",
                                        "Dark",
                                        theme_mode == ThemeMode::Dark,
                                        p,
                                        |this, cx| this.set_theme_mode(ThemeMode::Dark, cx),
                                        cx,
                                    )),
                            ),
                    )
                    .child(div().h(px(1.0)).bg(p.border))
                })
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.chrome_fg)
                                .child("Tab layout"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(pill_button(
                                    "layout_horiz",
                                    "Horizontal",
                                    tab_layout == TabLayout::Horizontal,
                                    p,
                                    |this, cx| this.set_tab_layout(TabLayout::Horizontal, cx),
                                    cx,
                                ))
                                .child(pill_button(
                                    "layout_vert",
                                    "Vertical",
                                    tab_layout == TabLayout::Vertical,
                                    p,
                                    |this, cx| this.set_tab_layout(TabLayout::Vertical, cx),
                                    cx,
                                )),
                        ),
                )
                .child(div().h(px(1.0)).bg(p.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.chrome_fg)
                                .child("Density"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(pill_button(
                                    "density_compact",
                                    "Compact",
                                    ui_density == UiDensity::Compact,
                                    p,
                                    |this, cx| this.set_ui_density(UiDensity::Compact, cx),
                                    cx,
                                ))
                                .child(pill_button(
                                    "density_comfort",
                                    "Comfort",
                                    ui_density == UiDensity::Comfort,
                                    p,
                                    |this, cx| this.set_ui_density(UiDensity::Comfort, cx),
                                    cx,
                                )),
                        ),
                )
                .child(div().h(px(1.0)).bg(p.border))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(2.0))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(p.chrome_fg)
                                                .child("UI Font"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(11.0))
                                                .text_color(p.muted_fg)
                                                .child("Font family used across the browser interface"),
                                        ),
                                )
                                .child(
                                    div()
                                        .id("ui_font_dropdown_btn")
                                        .w(px(220.0))
                                        .h(px(30.0))
                                        .px(px(10.0))
                                        .rounded(px(5.0))
                                        .bg(p.field_bg)
                                        .border_1()
                                        .border_color(if view.ui_font_dropdown_open {
                                            p.accent
                                        } else {
                                            p.field_border
                                        })
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(8.0))
                                        .cursor_pointer()
                                        .hover(move |s| s.bg(p.title_hover))
                                        .on_click(cx.listener(|this, _, _w, cx| {
                                            this.ui_font_dropdown_open = !this.ui_font_dropdown_open;
                                            if this.ui_font_dropdown_open {
                                                // Auto-scroll so the currently selected font is visible
                                                const ITEM_STEP: f32 = 28.0;
                                                const VIEWPORT_H: f32 = 220.0;
                                                let total_h = (this.available_ui_fonts.len() as f32) * ITEM_STEP + 8.0;
                                                let max_scroll = (total_h - VIEWPORT_H).max(0.0);
                                                if let Some(idx) = this
                                                    .available_ui_fonts
                                                    .iter()
                                                    .position(|f| f.eq_ignore_ascii_case(&this.settings.ui_font))
                                                {
                                                    let target = (idx as f32) * ITEM_STEP - (VIEWPORT_H / 2.0) + (ITEM_STEP / 2.0);
                                                    this.ui_font_scroll_y = target.clamp(0.0, max_scroll);
                                                } else {
                                                    this.ui_font_scroll_y = 0.0;
                                                }
                                            }
                                            cx.notify();
                                        }))
                                        .child(
                                            div()
                                                .text_size(px(12.5))
                                                .text_color(p.chrome_fg)
                                                .truncate()
                                                .child(view.settings.ui_font.clone()),
                                        )
                                        .child(svg_icon(ICON_CHEVRON_DOWN, 15.0, p.muted_fg)),
                                ),
                        )
                        .when(view.ui_font_dropdown_open, |this| {
                            const VIEWPORT_H: f32 = 220.0;
                            const ITEM_H: f32 = 26.0;
                            const ITEM_GAP: f32 = 2.0;
                            const ITEM_STEP: f32 = ITEM_H + ITEM_GAP;
                            const PAD: f32 = 4.0;

                            let cur_font = view.settings.ui_font.clone();
                            let count = view.available_ui_fonts.len();
                            let total_h = (count as f32) * ITEM_STEP + PAD * 2.0;
                            let box_h = VIEWPORT_H.min(total_h);
                            let max_scroll = (total_h - box_h).max(0.0);
                            let scroll_y = view.ui_font_scroll_y.clamp(0.0, max_scroll);

                            // Visible slice for smooth scrolling even with hundreds of system fonts
                            let start_idx = ((scroll_y - PAD).max(0.0) / ITEM_STEP).floor() as usize;
                            let start_idx = start_idx.saturating_sub(1).min(count);
                            let visible_rows = (box_h / ITEM_STEP).ceil() as usize + 3;
                            let end_idx = (start_idx + visible_rows).min(count);
                            let top_spacer = (start_idx as f32) * ITEM_STEP;

                            let track_h = (box_h - 8.0).max(20.0);
                            let thumb_h = if total_h > 0.0 {
                                ((box_h / total_h) * track_h).clamp(24.0, track_h)
                            } else {
                                track_h
                            };
                            let thumb_y = if max_scroll > 0.0 {
                                (scroll_y / max_scroll) * (track_h - thumb_h)
                            } else {
                                0.0
                            };

                            this.child(
                                div()
                                    .flex()
                                    .justify_end()
                                    .child(
                                        div()
                                            .id("ui_font_dropdown_list")
                                            .relative()
                                            .w(px(220.0))
                                            .h(px(box_h))
                                            .overflow_hidden()
                                            .bg(p.field_bg)
                                            .border_1()
                                            .border_color(p.border)
                                            .rounded(px(6.0))
                                            .shadow_md()
                                            .on_scroll(cx.listener(
                                                move |this, ev: &ScrollEvent, _w, cx| {
                                                    cx.stop_propagation();
                                                    let dy = match ev.delta {
                                                        ScrollDelta::Lines(pt) => pt.y * 36.0,
                                                        ScrollDelta::Pixels(pt) => f32::from(pt.y),
                                                    };
                                                    this.ui_font_scroll_y = (this.ui_font_scroll_y - dy)
                                                        .clamp(0.0, max_scroll);
                                                    cx.notify();
                                                },
                                            ))
                                            .child(
                                                div()
                                                    .w_full()
                                                    .pt(px(PAD))
                                                    .pl(px(PAD))
                                                    .pr(px(if max_scroll > 0.0 { 13.0 } else { PAD }))
                                                    .mt(px(-scroll_y))
                                                    .flex()
                                                    .flex_col()
                                                    .gap(px(ITEM_GAP))
                                                    .when(top_spacer > 0.0, |el| {
                                                        el.child(div().h(px(top_spacer)).flex_shrink_0())
                                                    })
                                                    .children(
                                                        view.available_ui_fonts[start_idx..end_idx]
                                                            .iter()
                                                            .enumerate()
                                                            .map(|(offset, fname)| {
                                                                let i = start_idx + offset;
                                                                let name = fname.clone();
                                                                let selected =
                                                                    cur_font.eq_ignore_ascii_case(&name);
                                                                div()
                                                                    .id(SharedString::from(format!(
                                                                        "uifont_opt_{i}"
                                                                    )))
                                                                    .h(px(ITEM_H))
                                                                    .flex_shrink_0()
                                                                    .px(px(8.0))
                                                                    .rounded(px(4.0))
                                                                    .bg(if selected {
                                                                        p.accent
                                                                    } else {
                                                                        rgba(0x00000000)
                                                                    })
                                                                    .text_color(if selected {
                                                                        p.tab_selected_fg
                                                                    } else {
                                                                        p.chrome_fg
                                                                    })
                                                                    .text_size(px(12.0))
                                                                    .font_family(SharedString::from(
                                                                        name.clone(),
                                                                    ))
                                                                    .flex()
                                                                    .items_center()
                                                                    .justify_between()
                                                                    .cursor_pointer()
                                                                    .hover(move |s| {
                                                                        if selected {
                                                                            s
                                                                        } else {
                                                                            s.bg(p.title_hover)
                                                                        }
                                                                    })
                                                                    .on_click(cx.listener(
                                                                        move |this, _, _w, cx| {
                                                                            this.settings.ui_font =
                                                                                name.clone();
                                                                            this.ui_font_dropdown_open =
                                                                                false;
                                                                            this.save_and_apply_settings(
                                                                                cx,
                                                                            );
                                                                        },
                                                                    ))
                                                                    .child(
                                                                        div()
                                                                            .flex_1()
                                                                            .min_w_0()
                                                                            .truncate()
                                                                            .child(fname.clone()),
                                                                    )
                                                                    .when(selected, |el| {
                                                                        el.child(svg_icon(
                                                                            ICON_CHECK,
                                                                            13.0,
                                                                            p.tab_selected_fg,
                                                                        ))
                                                                    })
                                                            }),
                                                    ),
                                            )
                                            .when(max_scroll > 0.0, |el| {
                                                el.child(
                                                    div()
                                                        .id("ui_font_scrollbar")
                                                        .absolute()
                                                        .top(px(4.0))
                                                        .bottom(px(4.0))
                                                        .right(px(3.0))
                                                        .w(px(6.0))
                                                        .rounded(px(3.0))
                                                        .bg(rgba(0x88888824))
                                                        .flex()
                                                        .flex_col()
                                                        .child(
                                                            div()
                                                                .id("ui_font_sb_up")
                                                                .w_full()
                                                                .h(px(thumb_y))
                                                                .flex_shrink_0()
                                                                .cursor_pointer()
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, _w, cx| {
                                                                            cx.stop_propagation();
                                                                            this.ui_font_scroll_y =
                                                                                (this.ui_font_scroll_y
                                                                                    - VIEWPORT_H
                                                                                        * 0.8)
                                                                                    .clamp(
                                                                                        0.0,
                                                                                        max_scroll,
                                                                                    );
                                                                            cx.notify();
                                                                        },
                                                                    ),
                                                                ),
                                                        )
                                                        .child(
                                                            div()
                                                                .w_full()
                                                                .h(px(thumb_h))
                                                                .flex_shrink_0()
                                                                .rounded(px(3.0))
                                                                .bg(p.muted_fg),
                                                        )
                                                        .child(
                                                            div()
                                                                .id("ui_font_sb_down")
                                                                .w_full()
                                                                .flex_1()
                                                                .cursor_pointer()
                                                                .on_mouse_down(
                                                                    MouseButton::Left,
                                                                    cx.listener(
                                                                        move |this, _, _w, cx| {
                                                                            cx.stop_propagation();
                                                                            this.ui_font_scroll_y =
                                                                                (this.ui_font_scroll_y
                                                                                    + VIEWPORT_H
                                                                                        * 0.8)
                                                                                    .clamp(
                                                                                        0.0,
                                                                                        max_scroll,
                                                                                    );
                                                                            cx.notify();
                                                                        },
                                                                    ),
                                                                ),
                                                        ),
                                                )
                                            }),
                                    ),
                            )
                        }),
                )
                .child(div().h(px(1.0)).bg(p.border))
                .child(checkbox_row(
                    "chk_show_tabs",
                    "Show tabs",
                    "Uncheck for compact single-window mode",
                    view.settings.tabs_enabled,
                    p,
                    |this, cx| {
                        this.settings.tabs_enabled = !this.settings.tabs_enabled;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                ))
                .child(checkbox_row(
                    "chk_show_bookmarks",
                    "Show bookmarks bar",
                    "Display saved bookmarks under the toolbar",
                    view.settings.show_bookmarks_bar,
                    p,
                    |this, cx| {
                        this.settings.show_bookmarks_bar = !this.settings.show_bookmarks_bar;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                ))
                .child(checkbox_row(
                    "chk_show_toolbar",
                    "Show toolbar",
                    "When hidden, navigation controls move to the ⋮ menu in the titlebar",
                    view.settings.show_toolbar,
                    p,
                    |this, cx| {
                        this.settings.show_toolbar = !this.settings.show_toolbar;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                ))
                .child(checkbox_row(
                    "chk_ptr",
                    "Pull to refresh",
                    "Pull down 80px at the top of a page to reload",
                    view.settings.pull_to_refresh,
                    p,
                    |this, cx| {
                        this.settings.pull_to_refresh = !this.settings.pull_to_refresh;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                )),
        )
        .child(
            card(p).child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.0))
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(p.chrome_fg)
                                    .child(format!("Default zoom ({zoom_pct}%)")),
                            )
                            .child(
                                div()
                                    .text_size(px(11.0))
                                    .text_color(p.muted_fg)
                                    .child("Range: 50% – 200%"),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(6.0))
                            .child(pill_button(
                                "zoom_minus",
                                "−",
                                false,
                                p,
                                |this, cx| this.adjust_zoom(-0.1, cx),
                                cx,
                            ))
                            .child(pill_button(
                                "zoom_100",
                                "100%",
                                zoom_pct == 100,
                                p,
                                |this, cx| this.set_zoom(1.0, cx),
                                cx,
                            ))
                            .child(pill_button(
                                "zoom_plus",
                                "+",
                                false,
                                p,
                                |this, cx| this.adjust_zoom(0.1, cx),
                                cx,
                            )),
                    ),
            ),
        )
        .when(!view.is_embedded(), |this| {
            this.child(
                card(p)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.chrome_fg)
                            .child("Accent color"),
                    )
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.0))
                        .children(ACCENT_SWATCHES.iter().enumerate().map(|(idx, &hex)| {
                            let val = crate::platform::theme::parse_hex_color(hex)
                                .unwrap_or(0x0078D4);
                            let selected = view.settings.accent_color.eq_ignore_ascii_case(hex);
                            div()
                                .id(SharedString::from(format!("swatch_{idx}")))
                                .w(px(24.0))
                                .h(px(24.0))
                                .rounded(px(5.0))
                                .bg(rgb(val))
                                .border_2()
                                .border_color(if selected {
                                    p.chrome_fg
                                } else {
                                    gpui::rgba(0x00000000)
                                })
                                .cursor_pointer()
                                .on_click(cx.listener(move |this, _, _w, cx| {
                                    this.apply_accent_hex(hex, cx);
                                }))
                        })),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(div().w(px(140.0)).child(view.accent_input.clone()))
                        .child(pill_button(
                            "accent_apply",
                            "Apply",
                            true,
                            p,
                            |this, cx| {
                                let raw = this.accent_input.read(cx).value().to_string();
                                this.apply_custom_accent(&raw, cx);
                            },
                            cx,
                        ))
                        .child(pill_button(
                            "accent_system",
                            "System",
                            view.settings.accent_color.is_empty(),
                            p,
                            |this, cx| this.apply_accent_hex("", cx),
                            cx,
                        )),
                )
                .when_some(view.accent_error.clone(), |this, err| {
                    this.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(rgb(0xE81123))
                            .child(err),
                    )
                }),
            )
        })
}

fn render_fonts(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    let current_host = normalize_host(&view.last_browsed_host);
    let current_rule = view
        .settings
        .web_font
        .per_site
        .iter()
        .find(|r| normalize_host(&r.host) == current_host)
        .map(|r| r.font.clone());

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(16.0))
                .text_color(p.chrome_fg)
                .child("Fonts"),
        )
        .child(
            card(p)
                .child(checkbox_row(
                    "chk_web_fonts",
                    "Change web page fonts",
                    "Applies bundled Persian/Arabic web fonts via https://fontara.local/ while preserving icons, code, and SVG",
                    view.settings.web_font.enabled,
                    p,
                    |this, cx| {
                        this.settings.web_font.enabled = !this.settings.web_font.enabled;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                ))
                .child(div().h(px(1.0)).bg(p.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.chrome_fg)
                                .child("Default font"),
                        )
                        .child(
                            div().flex().gap(px(6.0)).children({
                                let mut btns = Vec::new();
                                for &(name, _) in BUNDLED_FONTS {
                                    let active = view
                                        .settings
                                        .web_font
                                        .default_font
                                        .eq_ignore_ascii_case(name);
                                    btns.push(pill_button(
                                        format!("dfont_{name}"),
                                        name,
                                        active,
                                        p,
                                        move |this, cx| {
                                            this.settings.web_font.default_font = name.to_string();
                                            this.save_and_apply_settings(cx);
                                        },
                                        cx,
                                    ));
                                }
                                btns
                            }),
                        ),
                ),
        )
        .when(!current_host.is_empty(), |this| {
            let host_for_default = current_host.clone();
            let host_for_off = current_host.clone();
            this.child(
                card(p)
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(p.chrome_fg)
                            .child(format!("This site ({current_host})")),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.0))
                            .child(pill_button(
                                "site_font_default",
                                "Default",
                                current_rule.is_none(),
                                p,
                                move |this, cx| {
                                    this.set_site_font_rule(&host_for_default, None, cx);
                                },
                                cx,
                            ))
                            .child(pill_button(
                                "site_font_off",
                                "Off",
                                current_rule
                                    .as_deref()
                                    .map(|f| f.eq_ignore_ascii_case("off") || f.is_empty())
                                    .unwrap_or(false),
                                p,
                                move |this, cx| {
                                    this.set_site_font_rule(&host_for_off, Some("Off"), cx);
                                },
                                cx,
                            ))
                            .children({
                                let mut btns = Vec::new();
                                for &(name, _) in BUNDLED_FONTS {
                                    let h = current_host.clone();
                                    let active = current_rule
                                        .as_deref()
                                        .map(|f| f.eq_ignore_ascii_case(name))
                                        .unwrap_or(false);
                                    btns.push(pill_button(
                                        format!("site_font_{name}"),
                                        name,
                                        active,
                                        p,
                                        move |this, cx| {
                                            this.set_site_font_rule(&h, Some(name), cx);
                                        },
                                        cx,
                                    ));
                                }
                                btns
                            }),
                    ),
            )
        })
        .child(
            card(p)
                .child(
                    div()
                        .text_size(px(12.5))
                        .text_color(p.chrome_fg)
                        .child("Per-site rules"),
                )
                .when(view.settings.web_font.per_site.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(11.5))
                            .text_color(p.muted_fg)
                            .child("No per-site font overrides configured."),
                    )
                })
                .children(view.settings.web_font.per_site.iter().enumerate().map(|(i, rule)| {
                    let host = rule.host.clone();
                    let font = rule.font.clone();
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .py(px(4.0))
                        .border_t_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(p.chrome_fg)
                                        .child(host.clone()),
                                )
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.muted_fg)
                                        .child(font),
                                ),
                        )
                        .child(pill_button(
                            format!("rm_font_rule_{i}"),
                            "Remove",
                            false,
                            p,
                            move |this, cx| {
                                this.set_site_font_rule(&host, None, cx);
                            },
                            cx,
                        ))
                })),
        )
}

fn render_proxy(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    let mode = view.proxy_draft_mode;
    let ip_type = view.proxy_draft_type;

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .text_size(px(16.0))
                .text_color(p.chrome_fg)
                .child("Proxy"),
        )
        .child(
            card(p)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.chrome_fg)
                                .child("Mode"),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(6.0))
                                .child(pill_button(
                                    "pm_disabled",
                                    "Disabled",
                                    mode == ProxyMode::Disabled,
                                    p,
                                    |this, cx| {
                                        this.proxy_draft_mode = ProxyMode::Disabled;
                                        cx.notify();
                                    },
                                    cx,
                                ))
                                .child(pill_button(
                                    "pm_ip",
                                    "IP proxy",
                                    mode == ProxyMode::IpProxy,
                                    p,
                                    |this, cx| {
                                        this.proxy_draft_mode = ProxyMode::IpProxy;
                                        cx.notify();
                                    },
                                    cx,
                                ))
                                .child(pill_button(
                                    "pm_httpflow",
                                    "HttpFlowProxy",
                                    mode == ProxyMode::HttpFlowProxy,
                                    p,
                                    |this, cx| {
                                        this.proxy_draft_mode = ProxyMode::HttpFlowProxy;
                                        cx.notify();
                                    },
                                    cx,
                                )),
                        ),
                )
                .when(mode == ProxyMode::IpProxy, |this| {
                    this.child(div().h(px(1.0)).bg(p.border))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(
                                    div()
                                        .text_size(px(12.0))
                                        .text_color(p.muted_fg)
                                        .child("Type"),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(6.0))
                                        .child(pill_button(
                                            "pt_http",
                                            "HTTP",
                                            ip_type == IpProxyType::Http,
                                            p,
                                            |this, cx| {
                                                this.proxy_draft_type = IpProxyType::Http;
                                                cx.notify();
                                            },
                                            cx,
                                        ))
                                        .child(pill_button(
                                            "pt_https",
                                            "HTTPS",
                                            ip_type == IpProxyType::Https,
                                            p,
                                            |this, cx| {
                                                this.proxy_draft_type = IpProxyType::Https;
                                                cx.notify();
                                            },
                                            cx,
                                        ))
                                        .child(pill_button(
                                            "pt_socks4",
                                            "SOCKS4",
                                            ip_type == IpProxyType::Socks4,
                                            p,
                                            |this, cx| {
                                                this.proxy_draft_type = IpProxyType::Socks4;
                                                cx.notify();
                                            },
                                            cx,
                                        ))
                                        .child(pill_button(
                                            "pt_socks5",
                                            "SOCKS5",
                                            ip_type == IpProxyType::Socks5,
                                            p,
                                            |this, cx| {
                                                this.proxy_draft_type = IpProxyType::Socks5;
                                                cx.notify();
                                            },
                                            cx,
                                        )),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("Host"),
                                        )
                                        .child(view.proxy_host_input.clone()),
                                )
                                .child(
                                    div()
                                        .w(px(110.0))
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("Port"),
                                        )
                                        .child(view.proxy_port_input.clone()),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("Username (optional)"),
                                        )
                                        .child(view.proxy_user_input.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("Password (DPAPI encrypted)"),
                                        )
                                        .child(view.proxy_pass_input.clone()),
                                ),
                        )
                })
                .when(mode == ProxyMode::HttpFlowProxy, |this| {
                    this.child(div().h(px(1.0)).bg(p.border))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.0))
                                .child(
                                    div()
                                        .text_size(px(11.5))
                                        .text_color(p.muted_fg)
                                        .child("HttpFlowProxy endpoint URL"),
                                )
                                .child(view.proxy_url_input.clone()),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("Target-URL header name"),
                                        )
                                        .child(view.proxy_url_header_input.clone()),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .flex()
                                        .flex_col()
                                        .gap(px(4.0))
                                        .child(
                                            div()
                                                .text_size(px(11.5))
                                                .text_color(p.muted_fg)
                                                .child("No-redirect header name"),
                                        )
                                        .child(view.proxy_no_redirect_header_input.clone()),
                                ),
                        )
                })
                .child(div().h(px(1.0)).bg(p.border))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(12.0))
                        .child(pill_button(
                            "apply_proxy_btn",
                            "Apply proxy",
                            true,
                            p,
                            |this, cx| this.apply_proxy_from_inputs(cx),
                            cx,
                        ))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(11.5))
                                .text_color(p.muted_fg)
                                .truncate()
                                .child(view.proxy_status.clone()),
                        ),
                ),
        )
}

fn small_button(
    id: SharedString,
    label: &'static str,
    p: ThemePalette,
    on_click: impl Fn(&mut BrowserView, &mut Context<BrowserView>) + 'static,
    cx: &mut Context<BrowserView>,
) -> gpui::AnyElement {
    div()
        .id(id)
        .px(px(8.0))
        .py(px(3.0))
        .rounded(px(4.0))
        .border_1()
        .border_color(p.border)
        .bg(p.field_bg)
        .text_size(px(11.0))
        .text_color(p.chrome_fg)
        .cursor_pointer()
        .hover(move |s| s.bg(p.title_hover))
        .on_click(cx.listener(move |this, _, _w, cx| on_click(this, cx)))
        .child(label)
        .into_any_element()
}

fn render_downloads(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    let folder = view.effective_download_folder_display();
    let custom_folder = !view.settings.download_folder.trim().is_empty();
    let has_completed = view
        .downloads
        .iter()
        .any(|d| d.state == DownloadState::Completed);
    let (active, _) = aggregate_progress(&view.downloads);

    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(p.chrome_fg)
                        .child(if active > 0 {
                            format!("Downloads ({active} active)")
                        } else {
                            "Downloads".to_string()
                        }),
                )
                .when(has_completed, |this| {
                    this.child(pill_button(
                        "btn_clear_completed",
                        "Clear completed",
                        false,
                        p,
                        |this, cx| this.clear_completed_downloads(cx),
                        cx,
                    ))
                }),
        )
        .child(
            card(p)
                .child(
                    div()
                        .text_size(px(13.0))
                        .text_color(p.chrome_fg)
                        .child("Download folder"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.0))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.0))
                                .px(px(8.0))
                                .py(px(5.0))
                                .rounded(px(5.0))
                                .bg(p.field_bg)
                                .border_1()
                                .border_color(p.border)
                                .text_size(px(11.5))
                                .text_color(p.chrome_fg)
                                .truncate()
                                .child(folder),
                        )
                        .child(pill_button("btn_dl_folder", "Change\u{2026}", false, p, |this, cx| {
                            this.choose_download_folder(cx);
                        }, cx))
                        .when(custom_folder, |this| {
                            this.child(pill_button("btn_dl_folder_reset", "Default", false, p, |this, cx| {
                                this.reset_download_folder(cx);
                            }, cx))
                        }),
                )
                .child(checkbox_row(
                    "chk_ask_download",
                    "Ask where to save each file",
                    "Show a Save dialog before every download starts",
                    view.settings.ask_download_location,
                    p,
                    |this, cx| {
                        this.settings.ask_download_location = !this.settings.ask_download_location;
                        this.save_and_apply_settings(cx);
                    },
                    cx,
                )),
        )
        .child(
            card(p)
                .when(view.downloads.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.muted_fg)
                            .child("No downloads yet."),
                    )
                })
                .children(view.downloads.iter().map(|dl| {
                    let id = dl.id;
                    let file_name = download_file_name(dl);
                    let frac = progress_fraction(dl);
                    let pct = (frac * 100.0).round() as i32;
                    let speed = view.download_speed_of(id);
                    let received = format_bytes(dl.bytes_received);
                    let size_text = if dl.total_bytes > 0 {
                        format!("{received} / {}", format_bytes(dl.total_bytes))
                    } else {
                        received
                    };
                    let status_text = match dl.state {
                        DownloadState::InProgress => {
                            let mut t = if dl.total_bytes > 0 {
                                format!("{pct}%  \u{00b7}  {size_text}")
                            } else {
                                size_text.clone()
                            };
                            let sp = format_speed(speed);
                            if !sp.is_empty() {
                                t.push_str(&format!("  \u{00b7}  {sp}"));
                            }
                            if let Some(secs) = eta_seconds(dl.bytes_received, dl.total_bytes, speed) {
                                t.push_str(&format!("  \u{00b7}  {} left", format_eta(secs)));
                            }
                            t
                        }
                        DownloadState::Paused => format!("Paused  \u{00b7}  {size_text}"),
                        DownloadState::Completed => format!("Completed  \u{00b7}  {}", format_bytes(dl.bytes_received)),
                        DownloadState::Interrupted => format!("Interrupted  \u{00b7}  {size_text}"),
                        DownloadState::Cancelled => format!("Cancelled  \u{00b7}  {size_text}"),
                    };
                    let bar_color = match dl.state {
                        DownloadState::Interrupted | DownloadState::Cancelled => p.muted_fg,
                        _ => p.accent,
                    };

                    let mut buttons: Vec<gpui::AnyElement> = Vec::new();
                    match dl.state {
                        DownloadState::InProgress => {
                            buttons.push(small_button(format!("dl_pause_{id}").into(), "Pause", p, move |this, cx| this.pause_download(id, cx), cx));
                            buttons.push(small_button(format!("dl_cancel_{id}").into(), "Cancel", p, move |this, cx| this.cancel_download(id, cx), cx));
                        }
                        DownloadState::Paused => {
                            if dl.can_resume {
                                buttons.push(small_button(format!("dl_resume_{id}").into(), "Resume", p, move |this, cx| this.resume_download(id, cx), cx));
                            }
                            buttons.push(small_button(format!("dl_cancel_{id}").into(), "Cancel", p, move |this, cx| this.cancel_download(id, cx), cx));
                        }
                        DownloadState::Completed => {
                            buttons.push(small_button(format!("dl_open_{id}").into(), "Open file", p, move |this, cx| this.open_download_file(id, cx), cx));
                            buttons.push(small_button(format!("dl_folder_{id}").into(), "Show in folder", p, move |this, cx| this.show_download_in_folder(id, cx), cx));
                        }
                        DownloadState::Interrupted | DownloadState::Cancelled => {
                            if dl.state == DownloadState::Interrupted && dl.can_resume {
                                buttons.push(small_button(format!("dl_resume_{id}").into(), "Resume", p, move |this, cx| this.resume_download(id, cx), cx));
                            }
                            buttons.push(small_button(format!("dl_retry_{id}").into(), "Retry", p, move |this, cx| this.retry_download(id, cx), cx));
                        }
                    }
                    buttons.push(small_button(format!("dl_remove_{id}").into(), "Remove", p, move |this, cx| this.remove_download(id, cx), cx));

                    div()
                        .flex()
                        .flex_col()
                        .gap(px(6.0))
                        .py(px(8.0))
                        .border_b_1()
                        .border_color(p.border)
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .gap(px(10.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(12.5))
                                        .text_color(p.chrome_fg)
                                        .truncate()
                                        .child(file_name),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .text_size(px(11.0))
                                        .text_color(p.muted_fg)
                                        .child(status_text),
                                ),
                        )
                        .child(
                            div()
                                .w_full()
                                .h(px(4.0))
                                .rounded(px(2.0))
                                .bg(p.field_bg)
                                .overflow_hidden()
                                .child(div().h_full().w(gpui::relative(frac)).bg(bar_color)),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(8.0))
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w(px(0.0))
                                        .text_size(px(10.5))
                                        .text_color(p.muted_fg)
                                        .truncate()
                                        .child(dl.uri.clone()),
                                )
                                .child(div().flex().items_center().gap(px(6.0)).children(buttons)),
                        )
                })),
        )
}

fn render_history(view: &BrowserView, cx: &mut Context<BrowserView>) -> impl IntoElement {
    let p = view.palette;
    div()
        .flex()
        .flex_col()
        .gap(px(14.0))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(16.0))
                        .text_color(p.chrome_fg)
                        .child(format!("History ({})", view.history.len())),
                )
                .child(pill_button(
                    "history_refresh",
                    "Refresh",
                    false,
                    p,
                    |this, cx| {
                        this.history = this.history_svc.load();
                        cx.notify();
                    },
                    cx,
                )),
        )
        .child(
            card(p)
                .when(view.history.is_empty(), |this| {
                    this.child(
                        div()
                            .text_size(px(12.0))
                            .text_color(p.muted_fg)
                            .child("No browsing history yet."),
                    )
                })
                .children(view.history.iter().take(200).enumerate().map(|(i, h)| {
                    let url = h.url.clone();
                    let title = if h.title.is_empty() {
                        h.url.clone()
                    } else {
                        h.title.clone()
                    };
                    div()
                        .id(SharedString::from(format!("hist_{i}")))
                        .flex()
                        .flex_col()
                        .gap(px(2.0))
                        .px(px(8.0))
                        .py(px(6.0))
                        .rounded(px(5.0))
                        .cursor_pointer()
                        .hover(move |s| s.bg(p.title_hover))
                        .on_click(cx.listener(move |this, _, _w, cx| {
                            this.open_new_tab(Some(url.clone()), true, cx);
                        }))
                        .child(
                            div()
                                .text_size(px(12.5))
                                .text_color(p.chrome_fg)
                                .truncate()
                                .child(title),
                        )
                        .child(
                            div()
                                .text_size(px(11.0))
                                .text_color(p.muted_fg)
                                .truncate()
                                .child(h.url.clone()),
                        )
                })),
        )
}
