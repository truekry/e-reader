//! Start, loading, error views plus the notice toast and drop overlay.

use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, FontId, Frame, Label, Layout, Margin, Rect, RichText,
    Sense, Spinner, Stroke, StrokeKind, Ui, UiBuilder, Vec2,
};

use crate::model::{Action, Notice, NoticeMessage, ReaderError, Severity};
use crate::platform::{I18n, Palette};

use super::widgets::{primary_button, scrim_color, wrapped_label};

/// Place a bounded column horizontally centred in the available area.
fn column(
    ui: &mut Ui,
    max_width: f32,
    top_pad: f32,
    align: Align,
    add_contents: impl FnOnce(&mut Ui),
) {
    let avail = ui.available_rect_before_wrap();
    // Keep text off the window edges even on narrow windows.
    let side = 16.0_f32.min((avail.width() - 120.0).max(0.0) * 0.5);
    let width = (avail.width() - 2.0 * side).min(max_width).max(100.0);
    let rect = Rect::from_min_size(
        pos2(avail.center().x - width * 0.5, avail.top() + top_pad),
        vec2(width, (avail.height() - top_pad).max(0.0)),
    );
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::top_down(align)),
        |ui| {
            ui.set_max_width(width);
            add_contents(ui);
        },
    );
}

/// Decode the embedded application icon (`assets/icon/e-reader.png`, the same
/// artwork used for the window icon and the Explorer resource) into a texture.
pub(crate) fn load_app_icon(ctx: &egui::Context) -> egui::TextureHandle {
    let bytes = include_bytes!("../../assets/icon/e-reader.png");
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png)
        .expect("embedded application icon is a valid PNG")
        .to_rgba8();
    let color = egui::ColorImage::from_rgba_unmultiplied(
        [image.width() as usize, image.height() as usize],
        image.as_raw(),
    );
    ctx.load_texture("e-reader-app-icon", color, egui::TextureOptions::LINEAR)
}

/// Empty window with app icon, open button and drag-and-drop hint.
pub(crate) fn show_start(
    ui: &mut Ui,
    i18n: &I18n,
    palette: &Palette,
    app_icon: &egui::TextureHandle,
    actions: &mut Vec<Action>,
) {
    let avail_h = ui.available_height();
    let top = (avail_h * 0.16).clamp(24.0, 140.0);
    column(ui, 480.0, top, Align::Center, |ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(112.0, 112.0), Sense::hover());
        ui.painter().image(
            app_icon.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            egui::Color32::WHITE,
        );
        ui.add_space(10.0);
        ui.heading(i18n.tr("app.name"));
        ui.add_space(22.0);
        if primary_button(ui, palette, &i18n.tr("start.open_button")).clicked() {
            actions.push(Action::OpenDialog);
        }
        ui.add_space(12.0);
        let hint = i18n.tr("start.drop_hint");
        ui.add(
            Label::new(RichText::new(hint).color(palette.muted))
                .wrap()
                .selectable(false)
                .halign(Align::Center),
        );
    });
}

/// Opening a book: spinner and file name.
pub(crate) fn show_loading(ui: &mut Ui, i18n: &I18n, palette: &Palette, file_name: &str) {
    column(ui, 480.0, 110.0, Align::Center, |ui| {
        ui.add(Spinner::new().size(28.0).color(palette.accent));
        ui.add_space(14.0);
        let text = i18n.tr_args("loading.book", &[("name", file_name)]);
        ui.add(
            Label::new(RichText::new(text).color(palette.text))
                .wrap()
                .selectable(false)
                .halign(Align::Center),
        );
    });
}

/// First open failed while no book is open: message, retry and open another.
pub(crate) fn show_open_error(
    ui: &mut Ui,
    i18n: &I18n,
    palette: &Palette,
    error: &ReaderError,
    actions: &mut Vec<Action>,
) {
    column(ui, 520.0, 64.0, Align::Min, |ui| {
        ui.heading(i18n.tr("error.title"));
        ui.add_space(8.0);
        let message = i18n.error(error);
        wrapped_label(ui, &message, palette.text, true);
        ui.add_space(20.0);
        if primary_button(ui, palette, &i18n.tr("error.retry")).clicked() {
            actions.push(Action::Retry);
        }
        ui.add_space(8.0);
        let open_other =
            ui.add(Button::new(i18n.tr("error.open_other")).min_size(vec2(180.0, 32.0)));
        if open_other.clicked() {
            actions.push(Action::OpenDialog);
        }
    });
}

/// Non-blocking notice toast at the top centre below the header.
pub(crate) fn show_notice(
    ctx: &egui::Context,
    top_offset: f32,
    i18n: &I18n,
    palette: &Palette,
    notice: &Notice,
    actions: &mut Vec<Action>,
) {
    let screen = ctx.content_rect();
    let max_w = (screen.width() - 32.0).clamp(180.0, 520.0);
    let text_w = (max_w - 30.0).max(120.0);
    let text = match &notice.message {
        NoticeMessage::Error(error) => i18n.error(error),
        NoticeMessage::Key(key) => i18n.tr(key),
    };
    let indicator = match notice.severity {
        Severity::Error => palette.error,
        Severity::Warning => palette.warning,
        Severity::Info => palette.accent,
    };

    let area_id = egui::Id::unique(("notice-toast", notice.id));
    let resp = egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_TOP, [0.0, top_offset])
        .show(ctx, |ui| {
            let inner = Frame::new()
                .fill(palette.panel)
                .stroke(Stroke::new(1.0, palette.border))
                .corner_radius(8)
                .inner_margin(Margin {
                    left: 18,
                    right: 12,
                    top: 10,
                    bottom: 10,
                })
                .show(ui, |ui| {
                    ui.set_max_width(text_w);
                    wrapped_label(ui, &text, palette.text, true);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if notice.retry_path.is_some()
                            && ui.add(Button::new(i18n.tr("notice.retry"))).clicked()
                        {
                            actions.push(Action::Retry);
                        }
                        if ui.add(Button::new(i18n.tr("notice.dismiss"))).clicked() {
                            actions.push(Action::DismissNotice);
                        }
                    });
                });
            let rect = inner.response.rect;
            let bar = Rect::from_min_size(
                pos2(rect.left() + 7.0, rect.top() + 8.0),
                vec2(3.0, (rect.height() - 16.0).max(0.0)),
            );
            ui.painter().rect_filled(bar, 1.5, indicator);
        });

    let layer = egui::LayerId::new(egui::Order::Foreground, area_id);
    ctx.move_to_top(layer);
    let _ = resp;
}

/// Full-window drop target shown while files are hovered over the window.
pub(crate) fn show_drop_overlay(ctx: &egui::Context, i18n: &I18n, palette: &Palette) {
    let screen = ctx.content_rect();
    let area_id = egui::Id::unique("drop-overlay");
    egui::Area::new(area_id)
        .order(egui::Order::Foreground)
        .fixed_pos(screen.min)
        .constrain(false)
        .interactable(false)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(screen.size(), Sense::hover());
            let painter = ui.painter();
            painter.rect_filled(rect, 0.0, scrim_color(palette));
            let box_size = Vec2::new(
                (rect.width() - 48.0).clamp(160.0, 420.0),
                (rect.height() - 48.0).clamp(80.0, 140.0),
            );
            let box_rect = Rect::from_center_size(rect.center(), box_size);
            painter.rect(
                box_rect,
                10,
                palette.panel,
                Stroke::new(2.0, palette.accent),
                StrokeKind::Inside,
            );
            let text = i18n.tr("start.drop_active");
            let galley = painter.layout(
                text,
                FontId::proportional(18.0),
                palette.text,
                (box_size.x - 28.0).max(40.0),
            );
            let pos = box_rect.center() - galley.size() * 0.5;
            painter.galley(pos, galley, palette.text);
        });
    ctx.move_to_top(egui::LayerId::new(egui::Order::Foreground, area_id));
}
