//! Dedicated settings page: one horizontal navigation bar for all widths and
//! the category contents below it (appearance and highlight colour, typography,
//! shortcuts, read aloud, dictionary).

use eframe::egui::{
    self, pos2, vec2, Align, Button, Color32, ComboBox, FontId, Frame, Id, Key, Label, Layout,
    Margin, Painter, Rect, RichText, Role, ScrollArea, Sense, Slider, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, WidgetInfo,
};

use crate::model::{
    Action, LanguagePref, Preferences, ReadingFont, ReadingMode, ThemePref, AUTO_SCROLL_SPEED_MAX,
    AUTO_SCROLL_SPEED_MIN, COLUMN_WIDTH_MAX, COLUMN_WIDTH_MIN, COVER_WIDTH_MAX, COVER_WIDTH_MIN,
    FONT_SIZE_MAX, FONT_SIZE_MIN, LETTER_SPACING_MAX, LETTER_SPACING_MIN, LINE_HEIGHT_MAX,
    LINE_HEIGHT_MIN, MARGIN_MAX, MARGIN_MIN, PARAGRAPH_SPACING_MAX, PARAGRAPH_SPACING_MIN,
};
use crate::platform::{I18n, Palette};

use super::widgets::{lerp_color, with_alpha, wrapped_label};
use super::{Chrome, ChromeState, HexField};

const SWATCH_HEIGHT: f32 = 104.0;

/// Settings categories shown in the navigation bar.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum SettingsTab {
    #[default]
    Appearance,
    Typography,
    Shortcuts,
    ReadAloud,
}

impl SettingsTab {
    const ALL: [Self; 4] = [
        Self::Appearance,
        Self::Typography,
        Self::Shortcuts,
        Self::ReadAloud,
    ];

    fn title_key(self) -> &'static str {
        match self {
            Self::Appearance => "settings.appearance",
            Self::Typography => "settings.typography",
            Self::Shortcuts => "settings.shortcuts",
            Self::ReadAloud => "settings.read_aloud",
        }
    }

    fn scroll_id(self) -> &'static str {
        match self {
            Self::Appearance => "settings-scroll-appearance",
            Self::Typography => "settings-scroll-typography",
            Self::Shortcuts => "settings-scroll-shortcuts",
            Self::ReadAloud => "settings-scroll-read-aloud",
        }
    }
}

/// Format a font size value (`settings.font_size_value`).
pub(crate) fn format_font_size(i18n: &I18n, value: f64) -> String {
    let text = format!("{}", value.round() as i32);
    i18n.tr_args("settings.font_size_value", &[("value", &text)])
}

/// Format a line height value (`settings.line_height_value`).
pub(crate) fn format_line_height(i18n: &I18n, value: f64) -> String {
    let text = format!("{value:.2}");
    i18n.tr_args("settings.line_height_value", &[("value", &text)])
}

/// Format a pixel/point value (`settings.px_value`).
pub(crate) fn format_px(i18n: &I18n, value: f64) -> String {
    let text = format!("{}", value.round() as i32);
    i18n.tr_args("settings.px_value", &[("value", &text)])
}

/// Format a paragraph spacing multiplier (`settings.paragraph_spacing_value`).
pub(crate) fn format_paragraph_spacing(i18n: &I18n, value: f64) -> String {
    let text = format!("{value:.2}");
    i18n.tr_args("settings.paragraph_spacing_value", &[("value", &text)])
}

/// Format a letter spacing value (`settings.letter_spacing_value`).
pub(crate) fn format_letter_spacing(i18n: &I18n, value: f64) -> String {
    let text = format!("{value:.1}");
    i18n.tr_args("settings.letter_spacing_value", &[("value", &text)])
}

/// Format an auto-scroll speed (`settings.auto_scroll_speed_value`).
pub(crate) fn format_auto_scroll_speed(i18n: &I18n, value: f64) -> String {
    let text = format!("{}", value.round() as i32);
    i18n.tr_args("settings.auto_scroll_speed_value", &[("value", &text)])
}

/// Parse a typed slider value such as `"20 pt"`, `"1.50×"` or `"720 px"`.
pub(crate) fn parse_leading_number(text: &str) -> Option<f64> {
    let trimmed = text.trim();
    let mut end = 0usize;
    let mut seen_digit = false;
    let mut seen_separator = false;
    for (i, c) in trimmed.char_indices() {
        if c.is_ascii_digit() {
            seen_digit = true;
            end = i + c.len_utf8();
        } else if !seen_digit && (c == '-' || c == '+') {
            end = i + c.len_utf8();
        } else if seen_digit && !seen_separator && (c == '.' || c == ',') {
            seen_separator = true;
            end = i + c.len_utf8();
        } else {
            break;
        }
    }
    if !seen_digit {
        return None;
    }
    trimmed[..end].replace(',', ".").parse::<f64>().ok()
}

/// Format an RGB colour as `#RRGGBB`.
pub(crate) fn format_hex_color(rgb: [u8; 3]) -> String {
    format!("#{:02X}{:02X}{:02X}", rgb[0], rgb[1], rgb[2])
}

/// Parse `#RRGGBB` or `RRGGBB` (case-insensitive, surrounding blanks ignored).
pub(crate) fn parse_hex_color(text: &str) -> Option<[u8; 3]> {
    let digits = text.trim().strip_prefix('#').unwrap_or(text.trim());
    if digits.len() != 6 || !digits.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |range: std::ops::Range<usize>| u8::from_str_radix(&digits[range], 16).ok();
    Some([channel(0..2)?, channel(2..4)?, channel(4..6)?])
}

fn hex_text(rgb: Option<[u8; 3]>) -> String {
    rgb.map(format_hex_color).unwrap_or_default()
}

/// Child UI bound to an exact rect so the page can place columns and stay responsive.
fn child_ui<R>(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(rect));
            add(ui)
        },
    )
    .inner
}

/// Fixed-width column inside a horizontal layout.
pub(super) fn column(ui: &mut Ui, width: f32, add: impl FnOnce(&mut Ui)) {
    ui.allocate_ui_with_layout(vec2(width, 0.0), Layout::top_down(Align::Min), |ui| {
        ui.set_min_width(width);
        ui.set_max_width(width);
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        add(ui);
    });
}

/// Refined bordered panel that fills the available width.
pub(super) fn panel<R>(ui: &mut Ui, palette: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    Frame::new()
        .fill(palette.panel)
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(12)
        .inner_margin(Margin::same(14))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui)
        })
        .inner
}

pub(super) fn panel_title(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (bar, _) = ui.allocate_exact_size(vec2(3.5, 16.0), Sense::hover());
        ui.painter().rect_filled(bar, 2.0, palette.accent);
        ui.add(
            Label::new(RichText::new(text).size(15.5).strong().color(palette.text))
                .selectable(false),
        );
    });
    ui.add_space(4.0);
}

fn body_heading(ui: &mut Ui, text: &str, palette: &Palette) {
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 10.0;
        let (bar, _) = ui.allocate_exact_size(vec2(4.0, 22.0), Sense::hover());
        ui.painter().rect_filled(bar, 2.0, palette.accent);
        ui.add(
            Label::new(RichText::new(text).size(21.0).strong().color(palette.text))
                .selectable(false),
        );
    });
    ui.add_space(10.0);
}

/// Width of a category tab pill, matching [`tab_button`].
fn tab_button_width(ui: &Ui, label: &str) -> f32 {
    let galley = ui.painter().layout_no_wrap(
        label.to_owned(),
        FontId::proportional(14.0),
        Color32::PLACEHOLDER,
    );
    (galley.size().x + 2.0 * TAB_PAD_X).ceil().max(44.0)
}

const TAB_PAD_X: f32 = 12.0;

/// Custom-painted category tab: measured width (so tabs wrap cleanly), animated
/// selection fill, and a visible keyboard focus ring.
fn tab_button(ui: &mut Ui, palette: &Palette, id: &str, label: &str, selected: bool) -> bool {
    let t = ui.ctx().animate_bool_with_time(
        ui.make_persistent_id(("settings-tab", id)),
        selected,
        0.12,
    );
    let width = tab_button_width(ui, label);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 30.0), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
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
    let fg = lerp_color(palette.text, palette.on_accent, t);
    let painter = ui.painter();
    painter.rect(rect, 8.0, fill, border, StrokeKind::Inside);
    let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(14.0), fg);
    let pos = pos2(
        rect.center().x - galley.size().x * 0.5,
        rect.center().y - galley.size().y * 0.5,
    );
    painter.galley(pos, galley, fg);
    activated
}

/// Animated selectable button (language, reading font, defaults).
fn choice_button(ui: &mut Ui, palette: &Palette, id: &str, label: &str, selected: bool) -> bool {
    let t = ui.ctx().animate_bool_with_time(
        ui.make_persistent_id(("settings-choice", id)),
        selected,
        0.12,
    );
    let fill = lerp_color(palette.panel_alt, palette.accent, t);
    let fg = lerp_color(palette.text, palette.on_accent, t);
    ui.scope(|ui| {
        ui.visuals_mut().selection.bg_fill = fill;
        ui.visuals_mut().selection.stroke = Stroke::new(1.5, fg);
        if selected {
            // Keep the keyboard focus ring visible on an accent-filled chip.
            ui.visuals_mut().widgets.active.bg_stroke = Stroke::new(2.0, palette.on_accent);
        }
        ui.add(
            Button::new(RichText::new(label).color(fg))
                .selected(selected)
                .frame(true)
                .min_size(vec2(0.0, 30.0)),
        )
        .clicked()
    })
    .inner
}

/// Fixed horizontal navigation bar shared by all settings categories. Uses the
/// same `Panel::top` structure, margins and spacing as the reader header; the
/// category tabs wrap on narrow windows. Returns the bar rect.
fn settings_bar(
    ui: &mut Ui,
    selected: SettingsTab,
    i18n: &I18n,
    palette: &Palette,
    clicked_tab: &mut Option<SettingsTab>,
    reset: &mut bool,
    close_clicked: &mut bool,
) -> Rect {
    let wide = ui.available_width() >= 640.0;
    let h_margin = if wide { 16.0 } else { 8.0 };
    let v_margin = 8.0;
    // Wrap the category tabs ourselves: measured tab widths, one row per line.
    // Buttons never get squeezed or clip past the window.
    const TAB_GAP: f32 = 6.0;
    const TAB_HEIGHT: f32 = 30.0;
    let inner_w = (ui.available_width() - 2.0 * h_margin).max(1.0);
    let mut rows: Vec<Vec<SettingsTab>> = vec![Vec::new()];
    let mut x = 0.0;
    for tab in SettingsTab::ALL {
        let label = i18n.tr(tab.title_key());
        let w = tab_button_width(ui, &label);
        let row = rows.last_mut().expect("first row exists");
        if !row.is_empty() && x + TAB_GAP + w > inner_w {
            rows.push(Vec::new());
            x = 0.0;
        }
        let row = rows.last_mut().expect("row exists");
        if !row.is_empty() {
            x += TAB_GAP;
        }
        x += w;
        row.push(tab);
    }
    // Fixed bar height (32 px top row + tabs) so the panel is clickable on the
    // very first frame instead of waiting for a measured height pass.
    let tabs_h = rows.len() as f32 * TAB_HEIGHT + (rows.len().saturating_sub(1)) as f32 * TAB_GAP;
    let inline = rows.len() == 1 && inner_w >= x + 400.0;
    let bar_h = 2.0 * v_margin + 32.0 + if inline { 0.0 } else { TAB_GAP + tabs_h };
    let frame = Frame::new()
        .fill(palette.panel)
        .inner_margin(Margin::symmetric(h_margin as i8, v_margin as i8));
    let bar = egui::Panel::top("settings-bar")
        .exact_size(bar_h)
        .show_separator_line(false)
        .frame(frame)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing.x = if wide { 6.0 } else { 4.0 };
            let mut draw_tabs = |ui: &mut Ui, row: &[SettingsTab]| {
                ui.spacing_mut().item_spacing.x = TAB_GAP;
                for &tab in row {
                    let label = i18n.tr(tab.title_key());
                    if tab_button(ui, palette, tab.title_key(), &label, tab == selected) {
                        *clicked_tab = Some(tab);
                    }
                }
            };
            ui.horizontal(|ui| {
                let back = ui.add(Button::new(i18n.tr("settings.back")).min_size(vec2(60.0, 32.0)));
                if back.clicked() {
                    *close_clicked = true;
                }
                if inline {
                    draw_tabs(ui, &rows[0]);
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let reset_btn =
                        ui.add(Button::new(i18n.tr("settings.reset")).min_size(vec2(0.0, 32.0)));
                    let reset_btn = reset_btn.on_hover_text(i18n.tr("settings.reset_tooltip"));
                    if reset_btn.clicked() {
                        *reset = true;
                    }
                    let title = Label::new(
                        RichText::new(i18n.tr("settings.title"))
                            .size(17.0)
                            .strong()
                            .color(palette.text),
                    )
                    .truncate()
                    .selectable(false);
                    ui.add(title);
                });
            });
            if !inline {
                ui.add_space(TAB_GAP);
                ui.spacing_mut().item_spacing.y = TAB_GAP;
                for row in rows {
                    ui.horizontal(|ui| draw_tabs(ui, &row));
                }
            }
        });
    let rect = bar.response.rect;
    ui.painter().hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, palette.border),
    );
    rect
}

fn page_body(
    ui: &mut Ui,
    tab: SettingsTab,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    body_heading(ui, &i18n.tr(tab.title_key()), palette);
    let scroll_id = tab.scroll_id();
    for other in SettingsTab::ALL {
        if other != tab {
            ui.ctx().animate_bool_with_time(
                Id::unique(("ui-settings-tab-fade", other.scroll_id())),
                false,
                0.,
            );
        }
    }
    ScrollArea::vertical()
        .id_salt(scroll_id)
        .auto_shrink([false, false])
        .show(ui, |ui| {
            let fade = ui.ctx().animate_bool_with_time(
                Id::unique(("ui-settings-tab-fade", scroll_id)),
                true,
                0.12,
            );
            ui.multiply_opacity(0.86 + 0.14 * fade);
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let slider_width = (ui.available_width() - 100.0).clamp(90.0, 340.0);
            ui.spacing_mut().slider_width = slider_width;
            body_content(ui, tab, prefs, i18n, palette, chrome);
            ui.add_space(8.0);
        });
}

fn body_content(
    ui: &mut Ui,
    tab: SettingsTab,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    match tab {
        SettingsTab::Appearance => appearance_controls(ui, prefs, i18n, palette, chrome),
        SettingsTab::Typography => {
            typography_controls(ui, prefs, i18n, palette, &chrome.system_fonts)
        }
        SettingsTab::Shortcuts => {
            super::shortcuts::shortcuts_panel(ui, prefs, i18n, palette, chrome)
        }
        SettingsTab::ReadAloud => super::speech::controls(ui, prefs, i18n, palette, chrome),
    }
}

/// Show the dedicated settings page in the available UI area. Returns `true`
/// when the user asked to go back/close (Escape is handled by the caller).
pub(crate) fn show_settings_page(
    ui: &mut Ui,
    state: &ChromeState<'_>,
    chrome: &mut Chrome,
    actions: &mut Vec<Action>,
) -> bool {
    let i18n = state.i18n;
    let palette = state.palette;
    let area = ui.available_rect_before_wrap();
    if area.width() < 1.0 || area.height() < 1.0 {
        return false;
    }

    let ctx = ui.ctx().clone();
    let enter = ctx.animate_bool_with_time(Id::unique("ui-settings-page-enter"), true, 0.15);
    let page_opacity = 0.72 + 0.28 * enter;

    // Occupy the whole available area and swallow clicks so nothing below reacts.
    // `Sense::CLICK` (without focus) keeps the backdrop out of the tab order.
    let _ = ui.allocate_rect(area, Sense::CLICK);
    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, palette.bg);
    // Restrained accent wash below the bar for depth (derived from the palette).
    let wash = Rect::from_min_max(
        area.min,
        pos2(
            area.max.x,
            area.min.y + (area.height() * 0.2).clamp(56.0, 150.0),
        ),
    );
    painter.rect_filled(wash, 0.0, with_alpha(palette.accent, 8));

    let margin = if area.width() >= 720.0 { 24.0 } else { 12.0 };
    let mut prefs = state.prefs.clone();
    let mut reset = false;
    let mut close_clicked = false;
    let mut clicked_tab: Option<SettingsTab> = None;

    child_ui(ui, area, |ui| {
        ui.multiply_opacity(page_opacity);
        let selected = chrome.settings_tab;
        settings_bar(
            ui,
            selected,
            i18n,
            palette,
            &mut clicked_tab,
            &mut reset,
            &mut close_clicked,
        );
        if let Some(tab) = clicked_tab {
            chrome.settings_tab = tab;
        }
        let tab = chrome.settings_tab;
        let remaining = ui.available_rect_before_wrap();
        let left = remaining.left() + margin;
        let top = remaining.top() + 10.0;
        let right = (remaining.right() - margin - 4.0).max(left + 1.0);
        let bottom = (remaining.bottom() - margin * 0.5).max(top + 1.0);
        let content = Rect::from_min_max(pos2(left, top), pos2(right, bottom));
        child_ui(ui, content, |ui| {
            page_body(ui, tab, &mut prefs, i18n, palette, chrome);
        });
    });

    if reset {
        actions.push(Action::ResetPreferences);
    } else {
        prefs.sanitize();
        if prefs != *state.prefs {
            actions.push(Action::SetPreferences(prefs));
        }
    }

    if close_clicked || reset || chrome.settings_tab != SettingsTab::Shortcuts {
        chrome.recording_shortcut = None;
        chrome.shortcut_conflict = None;
    }
    close_clicked
}

// ---------------------------------------------------------------------------
// Appearance: theme, language and highlight colour
// ---------------------------------------------------------------------------

fn appearance_controls(
    ui: &mut Ui,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    let Preferences {
        theme,
        language,
        highlight_rgb,
        reader_bg_rgb,
        reader_text_rgb,
        ..
    } = prefs;
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.language"), palette);
        language_choices(ui, language, i18n, palette);
    });
    ui.add_space(12.0);
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.theme"), palette);
        theme_swatches(ui, theme, i18n, palette);
    });
    ui.add_space(12.0);
    highlight_panel(ui, highlight_rgb, i18n, palette, chrome);
    ui.add_space(12.0);
    reader_colors_panel(ui, reader_bg_rgb, reader_text_rgb, i18n, palette);
}

/// Custom text and background colours for the reading surface only, with a
/// live preview using the same contrast correction as the reader.
fn reader_colors_panel(
    ui: &mut Ui,
    reader_bg_rgb: &mut Option<[u8; 3]>,
    reader_text_rgb: &mut Option<[u8; 3]>,
    i18n: &I18n,
    palette: &Palette,
) {
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.reader_colors"), palette);
        wrapped_label(
            ui,
            &i18n.tr("settings.reader_colors_hint"),
            palette.muted,
            false,
        );
        ui.add_space(4.0);
        let default_bg = [palette.bg.r(), palette.bg.g(), palette.bg.b()];
        let default_text = [palette.text.r(), palette.text.g(), palette.text.b()];
        reader_color_row(
            ui,
            palette,
            i18n,
            "settings.reader_bg_default",
            &i18n.tr("settings.reader_bg"),
            reader_bg_rgb,
            default_bg,
        );
        reader_color_row(
            ui,
            palette,
            i18n,
            "settings.reader_text_default",
            &i18n.tr("settings.reader_text"),
            reader_text_rgb,
            default_text,
        );
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(i18n.tr("settings.highlight_preview"))
                    .size(13.0)
                    .color(palette.muted),
            )
            .selectable(false),
        );
        let preview = palette.with_reader_colors(*reader_bg_rgb, *reader_text_rgb);
        Frame::new()
            .fill(preview.bg)
            .stroke(Stroke::new(1.0, preview.border))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    Label::new(
                        RichText::new(i18n.tr("settings.highlight_preview_sentence"))
                            .size(17.0)
                            .color(preview.text),
                    )
                    .selectable(false),
                );
            });
    });
}

#[allow(clippy::too_many_arguments)]
fn reader_color_row(
    ui: &mut Ui,
    palette: &Palette,
    i18n: &I18n,
    id: &str,
    label: &str,
    value: &mut Option<[u8; 3]>,
    default_rgb: [u8; 3],
) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
        ui.add(Label::new(RichText::new(label).color(palette.text)).selectable(false));
        let default_label = i18n.tr(id);
        if choice_button(ui, palette, id, &default_label, value.is_none()) {
            *value = None;
        }
        let mut rgb = value.unwrap_or(default_rgb);
        let picker = ui.color_edit_button_srgb(&mut rgb);
        let picker = picker.on_hover_text(label);
        if picker.changed() {
            *value = Some(rgb);
        }
        let hex = format_hex_color(value.unwrap_or(default_rgb));
        ui.add(Label::new(RichText::new(hex).size(12.5).color(palette.muted)).selectable(false));
    });
}

/// Shared highlight colour: colour picker, direct hex input, "Theme default"
/// and a live preview using the same palette derivation as the reader.
fn highlight_panel(
    ui: &mut Ui,
    highlight_rgb: &mut Option<[u8; 3]>,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    let edit = chrome.highlight_hex.get_or_insert_with(|| HexField {
        text: hex_text(*highlight_rgb),
        value: *highlight_rgb,
    });
    if edit.value != *highlight_rgb {
        edit.text = hex_text(*highlight_rgb);
        edit.value = *highlight_rgb;
    }
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.highlight"), palette);
        wrapped_label(
            ui,
            &i18n.tr("settings.highlight_hint"),
            palette.muted,
            false,
        );
        ui.add_space(4.0);
        let default_rgb = [palette.accent.r(), palette.accent.g(), palette.accent.b()];
        let default_label = i18n.tr("settings.highlight_default");
        let picker_label = i18n.tr("settings.highlight_picker");
        let hex_label_text = i18n.tr("settings.highlight_hex");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            if choice_button(
                ui,
                palette,
                "settings.highlight_default",
                &default_label,
                highlight_rgb.is_none(),
            ) {
                *highlight_rgb = None;
                edit.text.clear();
                edit.value = None;
            }
            let mut rgb = highlight_rgb.unwrap_or(default_rgb);
            let picker = ui.color_edit_button_srgb(&mut rgb);
            picker.widget_info(|| WidgetInfo::labeled(Role::Button, true, picker_label.clone()));
            let picker = picker.on_hover_text(&picker_label);
            if picker.changed() {
                *highlight_rgb = Some(rgb);
                edit.text = format_hex_color(rgb);
                edit.value = Some(rgb);
            }
            let hex_label = ui.label(&hex_label_text);
            let before = edit.text.clone();
            let hex_edit = ui.add(
                TextEdit::singleline(&mut edit.text)
                    .desired_width(110.0)
                    .hint_text(format_hex_color(default_rgb)),
            );
            hex_edit.labelled_by(hex_label.id);
            if edit.text != before {
                if edit.text.trim().is_empty() {
                    *highlight_rgb = None;
                    edit.value = None;
                } else if let Some(rgb) = parse_hex_color(&edit.text) {
                    *highlight_rgb = Some(rgb);
                    edit.value = Some(rgb);
                }
            }
        });
        let invalid = !edit.text.trim().is_empty() && parse_hex_color(&edit.text).is_none();
        if invalid {
            wrapped_label(
                ui,
                &i18n.tr("settings.highlight_invalid"),
                palette.error,
                false,
            );
        }
        ui.add_space(6.0);
        ui.add(
            Label::new(
                RichText::new(i18n.tr("settings.highlight_preview"))
                    .size(13.0)
                    .color(palette.muted),
            )
            .selectable(false),
        );
        let preview = Palette::for_preferences(palette.mode, *highlight_rgb);
        Frame::new()
            .fill(preview.sentence)
            .stroke(Stroke::new(1.0, preview.sentence_outline))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.add(
                    Label::new(
                        RichText::new(i18n.tr("settings.highlight_preview_sentence"))
                            .size(17.0)
                            .color(preview.text),
                    )
                    .selectable(false),
                );
            });
        ui.add_space(6.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 6.0);
            Frame::new()
                .fill(preview.accent)
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(i18n.tr("settings.highlight_preview_button"))
                                .color(preview.on_accent),
                        )
                        .selectable(false),
                    );
                });
            Frame::new()
                .fill(preview.selection)
                .stroke(Stroke::new(1.0, preview.accent))
                .corner_radius(6)
                .inner_margin(Margin::symmetric(10, 5))
                .show(ui, |ui| {
                    ui.add(
                        Label::new(
                            RichText::new(i18n.tr("settings.highlight_preview_selection"))
                                .color(preview.text),
                        )
                        .selectable(false),
                    );
                });
        });
    });
}

fn theme_swatches(ui: &mut Ui, theme: &mut ThemePref, i18n: &I18n, palette: &Palette) {
    const OPTIONS: [(ThemePref, &str); 5] = [
        (ThemePref::System, "settings.theme.system"),
        (ThemePref::Light, "settings.theme.light"),
        (ThemePref::Dark, "settings.theme.dark"),
        (ThemePref::Oled, "settings.theme.oled"),
        (ThemePref::Sepia, "settings.theme.sepia"),
    ];
    let gap = 10.0;
    let avail = ui.available_width().max(1.0);
    let cols = if avail >= 560.0 {
        5
    } else if avail >= 420.0 {
        4
    } else if avail >= 300.0 {
        3
    } else {
        2
    };
    let card_w = ((avail - gap * (cols - 1) as f32) / cols as f32).clamp(64.0, 168.0);
    let rows = OPTIONS.len().div_ceil(cols);
    for row in 0..rows {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing = vec2(gap, 0.0);
            for col in 0..cols {
                let Some(&(value, key)) = OPTIONS.get(row * cols + col) else {
                    continue;
                };
                let selected = *theme == value;
                let label = i18n.tr(key);
                if theme_swatch(ui, palette, key, &label, card_w, selected, value) && !selected {
                    *theme = value;
                }
            }
        });
    }
}

fn theme_swatch(
    ui: &mut Ui,
    palette: &Palette,
    id: &str,
    label: &str,
    width: f32,
    selected: bool,
    value: ThemePref,
) -> bool {
    let ctx = ui.ctx().clone();
    let t = ctx.animate_bool_with_time(
        ui.make_persistent_id(("settings-theme", id)),
        selected,
        0.14,
    );
    let (rect, resp) = ui.allocate_exact_size(vec2(width, SWATCH_HEIGHT), Sense::click());
    resp.widget_info(|| WidgetInfo::selected(Role::Button, true, selected, label));
    let activated = resp.clicked()
        || (resp.has_focus()
            && ui.input(|i| i.key_pressed(Key::Enter) || i.key_pressed(Key::Space)));

    let hovered = resp.hovered();
    let fill = if hovered && !selected {
        lerp_color(palette.panel_alt, palette.selection, 0.35)
    } else {
        lerp_color(palette.panel_alt, palette.selection, t)
    };
    let border = if resp.has_focus() {
        Stroke::new(2.0, palette.accent)
    } else if selected {
        Stroke::new(1.0 + t, palette.accent)
    } else if hovered {
        Stroke::new(1.0, palette.accent)
    } else {
        Stroke::new(1.0, palette.border)
    };

    let painter = ui.painter();
    painter.rect(rect, 11.0, fill, border, StrokeKind::Inside);
    let preview = Rect::from_min_max(
        pos2(rect.left() + 8.0, rect.top() + 8.0),
        pos2(rect.right() - 8.0, rect.top() + 64.0),
    );
    paint_swatch_preview(painter, preview, value);
    if t > 0.01 {
        let marker = pos2(preview.right() - 8.0, preview.top() + 8.0);
        painter.circle_filled(marker, 5.0, palette.accent);
        if t > 0.5 {
            painter.circle_filled(marker, 1.8, palette.on_accent);
        }
    }

    let text_color = if selected {
        palette.text
    } else {
        palette.muted
    };
    let galley = painter.layout_no_wrap(label.to_owned(), FontId::proportional(13.0), text_color);
    let label_top = preview.bottom() + (rect.bottom() - preview.bottom() - galley.size().y) * 0.5;
    painter.galley(
        pos2(rect.center().x - galley.size().x * 0.5, label_top),
        galley,
        text_color,
    );
    activated
}

fn paint_swatch_preview(painter: &Painter, rect: Rect, value: ThemePref) {
    match value {
        ThemePref::System => {
            let gap = 4.0;
            let half = ((rect.width() - gap) * 0.5).max(1.0);
            let left = Rect::from_min_size(rect.min, vec2(half, rect.height()));
            let right = Rect::from_min_size(
                pos2(rect.left() + half + gap, rect.top()),
                vec2(half, rect.height()),
            );
            paint_mini_page(painter, left, &Palette::light());
            paint_mini_page(painter, right, &Palette::dark());
        }
        ThemePref::Light => paint_mini_page(painter, rect, &Palette::light()),
        ThemePref::Dark => paint_mini_page(painter, rect, &Palette::dark()),
        ThemePref::Oled => paint_mini_page(painter, rect, &Palette::oled()),
        ThemePref::Sepia => paint_mini_page(painter, rect, &Palette::sepia()),
    }
}

/// Miniature page mock-up: side panel with accent dot and text lines.
fn paint_mini_page(painter: &Painter, rect: Rect, p: &Palette) {
    painter.rect(
        rect,
        6.0,
        p.bg,
        Stroke::new(1.0, p.border),
        StrokeKind::Inside,
    );
    let pad = (rect.width() * 0.09).clamp(4.0, 8.0);
    let inner_w = (rect.width() - 2.0 * pad).max(1.0);
    let inner_h = (rect.height() - 2.0 * pad).max(1.0);

    let panel_w = (inner_w * 0.3).clamp(3.0, 18.0);
    let panel_rect = Rect::from_min_size(
        pos2(rect.left() + pad, rect.top() + pad),
        vec2(panel_w, inner_h),
    );
    painter.rect_filled(panel_rect, 2.5, p.panel);
    let dot_r = (panel_w * 0.18).clamp(1.0, 2.2);
    painter.circle_filled(
        pos2(panel_rect.center().x, panel_rect.top() + inner_h * 0.28),
        dot_r,
        p.accent,
    );
    let chip_w = (panel_w - 2.0 * dot_r).max(2.0);
    for (i, factor) in [0.8_f32, 0.55].iter().enumerate() {
        let y = panel_rect.top() + inner_h * (0.52 + 0.16 * i as f32);
        if y + 1.6 <= panel_rect.bottom() {
            painter.rect_filled(
                Rect::from_min_size(
                    pos2(panel_rect.center().x - chip_w * 0.5, y),
                    vec2(chip_w * factor, 1.6),
                ),
                0.8,
                p.muted,
            );
        }
    }

    let tx = panel_rect.right() + (pad * 0.8).max(3.0);
    let avail = (rect.right() - pad - tx).max(1.0);
    for (i, factor) in [0.92_f32, 0.78, 0.88, 0.58].iter().enumerate() {
        let y = rect.top() + pad + i as f32 * (inner_h * 0.19);
        if y + 2.6 <= rect.bottom() - pad {
            let color = if i == 0 { p.text } else { p.muted };
            let h = if i == 0 { 2.6 } else { 1.8 };
            painter.rect_filled(
                Rect::from_min_size(pos2(tx, y), vec2((avail * factor).max(2.0), h)),
                1.0,
                color,
            );
        }
    }
}

fn language_choices(ui: &mut Ui, language: &mut LanguagePref, i18n: &I18n, palette: &Palette) {
    const OPTIONS: [(LanguagePref, &str); 5] = [
        (LanguagePref::System, "settings.language.system"),
        (LanguagePref::En, "settings.language.en"),
        (LanguagePref::De, "settings.language.de"),
        (LanguagePref::Fr, "settings.language.fr"),
        (LanguagePref::Es, "settings.language.es"),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
        for (value, key) in OPTIONS {
            let label = i18n.tr(key);
            if choice_button(ui, palette, key, &label, *language == value) {
                *language = value;
            }
        }
    });
}

// ---------------------------------------------------------------------------
// Typography
// ---------------------------------------------------------------------------

fn typography_controls(
    ui: &mut Ui,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    fonts: &[String],
) {
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.typography"), palette);

        let label = ui.label(i18n.tr("settings.reading_font"));
        let serif = i18n.tr("settings.font.serif");
        let selected = prefs
            .system_font
            .as_ref()
            .filter(|name| fonts.contains(name));
        ComboBox::from_id_salt("reading-font")
            .width(ui.available_width().min(360.0))
            .selected_text(selected.unwrap_or(&serif))
            .show_ui(ui, |ui| {
                if ui
                    .selectable_label(prefs.system_font.is_none(), &serif)
                    .clicked()
                {
                    prefs.system_font = None;
                    prefs.reading_font = ReadingFont::Serif;
                }
                for name in fonts {
                    if ui
                        .selectable_label(prefs.system_font.as_ref() == Some(name), name)
                        .clicked()
                    {
                        prefs.system_font = Some(name.clone());
                        prefs.reading_font = ReadingFont::Serif;
                    }
                }
            })
            .response
            .labelled_by(label.id);
        ui.add_space(4.0);

        // Font size, 12..=40 in whole points.
        let font_label = ui.label(i18n.tr("settings.font_size"));
        let mut font_px = prefs.font_size.round() as i32;
        let resp = ui
            .add(
                Slider::new(&mut font_px, FONT_SIZE_MIN as i32..=FONT_SIZE_MAX as i32)
                    .custom_formatter(|n, _| format_font_size(i18n, n))
                    .custom_parser(parse_leading_number),
            )
            .labelled_by(font_label.id);
        if resp.changed() {
            prefs.font_size = font_px as f32;
        }

        // Line height, 1.1..=2.0 in 0.05 steps.
        let line_label = ui.label(i18n.tr("settings.line_height"));
        let mut line_height = f64::from(prefs.line_height);
        let resp = ui
            .add(
                Slider::new(
                    &mut line_height,
                    f64::from(LINE_HEIGHT_MIN)..=f64::from(LINE_HEIGHT_MAX),
                )
                .step_by(0.05)
                .custom_formatter(|n, _| format_line_height(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(line_label.id);
        if resp.changed() {
            prefs.line_height = (((line_height * 20.0).round() / 20.0) as f32)
                .clamp(LINE_HEIGHT_MIN, LINE_HEIGHT_MAX);
        }
    });

    ui.add_space(12.0);
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.layout"), palette);

        // Maximum column width, 400..=1000 in 10-point steps.
        let column_label = ui.label(i18n.tr("settings.max_column_width"));
        let mut column_width = prefs.max_column_width.round() as i32;
        let resp = ui
            .add(
                Slider::new(
                    &mut column_width,
                    COLUMN_WIDTH_MIN as i32..=COLUMN_WIDTH_MAX as i32,
                )
                .step_by(10.0)
                .custom_formatter(|n, _| format_px(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(column_label.id);
        if resp.changed() {
            prefs.max_column_width = column_width as f32;
        }

        // Inner margin, 8..=64 in whole points.
        let margin_label = ui.label(i18n.tr("settings.margin"));
        let mut margin = prefs.margin.round() as i32;
        let resp = ui
            .add(
                Slider::new(&mut margin, MARGIN_MIN as i32..=MARGIN_MAX as i32)
                    .custom_formatter(|n, _| format_px(i18n, n))
                    .custom_parser(parse_leading_number),
            )
            .labelled_by(margin_label.id);
        if resp.changed() {
            prefs.margin = margin as f32;
        }

        let cover_label = ui.label(i18n.tr("settings.cover_width"));
        let mut cover_width = prefs.cover_width.round() as i32;
        let resp = ui
            .add(
                Slider::new(
                    &mut cover_width,
                    COVER_WIDTH_MIN as i32..=COVER_WIDTH_MAX as i32,
                )
                .custom_formatter(|n, _| format_px(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(cover_label.id);
        if resp.changed() {
            prefs.cover_width = cover_width as f32;
        }
    });

    ui.add_space(12.0);
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.text_layout"), palette);
        ui.checkbox(&mut prefs.justify, i18n.tr("settings.justify"));
        ui.checkbox(&mut prefs.hyphenation, i18n.tr("settings.hyphenation"));

        // Paragraph spacing, 0.5..=2.5 in 0.05 steps.
        let spacing_label = ui.label(i18n.tr("settings.paragraph_spacing"));
        let mut spacing = f64::from(prefs.paragraph_spacing);
        let resp = ui
            .add(
                Slider::new(
                    &mut spacing,
                    f64::from(PARAGRAPH_SPACING_MIN)..=f64::from(PARAGRAPH_SPACING_MAX),
                )
                .step_by(0.05)
                .custom_formatter(|n, _| format_paragraph_spacing(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(spacing_label.id);
        if resp.changed() {
            prefs.paragraph_spacing = (((spacing * 20.0).round() / 20.0) as f32)
                .clamp(PARAGRAPH_SPACING_MIN, PARAGRAPH_SPACING_MAX);
        }

        // Extra letter spacing, 0.0..=4.0 in 0.1 steps.
        let letter_label = ui.label(i18n.tr("settings.letter_spacing"));
        let mut letter = f64::from(prefs.letter_spacing);
        let resp = ui
            .add(
                Slider::new(
                    &mut letter,
                    f64::from(LETTER_SPACING_MIN)..=f64::from(LETTER_SPACING_MAX),
                )
                .step_by(0.1)
                .custom_formatter(|n, _| format_letter_spacing(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(letter_label.id);
        if resp.changed() {
            prefs.letter_spacing = (((letter * 10.0).round() / 10.0) as f32)
                .clamp(LETTER_SPACING_MIN, LETTER_SPACING_MAX);
        }
    });

    ui.add_space(12.0);
    panel(ui, palette, |ui| {
        panel_title(ui, &i18n.tr("settings.reading_mode"), palette);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (mode, key) in [
                (ReadingMode::Scroll, "settings.mode.scroll"),
                (ReadingMode::SinglePage, "settings.mode.single"),
                (ReadingMode::DoublePage, "settings.mode.double"),
            ] {
                let label = i18n.tr(key);
                if choice_button(ui, palette, key, &label, prefs.reading_mode == mode) {
                    prefs.reading_mode = mode;
                }
            }
        });
        ui.add_space(6.0);
        let scroll_mode = prefs.reading_mode == ReadingMode::Scroll;
        ui.add_enabled(
            scroll_mode,
            egui::Checkbox::new(&mut prefs.auto_scroll, i18n.tr("settings.auto_scroll")),
        );
        let auto_label = ui.label(i18n.tr("settings.auto_scroll_speed"));
        let mut speed = prefs.auto_scroll_speed.round() as i32;
        let resp = ui
            .add_enabled(
                scroll_mode && prefs.auto_scroll,
                Slider::new(
                    &mut speed,
                    AUTO_SCROLL_SPEED_MIN as i32..=AUTO_SCROLL_SPEED_MAX as i32,
                )
                .step_by(5.0)
                .custom_formatter(|n, _| format_auto_scroll_speed(i18n, n))
                .custom_parser(parse_leading_number),
            )
            .labelled_by(auto_label.id);
        if resp.changed() {
            prefs.auto_scroll_speed = speed as f32;
        }
    });

    ui.add_space(4.0);
    wrapped_label(ui, &i18n.tr("settings.profile_hint"), palette.muted, false);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::ShortcutCommand;
    use crate::model::{BindingKey, KeyBinding, KeyboardShortcuts, Language, LanguagePref};
    use crate::tts::voices::Voice;
    use crate::ui::{
        shortcuts::shortcuts_controls,
        speech::{language_label, ordered_voice_labels},
    };
    use eframe::egui::{Event, Key, Modifiers, Pos2, RawInput, Rect};

    #[test]
    fn formats_values_with_catalog_templates() {
        let i18n = I18n::load(LanguagePref::En, Language::En);
        assert_eq!(format_font_size(&i18n, 20.4), "20 pt");
        assert_eq!(format_line_height(&i18n, 1.5), "1.50×");
        assert_eq!(format_line_height(&i18n, 1.1), "1.10×");
        assert_eq!(format_px(&i18n, 720.0), "720 px");
        assert_eq!(format_px(&i18n, 24.0), "24 px");
        assert_eq!(format_px(&i18n, 160.0), "160 px");
    }

    #[test]
    fn parses_formatted_numbers() {
        assert_eq!(parse_leading_number("20 pt"), Some(20.0));
        assert_eq!(parse_leading_number("1.50×"), Some(1.5));
        assert_eq!(parse_leading_number("1,50×"), Some(1.5));
        assert_eq!(parse_leading_number(" 720 px "), Some(720.0));
        assert_eq!(parse_leading_number("-3"), Some(-3.0));
        assert_eq!(parse_leading_number("abc"), None);
        assert_eq!(parse_leading_number(""), None);
        assert_eq!(parse_leading_number("12.5.3"), Some(12.5));
    }

    #[test]
    fn formats_and_parses_hex_colors() {
        assert_eq!(format_hex_color([0x0E, 0x7C, 0x7B]), "#0E7C7B");
        assert_eq!(format_hex_color([0, 0, 0]), "#000000");
        assert_eq!(parse_hex_color("#0E7C7B"), Some([0x0E, 0x7C, 0x7B]));
        assert_eq!(parse_hex_color("0e7c7b"), Some([0x0E, 0x7C, 0x7B]));
        assert_eq!(parse_hex_color("  #ff00aa "), Some([0xFF, 0x00, 0xAA]));
        assert_eq!(parse_hex_color(""), None);
        assert_eq!(parse_hex_color("#fff"), None);
        assert_eq!(parse_hex_color("#GG0000"), None);
        assert_eq!(parse_hex_color("#0E7C7B00"), None);
        assert_eq!(parse_hex_color("##0E7C7B"), None);
    }

    #[test]
    fn voice_sorting_uses_translated_names_and_german_umlaut_order() {
        let make = |id: &str, language: &str, name: &str| Voice {
            id: id.to_owned(),
            language: language.to_owned(),
            name: name.to_owned(),
            path: std::path::PathBuf::new(),
        };
        let voices = vec![
            make("english/alba", "english", "alba"),
            make("german/juergen", "german", "juergen"),
            make("german/anna", "german", "anna"),
            make("german/aerger", "german", "ärger"),
            make("german/zora", "german", "zora"),
        ];
        let de = I18n::load(LanguagePref::De, Language::En);
        let labels: Vec<String> = ordered_voice_labels(&de, &voices)
            .into_iter()
            .map(|(_, label)| label)
            .collect();
        assert_eq!(
            labels,
            vec![
                "Deutsch · anna",
                "Deutsch · ärger",
                "Deutsch · juergen",
                "Deutsch · zora",
                "Englisch · alba",
            ]
        );
        let en = I18n::load(LanguagePref::En, Language::En);
        let labels: Vec<String> = ordered_voice_labels(&en, &voices)
            .into_iter()
            .map(|(_, label)| label)
            .collect();
        assert_eq!(
            labels,
            vec![
                "English · alba",
                "German · anna",
                "German · ärger",
                "German · juergen",
                "German · zora",
            ]
        );

        // Same language and name in two variants shows the stable id.
        let twins = vec![
            make("english/b/alba", "english", "alba"),
            make("english/a/alba", "english", "alba"),
        ];
        let labels: Vec<String> = ordered_voice_labels(&en, &twins)
            .into_iter()
            .map(|(_, label)| label)
            .collect();
        assert_eq!(
            labels,
            vec![
                "English · alba (english/a/alba)",
                "English · alba (english/b/alba)",
            ]
        );
    }

    #[test]
    fn language_labels_translate_known_tags_and_capitalise_unknown() {
        let de = I18n::load(LanguagePref::De, Language::En);
        assert_eq!(language_label(&de, "english"), "Englisch");
        assert_eq!(language_label(&de, "german"), "Deutsch");
        assert_eq!(language_label(&de, "french"), "French");
        let en = I18n::load(LanguagePref::En, Language::En);
        assert_eq!(language_label(&en, "english"), "English");
        assert_eq!(language_label(&en, "german"), "German");
    }

    #[test]
    fn settings_tabs_have_distinct_translated_titles() {
        let i18n = I18n::load(LanguagePref::En, Language::En);
        assert_eq!(SettingsTab::default(), SettingsTab::Appearance);
        let titles: Vec<String> = SettingsTab::ALL
            .iter()
            .map(|tab| i18n.tr(tab.title_key()))
            .collect();
        assert_eq!(
            titles,
            vec![
                "Appearance",
                "Typography",
                "Keyboard shortcuts",
                "Read aloud"
            ]
        );
        let scroll_ids: Vec<&str> = SettingsTab::ALL.iter().map(|t| t.scroll_id()).collect();
        let unique: std::collections::BTreeSet<&str> = scroll_ids.iter().copied().collect();
        assert_eq!(unique.len(), SettingsTab::ALL.len());
        assert_ne!(i18n.tr("settings.back"), "settings.back");
        assert_ne!(i18n.tr("settings.layout"), "settings.layout");
        assert_ne!(i18n.tr("settings.cover_width"), "settings.cover_width");
    }

    fn key_event(key: Key, modifiers: Modifiers) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    fn run_controls(
        ctx: &egui::Context,
        i18n: &I18n,
        palette: &Palette,
        events: Vec<Event>,
        keyboard: &mut KeyboardShortcuts,
        chrome: &mut Chrome,
    ) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, egui::vec2(900.0, 4000.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            shortcuts_controls(ui, keyboard, i18n, palette, chrome);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn recording_assigns_clears_and_reports_conflicts() {
        let ctx = egui::Context::default();
        let i18n = I18n::load(LanguagePref::En, Language::En);
        let palette = Palette::light();
        let mut keyboard = KeyboardShortcuts::default();
        let mut chrome = Chrome::new();

        // Space is free: PageDown gets rebound to Space.
        chrome.recording_shortcut = Some((ShortcutCommand::PageDown, 0));
        run_controls(
            &ctx,
            &i18n,
            &palette,
            vec![key_event(Key::Space, Modifiers::NONE)],
            &mut keyboard,
            &mut chrome,
        );
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::PageDown),
            &[KeyBinding::new(BindingKey::Space)]
        );
        assert_eq!(chrome.recording_shortcut, None);
        assert_eq!(chrome.shortcut_conflict, None);

        // Ctrl+T belongs to ToggleContents: OpenFile keeps Ctrl+O and the
        // conflict is reported for display.
        chrome.recording_shortcut = Some((ShortcutCommand::OpenFile, 0));
        run_controls(
            &ctx,
            &i18n,
            &palette,
            vec![key_event(
                Key::T,
                Modifiers {
                    ctrl: true,
                    ..Modifiers::NONE
                },
            )],
            &mut keyboard,
            &mut chrome,
        );
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::O)],
            "conflicting key must not replace the binding"
        );
        assert_eq!(
            chrome.shortcut_conflict,
            Some(ShortcutCommand::ToggleContents)
        );
        assert_eq!(chrome.recording_shortcut, None);

        // Backspace clears the recorded slot (ZoomIn keeps its second binding).
        chrome.recording_shortcut = Some((ShortcutCommand::ZoomIn, 0));
        run_controls(
            &ctx,
            &i18n,
            &palette,
            vec![key_event(Key::Backspace, Modifiers::NONE)],
            &mut keyboard,
            &mut chrome,
        );
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::ZoomIn),
            &[KeyBinding::ctrl(BindingKey::Equals)]
        );
        assert_eq!(chrome.recording_shortcut, None);

        // A frame without a key press keeps recording; Escape is not captured.
        chrome.recording_shortcut = Some((ShortcutCommand::Library, 0));
        run_controls(
            &ctx,
            &i18n,
            &palette,
            vec![key_event(Key::Escape, Modifiers::NONE)],
            &mut keyboard,
            &mut chrome,
        );
        assert_eq!(
            chrome.recording_shortcut,
            Some((ShortcutCommand::Library, 0))
        );
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::Library),
            &[KeyBinding::ctrl(BindingKey::L)]
        );

        // Adding a second binding appends to the command.
        chrome.recording_shortcut = Some((ShortcutCommand::Library, 1));
        run_controls(
            &ctx,
            &i18n,
            &palette,
            vec![key_event(
                Key::L,
                Modifiers {
                    alt: true,
                    ..Modifiers::NONE
                },
            )],
            &mut keyboard,
            &mut chrome,
        );
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::Library),
            &[
                KeyBinding::ctrl(BindingKey::L),
                KeyBinding::alt(BindingKey::L)
            ]
        );

        // Every command label and both binding captions translate in the catalog.
        chrome.recording_shortcut = None;
        for command in ShortcutCommand::ALL {
            assert_ne!(i18n.tr(command.key()), command.key());
        }
        assert_ne!(i18n.tr("settings.shortcuts"), "settings.shortcuts");
        assert_ne!(
            i18n.tr("settings.shortcut_recording"),
            "settings.shortcut_recording"
        );
        assert_eq!(
            i18n.tr_args(
                "settings.shortcut_conflict",
                &[("command", &i18n.tr(ShortcutCommand::ToggleContents.key()))]
            ),
            "Already used by Toggle contents"
        );
    }

    #[test]
    fn formats_typography_and_auto_scroll_values() {
        let en = I18n::load(LanguagePref::En, Language::En);
        assert_eq!(format_paragraph_spacing(&en, 1.0), "1.00×");
        assert_eq!(format_paragraph_spacing(&en, 1.35), "1.35×");
        assert_eq!(format_letter_spacing(&en, 0.5), "0.5 px");
        assert_eq!(format_letter_spacing(&en, 2.0), "2.0 px");
        assert_eq!(format_auto_scroll_speed(&en, 40.0), "40 px/s");
        assert_eq!(
            parse_leading_number(&format_paragraph_spacing(&en, 1.25)),
            Some(1.25)
        );
        assert_eq!(
            parse_leading_number(&format_letter_spacing(&en, 1.5)),
            Some(1.5)
        );
        assert_eq!(
            parse_leading_number(&format_auto_scroll_speed(&en, 120.0)),
            Some(120.0)
        );
        for (pref, code) in [
            (LanguagePref::De, "de"),
            (LanguagePref::Fr, "fr"),
            (LanguagePref::Es, "es"),
        ] {
            let i18n = I18n::load(pref, Language::En);
            let paragraph = format_paragraph_spacing(&i18n, 1.35);
            let letter = format_letter_spacing(&i18n, 0.5);
            let speed = format_auto_scroll_speed(&i18n, 40.0);
            assert!(paragraph.contains("1.35"), "{code}: {paragraph}");
            assert!(letter.contains("0.5"), "{code}: {letter}");
            assert!(speed.contains("40"), "{code}: {speed}");
            assert!(!paragraph.contains('{'), "{code}: {paragraph}");
            assert!(!letter.contains('{'), "{code}: {letter}");
            assert!(!speed.contains('{'), "{code}: {speed}");
        }
    }

    #[test]
    fn typography_mode_and_book_colour_controls_render_in_all_languages() {
        let fonts = vec!["Arial".to_owned()];
        let keys = [
            "settings.theme.sepia",
            "settings.reader_colors",
            "settings.reader_colors_hint",
            "settings.reader_bg",
            "settings.reader_text",
            "settings.reader_bg_default",
            "settings.reader_text_default",
            "settings.text_layout",
            "settings.justify",
            "settings.hyphenation",
            "settings.paragraph_spacing",
            "settings.letter_spacing",
            "settings.reading_mode",
            "settings.mode.scroll",
            "settings.mode.single",
            "settings.mode.double",
            "settings.auto_scroll",
            "settings.auto_scroll_speed",
            "settings.profile_hint",
        ];
        for language in [Language::En, Language::De, Language::Fr, Language::Es] {
            for width in [900.0_f32, 400.0] {
                let ctx = egui::Context::default();
                ctx.enable_accesskit();
                let i18n = I18n::load(LanguagePref::System, language);
                let palette = Palette::light();
                palette.apply(&ctx);
                let mut prefs = Preferences::default();
                let mut chrome = Chrome::new();
                let mut labels = Vec::new();
                for _ in 0..2 {
                    let raw = RawInput {
                        screen_rect: Some(Rect::from_min_size(
                            Pos2::ZERO,
                            egui::vec2(width, 4000.0),
                        )),
                        ..Default::default()
                    };
                    let mut out = ctx.run_ui(raw, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| {
                            typography_controls(ui, &mut prefs, &i18n, &palette, &fonts);
                            appearance_controls(ui, &mut prefs, &i18n, &palette, &mut chrome);
                        });
                    });
                    out.textures_delta.clear();
                    if let Some(update) = &out.platform_output.accesskit_update {
                        for (_, node) in &update.nodes {
                            if let Some(label) = node.label() {
                                labels.push(label.to_owned());
                            }
                            if let Some(value) = node.value() {
                                labels.push(value.to_owned());
                            }
                            if let Some(rect) = node.bounds() {
                                let ppp = ctx.pixels_per_point() as f64;
                                assert!(
                                    rect.x0 / ppp >= -1.0 && rect.x1 / ppp <= width as f64 + 1.0,
                                    "{} at width {width}: {:?} exceeds bounds {rect:?}",
                                    language.code(),
                                    node.label()
                                );
                            }
                        }
                    }
                }
                assert_eq!(prefs, Preferences::default(), "rendering keeps defaults");
                for key in keys {
                    let text = i18n.tr(key);
                    assert_ne!(text, key, "{}: missing {key}", language.code());
                    assert!(
                        labels.iter().any(|label| label == &text),
                        "{} at width {width}: {key} ({text}) not rendered",
                        language.code()
                    );
                }
            }
        }
    }
}
