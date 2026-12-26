//! Keyboard shortcuts settings page: one tidy row per command, its bindings
//! drawn as small keycaps (modifier and key caps, painted glyphs for arrows
//! and operators) and a compact add key while a slot is free.

use super::settings::panel;
use super::widgets::{lerp_color, with_alpha, wrapped_label};
use super::Chrome;
use crate::model::{
    BindingKey, KeyBinding, KeyboardShortcuts, Preferences, ShortcutCommand,
    MAX_BINDINGS_PER_COMMAND,
};
use crate::platform::shortcuts::{self, Capture};
use crate::platform::{I18n, Palette};
use eframe::egui::{
    self, pos2, vec2, Color32, CornerRadius, CursorIcon, FontId, Frame, Label, Margin, Painter,
    Rect, Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};

const KEYCAP_H: f32 = 22.0;
/// Bottom lip of a keycap that gives it a raised key look.
const KEYCAP_LIP: f32 = 2.0;
const KEYCAP_RADIUS: u8 = 5;
const KEYCAP_FONT: f32 = 11.5;
const KEYCAP_PAD_X: f32 = 6.0;
const KEYCAP_MIN_W: f32 = 22.0;
const KEYCAP_GAP: f32 = 3.0;
/// Gap between two alternative bindings of the same command.
const BINDING_GAP: f32 = 8.0;
const ADD_W: f32 = KEYCAP_MIN_W;
const ROW_FONT: f32 = 13.5;
const ROW_RADIUS: u8 = 9;
/// Command rows sit in two columns once the list is at least this wide.
const TWO_COLUMN_MIN_WIDTH: f32 = 720.0;

pub(super) fn shortcuts_panel(
    ui: &mut Ui,
    prefs: &mut Preferences,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    panel(ui, palette, |ui| {
        let hint = i18n.tr("settings.shortcuts_hint");
        wrapped_label(ui, &hint, palette.muted, false);
        ui.add_space(6.0);
        shortcuts_controls(ui, &mut prefs.keyboard, i18n, palette, chrome);
    });
}

/// Keyboard section: click a binding to record a new combination; conflicts
/// are reported inline and never overwrite the other command.
pub(super) fn shortcuts_controls(
    ui: &mut Ui,
    keyboard: &mut KeyboardShortcuts,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
) {
    // Read the recorded key before drawing so the new binding shows this frame.
    if let Some((command, slot)) = chrome.recording_shortcut {
        if let Some(capture) = ui.input(shortcuts::capture_binding) {
            match capture {
                Capture::Clear => {
                    keyboard.remove(command, slot);
                    chrome.recording_shortcut = None;
                    chrome.shortcut_conflict = None;
                }
                Capture::Key(binding) => match keyboard.assign(command, slot, binding) {
                    Ok(()) => {
                        chrome.recording_shortcut = None;
                        chrome.shortcut_conflict = None;
                    }
                    Err(owner) => {
                        chrome.recording_shortcut = None;
                        chrome.shortcut_conflict = Some(owner);
                    }
                },
            }
        }
    }

    if let Some(owner) = chrome.shortcut_conflict {
        let owner_name = i18n.tr(owner.key());
        let message = i18n.tr_args("settings.shortcut_conflict", &[("command", &owner_name)]);
        Frame::new()
            .fill(with_alpha(palette.error, 20))
            .stroke(Stroke::new(1.0, with_alpha(palette.error, 130)))
            .corner_radius(8)
            .inner_margin(Margin::symmetric(10, 8))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                wrapped_label(ui, &message, palette.error, false);
            });
        ui.add_space(6.0);
    }

    let font = FontId::proportional(KEYCAP_FONT);
    if ui.available_width() >= TWO_COLUMN_MIN_WIDTH {
        ui.columns(2, |cols| {
            for (i, command) in ShortcutCommand::ALL.into_iter().enumerate() {
                let col = &mut cols[i % 2];
                shortcut_row(col, command, keyboard, i18n, palette, chrome, &font);
                col.add_space(6.0);
            }
        });
    } else {
        for command in ShortcutCommand::ALL {
            shortcut_row(ui, command, keyboard, i18n, palette, chrome, &font);
            ui.add_space(6.0);
        }
    }
}

/// One command row. Wide rows keep the command name on the left and the
/// keycaps right-aligned; when the text and keys do not fit side by side the
/// keys move below the (wrapping) name.
fn shortcut_row(
    ui: &mut Ui,
    command: ShortcutCommand,
    keyboard: &KeyboardShortcuts,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
    font: &FontId,
) {
    let keys = keyboard.keys_for(command).to_vec();
    let can_add = keys.len() < MAX_BINDINGS_PER_COMMAND;
    let name = i18n.tr(command.key());
    Frame::new()
        .fill(lerp_color(palette.panel, palette.panel_alt, 0.6))
        .stroke(Stroke::new(1.0, palette.border))
        .corner_radius(ROW_RADIUS)
        .inner_margin(Margin::symmetric(10, 7))
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            let avail = ui.available_width().max(1.0);
            let label_w = ui
                .painter()
                .layout_no_wrap(name.clone(), FontId::proportional(ROW_FONT), palette.text)
                .size()
                .x;
            let keys_w = keys_width(
                ui,
                &keys,
                can_add,
                chrome.recording_shortcut,
                command,
                i18n,
                font,
            );
            let inline = label_w + keys_w + 14.0 <= avail && label_w <= avail * 0.62;
            if inline {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let label = ui.add(
                        Label::new(RichText::new(&name).size(ROW_FONT).color(palette.text))
                            .selectable(false),
                    );
                    let gap = (avail - label.rect.width() - keys_w).max(8.0);
                    ui.add_space(gap);
                    draw_keys(ui, command, &keys, can_add, i18n, palette, chrome, font);
                });
            } else {
                ui.add(
                    Label::new(RichText::new(&name).size(ROW_FONT).color(palette.text))
                        .selectable(false),
                );
                ui.add_space(5.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    draw_keys(ui, command, &keys, can_add, i18n, palette, chrome, font);
                });
            }
        });
}

/// Width of everything [`draw_keys`] adds for one command, so the inline
/// layout can right-align the keycaps.
fn keys_width(
    ui: &Ui,
    keys: &[KeyBinding],
    can_add: bool,
    recording: Option<(ShortcutCommand, usize)>,
    command: ShortcutCommand,
    i18n: &I18n,
    font: &FontId,
) -> f32 {
    let mut width = 0.0;
    let mut count: usize = 0;
    let recording_text = i18n.tr("settings.shortcut_recording");
    let add_recording = recording == Some((command, keys.len()));
    for (slot, binding) in keys.iter().enumerate() {
        let caps = if recording == Some((command, slot)) {
            vec![Cap::Text(recording_text.clone())]
        } else {
            binding_caps(*binding)
        };
        width += caps_width(ui, &caps, font);
        count += 1;
    }
    if can_add {
        width += if add_recording {
            cap_width(ui, &Cap::Text(recording_text), font)
        } else {
            ADD_W
        };
        count += 1;
    }
    width + BINDING_GAP * count.saturating_sub(1) as f32
}

/// Draws bindings left to right, followed by the add key while a slot is free.
/// Expects zero `item_spacing.x`; all gaps are added explicitly.
#[allow(clippy::too_many_arguments)]
fn draw_keys(
    ui: &mut Ui,
    command: ShortcutCommand,
    keys: &[KeyBinding],
    can_add: bool,
    i18n: &I18n,
    palette: &Palette,
    chrome: &mut Chrome,
    font: &FontId,
) {
    let recording = chrome.recording_shortcut;
    let command_name = i18n.tr(command.key());
    let recording_text = i18n.tr("settings.shortcut_recording");
    let add_text = i18n.tr("settings.shortcut_add");
    let mut first = true;
    let gap = |ui: &mut Ui, first: &mut bool| {
        if !*first {
            ui.add_space(BINDING_GAP);
        }
        *first = false;
    };

    for (slot, binding) in keys.iter().enumerate() {
        gap(ui, &mut first);
        let is_recording = recording == Some((command, slot));
        let tip = if is_recording {
            command_name.clone()
        } else {
            format!("{}: {}", command_name, binding.label())
        };
        if is_recording {
            let resp = text_cap(
                ui,
                palette,
                &recording_text,
                &recording_text,
                &tip,
                CapStyle::Recording,
                font,
            );
            if resp.clicked() {
                chrome.shortcut_conflict = None;
                chrome.recording_shortcut = None;
            }
        } else {
            let caps = binding_caps(*binding);
            let accessible = binding.label();
            let clicked = caps_control(ui, palette, &caps, &accessible, &tip, CapStyle::Key, font);
            if clicked {
                chrome.shortcut_conflict = None;
                chrome.recording_shortcut = Some((command, slot));
            }
        }
    }

    if can_add {
        gap(ui, &mut first);
        let slot = keys.len();
        let is_recording = recording == Some((command, slot));
        let tip = format!("{}: {}", add_text, command_name);
        let resp = if is_recording {
            text_cap(
                ui,
                palette,
                &recording_text,
                &recording_text,
                &tip,
                CapStyle::Recording,
                font,
            )
        } else {
            add_cap(ui, palette, &add_text, &tip)
        };
        if resp.clicked() {
            chrome.shortcut_conflict = None;
            chrome.recording_shortcut = if is_recording {
                None
            } else {
                Some((command, slot))
            };
        }
    }
}

/// One visible piece of a key combination: a short text such as `Ctrl`, `L`
/// or `PgUp`, or a painted glyph for arrows and operators.
enum Cap {
    Text(String),
    Glyph(Glyph),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Glyph {
    Left,
    Right,
    Up,
    Down,
    Plus,
    Minus,
    Equals,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum CapStyle {
    Key,
    Recording,
    Add,
}

fn binding_caps(binding: KeyBinding) -> Vec<Cap> {
    let mut caps = Vec::with_capacity(4);
    if binding.ctrl {
        caps.push(Cap::Text("Ctrl".to_owned()));
    }
    if binding.alt {
        caps.push(Cap::Text("Alt".to_owned()));
    }
    if binding.shift {
        caps.push(Cap::Text("Shift".to_owned()));
    }
    caps.push(match binding.key {
        BindingKey::ArrowLeft => Cap::Glyph(Glyph::Left),
        BindingKey::ArrowRight => Cap::Glyph(Glyph::Right),
        BindingKey::ArrowUp => Cap::Glyph(Glyph::Up),
        BindingKey::ArrowDown => Cap::Glyph(Glyph::Down),
        BindingKey::Plus => Cap::Glyph(Glyph::Plus),
        BindingKey::Minus => Cap::Glyph(Glyph::Minus),
        BindingKey::Equals => Cap::Glyph(Glyph::Equals),
        BindingKey::PageUp => Cap::Text("PgUp".to_owned()),
        BindingKey::PageDown => Cap::Text("PgDn".to_owned()),
        key => Cap::Text(key.label().to_owned()),
    });
    caps
}

fn caps_width(ui: &Ui, caps: &[Cap], font: &FontId) -> f32 {
    let widths: f32 = caps.iter().map(|cap| cap_width(ui, cap, font)).sum();
    widths + KEYCAP_GAP * caps.len().saturating_sub(1) as f32
}

fn cap_width(ui: &Ui, cap: &Cap, font: &FontId) -> f32 {
    match cap {
        Cap::Glyph(_) => KEYCAP_MIN_W,
        Cap::Text(text) => {
            let text_w = ui
                .painter()
                .layout_no_wrap(text.clone(), font.clone(), Color32::PLACEHOLDER)
                .size()
                .x;
            (text_w + 2.0 * KEYCAP_PAD_X).max(KEYCAP_MIN_W)
        }
    }
}

/// Draws the caps of one binding as one button: clicking anywhere on the
/// combination starts (or cancels) recording for it. Accessible name is the
/// plain combination caption (`Ctrl+L`, `Page Down`).
fn caps_control(
    ui: &mut Ui,
    palette: &Palette,
    caps: &[Cap],
    accessible: &str,
    tip: &str,
    style: CapStyle,
    font: &FontId,
) -> bool {
    let width = caps_width(ui, caps, font);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, KEYCAP_H), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, accessible));
    let (fill, border, fg, lip) = cap_colors(palette, style, &resp);
    let painter = ui.painter();
    let radius = CornerRadius::same(KEYCAP_RADIUS);
    if let Some(lip) = lip {
        painter.rect(
            rect,
            radius,
            lip,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    let body = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - KEYCAP_LIP));
    if lip.is_some() {
        painter.rect(
            body,
            radius,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    } else {
        painter.rect(
            rect,
            radius,
            fill,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    let target = if lip.is_some() { body } else { rect };
    if resp.has_focus() {
        let ring = if style == CapStyle::Recording {
            palette.on_accent
        } else {
            palette.accent
        };
        let outline = if style == CapStyle::Add { rect } else { body };
        painter.rect_stroke(outline, radius, Stroke::new(2.0, ring), StrokeKind::Inside);
    }
    let mut x = target.left();
    for cap in caps {
        let w = cap_width(ui, cap, font);
        let cap_rect = Rect::from_min_size(pos2(x, target.top()), vec2(w, target.height()));
        match cap {
            Cap::Glyph(glyph) => paint_glyph(painter, cap_rect.center(), *glyph, fg),
            Cap::Text(text) => {
                let galley = painter.layout_no_wrap(text.clone(), font.clone(), fg);
                let pos = cap_rect.center() - galley.size() * 0.5;
                painter.galley(pos, galley, fg);
            }
        }
        x += w + KEYCAP_GAP;
    }
    resp.clicked()
}

/// Pill keycap showing a caption (recording status). Accessible name is the
/// same caption.
fn text_cap(
    ui: &mut Ui,
    palette: &Palette,
    text: &str,
    accessible: &str,
    tip: &str,
    style: CapStyle,
    font: &FontId,
) -> Response {
    let cap = Cap::Text(text.to_owned());
    let width = cap_width(ui, &cap, font);
    let (rect, resp) = ui.allocate_exact_size(vec2(width, KEYCAP_H), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, accessible));
    let (fill, border, fg, lip) = cap_colors(palette, style, &resp);
    let painter = ui.painter();
    let radius = CornerRadius::same(KEYCAP_RADIUS);
    if let Some(lip) = lip {
        painter.rect(
            rect,
            radius,
            lip,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
    }
    let body = if lip.is_some() {
        Rect::from_min_max(rect.min, pos2(rect.max.x, rect.max.y - KEYCAP_LIP))
    } else {
        rect
    };
    painter.rect(
        body,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        let ring = if style == CapStyle::Recording {
            palette.on_accent
        } else {
            palette.accent
        };
        painter.rect_stroke(body, radius, Stroke::new(2.0, ring), StrokeKind::Inside);
    }
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), fg);
    let pos = body.center() - galley.size() * 0.5;
    painter.galley(pos, galley, fg);
    resp
}

/// Compact dashed-looking add key (`+`) for a free binding slot. Accessible
/// name and tooltip use the localized "Add shortcut" caption.
fn add_cap(ui: &mut Ui, palette: &Palette, accessible: &str, tip: &str) -> Response {
    let (rect, resp) = ui.allocate_exact_size(vec2(ADD_W, KEYCAP_H), Sense::click());
    let resp = resp
        .on_hover_cursor(CursorIcon::PointingHand)
        .on_hover_text(tip);
    resp.widget_info(|| WidgetInfo::labeled(Role::Button, true, accessible));
    let (fill, border, fg, _) = cap_colors(palette, CapStyle::Add, &resp);
    let painter = ui.painter();
    let radius = CornerRadius::same(KEYCAP_RADIUS);
    painter.rect(
        rect,
        radius,
        fill,
        Stroke::new(1.0, border),
        StrokeKind::Inside,
    );
    if resp.has_focus() {
        painter.rect_stroke(
            rect,
            radius,
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }
    paint_glyph(painter, rect.center(), Glyph::Plus, fg);
    resp
}

/// Fill, border, foreground and key lip for a cap in its current state.
fn cap_colors(
    palette: &Palette,
    style: CapStyle,
    resp: &Response,
) -> (Color32, Color32, Color32, Option<Color32>) {
    let hot = resp.hovered() || resp.has_focus();
    let held = resp.is_pointer_button_down_on();
    match style {
        CapStyle::Key => {
            let base = palette.panel_alt;
            let fill = if held {
                lerp_color(base, palette.accent, 0.30)
            } else if hot {
                lerp_color(base, palette.accent, 0.14)
            } else {
                base
            };
            let border = if hot { palette.accent } else { palette.border };
            let lip = lerp_color(fill, palette.text, 0.22);
            (fill, border, palette.text, Some(lip))
        }
        CapStyle::Recording => {
            let fill = palette.accent;
            let lip = lerp_color(palette.accent, palette.bg, 0.30);
            (fill, palette.accent, palette.on_accent, Some(lip))
        }
        CapStyle::Add => {
            let fill = if held {
                with_alpha(palette.accent, 44)
            } else if hot {
                with_alpha(palette.accent, 26)
            } else {
                Color32::TRANSPARENT
            };
            let border = if hot {
                palette.accent
            } else {
                with_alpha(palette.muted, 150)
            };
            let fg = if hot { palette.accent } else { palette.muted };
            (fill, border, fg, None)
        }
    }
}

fn paint_glyph(painter: &Painter, c: egui::Pos2, glyph: Glyph, color: Color32) {
    let stroke = Stroke::new(1.7, color);
    match glyph {
        Glyph::Left => {
            painter.line(
                vec![c + vec2(2.0, -3.6), c + vec2(-2.0, 0.0), c + vec2(2.0, 3.6)],
                stroke,
            );
        }
        Glyph::Right => {
            painter.line(
                vec![
                    c + vec2(-2.0, -3.6),
                    c + vec2(2.0, 0.0),
                    c + vec2(-2.0, 3.6),
                ],
                stroke,
            );
        }
        Glyph::Up => {
            painter.line(
                vec![c + vec2(-3.6, 1.8), c + vec2(0.0, -2.0), c + vec2(3.6, 1.8)],
                stroke,
            );
        }
        Glyph::Down => {
            painter.line(
                vec![
                    c + vec2(-3.6, -1.8),
                    c + vec2(0.0, 2.0),
                    c + vec2(3.6, -1.8),
                ],
                stroke,
            );
        }
        Glyph::Plus => {
            painter.line_segment([c + vec2(-3.4, 0.0), c + vec2(3.4, 0.0)], stroke);
            painter.line_segment([c + vec2(0.0, -3.4), c + vec2(0.0, 3.4)], stroke);
        }
        Glyph::Minus => {
            painter.line_segment([c + vec2(-3.4, 0.0), c + vec2(3.4, 0.0)], stroke);
        }
        Glyph::Equals => {
            for dy in [-1.8, 1.8] {
                painter.line_segment([c + vec2(-3.4, dy), c + vec2(3.4, dy)], stroke);
            }
        }
    }
}

#[cfg(test)]
#[path = "shortcuts_tests.rs"]
mod shortcuts_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::LanguagePref;
    use eframe::egui::{Event, Pos2, RawInput};

    fn run(
        ctx: &egui::Context,
        keyboard: &mut KeyboardShortcuts,
        i18n: &I18n,
        palette: &Palette,
        chrome: &mut Chrome,
        width: f32,
        events: Vec<Event>,
    ) -> Vec<(String, Rect)> {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 3000.0))),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(raw, |ui| {
            shortcuts_controls(ui, keyboard, i18n, palette, chrome);
        });
        let ppp = ctx.pixels_per_point() as f64;
        let buttons = out
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|update| {
                update
                    .nodes
                    .iter()
                    .filter_map(|(_, node)| {
                        if node.role() != Role::Button {
                            return None;
                        }
                        let rect = node.bounds()?;
                        Some((
                            node.label()?.to_owned(),
                            Rect::from_min_max(
                                pos2((rect.x0 / ppp) as f32, (rect.y0 / ppp) as f32),
                                pos2((rect.x1 / ppp) as f32, (rect.y1 / ppp) as f32),
                            ),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default();
        out.textures_delta.clear();
        buttons
    }

    fn pointer(pos: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button: eframe::egui::PointerButton::Primary,
                pressed,
                modifiers: eframe::egui::Modifiers::NONE,
            },
        ]
    }

    #[test]
    fn keycaps_expose_accessible_labels_and_fit_wide_and_narrow() {
        for width in [620.0_f32, 260.0, 200.0] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let i18n = I18n::load(LanguagePref::En, crate::model::Language::En);
            let palette = Palette::light();
            let mut keyboard = KeyboardShortcuts::default();
            let mut chrome = Chrome::new();
            let buttons = run(
                &ctx,
                &mut keyboard,
                &i18n,
                &palette,
                &mut chrome,
                width,
                vec![],
            );
            for caption in [
                "Ctrl+L",
                "Ctrl+O",
                "Alt+Left",
                "Page Down",
                "Ctrl+R",
                "Ctrl+P",
                "Ctrl+S",
                "Ctrl+Down",
                "Ctrl+Up",
                "Add shortcut",
            ] {
                assert!(
                    buttons.iter().any(|(label, _)| label == caption),
                    "missing accessible button {caption:?} at width {width}"
                );
            }
            // ZoomIn already uses both slots, so every other command shows an add key.
            assert_eq!(
                buttons.iter().filter(|(l, _)| l == "Add shortcut").count(),
                ShortcutCommand::ALL.len() - 1
            );
            for (label, rect) in &buttons {
                assert!(
                    rect.left() >= -0.5 && rect.right() <= width + 0.5,
                    "{label:?} exceeds width {width}: {rect:?}"
                );
            }
            // Keys never overlap the add key; wide rows push them to the right,
            // rows too narrow for name and keys side by side start them at the left.
            let ctrl_l = buttons.iter().find(|(l, _)| l == "Ctrl+L").unwrap().1;
            let add_l = buttons.iter().find(|(l, _)| l == "Add shortcut").unwrap().1;
            assert!(ctrl_l.right() < add_l.left());
            if width < 220.0 {
                assert!(ctrl_l.left() < 64.0, "stacked keys start at the row's left");
            } else if width > 400.0 {
                assert!(
                    ctrl_l.right() > width - 60.0,
                    "wide rows right-align keycaps"
                );
            }
        }
    }

    #[test]
    fn clicking_a_keycap_starts_recording_and_shows_status() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let i18n = I18n::load(LanguagePref::En, crate::model::Language::En);
        let palette = Palette::light();
        let mut keyboard = KeyboardShortcuts::default();
        let mut chrome = Chrome::new();
        let buttons = run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            vec![],
        );
        let target = buttons
            .iter()
            .find(|(l, _)| l == "Ctrl+O")
            .unwrap()
            .1
            .center();
        run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            pointer(target, true),
        );
        assert_eq!(
            chrome.recording_shortcut, None,
            "press alone must not toggle"
        );
        run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            pointer(target, false),
        );
        assert_eq!(
            chrome.recording_shortcut,
            Some((ShortcutCommand::OpenFile, 0))
        );
        let buttons = run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            vec![],
        );
        assert!(buttons.iter().any(|(l, _)| l == "Press keys…"));
        assert!(!buttons.iter().any(|(l, _)| l == "Ctrl+O"));
        // Clicking the recording chip again cancels without changing the binding.
        let chip = buttons
            .iter()
            .find(|(l, _)| l == "Press keys…")
            .unwrap()
            .1
            .center();
        run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            pointer(chip, true),
        );
        run(
            &ctx,
            &mut keyboard,
            &i18n,
            &palette,
            &mut chrome,
            620.0,
            pointer(chip, false),
        );
        assert_eq!(chrome.recording_shortcut, None);
        assert_eq!(
            keyboard.keys_for(ShortcutCommand::OpenFile),
            &[KeyBinding::ctrl(BindingKey::O)]
        );
    }
}
