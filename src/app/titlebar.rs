use super::ReaderApp;
use crate::model::{Language, APP_NAME};
use egui::{
    vec2, Align2, Color32, CursorIcon, FontId, Frame, Panel, PointerButton, Pos2, Rect,
    ResizeDirection, Role, Sense, Stroke, StrokeKind, Ui, ViewportCommand, WidgetInfo,
};

const HEIGHT: f32 = 40.;
const BUTTON: f32 = 46.;

impl ReaderApp {
    pub(super) fn titlebar(&mut self, ui: &mut Ui) -> Rect {
        let ctx = ui.ctx().clone();
        let maximized = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
        let fullscreen = ctx.input(|i| i.viewport().fullscreen.unwrap_or(false));
        let palette = self.palette;
        let labels = match self.i18n.language() {
            Language::De => ["Minimieren", "Maximieren", "Schließen", "Wiederherstellen"],
            Language::En => ["Minimize", "Maximize", "Close", "Restore"],
            Language::Fr => ["Réduire", "Agrandir", "Fermer", "Restaurer"],
            Language::Es => ["Minimizar", "Maximizar", "Cerrar", "Restaurar"],
        };
        Panel::top("titlebar")
            .exact_size(HEIGHT)
            .resizable(false)
            .show_separator_line(false)
            .frame(Frame::NONE.fill(palette.panel))
            .show(ui, |ui| {
                let bar = ui.max_rect();
                let painter = ui.painter();
                painter.hline(
                    bar.x_range(),
                    bar.bottom() - 0.5,
                    Stroke::new(1., palette.border),
                );
                let active = if maximized {
                    bar
                } else {
                    bar.intersect(ctx.content_rect().shrink(5.))
                };
                let mut drag = active;
                drag.max.x = bar.right() - BUTTON * 3.;
                let response =
                    ui.interact(drag, ui.scope_id().with("drag"), Sense::click_and_drag());
                // Dragging and maximizing would leave the fullscreen view.
                if !fullscreen && response.double_clicked() {
                    ctx.send_viewport_cmd(ViewportCommand::Maximized(!maximized));
                } else if !fullscreen && response.drag_started_by(PointerButton::Primary) {
                    ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                }
                let origin = bar.left_center();
                egui::Image::new(&self.title_icon).paint_at(
                    ui,
                    Rect::from_center_size(origin + vec2(25., 0.), vec2(24., 24.)),
                );
                painter.text(
                    origin + vec2(44., 0.),
                    Align2::LEFT_CENTER,
                    APP_NAME,
                    FontId::proportional(14.),
                    palette.text,
                );
                for (i, command) in [
                    ViewportCommand::Minimized(true),
                    ViewportCommand::Maximized(!maximized),
                    ViewportCommand::Close,
                ]
                .into_iter()
                .enumerate()
                {
                    let rect = Rect::from_min_size(
                        bar.right_top() - vec2((3 - i) as f32 * BUTTON, 0.),
                        vec2(BUTTON, HEIGHT),
                    );
                    let label = labels[if i == 1 && (maximized || fullscreen) {
                        3
                    } else {
                        i
                    }];
                    let r = ui
                        .interact(
                            rect.intersect(active),
                            ui.scope_id().with(i),
                            Sense::click(),
                        )
                        .on_hover_text(label);
                    r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                    let t = ctx.animate_bool_with_time(r.id, r.hovered() || r.has_focus(), 0.11);
                    let close = i == 2;
                    let fill = if close {
                        Color32::from_rgb(202, 48, 66)
                    } else {
                        palette.selection
                    };
                    painter.rect_filled(rect.shrink(3.), 6., palette.panel.lerp_to_gamma(fill, t));
                    let color = if close {
                        palette.text.lerp_to_gamma(Color32::WHITE, t)
                    } else {
                        palette.text
                    };
                    let stroke = Stroke::new(1.25, color);
                    let glyph = Rect::from_center_size(rect.center(), vec2(10., 10.));
                    match i {
                        0 => {
                            painter.hline(glyph.x_range(), glyph.center().y, stroke);
                        }
                        1 if maximized || fullscreen => {
                            let back = glyph.translate(vec2(1., -1.)).shrink(1.);
                            painter.rect_stroke(back, 1., stroke, StrokeKind::Inside);
                            painter.rect(
                                back.translate(vec2(-2., 2.)),
                                1.,
                                palette.panel.lerp_to_gamma(fill, t),
                                stroke,
                                StrokeKind::Inside,
                            );
                        }
                        1 => {
                            painter.rect_stroke(glyph, 1., stroke, StrokeKind::Inside);
                        }
                        _ => {
                            painter.line_segment([glyph.left_top(), glyph.right_bottom()], stroke);
                            painter.line_segment([glyph.left_bottom(), glyph.right_top()], stroke);
                        }
                    }
                    if r.clicked() {
                        if fullscreen && i == 1 {
                            self.fullscreen.toggle(&ctx);
                        } else {
                            ctx.send_viewport_cmd(command);
                        }
                    }
                }
                bar
            })
            .inner
    }

    pub(super) fn reading_status(&self, ui: &Ui, bar: Rect) {
        let Some(book) = &self.view.book else { return };
        let chapters = &book.index.chapters;
        let Some(chapter) = chapters.get(book.chapter_idx) else {
            return;
        };
        let fraction =
            (book.chapter_idx as f32 + self.reader.chapter_progress()) / chapters.len() as f32;
        let painter = ui.painter();
        painter.hline(
            bar.left()..=bar.left() + bar.width() * fraction,
            bar.bottom() - 1.,
            Stroke::new(2., self.palette.accent),
        );
        if let Some(title) = chapter
            .title
            .as_deref()
            .filter(|t| bar.width() > 560. && t.len() < 512)
        {
            let text = painter.layout_no_wrap(
                title.to_owned(),
                FontId::proportional(12.),
                self.palette.muted,
            );
            if text.size().x < bar.width() - 310. {
                painter.galley(bar.center() - text.size() * 0.5, text, self.palette.muted);
            }
        }
    }
}

// An undecorated window has no native resize borders. Hand off to Windows on press.
pub(super) fn resize(ctx: &egui::Context) {
    let Some((direction, cursor, pressed)) = ctx.input(|i| {
        if i.viewport().maximized == Some(true) || i.viewport().fullscreen == Some(true) {
            return None;
        }
        let (direction, cursor) = edge(i.content_rect(), i.pointer.hover_pos()?)?;
        Some((direction, cursor, i.pointer.primary_pressed()))
    }) else {
        return;
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(ViewportCommand::BeginResize(direction));
    }
}

fn edge(rect: Rect, pos: Pos2) -> Option<(ResizeDirection, CursorIcon)> {
    use ResizeDirection::*;
    if !rect.contains(pos) {
        return None;
    }
    let x = pos.x - rect.left();
    let y = pos.y - rect.top();
    let right = rect.width() - x;
    let bottom = rect.height() - y;
    Some(if x.min(right).min(y).min(bottom) > 5. {
        return None;
    } else if x < 10. && y < 10. {
        (NorthWest, CursorIcon::ResizeNwSe)
    } else if right < 10. && y < 10. {
        (NorthEast, CursorIcon::ResizeNeSw)
    } else if x < 10. && bottom < 10. {
        (SouthWest, CursorIcon::ResizeNeSw)
    } else if right < 10. && bottom < 10. {
        (SouthEast, CursorIcon::ResizeNwSe)
    } else if x <= 5. {
        (West, CursorIcon::ResizeHorizontal)
    } else if right <= 5. {
        (East, CursorIcon::ResizeHorizontal)
    } else if y <= 5. {
        (North, CursorIcon::ResizeVertical)
    } else {
        (South, CursorIcon::ResizeVertical)
    })
}

#[test]
fn resize_zones_leave_caption_controls_free() {
    use egui::pos2;
    let window = Rect::from_min_size(pos2(0., 0.), vec2(800., 500.));
    assert_eq!(
        edge(window, pos2(799., 497.)).unwrap().0,
        ResizeDirection::SouthEast
    );
    assert_eq!(
        edge(window, pos2(400., 2.)).unwrap().0,
        ResizeDirection::North
    );
    assert!(edge(window, pos2(777., 20.)).is_none());
}
