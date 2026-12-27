//! Small drawing and text helpers shared by the UI modules.

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Button, Color32, CornerRadius, FontId, FontSelection,
    Label, Rect, Response, RichText, Sense, Shape, Stroke, StrokeKind, TextStyle, TextWrapMode, Ui,
    Vec2, WidgetInfo, WidgetText,
};

use crate::platform::Palette;

/// Same palette colour with a different alpha, e.g. for scrims.
pub(crate) fn with_alpha(color: Color32, alpha: u8) -> Color32 {
    let [r, g, b, _] = color.to_array();
    Color32::from_rgba_unmultiplied(r, g, b, alpha)
}

/// Linear blend between two opaque palette colours (`t` clamped to 0..=1).
pub(crate) fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    a.lerp_to_gamma(b, t.clamp(0.0, 1.0))
}

/// Return keyboard focus to the widget that opened a popup when focus had moved
/// into the popup and it closes without a pointer click.
pub(crate) fn restore_popup_focus(ctx: &egui::Context, trigger: egui::Id, open: bool) {
    let key = trigger.with("ui-popup-focus-return");
    if open {
        let focused_inside = ctx
            .memory(|memory| memory.focused())
            .is_some_and(|focused| focused != trigger);
        let had_focus = ctx
            .data(|data| data.get_temp::<(egui::Id, bool)>(key))
            .is_some_and(|(_, had_focus)| had_focus);
        ctx.data_mut(|data| data.insert_temp(key, (trigger, had_focus || focused_inside)));
    } else if let Some((target, had_focus)) =
        ctx.data(|data| data.get_temp::<(egui::Id, bool)>(key))
    {
        ctx.data_mut(|data| data.remove::<(egui::Id, bool)>(key));
        if had_focus && !ctx.input(|input| input.pointer.any_click()) {
            ctx.memory_mut(|memory| memory.request_focus(target));
        }
    }
}

/// Translucent veil painted behind the contents overlay and drop target.
pub(crate) fn scrim_color(palette: &Palette) -> Color32 {
    with_alpha(palette.bg, 200)
}

/// Layout job that wraps at word boundaries and, when requested, also breaks
/// long unbroken tokens such as file paths.
pub(crate) fn text_job(
    ui: &Ui,
    text: &str,
    color: Color32,
    break_anywhere: bool,
    wrap_width: f32,
) -> LayoutJob {
    let mut job = std::sync::Arc::unwrap_or_clone(
        WidgetText::from(RichText::new(text).color(color)).into_layout_job(
            ui.style(),
            FontSelection::Default,
            Align::LEFT,
        ),
    );
    job.wrap.break_anywhere = break_anywhere;
    job.wrap.max_width = wrap_width.max(1.0);
    job
}

/// Wrapping, non-selectable text label constrained to the available width.
pub(crate) fn wrapped_label(
    ui: &mut Ui,
    text: &str,
    color: Color32,
    break_anywhere: bool,
) -> Response {
    let width = ui.available_width().max(1.0);
    let job = text_job(ui, text, color, break_anywhere, width);
    ui.add(
        Label::new(job)
            .wrap_mode(TextWrapMode::Wrap)
            .selectable(false),
    )
}

/// Accent-filled main action button with a visible keyboard focus ring.
pub(crate) fn primary_button(ui: &mut Ui, palette: &Palette, text: &str) -> Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for visuals in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            visuals.weak_bg_fill = palette.accent;
            visuals.bg_fill = palette.accent;
            visuals.fg_stroke.color = palette.on_accent;
        }
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.accent);
        widgets.hovered.bg_stroke = Stroke::new(1.5, palette.on_accent);
        // Focused widgets use the `active` visuals, so this doubles as focus ring.
        widgets.active.bg_stroke = Stroke::new(2.0, palette.text);
        ui.add(Button::new(text).min_size(egui::vec2(180.0, 36.0)))
    })
    .inner
}

/// Proportional body font used for custom drawn labels.
pub(crate) fn body_font(ui: &Ui) -> FontId {
    ui.style()
        .text_styles
        .get(&egui::TextStyle::Body)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(14.0))
}

/// Button text font (falls back to the body size).
pub(crate) fn button_font(ui: &Ui) -> FontId {
    ui.style()
        .text_styles
        .get(&TextStyle::Button)
        .cloned()
        .unwrap_or_else(|| FontId::proportional(14.0))
}

/// Small custom painted navigation icons (the default fonts have no icon set).
#[derive(Clone, Copy, Debug)]
pub(crate) enum Icon {
    Library,
    Contents,
    Open,
    ChevronLeft,
    ChevronRight,
    Close,
    Speak,
    AutoScroll,
    Statistics,
    Backup,
    Restore,
    Pause,
    Play,
    Stop,
    Gear,
    Timer,
    Rename,
    Delete,
}

pub(crate) fn paint_icon(painter: &egui::Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    match icon {
        Icon::Statistics => {
            for (dx, height) in [(-5., 8.), (0., 14.), (5., 11.)] {
                painter.line_segment(
                    [c + vec2(dx, 7.), c + vec2(dx, 7. - height)],
                    Stroke::new(3., color),
                );
            }
        }
        Icon::Backup | Icon::Restore => {
            let stroke = Stroke::new(1.7, color);
            let y = if matches!(icon, Icon::Backup) {
                -6.
            } else {
                4.
            };
            let tip = c + vec2(0., y);
            painter.line_segment([c + vec2(0., -6.), c + vec2(0., 4.)], stroke);
            for dx in [-4., 4.] {
                painter.line_segment([tip, tip + vec2(dx, -y.signum() * 4.)], stroke);
            }
            painter.line_segment([c + vec2(-7., 7.), c + vec2(7., 7.)], stroke);
        }
        Icon::AutoScroll => {
            let stroke = Stroke::new(1.7, color);
            for y in [-4., 1.] {
                painter.line_segment([c + vec2(-5., y), c + vec2(0., y + 4.)], stroke);
                painter.line_segment([c + vec2(0., y + 4.), c + vec2(5., y)], stroke);
            }
        }
        Icon::Library => {
            // Three book spines on a shelf.
            for (dx, top, bottom) in [(-5.2, -4.4, 4.6), (-1.3, -5.6, 4.6), (2.6, -3.0, 4.6)] {
                let spine = Rect::from_min_max(
                    pos2(c.x + dx - 1.5, c.y + top),
                    pos2(c.x + dx + 1.5, c.y + bottom),
                );
                painter.rect_filled(spine, CornerRadius::same(1), color);
            }
            let shelf = Rect::from_min_max(pos2(c.x - 6.8, c.y + 4.6), pos2(c.x + 6.8, c.y + 6.0));
            painter.rect_filled(shelf, CornerRadius::same(1), color);
        }
        Icon::Contents => {
            // Bulleted list.
            let stroke = Stroke::new(1.6, color);
            for dy in [-4.6, 0.0, 4.6] {
                painter.circle_filled(pos2(c.x - 5.4, c.y + dy), 1.2, color);
                painter.line_segment(
                    [pos2(c.x - 1.8, c.y + dy), pos2(c.x + 6.2, c.y + dy)],
                    stroke,
                );
            }
        }
        Icon::Open => {
            // Open book: two pages meeting at the spine.
            let stroke = Stroke::new(1.5, color);
            let p = |x: f32, y: f32| pos2(c.x + x * 0.85, c.y + y * 0.85);
            painter.line(
                vec![p(0.0, -4.6), p(-6.6, -3.2), p(-6.6, 4.4), p(0.0, 5.8)],
                stroke,
            );
            painter.line(
                vec![p(0.0, -4.6), p(6.6, -3.2), p(6.6, 4.4), p(0.0, 5.8)],
                stroke,
            );
            painter.line_segment([p(0.0, -4.6), p(0.0, 5.8)], stroke);
        }
        Icon::ChevronLeft => {
            let stroke = Stroke::new(1.8, color);
            painter.line(
                vec![
                    pos2(c.x + 2.4, c.y - 4.6),
                    pos2(c.x - 2.4, c.y),
                    pos2(c.x + 2.4, c.y + 4.6),
                ],
                stroke,
            );
        }
        Icon::ChevronRight => {
            let stroke = Stroke::new(1.8, color);
            painter.line(
                vec![
                    pos2(c.x - 2.4, c.y - 4.6),
                    pos2(c.x + 2.4, c.y),
                    pos2(c.x - 2.4, c.y + 4.6),
                ],
                stroke,
            );
        }
        Icon::Close => {
            let stroke = Stroke::new(1.7, color);
            painter.line_segment(
                [pos2(c.x - 4.0, c.y - 4.0), pos2(c.x + 4.0, c.y + 4.0)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x + 4.0, c.y - 4.0), pos2(c.x - 4.0, c.y + 4.0)],
                stroke,
            );
        }
        Icon::Speak => {
            // Speaker with two sound arcs.
            painter.rect_filled(
                Rect::from_min_size(pos2(c.x - 6.6, c.y - 2.4), vec2(3.2, 4.8)),
                CornerRadius::same(1),
                color,
            );
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(c.x - 3.6, c.y - 2.4),
                    pos2(c.x + 0.2, c.y - 5.6),
                    pos2(c.x + 0.2, c.y + 5.6),
                    pos2(c.x - 3.6, c.y + 2.4),
                ],
                color,
                Stroke::NONE,
            ));
            let stroke = Stroke::new(1.4, color);
            painter.line(
                vec![
                    pos2(c.x + 2.4, c.y - 2.6),
                    pos2(c.x + 4.2, c.y),
                    pos2(c.x + 2.4, c.y + 2.6),
                ],
                stroke,
            );
            painter.line(
                vec![
                    pos2(c.x + 4.6, c.y - 4.6),
                    pos2(c.x + 6.8, c.y),
                    pos2(c.x + 4.6, c.y + 4.6),
                ],
                stroke,
            );
        }
        Icon::Pause => {
            for dx in [-3.8, 1.2] {
                painter.rect_filled(
                    Rect::from_min_size(pos2(c.x + dx, c.y - 5.0), vec2(2.8, 10.0)),
                    CornerRadius::same(1),
                    color,
                );
            }
        }
        Icon::Play => {
            painter.add(Shape::convex_polygon(
                vec![
                    pos2(c.x - 3.6, c.y - 5.4),
                    pos2(c.x + 5.4, c.y),
                    pos2(c.x - 3.6, c.y + 5.4),
                ],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Stop => {
            painter.rect_filled(
                Rect::from_min_size(pos2(c.x - 4.6, c.y - 4.6), vec2(9.2, 9.2)),
                CornerRadius::same(2),
                color,
            );
        }
        Icon::Gear => {
            // Toothed wheel: outer ring, eight teeth and a hub.
            let ring = 4.2;
            painter.circle_stroke(c, ring, Stroke::new(1.5, color));
            painter.circle_stroke(c, 1.25, Stroke::new(1.3, color));
            for i in 0..8 {
                let angle = i as f32 * std::f32::consts::TAU / 8.0;
                let dir = vec2(angle.cos(), angle.sin());
                painter.line_segment(
                    [c + dir * (ring - 0.2), c + dir * 6.4],
                    Stroke::new(2.6, color),
                );
            }
        }
        Icon::Timer => {
            // Clock face with hands.
            let stroke = Stroke::new(1.5, color);
            painter.circle_stroke(c, 5.8, stroke);
            painter.line_segment([c, pos2(c.x, c.y - 3.4)], stroke);
            painter.line_segment([c, pos2(c.x + 2.8, c.y + 1.2)], stroke);
        }
        Icon::Rename => {
            // Pencil with an underline.
            let stroke = Stroke::new(1.5, color);
            painter.line(
                vec![
                    pos2(c.x - 4.8, c.y + 1.8),
                    pos2(c.x + 2.8, c.y - 5.8),
                    pos2(c.x + 5.2, c.y - 3.4),
                    pos2(c.x - 2.4, c.y + 4.2),
                    pos2(c.x - 5.8, c.y + 4.8),
                    pos2(c.x - 4.8, c.y + 1.8),
                ],
                stroke,
            );
            painter.line_segment([pos2(c.x - 2.4, c.y + 4.2), pos2(c.x, c.y + 1.8)], stroke);
        }
        Icon::Delete => {
            // Trash can.
            let stroke = Stroke::new(1.5, color);
            let top = c.y - 4.4;
            painter.line_segment([pos2(c.x - 6.0, top), pos2(c.x + 6.0, top)], stroke);
            painter.line(
                vec![
                    pos2(c.x - 2.2, top),
                    pos2(c.x - 1.4, top - 2.4),
                    pos2(c.x + 1.4, top - 2.4),
                    pos2(c.x + 2.2, top),
                ],
                stroke,
            );
            let body = Rect::from_min_max(pos2(c.x - 4.4, top + 1.6), pos2(c.x + 4.4, c.y + 6.4));
            painter.rect_stroke(body, CornerRadius::same(2), stroke, StrokeKind::Inside);
            for dx in [-1.5, 1.5] {
                painter.line_segment(
                    [pos2(c.x + dx, top + 3.4), pos2(c.x + dx, c.y + 4.2)],
                    Stroke::new(1.2, color),
                );
            }
        }
    }
}

/// Shared rounded surface for header and sidebar icon buttons. Hover fades in
/// quickly and settles; selection, press and keyboard focus are immediate.
/// Returns the hover animation value (0..=1).
pub(super) fn button_surface(
    ui: &Ui,
    palette: &Palette,
    rect: Rect,
    resp: &Response,
    selected: bool,
) -> f32 {
    let on = ui.is_enabled();
    let radius = CornerRadius::same(8);
    let hot = on && (resp.hovered() || resp.has_focus());
    let held = on && resp.is_pointer_button_down_on();
    let t = if on {
        ui.ctx()
            .animate_bool_with_time(resp.id.with("hover"), hot, 0.12)
    } else {
        0.0
    };
    let painter = ui.painter();
    if selected || held || t > 0.0 {
        let fill = if selected || held {
            palette.selection
        } else {
            lerp_color(palette.panel, palette.selection, t)
        };
        painter.rect_filled(rect, radius, fill);
    }
    if selected {
        painter.rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0, palette.accent),
            StrokeKind::Inside,
        );
    } else if t > 0.0 {
        painter.rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(1.0, with_alpha(palette.accent, (t * 220.0) as u8)),
            StrokeKind::Inside,
        );
    }
    if on && resp.has_focus() {
        painter.rect_stroke(
            rect.shrink(0.5),
            radius,
            Stroke::new(2.0, palette.accent),
            StrokeKind::Inside,
        );
    }
    t
}

/// Header navigation button with a painted leading icon and visible label.
/// `selected`: `None` for a plain button, `Some(open)` for a toggle button.
/// Accessible name is the visible `text`; `tip` is the hover tooltip.
pub(crate) fn nav_button(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    text: &str,
    selected: Option<bool>,
    tip: &str,
) -> Response {
    let min_width = if matches!(icon, Icon::AutoScroll) {
        950.
    } else {
        760.
    };
    let galley = (ui.ctx().content_rect().width() >= min_width).then(|| {
        ui.painter()
            .layout_no_wrap(text.to_owned(), button_font(ui), palette.text)
    });
    let pad_x = 10.0;
    let icon_size = 16.0;
    let gap = 7.0;
    let height = 32.0_f32.max(ui.spacing().interact_size.y);
    let width = (2.0 * pad_x + icon_size + galley.as_ref().map_or(0., |g| gap + g.size().x)).ceil();
    let (_id, rect) = ui.allocate_space(vec2(width, height));
    let id = ui.make_persistent_id(("nav-button", text));
    let enabled = ui.is_enabled();
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_text(tip)
        .on_disabled_hover_text(tip);
    resp.widget_info(|| match selected {
        Some(on) => WidgetInfo::selected(egui::Role::Button, enabled, on, text),
        None => WidgetInfo::labeled(egui::Role::Button, enabled, text),
    });
    let active = selected == Some(true);
    let t = button_surface(ui, palette, rect, &resp, active);
    let icon_color = if active {
        palette.accent
    } else {
        lerp_color(palette.muted, palette.text, t)
    };
    let icon_rect = Rect::from_min_size(
        pos2(rect.left() + pad_x, rect.center().y - icon_size * 0.5),
        vec2(icon_size, icon_size),
    );
    let painter = ui.painter();
    paint_icon(painter, icon_rect, icon, icon_color);
    if let Some(galley) = galley {
        let text_pos = pos2(
            icon_rect.right() + gap,
            rect.center().y - galley.size().y * 0.5,
        );
        painter.galley(text_pos, galley, palette.text);
    }
    resp
}

/// Icon-only button (chapter navigation, close). Accessible name is `name`;
/// `tip` is shown on hover, also when disabled.
pub(crate) fn icon_button(
    ui: &mut Ui,
    palette: &Palette,
    icon: Icon,
    name: &str,
    tip: &str,
    enabled: bool,
    size: Vec2,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        let (_id, rect) = ui.allocate_space(size);
        let id = ui.make_persistent_id(("icon-button", name));
        let resp = ui
            .interact(rect, id, Sense::click())
            .on_hover_text(tip)
            .on_disabled_hover_text(tip);
        let on = ui.is_enabled();
        resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, on, name));
        let t = button_surface(ui, palette, rect, &resp, false);
        let color = if on {
            lerp_color(palette.muted, palette.text, t)
        } else {
            with_alpha(palette.muted, 120)
        };
        paint_icon(ui.painter(), rect, icon, color);
        resp
    })
    .inner
}
