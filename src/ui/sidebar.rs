//! Table-of-contents sidebar: docked tree, narrow overlay and resize handle.

use std::collections::HashSet;

use eframe::egui::{
    self, pos2,
    text::{LayoutJob, TextFormat, TextWrapping},
    vec2, Align, CornerRadius, CursorIcon, FontId, Frame, Key, Layout, Margin, Rect, Role,
    ScrollArea, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};

use crate::model::{
    toc_child_key, Action, BookIndex, Preferences, TocNode, MIN_TEXT_WIDTH_WITH_SIDEBAR,
    SIDEBAR_WIDTH_MAX, SIDEBAR_WIDTH_MIN,
};
use crate::platform::{I18n, Palette};

use super::widgets::{body_font, icon_button, lerp_color, scrim_color, wrapped_label, Icon};
use super::{Chrome, ChromeState};

/// Whether the sidebar overlays the reader instead of docking beside it.
pub(crate) fn is_overlay(ctx: &egui::Context, prefs: &Preferences) -> bool {
    ctx.content_rect().width() - prefs.sidebar_width < MIN_TEXT_WIDTH_WITH_SIDEBAR
}

/// Clamp and round a sidebar width to the stored 10-point steps.
pub(crate) fn snap_sidebar_width(width: f32) -> f32 {
    let clamped = if width.is_finite() {
        width.clamp(SIDEBAR_WIDTH_MIN, SIDEBAR_WIDTH_MAX)
    } else {
        SIDEBAR_WIDTH_MAX
    };
    (clamped / 10.0).round() * 10.0
}

/// Keys of every ancestor of a TOC node key (`"0.2.1"` -> `["0", "0.2"]`).
pub(crate) fn toc_ancestors(key: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    let mut parts = key.split('.').peekable();
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        if !current.is_empty() {
            current.push('.');
        }
        current.push_str(part);
        out.push(current.clone());
    }
    out
}

/// Drop expansion state when another book was opened and auto-expand the
/// ancestors of a newly active node.
pub(crate) fn sync_state(chrome: &mut Chrome, state: &ChromeState<'_>) {
    let Some(index) = reading_index(state) else {
        return;
    };
    if chrome.last_book_id.as_deref() != Some(index.id.as_str()) {
        chrome.last_book_id = Some(index.id.clone());
        chrome.expanded_toc.clear();
        chrome.last_active_toc = None;
        chrome.sidebar_drag_base = None;
    }
    if chrome.last_active_toc.as_deref() != state.active_toc {
        chrome.last_active_toc = state.active_toc.map(str::to_owned);
        if let Some(active) = state.active_toc {
            for ancestor in toc_ancestors(active) {
                chrome.expanded_toc.insert(ancestor);
            }
        }
    }
}

fn reading_index<'a>(state: &ChromeState<'a>) -> Option<&'a BookIndex> {
    match &state.phase {
        super::Phase::Reading { index, .. } => Some(index),
        _ => None,
    }
}

/// Whether the contents sidebar should be shown in this frame. Books without
/// a table of contents still show it for their bookmarks tab.
pub(crate) fn should_show<'a>(state: &ChromeState<'a>) -> Option<&'a BookIndex> {
    let index = reading_index(state)?;
    state.prefs.sidebar_open.then_some(index)
}

/// Docked sidebar beside the reader. Returns the panel rect (for the resize
/// handle) when it was shown.
pub(crate) fn show_docked(
    ui: &mut Ui,
    index: &BookIndex,
    state: &ChromeState<'_>,
    chrome: &mut Chrome,
    actions: &mut Vec<Action>,
) -> Option<Rect> {
    let frame = Frame::new()
        .fill(state.palette.panel)
        .inner_margin(Margin::symmetric(10, 10));
    let panel = egui::Panel::left("toc-sidebar")
        .exact_size(state.prefs.sidebar_width)
        .resizable(false)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            sidebar_contents(ui, index, state, chrome, false, false, actions);
        });
    let rect = panel.response.rect;
    ui.painter().vline(
        rect.right() - 0.5,
        rect.y_range(),
        Stroke::new(1.0, state.palette.border),
    );
    Some(rect)
}

/// Overlay sidebar on narrow windows, drawn above the reader below the header.
pub(crate) fn show_overlay(
    ctx: &egui::Context,
    region: Rect,
    index: &BookIndex,
    state: &ChromeState<'_>,
    chrome: &mut Chrome,
    actions: &mut Vec<Action>,
) {
    let palette = state.palette;
    // Keep a strip of scrim clickable even on very narrow windows.
    let width = state
        .prefs
        .sidebar_width
        .min((region.width() - 48.0).max(140.0))
        .min(region.width().max(0.0));
    let sidebar_rect = Rect::from_min_size(region.min, vec2(width, region.height()));
    let scrim_rect = Rect::from_min_max(pos2(region.left() + width, region.top()), region.max);

    if scrim_rect.width() > 0.5 && scrim_rect.height() > 0.5 {
        egui::Area::new(egui::Id::unique("toc-scrim"))
            .order(egui::Order::Middle)
            .fixed_pos(scrim_rect.min)
            .constrain(false)
            .show(ctx, |ui| {
                let (rect, resp) = ui.allocate_exact_size(scrim_rect.size(), Sense::click());
                ui.painter().rect_filled(rect, 0.0, scrim_color(palette));
                if resp.clicked() {
                    actions.push(Action::CloseSidebar);
                }
            });
    }

    let focus_close = !chrome.overlay_was_shown;
    chrome.overlay_was_shown = true;

    egui::Area::new(egui::Id::unique("toc-overlay"))
        .order(egui::Order::Middle)
        .fixed_pos(sidebar_rect.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (outer, _) = ui.allocate_exact_size(sidebar_rect.size(), Sense::hover());
            let radius = CornerRadius {
                nw: 0,
                ne: 12,
                sw: 0,
                se: 12,
            };
            ui.painter().rect_filled(outer, radius, palette.panel);
            let inner = outer.shrink2(vec2(10.0, 8.0));
            ui.scope_builder(
                egui::UiBuilder::new()
                    .max_rect(inner)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    ui.set_min_size(inner.size());
                    sidebar_contents(ui, index, state, chrome, true, focus_close, actions);
                },
            );
            ui.painter().rect_stroke(
                outer,
                radius,
                Stroke::new(1.0, palette.border),
                StrokeKind::Inside,
            );
        });
}

/// Draggable handle on the right edge of the docked sidebar. The displayed
/// width is always `prefs.sidebar_width`, so external resets take effect.
pub(crate) fn show_resize_handle(
    ctx: &egui::Context,
    sidebar_rect: Rect,
    state: &ChromeState<'_>,
    chrome: &mut Chrome,
    actions: &mut Vec<Action>,
) {
    let palette = state.palette;
    let prefs = state.prefs;
    if sidebar_rect.height() < 8.0 {
        return;
    }
    let handle = Rect::from_min_max(
        pos2(sidebar_rect.right() - 3.0, sidebar_rect.top()),
        pos2(sidebar_rect.right() + 3.0, sidebar_rect.bottom()),
    );
    let tip = state.i18n.tr("toc.resize");
    egui::Area::new(egui::Id::unique("toc-resize"))
        .order(egui::Order::Middle)
        .fixed_pos(handle.min)
        .constrain(false)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(handle.size(), Sense::click_and_drag());
            let resp = resp.on_hover_text(&tip);
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Splitter, true, tip.clone()));
            if resp.clicked() || resp.drag_started() {
                resp.request_focus();
            }
            let active = resp.dragged() || resp.has_focus();
            let t = if active {
                1.0
            } else {
                ui.ctx()
                    .animate_bool_with_time(resp.id.with("hover"), resp.hovered(), 0.12)
            };
            ui.painter().vline(
                rect.center().x,
                rect.y_range(),
                Stroke::new(1.0 + t, lerp_color(palette.border, palette.accent, t)),
            );

            let mut new_width: Option<f32> = None;

            if resp.drag_started() {
                chrome.sidebar_drag_base = Some(prefs.sidebar_width);
            }
            if resp.dragged() {
                let base = chrome.sidebar_drag_base.unwrap_or(prefs.sidebar_width);
                let delta = resp.total_drag_delta().map_or(0.0, |d| d.x);
                let target = snap_sidebar_width(base + delta);
                if (target - prefs.sidebar_width).abs() >= 0.5 {
                    new_width = Some(target);
                }
            }
            if resp.drag_stopped() {
                chrome.sidebar_drag_base = None;
            }
            if resp.has_focus() {
                let step = ui.input(|i| {
                    if i.key_pressed(egui::Key::ArrowLeft) {
                        -10.0
                    } else if i.key_pressed(egui::Key::ArrowRight) {
                        10.0
                    } else {
                        0.0
                    }
                });
                if step != 0.0 {
                    let target = snap_sidebar_width(prefs.sidebar_width + step);
                    if (target - prefs.sidebar_width).abs() >= 0.5 {
                        new_width = Some(target);
                    }
                }
            }

            if let Some(width) = new_width {
                actions.push(Action::SetSidebarWidth(width));
            }
        });
}

fn sidebar_contents(
    ui: &mut Ui,
    index: &BookIndex,
    state: &ChromeState<'_>,
    chrome: &mut Chrome,
    overlay: bool,
    focus_close: bool,
    actions: &mut Vec<Action>,
) {
    let i18n = state.i18n;
    let palette = state.palette;

    // Books without a table of contents open on the bookmarks tab.
    let default_tab = if index.has_toc() {
        SidebarTab::Toc
    } else {
        SidebarTab::Bookmarks
    };
    let tab_key = ui.make_persistent_id(("sidebar-tab", index.id.as_str()));
    let mut tab = ui
        .data(|data| data.get_temp::<SidebarTab>(tab_key))
        .unwrap_or(default_tab);
    sidebar_header(ui, i18n, palette, &mut tab, focus_close, actions);
    ui.data_mut(|data| data.insert_temp(tab_key, tab));

    let separator_y = ui.cursor().top() + 2.0;
    let separator_x = ui.available_rect_before_wrap().x_range();
    ui.painter()
        .hline(separator_x, separator_y, Stroke::new(1.0, palette.border));
    ui.add_space(9.0);

    let list_height = ui.available_height().max(40.0);
    match tab {
        SidebarTab::Toc => {
            ScrollArea::vertical()
                .id_salt(if overlay {
                    "toc-scroll-overlay"
                } else {
                    "toc-scroll-docked"
                })
                .auto_shrink([false, false])
                .max_height(list_height)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
                    let toc = index.toc.as_deref().unwrap_or(&[]);
                    if toc.is_empty() {
                        let empty = i18n.tr("toc.empty");
                        wrapped_label(ui, &empty, palette.muted, true);
                    } else {
                        toc_nodes_ui(
                            ui,
                            toc,
                            "",
                            0,
                            state.active_toc,
                            &mut chrome.expanded_toc,
                            i18n,
                            palette,
                            overlay,
                            actions,
                        );
                    }
                });
        }
        SidebarTab::Bookmarks => {
            ScrollArea::vertical()
                .id_salt(if overlay {
                    "bookmark-scroll-overlay"
                } else {
                    "bookmark-scroll-docked"
                })
                .auto_shrink([false, false])
                .max_height(list_height)
                .show(ui, |ui| {
                    chrome
                        .bookmarks
                        .sidebar_entries(ui, state, overlay, actions);
                });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SidebarTab {
    Toc,
    Bookmarks,
}

const TAB_FONT: f32 = 13.0;
const TAB_HEIGHT: f32 = 28.0;
const TAB_GAP: f32 = 6.0;
const TAB_PAD_X: f32 = 10.0;
const TAB_PAD_X_COMPACT: f32 = 4.0;
const TAB_MIN_WIDTH: f32 = 34.0;
const HEADER_CLOSE_SIZE: f32 = 28.0;
const HEADER_GAP: f32 = 7.0;

/// Sizes both header tabs next to the close button. Regular padding while both
/// fit, compact padding at about 256 pt, then the wider tab shrinks with an
/// ellipsis before both split the remaining width.
fn fit_tab_widths(avail: f32, text_w: [f32; 2]) -> ([f32; 2], f32) {
    let width = |pad_x: f32, i: usize| (text_w[i] + 2.0 * pad_x).ceil().max(44.0);
    let regular = [width(TAB_PAD_X, 0), width(TAB_PAD_X, 1)];
    if regular[0] + regular[1] + TAB_GAP <= avail {
        return (regular, TAB_PAD_X);
    }
    let compact = [width(TAB_PAD_X_COMPACT, 0), width(TAB_PAD_X_COMPACT, 1)];
    let total = (avail - TAB_GAP).max(0.0);
    if compact[0] + compact[1] <= total {
        return (compact, TAB_PAD_X_COMPACT);
    }
    let [mut a, mut b] = compact;
    let mut excess = a + b - total;
    for i in if a >= b { [0, 1] } else { [1, 0] } {
        let cur = if i == 0 { a } else { b };
        let take = excess.min(cur - TAB_MIN_WIDTH.min(cur));
        if i == 0 {
            a -= take;
        } else {
            b -= take;
        }
        excess -= take;
    }
    if excess > 0.0 && total > 0.0 {
        let scale = (total / (a + b).max(f32::MIN_POSITIVE)).min(1.0);
        a *= scale;
        b *= scale;
    }
    ([a, b], TAB_PAD_X_COMPACT)
}

/// Sidebar header: contents/bookmarks tabs on the left (where the title used
/// to be) and the close button on the right. Close is added first so it keeps
/// initial keyboard focus and Tab reaches the tabs next.
fn sidebar_header(
    ui: &mut Ui,
    i18n: &I18n,
    palette: &Palette,
    tab: &mut SidebarTab,
    focus_close: bool,
    actions: &mut Vec<Action>,
) {
    let toc_label = i18n.tr("bookmark.tab_contents");
    let bookmark_label = i18n.tr("bookmark.tab_bookmarks");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = HEADER_GAP;
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let tip = i18n.tr("toc.close");
            let close = icon_button(
                ui,
                palette,
                Icon::Close,
                &tip,
                &tip,
                true,
                vec2(HEADER_CLOSE_SIZE, HEADER_CLOSE_SIZE),
            );
            if focus_close {
                close.request_focus();
            }
            if close.clicked() {
                actions.push(Action::CloseSidebar);
            }
            let tabs_avail = ui.available_width().max(1.0);
            ui.allocate_ui_with_layout(
                vec2(tabs_avail, TAB_HEIGHT),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.spacing_mut().item_spacing.x = TAB_GAP;
                    let font = FontId::proportional(TAB_FONT);
                    let text_w = [toc_label.as_str(), bookmark_label.as_str()].map(|label| {
                        ui.painter()
                            .layout_no_wrap(label.to_owned(), font.clone(), palette.text)
                            .size()
                            .x
                    });
                    let ([toc_w, bookmark_w], pad_x) = fit_tab_widths(tabs_avail, text_w);
                    if sidebar_tab_button(
                        ui,
                        palette,
                        "toc",
                        &toc_label,
                        *tab == SidebarTab::Toc,
                        toc_w,
                        pad_x,
                    ) {
                        *tab = SidebarTab::Toc;
                    }
                    if sidebar_tab_button(
                        ui,
                        palette,
                        "bookmarks",
                        &bookmark_label,
                        *tab == SidebarTab::Bookmarks,
                        bookmark_w,
                        pad_x,
                    ) {
                        *tab = SidebarTab::Bookmarks;
                    }
                },
            );
        });
    });
}

/// Segmented tab inside the sidebar header; mirrors the settings tab style.
/// Truncates visually with an ellipsis when narrow; the accessible name and
/// hover tooltip always carry the full label.
fn sidebar_tab_button(
    ui: &mut Ui,
    palette: &Palette,
    id: &str,
    label: &str,
    selected: bool,
    width: f32,
    pad_x: f32,
) -> bool {
    let t = ui.ctx().animate_bool_with_time(
        ui.make_persistent_id(("sidebar-tab-button", id)),
        selected,
        0.12,
    );
    let (rect, resp) = ui.allocate_exact_size(vec2(width, TAB_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    let fg = lerp_color(palette.text, palette.on_accent, t);
    let text_w = (rect.width() - 2.0 * pad_x).max(1.0);
    let mut job = LayoutJob::single_section(
        label.to_owned(),
        TextFormat {
            font_id: FontId::proportional(TAB_FONT),
            color: fg,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: text_w,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = ui.painter().layout_job(job);
    // Only elided labels need a tooltip; the accessible name is always full.
    let resp = if galley.elided {
        resp.on_hover_text(label)
    } else {
        resp
    };
    let activated = resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)));
    let hovered = resp.hovered();
    let fill = if hovered && !selected {
        lerp_color(palette.panel_alt, palette.accent, 0.18)
    } else {
        lerp_color(palette.panel_alt, palette.accent, t)
    };
    let border = if resp.has_focus() {
        Stroke::new(
            2.0,
            if selected {
                palette.on_accent
            } else {
                palette.accent
            },
        )
    } else if selected || hovered {
        Stroke::new(1.0, palette.accent)
    } else {
        Stroke::new(1.0, palette.border)
    };
    let painter = ui.painter();
    painter.rect(rect, 8.0, fill, border, StrokeKind::Inside);
    let pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, fg);
    activated
}

#[allow(clippy::too_many_arguments)]
fn toc_nodes_ui(
    ui: &mut Ui,
    nodes: &[TocNode],
    parent_key: &str,
    depth: usize,
    active: Option<&str>,
    expanded: &mut HashSet<String>,
    i18n: &I18n,
    palette: &Palette,
    overlay: bool,
    actions: &mut Vec<Action>,
) {
    for (index, node) in nodes.iter().enumerate() {
        let key = toc_child_key(parent_key, index);
        let has_children = !node.children.is_empty();
        let is_expanded = has_children && expanded.contains(&key);
        let is_active = active == Some(key.as_str());
        let label_text = if node.label.trim().is_empty() {
            i18n.tr("toc.empty")
        } else {
            node.label.trim().to_owned()
        };

        let font = body_font(ui);
        let indent = 6.0 + depth as f32 * 14.0;
        let toggle_w = 20.0;
        let hpad = 8.0;
        let vpad = 5.0;
        let full_w = ui.available_width().max(48.0);
        let text_w = (full_w - indent - toggle_w - 2.0 * hpad).max(24.0);

        let mut job = LayoutJob::simple(label_text.clone(), font.clone(), palette.text, text_w);
        job.wrap.break_anywhere = true;
        let galley = ui.fonts_mut(|f| f.layout_job(job));
        let text_h = galley.size().y;
        let row_h = (text_h + 2.0 * vpad).max(30.0);

        let (_id, row_rect) = ui.allocate_space(vec2(full_w, row_h));
        let toggle_rect = Rect::from_min_size(
            pos2(row_rect.left() + indent, row_rect.top()),
            vec2(toggle_w, row_h),
        );
        let label_area = Rect::from_min_max(
            pos2(row_rect.left() + indent + toggle_w, row_rect.top()),
            pos2(row_rect.right(), row_rect.bottom()),
        );

        let clickable = node.target.is_some() || has_children;
        let row_id = ui.make_persistent_id(("toc-row", key.as_str()));
        let mut row_resp = ui.interact(label_area, row_id, Sense::click());
        if clickable {
            row_resp = row_resp.on_hover_cursor(CursorIcon::PointingHand);
        }

        let mut toggle_resp = None;
        if has_children {
            let toggle_id = ui.make_persistent_id(("toc-toggle", key.as_str()));
            let tip = i18n.tr(if is_expanded {
                "toc.collapse"
            } else {
                "toc.expand"
            });
            let resp = ui.interact(toggle_rect, toggle_id, Sense::click());
            let resp = resp.on_hover_text(&tip);
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, tip.clone()));
            toggle_resp = Some(resp);
        }

        if ui.is_rect_visible(row_rect) {
            let radius = CornerRadius::same(7);
            let toggle_id = ui.make_persistent_id(("toc-toggle", key.as_str()));
            let ctx = ui.ctx().clone();
            // Hover and disclosure motion are short and settle; active selection
            // and focus rings are painted immediately.
            let hover_t = ctx.animate_bool_with_time(
                row_id.with("hover"),
                !is_active && (row_resp.hovered() || row_resp.has_focus()),
                0.12,
            );
            let toggle_hot = toggle_resp.as_ref().is_some_and(|toggle| {
                toggle.hovered() || toggle.has_focus() || toggle.is_pointer_button_down_on()
            });
            let painter = ui.painter();
            if is_active {
                painter.rect_filled(label_area, radius, palette.selection);
            } else if hover_t > 0.0 {
                painter.rect_filled(
                    label_area,
                    radius,
                    lerp_color(palette.panel, palette.panel_alt, hover_t),
                );
            }
            if is_active {
                let bar = Rect::from_min_size(
                    pos2(label_area.left() + 2.0, label_area.top() + 6.0),
                    vec2(3.0, (label_area.height() - 12.0).max(4.0)),
                );
                painter.rect_filled(bar, CornerRadius::same(2), palette.accent);
            }
            let text_pos = pos2(
                label_area.left() + hpad,
                row_rect.top() + ((row_h - text_h) / 2.0).max(vpad),
            );
            painter.galley(text_pos, galley, palette.text);
            if row_resp.has_focus() {
                painter.rect_stroke(
                    label_area.shrink(0.5),
                    radius,
                    Stroke::new(1.5, palette.accent),
                    StrokeKind::Inside,
                );
            }
            if let Some(toggle) = toggle_resp.as_ref() {
                let toggle_t =
                    ctx.animate_bool_with_time(toggle_id.with("hover"), toggle_hot, 0.12);
                let arrow_t = ctx.animate_bool_with_time(toggle_id.with("open"), is_expanded, 0.14);
                if toggle_t > 0.0 {
                    let fill = if toggle.has_focus() {
                        lerp_color(palette.panel, palette.selection, toggle_t)
                    } else {
                        lerp_color(palette.panel, palette.panel_alt, toggle_t)
                    };
                    painter.rect_filled(
                        toggle_rect.shrink2(vec2(1.0, 3.0)),
                        CornerRadius::same(6),
                        fill,
                    );
                }
                let glyph_color = if toggle_hot {
                    palette.accent
                } else {
                    palette.muted
                };
                paint_disclosure_arrow(painter, toggle_rect, arrow_t, glyph_color);
                if toggle.has_focus() {
                    painter.rect_stroke(
                        toggle_rect.shrink(0.5),
                        CornerRadius::same(6),
                        Stroke::new(1.5, palette.accent),
                        StrokeKind::Inside,
                    );
                }
            }
        }

        row_resp.widget_info(|| {
            WidgetInfo::selected(egui::Role::Button, true, is_active, label_text.clone())
        });

        let row_clicked = row_resp.clicked();
        let toggle_clicked = toggle_resp.as_ref().is_some_and(|r| r.clicked());

        if row_clicked {
            if let Some(target) = &node.target {
                actions.push(Action::Jump(target.clone()));
                if overlay {
                    actions.push(Action::CloseSidebar);
                }
            } else if has_children {
                toggle_expanded(expanded, &key);
            }
        }
        if toggle_clicked {
            toggle_expanded(expanded, &key);
        }

        if has_children && (is_expanded || toggle_clicked) {
            toc_nodes_ui(
                ui,
                &node.children,
                &key,
                depth + 1,
                active,
                expanded,
                i18n,
                palette,
                overlay,
                actions,
            );
        }
    }
}

fn toggle_expanded(expanded: &mut HashSet<String>, key: &str) {
    if !expanded.remove(key) {
        expanded.insert(key.to_owned());
    }
}

/// Paint the expand/collapse chevron with shapes (the default egui fonts
/// contain no geometric-shape glyphs). `progress` rotates it from pointing
/// right (collapsed, 0.0) to pointing down (expanded, 1.0).
fn paint_disclosure_arrow(
    painter: &egui::Painter,
    rect: Rect,
    progress: f32,
    color: egui::Color32,
) {
    let center = rect.center();
    let angle = progress.clamp(0.0, 1.0) * std::f32::consts::FRAC_PI_2;
    let (sin, cos) = angle.sin_cos();
    let points = [(-2.4_f32, -4.2_f32), (2.2, 0.0), (-2.4, 4.2)]
        .into_iter()
        .map(|(dx, dy)| {
            pos2(
                center.x + dx * cos - dy * sin,
                center.y + dx * sin + dy * cos,
            )
        })
        .collect();
    painter.line(points, Stroke::new(1.7, color));
}

#[cfg(test)]
#[path = "sidebar_tests.rs"]
mod sidebar_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ancestors_of_nested_keys() {
        assert!(toc_ancestors("0").is_empty());
        assert_eq!(toc_ancestors("0.2"), vec!["0".to_owned()]);
        assert_eq!(
            toc_ancestors("1.0.2"),
            vec!["1".to_owned(), "1.0".to_owned()]
        );
        assert!(toc_ancestors("").is_empty());
    }

    #[test]
    fn width_snapping_clamps_and_rounds() {
        assert_eq!(snap_sidebar_width(100.0), SIDEBAR_WIDTH_MIN);
        assert_eq!(snap_sidebar_width(500.0), SIDEBAR_WIDTH_MAX);
        assert_eq!(snap_sidebar_width(264.0), 260.0);
        assert_eq!(snap_sidebar_width(266.0), 270.0);
        assert_eq!(snap_sidebar_width(f32::NAN), SIDEBAR_WIDTH_MAX);
    }

    #[test]
    fn toggle_flips_expansion() {
        let mut expanded = HashSet::new();
        toggle_expanded(&mut expanded, "1");
        assert!(expanded.contains("1"));
        toggle_expanded(&mut expanded, "1");
        assert!(!expanded.contains("1"));
    }
}
