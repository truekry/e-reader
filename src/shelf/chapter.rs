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

#[allow(clippy::too_many_arguments)]
fn show_chapter_menu(
    ui: &mut Ui,
    i18n: &crate::platform::I18n,
    reader: &crate::reader::ReaderView,
    label: &str,
    menu_id: Id,
    actions: &mut Vec<crate::model::Action>,
    edit: &mut bool,
    copy: &mut bool,
    action_taken: &mut bool,
    focus_first: bool,
) {
    use crate::model::Action;
    let mut focused = false;
    let mut button = |ui: &mut Ui, text: String| -> bool {
        let response = ui.button(text);
        if focus_first && !focused {
            response.request_focus();
            focused = true;
        }
        let clicked = response.clicked();
        if clicked {
            *action_taken = true;
        }
        clicked
    };
    if reader.selection.is_some() && button(ui, i18n.tr("reader.copy")) {
        *copy = true;
        ui.close();
    }
    for (key, action) in [
        ("search.open", Action::Search),
        ("bookmark.add", Action::Bookmark),
    ] {
        if button(ui, i18n.tr(key)) {
            actions.push(action);
            ui.close();
        }
    }
    let cursor = ui
        .data(|data| data.get_temp::<Option<(usize, usize)>>(menu_id))
        .flatten();
    if reader.selection.is_some() || cursor.is_some() {
        ui.separator();
    }
    if reader.selection.is_some() && button(ui, i18n.tr("speech.read_selection")) {
        actions.push(Action::SpeakSelection);
        ui.close();
    }
    if let Some((block, offset)) = cursor {
        if button(ui, i18n.tr("speech.read_from_here")) {
            actions.push(Action::SpeakFrom(block, offset));
            ui.close();
        }
    }
    ui.separator();
    if button(ui, label.to_owned()) {
        *edit = true;
        ui.close();
    }
}

pub(crate) fn gesture(
    ui: &mut Ui,
    i18n: &crate::platform::I18n,
    reader: &mut crate::reader::ReaderView,
    actions: &mut Vec<crate::model::Action>,
) -> bool {
    let mut area = ui.available_rect_before_wrap();
    area.max.x -= ui.spacing().scroll.bar_width + 5.;
    let response = ui.interact(area, document_id(), Sense::click_and_drag());
    let label = strings(i18n.language()).edit_chapter;
    response.widget_info(|| {
        egui::WidgetInfo::labeled(egui::Role::Document, true, reader.visible_text(160))
    });
    reader.select(&response);
    let focused_document = response.has_focus() && !ui.ctx().text_edit_focused();
    let document_keys = focused_document
        && !egui::Popup::is_any_open(ui.ctx())
        && reader.zoom.is_none()
        && reader.footnote.is_none();
    if document_keys {
        let select_all = ui.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::A));
        if select_all {
            reader.select_all_text();
        }
        reader.handle_selection_keys(ui);
    }
    let mut edit = false;
    let mut copy = !ui.ctx().text_edit_focused()
        && ui.input(|i| {
            i.events.iter().any(|event| match event {
                egui::Event::Copy => true,
                egui::Event::Key {
                    key: egui::Key::C,
                    pressed: true,
                    modifiers,
                    ..
                } => (modifiers.command || modifiers.ctrl) && !modifiers.alt && !modifiers.shift,
                _ => false,
            })
        });
    let menu_id = ui.make_persistent_id("chapter-menu-cursor");
    let keyboard_menu_id = ui.make_persistent_id("chapter-menu-keyboard");
    let menu_pos_id = ui.make_persistent_id("chapter-menu-position");
    let popup_id = egui::Popup::default_response_id(&response);
    let keyboard_was_open = ui.data(|d| d.get_temp::<bool>(keyboard_menu_id).unwrap_or(false));
    let keyboard_open_mode = focused_document
        && !egui::Popup::is_any_open(ui.ctx())
        && ui.input_mut(|i| {
            i.consume_key(egui::Modifiers::SHIFT, egui::Key::F10)
                || i.consume_key(egui::Modifiers::NONE, egui::Key::Menu)
        });
    if keyboard_open_mode {
        let fallback = response.rect.left_top() + egui::vec2(24.0, 24.0);
        let pos = reader.visible_anchor_screen().unwrap_or(fallback);
        ui.data_mut(|d| {
            d.insert_temp(keyboard_menu_id, true);
            d.insert_temp(menu_pos_id, pos);
            d.insert_temp(menu_id, reader.visible_anchor());
        });
    }
    let mut keyboard_open = keyboard_open_mode || keyboard_was_open;
    if response.secondary_clicked() {
        keyboard_open = false;
        ui.data_mut(|d| d.insert_temp(keyboard_menu_id, false));
        let pos = response
            .interact_pointer_pos()
            .or_else(|| ui.input(|i| i.pointer.interact_pos()));
        let cursor = pos.and_then(|pos| reader.cursor_at(pos));
        ui.data_mut(|data| data.insert_temp(menu_id, cursor));
    }
    let mut action_taken = false;
    let mut menu = |ui: &mut Ui, focus_first: bool| {
        show_chapter_menu(
            ui,
            i18n,
            reader,
            label,
            menu_id,
            actions,
            &mut edit,
            &mut copy,
            &mut action_taken,
            focus_first,
        );
    };
    if keyboard_open {
        let fallback = response.rect.left_top() + egui::vec2(24.0, 24.0);
        let pos = ui
            .data(|d| d.get_temp::<egui::Pos2>(menu_pos_id))
            .unwrap_or(fallback);
        let open_cmd = keyboard_open_mode.then_some(egui::SetOpenCommand::Bool(true));
        egui::Popup::menu(&response)
            .id(popup_id)
            .anchor(egui::PopupAnchor::Position(pos))
            .open_memory(open_cmd)
            .show(|ui| menu(ui, keyboard_open_mode));
    } else {
        response.context_menu(|ui| menu(ui, false));
    }
    if keyboard_open && !egui::Popup::is_id_open(ui.ctx(), popup_id) {
        ui.data_mut(|d| d.insert_temp(keyboard_menu_id, false));
        if !action_taken {
            ui.ctx().memory_mut(|m| m.request_focus(document_id()));
        }
    }
    if copy {
        if let Some(text) = reader.selected_text() {
            ui.ctx().copy_text(text);
        }
    }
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

    fn render(
        ctx: &Context,
        reader: &mut crate::reader::ReaderView,
        actions: &mut Vec<crate::model::Action>,
        events: Vec<Event>,
    ) -> (bool, Vec<(String, Rect)>, Vec<egui::OutputCommand>) {
        let mut edit = false;
        let full = ctx.run_ui(input(events), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let i18n =
                    crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
                edit |= gesture(ui, &i18n, reader, actions);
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
        let commands = full.platform_output.commands.clone();
        full.drop_without_applying_deltas();
        (edit, rects, commands)
    }

    fn open_menu(
        ctx: &Context,
        reader: &mut crate::reader::ReaderView,
        actions: &mut Vec<crate::model::Action>,
        pos: Pos2,
    ) -> Vec<(String, Rect)> {
        for _ in 0..2 {
            render(ctx, reader, actions, vec![Event::PointerMoved(pos)]);
        }
        for pressed in [true, false] {
            let (edit, _, _) = render(
                ctx,
                reader,
                actions,
                pointer(pos, PointerButton::Secondary, pressed),
            );
            assert!(!edit, "opening the menu must not edit yet");
        }
        let mut rects = Vec::new();
        for _ in 0..3 {
            let (edit, drawn, _) = render(ctx, reader, actions, vec![Event::PointerMoved(pos)]);
            assert!(!edit);
            rects = drawn;
        }
        rects
    }

    fn copy_text(commands: &[egui::OutputCommand]) -> Option<String> {
        commands.iter().find_map(|command| match command {
            egui::OutputCommand::CopyText(text) => Some(text.clone()),
            _ => None,
        })
    }

    fn synthetic_reader(body: &str) -> crate::reader::ReaderView {
        let parsed = crate::reader::parse_chapter(&crate::model::ChapterSource {
            path: "OEBPS/text/ch.xhtml".to_owned(),
            xhtml: format!("<html><body>{body}</body></html>"),
        });
        let mut reader = crate::reader::ReaderView::new();
        reader.set_chapter(
            "test-book",
            "OEBPS/text/ch.xhtml",
            parsed,
            crate::reader::ImagePayload::new(),
            crate::reader::StartPosition::ChapterStart,
        );
        reader
    }

    fn ctrl_c() -> Event {
        Event::Key {
            key: egui::Key::C,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Modifiers {
                ctrl: true,
                command: true,
                ..Modifiers::NONE
            },
        }
    }

    #[test]
    fn only_right_click_menu_enters_edit() {
        for menu in [true, false] {
            let ctx = Context::default();
            let mut reader = crate::reader::ReaderView::new();
            let mut actions = Vec::new();
            let pos = pos2(360., 260.);
            let mut requested = false;
            for _ in 0..2 {
                assert!(
                    !render(
                        &ctx,
                        &mut reader,
                        &mut actions,
                        vec![Event::PointerMoved(pos)]
                    )
                    .0
                );
            }
            if menu {
                let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
                let target = find_text_center(&rects, "Edit chapter");
                requested |= render(
                    &ctx,
                    &mut reader,
                    &mut actions,
                    pointer(target, PointerButton::Primary, true),
                )
                .0;
                requested |= render(
                    &ctx,
                    &mut reader,
                    &mut actions,
                    pointer(target, PointerButton::Primary, false),
                )
                .0;
            } else {
                for _ in 0..2 {
                    requested |= render(
                        &ctx,
                        &mut reader,
                        &mut actions,
                        pointer(pos, PointerButton::Primary, true),
                    )
                    .0;
                    requested |= render(
                        &ctx,
                        &mut reader,
                        &mut actions,
                        pointer(pos, PointerButton::Primary, false),
                    )
                    .0;
                }
            }
            assert_eq!(
                requested, menu,
                "double-click is reserved for word selection"
            );
        }
    }

    #[test]
    fn context_menu_copy_requires_selection_and_matches_keyboard() {
        let pos = pos2(360., 260.);
        let copy_label = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En)
            .tr("reader.copy");
        let body = "<p>Öl <a href='#x'>Licht</a></p><p>grün heute.</p>";
        let expected = "Öl Licht\n\ngrün";

        // Without a selection the menu omits Copy and keyboard copy stays silent.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        let mut actions = Vec::new();
        let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(labels.contains(&"Search"), "menu keeps Search: {labels:?}");
        assert!(
            labels.contains(&"Bookmarks"),
            "menu keeps Bookmarks: {labels:?}"
        );
        assert!(
            labels.contains(&"Edit chapter"),
            "menu keeps chapter editing: {labels:?}"
        );
        assert!(
            !labels.contains(&copy_label.as_str()),
            "Copy must be hidden without a selection: {labels:?}"
        );
        for events in [vec![Event::Copy], vec![ctrl_c()]] {
            let (_, _, commands) = render(&ctx, &mut reader, &mut actions, events);
            assert_eq!(copy_text(&commands), None, "no selection must not copy");
        }

        // With a selection right-click keeps it and all copy routes yield the
        // same plain text.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        reader.selection = Some(((0, 0), (1, 4)));
        assert_eq!(reader.selected_text().as_deref(), Some(expected));
        let mut actions = Vec::new();
        let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
        assert_eq!(
            reader.selection,
            Some(((0, 0), (1, 4))),
            "right-click inside the selection keeps it"
        );
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(labels.contains(&copy_label.as_str()), "{labels:?}");
        assert!(labels.contains(&"Search"), "{labels:?}");
        assert!(labels.contains(&"Bookmarks"), "{labels:?}");
        assert!(labels.contains(&"Edit chapter"), "{labels:?}");
        let target = find_text_center(&rects, &copy_label);
        let (edit, _, _) = render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, true),
        );
        assert!(!edit);
        let (edit, _, commands) = render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, false),
        );
        assert!(!edit);
        let menu_copy = copy_text(&commands).expect("menu copy emits CopyText");
        assert_eq!(menu_copy, expected);

        let (_, _, commands) = render(&ctx, &mut reader, &mut actions, vec![Event::Copy]);
        assert_eq!(copy_text(&commands).as_deref(), Some(expected));
        let (_, _, commands) = render(&ctx, &mut reader, &mut actions, vec![ctrl_c()]);
        assert_eq!(copy_text(&commands).as_deref(), Some(expected));
        for modifiers in [
            Modifiers::NONE,
            Modifiers::SHIFT,
            Modifiers {
                ctrl: true,
                command: true,
                alt: true,
                ..Modifiers::NONE
            },
            Modifiers {
                ctrl: true,
                command: true,
                shift: true,
                ..Modifiers::NONE
            },
        ] {
            let event = Event::Key {
                key: egui::Key::C,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers,
            };
            let (_, _, commands) = render(&ctx, &mut reader, &mut actions, vec![event]);
            assert_eq!(
                copy_text(&commands),
                None,
                "only unmodified Ctrl+C copies: {modifiers:?}"
            );
        }
        assert_eq!(reader.selected_text().as_deref(), Some(expected));

        for (label, action) in [
            ("Search", crate::model::Action::Search),
            ("Bookmarks", crate::model::Action::Bookmark),
        ] {
            let ctx = Context::default();
            let mut reader = synthetic_reader(body);
            let mut actions = Vec::new();
            let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
            let target = find_text_center(&rects, label);
            render(
                &ctx,
                &mut reader,
                &mut actions,
                pointer(target, PointerButton::Primary, true),
            );
            render(
                &ctx,
                &mut reader,
                &mut actions,
                pointer(target, PointerButton::Primary, false),
            );
            assert_eq!(actions, vec![action]);
        }
    }

    #[test]
    fn context_menu_reads_from_clicked_position_and_selection() {
        let body = "<p>First sentence. Second sentence.</p><p>Other block.</p>";
        let pos = pos2(360., 260.);
        let warm = |ctx: &Context, reader: &mut crate::reader::ReaderView| -> Vec<(String, Rect)> {
            crate::reader::fonts::install(ctx);
            let full = ctx.run_ui(input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let prefs = Preferences::default();
                    let palette = crate::platform::Palette::light();
                    let texts = crate::reader::ReaderTexts {
                        next_chapter: "Next chapter".into(),
                        prev_chapter: "Previous chapter".into(),
                        end_of_book: "End of book".into(),
                        image_unavailable: "Image unavailable".into(),
                    };
                    let _ = reader.show(ui, &prefs, &palette, &texts, false, false, true);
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
            rects
        };

        // Clicked position starts reading at the sentence containing the click.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        let _ = warm(&ctx, &mut reader);
        let expected = reader.cursor_at(pos).expect("text cursor at click");
        let mut actions = Vec::new();
        let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(
            labels.contains(&"Read aloud from here"),
            "menu offers read from clicked position: {labels:?}"
        );
        assert!(!labels.contains(&"Read aloud selection"));
        let target = find_text_center(&rects, "Read aloud from here");
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, true),
        );
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, false),
        );
        assert_eq!(
            actions,
            vec![crate::model::Action::SpeakFrom(expected.0, expected.1)]
        );

        // With a selection the menu also reads only the selection.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        let _ = warm(&ctx, &mut reader);
        reader.selection = Some(((0, 0), (1, 4)));
        let mut actions = Vec::new();
        let rects = open_menu(&ctx, &mut reader, &mut actions, pos);
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(
            labels.contains(&"Read aloud selection"),
            "menu offers reading the selection: {labels:?}"
        );
        assert!(labels.contains(&"Read aloud from here"));
        let target = find_text_center(&rects, "Read aloud selection");
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, true),
        );
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, false),
        );
        assert_eq!(actions, vec![crate::model::Action::SpeakSelection]);

        // Link text with umlauts reports the exact character offset in the
        // original block text, not a byte offset.
        let body = "<p>Öl <a href='#x'>Licht</a> grün.</p>";
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        let drawn = warm(&ctx, &mut reader);
        let mut actions = Vec::new();
        let text_rect = drawn
            .iter()
            .find(|(label, _)| label.contains("grün"))
            .expect("block text is drawn")
            .1;
        let click = pos2(text_rect.right() - 1.0, text_rect.center().y);
        let plain = &reader.parsed().blocks[0].plain_text;
        assert!(
            plain.len() > plain.chars().count(),
            "umlauts need several bytes"
        );
        let expected = reader.cursor_at(click).expect("cursor over link block");
        assert_eq!(expected.0, 0);
        assert_eq!(expected.1, plain.chars().count(), "end of block in chars");
        let rects = open_menu(&ctx, &mut reader, &mut actions, click);
        let target = find_text_center(&rects, "Read aloud from here");
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, true),
        );
        render(
            &ctx,
            &mut reader,
            &mut actions,
            pointer(target, PointerButton::Primary, false),
        );
        assert_eq!(
            actions,
            vec![crate::model::Action::SpeakFrom(expected.0, expected.1)]
        );
    }

    fn key(key: egui::Key, modifiers: Modifiers, pressed: bool) -> Event {
        Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        }
    }

    fn structured_params() -> (
        Context,
        crate::reader::ReaderView,
        Vec<crate::model::Action>,
    ) {
        let ctx = Context::default();
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let reader = synthetic_reader(
            "<p>Erster Absatz mit Öl und Licht.</p><p>Zweiter Absatz zum Vorlesen.</p>",
        );
        let actions = Vec::new();
        (ctx, reader, actions)
    }

    fn open_keyboard_menu(
        ctx: &Context,
        reader: &mut crate::reader::ReaderView,
        actions: &mut Vec<crate::model::Action>,
        i18n: &crate::platform::I18n,
        width: f32,
    ) -> Vec<(String, Rect)> {
        let prefs = Preferences::default();
        let palette = crate::platform::Palette::light();
        let texts = crate::reader::ReaderTexts {
            next_chapter: i18n.tr("reader.next_chapter"),
            prev_chapter: i18n.tr("reader.prev_chapter"),
            end_of_book: i18n.tr("reader.end_of_book"),
            image_unavailable: i18n.tr("reader.image_unavailable"),
        };
        let mut frame = |events: Vec<Event>, actions: &mut Vec<crate::model::Action>| {
            let mut edit = false;
            let full = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                    events,
                    ..Default::default()
                },
                |ui| {
                    egui::CentralPanel::default().show(ui, |ui| {
                        edit |= gesture(ui, i18n, reader, actions);
                        let _ = reader.show(ui, &prefs, &palette, &texts, false, false, true);
                    });
                },
            );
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
        };
        for _ in 0..2 {
            let _ = frame(Vec::new(), actions);
        }
        let (_, _) = frame(vec![key(egui::Key::F10, Modifiers::SHIFT, true)], actions);
        let mut rects = Vec::new();
        for _ in 0..3 {
            let (edit, drawn) = frame(Vec::new(), actions);
            assert!(!edit);
            rects = drawn;
        }
        rects
    }

    #[test]
    fn shift_f10_opens_shared_menu_with_keyboard_and_escape_restores_focus() {
        let (ctx, mut reader, mut actions) = structured_params();
        let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
        let rects = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        let anchor = reader
            .visible_anchor_screen()
            .expect("visible reading anchor");
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        for expected in [
            "Search",
            "Bookmarks",
            "Read aloud from here",
            "Edit chapter",
        ] {
            assert!(
                labels.contains(&expected),
                "menu missing {expected}: {labels:?}"
            );
        }
        let search_rect = rects
            .iter()
            .find(|(label, _)| label == "Search")
            .expect("search entry")
            .1;
        assert!(
            (search_rect.min.y - anchor.y).abs() < 80.0,
            "menu should open near visible reading position: menu={search_rect:?} anchor={anchor:?}"
        );
        assert!(actions.is_empty());

        // Escape closes the keyboard menu and returns focus to the document.
        let escape = key(egui::Key::Escape, Modifiers::NONE, true);
        let _ = render(&ctx, &mut reader, &mut actions, vec![escape]);
        let (_, rects, _) = render(&ctx, &mut reader, &mut actions, Vec::new());
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(
            !labels.contains(&"Search"),
            "menu should be closed: {labels:?}"
        );
        assert!(ctx.memory(|m| m.has_focus(document_id())));
        assert!(actions.is_empty());

        // App-level Escape closes the popup before gesture runs; it must not reopen.
        let _ = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        egui::Popup::close_all(&ctx);
        let (_, rects, _) = render(&ctx, &mut reader, &mut actions, Vec::new());
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(
            !labels.contains(&"Search"),
            "pre-closed menu stays closed: {labels:?}"
        );
        assert!(ctx.memory(|m| m.has_focus(document_id())));
    }

    #[test]
    fn keyboard_menu_focuses_first_entry_and_enter_activates_it() {
        let (ctx, mut reader, mut actions) = structured_params();
        let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
        let _ = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        let (edit, _, _) = render(
            &ctx,
            &mut reader,
            &mut actions,
            vec![key(egui::Key::Enter, Modifiers::NONE, true)],
        );
        assert!(!edit);
        assert_eq!(actions, vec![crate::model::Action::Search]);
    }

    #[test]
    fn keyboard_menu_reaches_all_entries_and_reads_from_visible_anchor() {
        for (downs, want_edit, want_action) in [
            (0usize, false, Some(crate::model::Action::Search)),
            (1, false, Some(crate::model::Action::Bookmark)),
            (2, false, None),
            (3, true, None),
        ] {
            let (ctx, mut reader, mut actions) = structured_params();
            let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
            let _ = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
            let anchor = reader.visible_anchor().expect("visible anchor");
            for _ in 0..downs {
                let _ = render(
                    &ctx,
                    &mut reader,
                    &mut actions,
                    vec![key(egui::Key::ArrowDown, Modifiers::NONE, true)],
                );
                let _ = render(&ctx, &mut reader, &mut actions, Vec::new());
            }
            let (edit, _, _) = render(
                &ctx,
                &mut reader,
                &mut actions,
                vec![key(egui::Key::Enter, Modifiers::NONE, true)],
            );
            assert_eq!(edit, want_edit, "downs={downs}");
            match want_action {
                Some(action) => assert_eq!(actions, vec![action], "downs={downs}"),
                None if downs == 2 => assert_eq!(
                    actions,
                    vec![crate::model::Action::SpeakFrom(anchor.0, anchor.1)],
                    "keyboard menu reads from the visible anchor"
                ),
                None => assert!(actions.is_empty(), "downs={downs}: {actions:?}"),
            }
        }
    }

    #[test]
    fn keyboard_menu_works_at_360_px_in_all_languages() {
        for (pref, code, expected) in [
            (crate::model::LanguagePref::De, "de", "Suche"),
            (crate::model::LanguagePref::En, "en", "Search"),
            (crate::model::LanguagePref::Fr, "fr", "Rechercher"),
            (crate::model::LanguagePref::Es, "es", "Buscar"),
        ] {
            let ctx = Context::default();
            ctx.memory_mut(|m| m.request_focus(document_id()));
            let mut reader = synthetic_reader("<p>Kurzer Absatz mit Text.</p>");
            let mut actions = Vec::new();
            let i18n = crate::platform::I18n::load(pref, Language::En);
            let rects = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 360.);
            let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
            assert!(labels.contains(&expected), "{code}: {labels:?}");
            for (label, rect) in &rects {
                if label == expected {
                    assert!(
                        rect.min.x >= -0.5 && rect.max.x <= 360.5,
                        "{code}: menu entry exceeds narrow viewport: {rect:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn focused_text_field_blocks_shift_f10_and_ctrl_a_selects_reading_text() {
        let ctx = Context::default();
        let field_id = egui::Id::unique("chapter-menu-text-field");
        let mut text = "query".to_owned();
        let mut reader = synthetic_reader("<p>Öl und Licht.</p><p>Zweiter Absatz.</p>");
        let mut actions = Vec::new();
        let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
        {
            let full = ctx.run_ui(input(Vec::new()), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let prefs = Preferences::default();
                    let palette = crate::platform::Palette::light();
                    let texts = crate::reader::ReaderTexts {
                        next_chapter: "Next chapter".into(),
                        prev_chapter: "Previous chapter".into(),
                        end_of_book: "End of book".into(),
                        image_unavailable: "Image unavailable".into(),
                    };
                    let _ = reader.show(ui, &prefs, &palette, &texts, false, false, true);
                });
            });
            full.drop_without_applying_deltas();
        }
        ctx.memory_mut(|m| m.request_focus(field_id));
        let mut rects = Vec::new();
        for events in [
            Vec::new(),
            vec![key(egui::Key::F10, Modifiers::SHIFT, true)],
            vec![key(egui::Key::A, Modifiers::CTRL, true)],
            vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)],
            vec![key(
                egui::Key::ArrowRight,
                Modifiers {
                    ctrl: true,
                    command: true,
                    shift: true,
                    ..Modifiers::NONE
                },
                true,
            )],
            vec![key(egui::Key::ArrowDown, Modifiers::SHIFT, true)],
            vec![key(egui::Key::End, Modifiers::SHIFT, true)],
        ] {
            let full = ctx.run_ui(input(events), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(field_id)
                            .desired_width(200.),
                    );
                    assert!(response.has_focus(), "text field keeps focus");
                    assert!(!gesture(ui, &i18n, &mut reader, &mut actions));
                });
            });
            let mut drawn = Vec::new();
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
                walk(&clipped.shape, &mut drawn);
            }
            full.drop_without_applying_deltas();
            rects = drawn;
        }
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        assert!(
            !labels.contains(&"Search"),
            "no menu from text field: {labels:?}"
        );
        assert_eq!(
            reader.selection, None,
            "selection keys and Ctrl+A must not select reading text"
        );
        assert_eq!(reader.selected_text(), None);
        assert_eq!(text, "query", "text field keeps its own content");
        assert_eq!(actions, Vec::<crate::model::Action>::new());
        assert!(ctx.memory(|m| m.has_focus(field_id)));

        // With document focus Ctrl+A selects the whole chapter for copy/menu.
        let ctx = Context::default();
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let mut reader = synthetic_reader("<p>Öl und Licht.</p><p>Zweiter Absatz.</p>");
        let _ = render(&ctx, &mut reader, &mut actions, Vec::new());
        let _ = render(
            &ctx,
            &mut reader,
            &mut actions,
            vec![key(egui::Key::A, Modifiers::CTRL, true)],
        );
        assert_eq!(
            reader.selected_text().as_deref(),
            Some("Öl und Licht.\n\nZweiter Absatz.")
        );
    }

    fn warm_reader(ctx: &Context, reader: &mut crate::reader::ReaderView) {
        let full = ctx.run_ui(input(Vec::new()), |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let prefs = Preferences::default();
                let palette = crate::platform::Palette::light();
                let texts = crate::reader::ReaderTexts {
                    next_chapter: "Next chapter".into(),
                    prev_chapter: "Previous chapter".into(),
                    end_of_book: "End of book".into(),
                    image_unavailable: "Image unavailable".into(),
                };
                let _ = reader.show(ui, &prefs, &palette, &texts, false, false, true);
            });
        });
        full.drop_without_applying_deltas();
    }

    #[test]
    fn selection_keys_ignore_overlay_and_menu_and_alt_shift_passes_through() {
        let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
        let body = "<p>Öl und Licht.</p><p>Zweiter Absatz.</p>";

        // Document focus consumes Shift+Right and starts a selection.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        warm_reader(&ctx, &mut reader);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let mut remaining = true;
        let full = ctx.run_ui(
            input(vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    assert!(!gesture(ui, &i18n, &mut reader, &mut Vec::new()));
                    remaining = ui.input(|i| {
                        i.events.iter().any(|event| {
                            matches!(
                                event,
                                Event::Key {
                                    key: egui::Key::ArrowRight,
                                    modifiers,
                                    ..
                                } if modifiers.shift
                            )
                        })
                    });
                });
            },
        );
        full.drop_without_applying_deltas();
        assert!(
            !remaining,
            "selection key is consumed before reader scrolling"
        );
        assert_eq!(reader.selected_text().as_deref(), Some("Ö"));

        // Open overlay blocks selection keys.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        warm_reader(&ctx, &mut reader);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        reader.zoom = Some((egui::TextureId::Managed(0), vec2(48., 48.)));
        let _ = render(
            &ctx,
            &mut reader,
            &mut Vec::new(),
            vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)],
        );
        assert_eq!(reader.selection, None);
        reader.close_image();

        // Open keyboard menu blocks selection keys.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let mut actions = Vec::new();
        let _ = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        let _ = render(
            &ctx,
            &mut reader,
            &mut actions,
            vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)],
        );
        assert_eq!(reader.selection, None);
        assert_eq!(reader.selected_text(), None);

        // Alt+Shift+Left stays available for history navigation.
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        warm_reader(&ctx, &mut reader);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let alt_shift = Modifiers {
            alt: true,
            shift: true,
            ..Modifiers::NONE
        };
        let mut passed_through = false;
        let full = ctx.run_ui(
            input(vec![key(egui::Key::ArrowLeft, alt_shift, true)]),
            |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    assert!(!gesture(ui, &i18n, &mut reader, &mut Vec::new()));
                    passed_through = ui.input(|i| {
                        i.events.iter().any(|event| {
                            matches!(
                                event,
                                Event::Key {
                                    key: egui::Key::ArrowLeft,
                                    modifiers,
                                    ..
                                } if modifiers.alt && modifiers.shift
                            )
                        })
                    });
                });
            },
        );
        full.drop_without_applying_deltas();
        assert!(
            passed_through,
            "Alt+Shift+Left remains for history navigation"
        );
        assert_eq!(reader.selection, None);
    }

    #[test]
    fn keyboard_selection_copies_and_exposes_speak_selection() {
        let body = "<p>Öl e\u{0301}lig und Licht.</p><p>Zweiter Absatz.</p>";
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        warm_reader(&ctx, &mut reader);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let mut actions = Vec::new();
        for _ in 0..4 {
            let _ = render(
                &ctx,
                &mut reader,
                &mut actions,
                vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)],
            );
        }
        assert_eq!(reader.selected_text().as_deref(), Some("Öl e\u{0301}"));
        let (_, _, commands) = render(&ctx, &mut reader, &mut actions, vec![ctrl_c()]);
        assert_eq!(copy_text(&commands).as_deref(), Some("Öl e\u{0301}"));

        // Keyboard context menu offers Copy first and activates it with Enter.
        let i18n = crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
        let rects = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        let labels: Vec<&str> = rects.iter().map(|(label, _)| label.as_str()).collect();
        for expected in ["Copy", "Read aloud selection", "Edit chapter"] {
            assert!(
                labels.contains(&expected),
                "menu lacks {expected}: {labels:?}"
            );
        }
        let (edit, _, commands) = render(
            &ctx,
            &mut reader,
            &mut actions,
            vec![key(egui::Key::Enter, Modifiers::NONE, true)],
        );
        assert!(!edit);
        assert_eq!(copy_text(&commands).as_deref(), Some("Öl e\u{0301}"));

        // Arrow navigation reaches "Read aloud selection".
        let ctx = Context::default();
        let mut reader = synthetic_reader(body);
        warm_reader(&ctx, &mut reader);
        ctx.memory_mut(|m| m.request_focus(document_id()));
        let mut actions = Vec::new();
        for _ in 0..4 {
            let _ = render(
                &ctx,
                &mut reader,
                &mut actions,
                vec![key(egui::Key::ArrowRight, Modifiers::SHIFT, true)],
            );
        }
        let _ = open_keyboard_menu(&ctx, &mut reader, &mut actions, &i18n, 800.);
        for _ in 0..3 {
            let _ = render(
                &ctx,
                &mut reader,
                &mut actions,
                vec![key(egui::Key::ArrowDown, Modifiers::NONE, true)],
            );
            let _ = render(&ctx, &mut reader, &mut actions, Vec::new());
        }
        let _ = render(
            &ctx,
            &mut reader,
            &mut actions,
            vec![key(egui::Key::Enter, Modifiers::NONE, true)],
        );
        assert_eq!(actions, vec![crate::model::Action::SpeakSelection]);
    }

    #[test]
    fn focused_text_field_keeps_its_own_copy() {
        let ctx = Context::default();
        let field_id = egui::Id::unique("search-field-copy-test");
        let mut text = "query".to_owned();
        let mut state = egui::text_edit::TextEditState::default();
        state
            .cursor
            .set_char_range(Some(egui::text::CCursorRange::select_all_str(&text)));
        egui::TextEdit::store_state(&ctx, field_id, state);
        ctx.memory_mut(|m| m.request_focus(field_id));
        let mut reader = synthetic_reader("<p>Öl Licht</p>");
        let selection = (
            (0, 0),
            (0, reader.parsed().blocks[0].plain_text.chars().count()),
        );
        reader.selection = Some(selection);
        let mut commands = Vec::new();
        for events in [Vec::new(), vec![Event::Copy]] {
            let full = ctx.run_ui(input(events), |ui| {
                egui::CentralPanel::default().show(ui, |ui| {
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(field_id)
                            .desired_width(200.),
                    );
                    assert!(response.has_focus(), "search field keeps focus");
                    let i18n =
                        crate::platform::I18n::load(crate::model::LanguagePref::En, Language::En);
                    assert!(!gesture(ui, &i18n, &mut reader, &mut Vec::new()));
                });
            });
            commands = full.platform_output.commands.clone();
            full.drop_without_applying_deltas();
        }
        assert_eq!(copy_text(&commands).as_deref(), Some("query"));
        assert_eq!(reader.selected_text().as_deref(), Some("Öl Licht"));
        assert!(!commands.iter().any(
            |command| matches!(command, egui::OutputCommand::CopyText(text) if text == "Öl Licht")
        ));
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
