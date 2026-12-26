//! Editing the active chapter replaces just the reading area until save or cancel.
use super::{danger_button, primary_button, strings};
use crate::library::ChapterEdit;
use crate::model::{Language, Preferences};
use egui::{
    Align, FontId, Frame, Id, Layout, Margin, RichText, ScrollArea, Sense, TextEdit, Ui,
    ViewportCommand,
};

pub(crate) fn document_id() -> Id {
    Id::unique("chapter-actions")
}

pub(crate) fn gesture(
    ui: &mut Ui,
    i18n: &crate::platform::I18n,
    actions: &mut Vec<crate::model::Action>,
) -> bool {
    use crate::model::Action;
    let mut area = ui.available_rect_before_wrap();
    area.max.x -= ui.spacing().scroll.bar_width + 5.;
    let response = ui.interact(area, document_id(), Sense::click());
    let label = strings(i18n.language()).edit_chapter;
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let mut edit = response.double_clicked();
    response.context_menu(|ui| {
        for (key, action) in [
            ("search.open", Action::Search),
            ("bookmark.add", Action::Bookmark),
        ] {
            if ui.button(i18n.tr(key)).clicked() {
                actions.push(action);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(label).clicked() {
            edit = true;
            ui.close();
        }
    });
    edit
}

pub(crate) enum Outcome {
    Stay,
    Save,
    Leave,
}

pub(crate) struct Editor {
    pub original: ChapterEdit,
    pub draft: ChapterEdit,
    pub error: Option<String>,
    paragraph: usize,
    offset: usize,
    focus: bool,
    confirm: bool,
    closing: bool,
}

impl Editor {
    pub fn new(original: ChapterEdit, paragraph: usize, offset: usize) -> Self {
        Self {
            draft: original.clone(),
            original,
            error: None,
            paragraph,
            offset,
            focus: true,
            confirm: false,
            closing: false,
        }
    }

    pub fn resume(&self, original_position: (usize, usize)) -> (usize, usize) {
        if self.original.text == self.draft.text {
            return original_position;
        }
        // After conversion each nonempty paragraph becomes a single reading block.
        // Keep the original passage in view when preceding paragraphs were inserted.
        let current = self.original.text.split("\n\n").nth(self.paragraph);
        let closest = self
            .draft
            .text
            .split("\n\n")
            .filter(|p| !p.trim().is_empty())
            .enumerate()
            .filter(|(_, p)| Some(*p) == current)
            .map(|(i, _)| i)
            .min_by_key(|i| i.abs_diff(self.paragraph));
        (closest.unwrap_or(self.paragraph), self.offset)
    }

    pub fn show(
        &mut self,
        ui: &mut Ui,
        index: usize,
        lang: Language,
        prefs: &Preferences,
        busy: bool,
    ) -> Outcome {
        let t = strings(lang);
        let ctx = ui.ctx().clone();
        let mut save = false;
        let mut cancel = false;
        let close = ctx.input(|i| i.viewport().close_requested());
        if close {
            ctx.send_viewport_cmd(ViewportCommand::CancelClose);
        }
        if !busy && !self.confirm {
            save = ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S));
            cancel =
                close || ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
        }
        let pad = if ui.available_width() < 540. { 10 } else { 20 };
        let frame = Frame::new()
            .fill(ui.visuals().panel_fill)
            .inner_margin(Margin::symmetric(pad, 12));
        egui::CentralPanel::default().frame(frame).show(ui, |ui| {
            if busy || self.confirm {
                ui.disable();
            }
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("{} {}", t.chapter, index + 1))
                        .size(17.)
                        .strong(),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_enabled_ui(!self.draft.title.trim().is_empty(), |ui| {
                        save |= primary_button(ui, if busy { t.saving } else { t.save })
                            .on_hover_text("Ctrl+S")
                            .clicked();
                    });
                    cancel |= ui.button(t.cancel).clicked();
                });
            });
            ui.add_space(6.);
            let title_id = Id::unique("chapter-edit-title");
            let text_id = Id::unique("chapter-edit-text");
            if self.focus {
                // Discard undo histories from previously edited chapters.
                TextEdit::store_state(&ctx, title_id, Default::default());
                let mut state = egui::text_edit::TextEditState::default();
                let start = self
                    .original
                    .text
                    .split("\n\n")
                    .take(self.paragraph)
                    .map(|p| p.chars().count() + 2)
                    .sum::<usize>();
                let cursor = egui::text::CCursor::new(
                    (start + self.offset).min(self.original.text.chars().count()),
                );
                state
                    .cursor
                    .set_char_range(Some(egui::text::CCursorRange::one(cursor)));
                TextEdit::store_state(&ctx, text_id, state);
                ctx.memory_mut(|m| m.request_focus(text_id));
            }
            ui.add(
                TextEdit::singleline(&mut self.draft.title)
                    .id(title_id)
                    .hint_text(t.chapter_title)
                    .desired_width(f32::INFINITY),
            )
            .accessible_name(t.chapter_title);
            ui.label(RichText::new(t.chapter_text).size(12.).weak());
            if let Some(message) = &self.error {
                ui.colored_label(ui.visuals().error_fg_color, message);
            }
            let height = ui.available_height().max(40.);
            ScrollArea::vertical()
                .id_salt("chapter-text-area")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let out = TextEdit::multiline(&mut self.draft.text)
                        .id(text_id)
                        .font(FontId::new(
                            prefs.font_size,
                            crate::reader::fonts::family(prefs.reading_font),
                        ))
                        .desired_width(f32::INFINITY)
                        .min_size(egui::vec2(0., height))
                        .hint_text(t.chapter_empty)
                        .show(ui);
                    if self.focus {
                        if let Some(range) = out.cursor_range {
                            let caret = out
                                .galley
                                .pos_from_cursor(range.primary)
                                .translate(out.galley_pos.to_vec2());
                            ui.scroll_to_rect(caret, Some(Align::Min));
                        }
                        self.focus = false;
                    }
                    out.response.response.accessible_name(t.chapter_empty);
                });
        });
        if busy {
            return Outcome::Stay;
        }
        if self.confirm {
            let response = egui::Modal::new(Id::unique("discard-chapter")).show(&ctx, |ui| {
                ui.set_width((ctx.content_rect().width() - 60.).min(390.));
                ui.heading(t.discard_title);
                ui.label(t.discard_body);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t.keep_editing).clicked() {
                        ui.close();
                    }
                    danger_button(ui, t.discard).clicked()
                })
                .inner
            });
            if response.inner {
                if self.closing {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                return Outcome::Leave;
            }
            if response.should_close() {
                self.confirm = false;
                self.closing = false;
            }
        } else if cancel {
            if self.draft == self.original {
                if close {
                    ctx.send_viewport_cmd(ViewportCommand::Close);
                }
                return Outcome::Leave;
            }
            self.confirm = true;
            self.closing = close;
            ctx.request_repaint();
        } else if save && !self.draft.title.trim().is_empty() {
            if self.draft == self.original {
                return Outcome::Leave;
            }
            return Outcome::Save;
        }
        Outcome::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2, Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    fn input(events: Vec<Event>) -> RawInput {
        RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        }
    }

    fn pointer(pos: Pos2, button: PointerButton, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(pos),
            Event::PointerButton {
                pos,
                button,
                pressed,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    fn render(ctx: &Context, events: Vec<Event>) -> (bool, Vec<(String, Rect)>) {
        let mut edit = false;
        let full = ctx.run_ui(input(events), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let i18n =
                    crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
                edit |= gesture(ui, &i18n, &mut Vec::new());
            });
        });
        let mut rects = Vec::new();
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    out.push((text.galley.job.text.clone(), text.visual_bounding_rect()))
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &full.shapes {
            walk(&clipped.shape, &mut rects);
        }
        full.drop_without_applying_deltas();
        (edit, rects)
    }

    #[test]
    fn right_click_menu_and_double_click_enter_edit() {
        for menu in [true, false] {
            let ctx = Context::default();
            let pos = pos2(360., 260.);
            let mut requested = false;
            for _ in 0..2 {
                assert!(!render(&ctx, vec![Event::PointerMoved(pos)]).0);
            }
            if menu {
                for pressed in [true, false] {
                    let (edit, _) = render(&ctx, pointer(pos, PointerButton::Secondary, pressed));
                    assert!(!edit, "opening the menu must not edit yet");
                }
                let mut target = None;
                for _ in 0..3 {
                    let (edit, rects) = render(&ctx, vec![Event::PointerMoved(pos)]);
                    assert!(!edit);
                    target = rects
                        .into_iter()
                        .find_map(|(text, rect)| (text == "Edit chapter").then_some(rect.center()));
                }
                let target = target.expect("context menu action is drawn");
                requested |= render(&ctx, pointer(target, PointerButton::Primary, true)).0;
                requested |= render(&ctx, pointer(target, PointerButton::Primary, false)).0;
            } else {
                for _ in 0..2 {
                    requested |= render(&ctx, pointer(pos, PointerButton::Primary, true)).0;
                    requested |= render(&ctx, pointer(pos, PointerButton::Primary, false)).0;
                }
            }
            assert!(
                requested,
                "menu={menu}: action must open the chapter editor"
            );
        }
    }

    fn editor_render(
        ctx: &Context,
        editor: &mut Editor,
        events: Vec<Event>,
    ) -> (Outcome, Vec<(String, Rect)>) {
        let mut outcome = Outcome::Stay;
        let full = ctx.run_ui(input(events), |ui| {
            outcome = editor.show(ui, 0, Language::En, &Preferences::default(), false);
        });
        let mut rects = Vec::new();
        fn walk(shape: &egui::epaint::Shape, out: &mut Vec<(String, Rect)>) {
            match shape {
                egui::epaint::Shape::Text(text) => {
                    out.push((text.galley.job.text.clone(), text.visual_bounding_rect()))
                }
                egui::epaint::Shape::Vec(shapes) => {
                    for shape in shapes {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        for clipped in &full.shapes {
            walk(&clipped.shape, &mut rects);
        }
        full.drop_without_applying_deltas();
        (outcome, rects)
    }

    fn find_text_center(rects: &[(String, Rect)], text: &str) -> Pos2 {
        rects
            .iter()
            .find_map(|(label, rect)| (label == text).then_some(rect.center()))
            .unwrap_or_else(|| panic!("missing button text {text:?}"))
    }

    fn click_editor(
        ctx: &Context,
        editor: &mut Editor,
        target: Pos2,
    ) -> (Outcome, Vec<(String, Rect)>) {
        for _ in 0..2 {
            editor_render(ctx, editor, vec![Event::PointerMoved(target)]);
        }
        let (out, _) = editor_render(ctx, editor, pointer(target, PointerButton::Primary, true));
        assert!(matches!(out, Outcome::Stay));
        editor_render(ctx, editor, pointer(target, PointerButton::Primary, false))
    }

    fn escape_event(pressed: bool) -> Event {
        Event::Key {
            key: egui::Key::Escape,
            modifiers: Modifiers::NONE,
            physical_key: None,
            pressed,
            repeat: false,
        }
    }

    #[test]
    fn cancel_and_close_only_discard_after_confirmation() {
        let ctx = Context::default();
        let original = ChapterEdit {
            title: "One".into(),
            text: "Original text.".into(),
        };
        let mut editor = Editor::new(original, 0, 0);
        let _ = editor_render(&ctx, &mut editor, Vec::new());
        editor.draft.text.push_str(" Unsaved.");
        let (out, _) = editor_render(&ctx, &mut editor, vec![escape_event(true)]);
        assert!(
            matches!(out, Outcome::Stay),
            "dirty cancel needs confirmation"
        );
        assert!(editor.confirm);
        let _ = editor_render(&ctx, &mut editor, vec![escape_event(false)]);
        let (_, rects) = editor_render(&ctx, &mut editor, Vec::new());
        assert!(
            rects
                .iter()
                .any(|(text, _)| text == "Discard unsaved changes?"),
            "confirmation dialog is drawn"
        );

        // Keep editing returns to the dirty editor without losing the text.
        let keep = find_text_center(&rects, "Keep editing");
        let (out, _) = click_editor(&ctx, &mut editor, keep);
        assert!(matches!(out, Outcome::Stay));
        assert!(!editor.confirm, "keeping editing dismisses the prompt");
        assert!(editor.draft.text.ends_with("Unsaved."));

        // Cancel again and confirm Discard: leaves without saving.
        let _ = editor_render(&ctx, &mut editor, vec![escape_event(true)]);
        let _ = editor_render(&ctx, &mut editor, vec![escape_event(false)]);
        let (_, rects) = editor_render(&ctx, &mut editor, Vec::new());
        let discard = find_text_center(&rects, "Discard");
        let (out, _) = click_editor(&ctx, &mut editor, discard);
        assert!(matches!(out, Outcome::Leave));
        assert!(
            editor.draft.text.ends_with("Unsaved."),
            "caller decides not to save"
        );
    }

    #[test]
    fn clean_cancel_leaves_without_prompt() {
        let ctx = Context::default();
        let mut editor = Editor::new(
            ChapterEdit {
                title: "One".into(),
                text: "Text.".into(),
            },
            0,
            0,
        );
        let _ = editor_render(&ctx, &mut editor, Vec::new());
        let (out, _) = editor_render(&ctx, &mut editor, vec![escape_event(true)]);
        assert!(matches!(out, Outcome::Leave));
        assert!(!editor.confirm);
    }
}
