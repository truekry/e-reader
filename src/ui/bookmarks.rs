//! Reading bookmarks: persistence mirror, add dialog and sidebar list.

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align, Align2, Button, CornerRadius, CursorIcon, Frame, Id,
    Key, Label, Layout, Margin, Modal, Order, Rect, RichText, Sense, Stroke, StrokeKind, TextEdit,
    Ui, UiBuilder, WidgetInfo,
};

use crate::model::{Action, BookIndex, ReadingPosition};
use crate::platform::Palette;
use crate::reader::ParsedChapter;
use crate::settings::{
    clean_bookmark_excerpt, clean_bookmark_name, AppData, Bookmark, BOOKMARK_EXCERPT_MAX,
    BOOKMARK_NAME_MAX,
};

use super::widgets::{body_font, icon_button, lerp_color, primary_button, wrapped_label, Icon};
use super::{ChromeState, Phase};

/// One bookmark of the current book with display data derived in [`Bookmarks::sync`].
#[derive(Clone, Debug)]
struct Entry {
    bookmark: Bookmark,
    /// Spine index of the bookmark chapter, `None` when it no longer exists.
    chapter_idx: Option<usize>,
    chapter_title: String,
    /// False when the stored position can no longer be resolved.
    available: bool,
}

impl Entry {
    fn new(bookmark: Bookmark) -> Self {
        let chapter_title = bookmark.position.chapter.clone();
        Self {
            bookmark,
            chapter_idx: None,
            chapter_title,
            available: true,
        }
    }

    /// Visible title: user name, otherwise excerpt, otherwise chapter title.
    fn primary(&self) -> &str {
        if let Some(name) = self
            .bookmark
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
        {
            name
        } else if !self.bookmark.excerpt.trim().is_empty() {
            self.bookmark.excerpt.as_str()
        } else {
            self.chapter_title.as_str()
        }
    }
}

#[derive(Clone, Debug)]
struct AddDialog {
    book_id: String,
    position: ReadingPosition,
    name: String,
    /// Keep requesting input focus until the field receives it.
    focus: bool,
    /// Clear stored text edit state once for the freshly opened dialog.
    store_state: bool,
}

#[derive(Clone, Debug)]
enum SidebarDialog {
    Rename {
        position: ReadingPosition,
        text: String,
        focus: bool,
    },
    Delete {
        position: ReadingPosition,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowAction {
    Jump,
    Rename,
    Delete,
}

/// Transient bookmark state kept by [`super::Chrome`].
#[derive(Default)]
pub(crate) struct Bookmarks {
    /// Book whose entries are currently mirrored.
    loaded_book: Option<String>,
    /// Reload the entries from [`AppData`] on the next [`Self::sync`].
    needs_load: bool,
    entries: Vec<Entry>,
    /// Entries changed since the last successful [`Self::sync`] flush.
    dirty: bool,
    /// Inputs (chapter list, current chapter, parsed block count) the derived
    /// chapter titles and availability were last computed for.
    derived_state: Option<(u64, usize, usize)>,
    /// Confirmation panel under the header after adding a bookmark.
    dialog: Option<AddDialog>,
    /// Rename or delete confirmation opened from the sidebar.
    sidebar_dialog: Option<SidebarDialog>,
    /// Jump requested by the sidebar; returned by the next [`Self::show`].
    pending_jump: Option<ReadingPosition>,
    /// Sidebar control focused before opening a rename/delete dialog.
    pending_focus: Option<Id>,
}

impl Bookmarks {
    /// Set a bookmark at `pos` and open the confirmation panel with an
    /// optional name. An existing bookmark at the same position is reused.
    pub(crate) fn add(&mut self, pos: ReadingPosition, chapter: &ParsedChapter) {
        if self.loaded_book.as_deref() != Some(pos.book_id.as_str()) {
            // sync was not called for this book yet: keep the new entry and
            // merge it with the persisted list on the next sync.
            self.loaded_book = Some(pos.book_id.clone());
            self.entries.clear();
            self.dirty = false;
            self.sidebar_dialog = None;
            self.pending_focus = None;
            self.needs_load = true;
            self.dialog = None;
        }
        let existing = self
            .entries
            .iter()
            .position(|entry| entry.bookmark.position == pos);
        let name = match existing {
            Some(index) => {
                let entry = &mut self.entries[index];
                let excerpt = excerpt_at(chapter, &pos);
                if entry.bookmark.excerpt.trim().is_empty() && !excerpt.is_empty() {
                    entry.bookmark.excerpt = excerpt;
                    self.dirty = true;
                }
                entry.bookmark.name.clone().unwrap_or_default()
            }
            None => {
                self.entries.push(Entry::new(Bookmark {
                    position: pos.clone(),
                    name: None,
                    excerpt: excerpt_at(chapter, &pos),
                }));
                self.dirty = true;
                String::new()
            }
        };
        self.dialog = Some(AddDialog {
            book_id: pos.book_id.clone(),
            position: pos,
            name,
            focus: true,
            store_state: true,
        });
    }

    /// Whether any bookmark dialog is open (suppresses global shortcuts).
    pub(crate) fn is_open(&self) -> bool {
        self.dialog.is_some() || self.sidebar_dialog.is_some()
    }

    /// Close every bookmark dialog without changing the stored bookmarks.
    pub(crate) fn close(&mut self) {
        self.dialog = None;
        self.sidebar_dialog = None;
    }

    /// Mirror the current book's bookmarks, refresh chapter titles and
    /// availability, and flush edits into `data`. Returns `true` when `data`
    /// changed in a way that needs saving.
    pub(crate) fn sync(
        &mut self,
        data: &mut AppData,
        index: &BookIndex,
        chapter_idx: usize,
        parsed: &ParsedChapter,
    ) -> bool {
        let id = index.id.as_str();
        let mut recompute = false;
        if self.loaded_book.as_deref() != Some(id) {
            self.loaded_book = Some(index.id.clone());
            self.entries.clear();
            self.sidebar_dialog = None;
            self.pending_focus = None;
            self.dirty = false;
            self.derived_state = None;
            self.needs_load = true;
            if self
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.book_id.as_str() != id)
            {
                self.dialog = None;
            }
        }
        if std::mem::take(&mut self.needs_load) {
            recompute = true;
            let mut entries: Vec<Entry> = data
                .bookmarks
                .get(id)
                .map(|list| list.as_slice())
                .unwrap_or(&[])
                .iter()
                .cloned()
                .map(Entry::new)
                .collect();
            for entry in self.entries.drain(..) {
                if !entries
                    .iter()
                    .any(|existing| existing.bookmark.position == entry.bookmark.position)
                {
                    entries.push(entry);
                    self.dirty = true;
                }
            }
            self.entries = entries;
        }

        // Deriving titles, availability and reading order scans the chapter
        // list, so it only runs when an input changed since the last frame.
        let key = (index_fingerprint(index), chapter_idx, parsed.blocks.len());
        if self.dirty || recompute || self.derived_state != Some(key) {
            self.recompute_derived(index, chapter_idx, parsed);
            self.derived_state = Some(key);
        }

        if !self.dirty {
            return false;
        }
        self.dirty = false;
        let list: Vec<Bookmark> = self
            .entries
            .iter()
            .map(|entry| entry.bookmark.clone())
            .collect();
        if list.is_empty() {
            return data.bookmarks.remove(id).is_some();
        }
        if data.bookmarks.get(id) == Some(&list) {
            return false;
        }
        data.bookmarks.insert(index.id.clone(), list);
        true
    }

    /// Resolve chapter titles, availability and reading order of all entries.
    fn recompute_derived(&mut self, index: &BookIndex, chapter_idx: usize, parsed: &ParsedChapter) {
        let lookup: std::collections::BTreeMap<&str, usize> = index
            .chapters
            .iter()
            .enumerate()
            .map(|(idx, chapter)| (chapter.path.as_str(), idx))
            .collect();
        for entry in &mut self.entries {
            let chapter = lookup
                .get(entry.bookmark.position.chapter.as_str())
                .copied();
            entry.chapter_idx = chapter;
            entry.chapter_title = chapter
                .and_then(|idx| index.chapters.get(idx))
                .map(|chapter_ref| {
                    chapter_ref
                        .title
                        .as_deref()
                        .map(str::trim)
                        .filter(|title| !title.is_empty())
                        .map(str::to_owned)
                        .unwrap_or_else(|| chapter_ref.path.clone())
                })
                .unwrap_or_else(|| entry.bookmark.position.chapter.clone());
            entry.available = match chapter {
                None => false,
                Some(current) if current == chapter_idx => {
                    entry.bookmark.position.block < parsed.blocks.len()
                }
                Some(_) => true,
            };
        }
        self.entries.sort_by_key(|entry| {
            (
                entry.chapter_idx.unwrap_or(usize::MAX),
                entry.bookmark.position.block,
                entry.bookmark.position.char_offset,
            )
        });
    }

    /// Draw the add-confirm panel over the reading area and the sidebar
    /// rename/delete modals. Returns a jump requested from the sidebar.
    pub(crate) fn show(
        &mut self,
        ui: &mut egui::Ui,
        state: &ChromeState<'_>,
    ) -> Option<ReadingPosition> {
        let jump = self.pending_jump.take();
        if let Some(index) = reading_index(state) {
            if self
                .dialog
                .as_ref()
                .is_some_and(|dialog| dialog.book_id.as_str() != index.id.as_str())
            {
                self.dialog = None;
            }
            if self.dialog.is_some() {
                self.show_add_dialog(ui, state);
            }
            let ctx = ui.ctx().clone();
            self.show_sidebar_modal(&ctx, state);
            if !self.is_open() && ctx.memory(|memory| memory.top_modal_layer()).is_none() {
                if let Some(target) = self.pending_focus.take() {
                    ctx.memory_mut(|memory| memory.request_focus(target));
                    ctx.request_repaint();
                }
            }
        }
        jump
    }

    fn show_add_dialog(&mut self, ui: &mut Ui, state: &ChromeState<'_>) {
        let i18n = state.i18n;
        let palette = state.palette;
        let ctx = ui.ctx().clone();
        let region = ui.available_rect_before_wrap();
        if region.width() < 80.0 || region.height() < 40.0 {
            return;
        }
        let width = (region.width() - 24.0).clamp(220.0, 440.0);
        let anchor = pos2(region.center().x, region.top() + 10.0);
        let mut close = false;
        {
            let Self {
                dialog,
                entries,
                dirty,
                ..
            } = self;
            let Some(dialog) = dialog.as_mut() else {
                return;
            };
            let preview = entries
                .iter()
                .find(|entry| entry.bookmark.position == dialog.position);
            let primary = preview.map(|entry| entry.primary().to_owned());
            let chapter_title = preview
                .map(|entry| entry.chapter_title.clone())
                .unwrap_or_else(|| dialog.position.chapter.clone());
            let added_label = i18n.tr("bookmark.added");
            let close_label = i18n.tr("bookmark.close");
            let name_label = i18n.tr("bookmark.name");

            egui::Area::new(Id::unique("bookmark-add-dialog"))
                .order(Order::Foreground)
                .pivot(Align2::CENTER_TOP)
                .fixed_pos(anchor)
                .constrain_to(region)
                .show(&ctx, |ui| {
                    Frame::new()
                        .fill(palette.panel)
                        .stroke(Stroke::new(1.0, palette.border))
                        .corner_radius(12)
                        .inner_margin(Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_min_width(width - 28.0);
                            ui.set_max_width(width - 28.0);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 8.0;
                                ui.horizontal(|ui| {
                                    ui.add(
                                        Label::new(
                                            RichText::new(&added_label)
                                                .color(palette.text)
                                                .strong(),
                                        )
                                        .selectable(false),
                                    );
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.button(&close_label).clicked() {
                                            close = true;
                                        }
                                    });
                                });
                                if let Some(primary) = primary.as_deref() {
                                    if !primary.is_empty() {
                                        wrapped_label(ui, primary, palette.text, true);
                                    }
                                }
                                if chapter_title != primary.as_deref().unwrap_or("")
                                    && !chapter_title.is_empty()
                                {
                                    wrapped_label(ui, &chapter_title, palette.muted, true);
                                }
                                let input_id = Id::unique("bookmark-name-input");
                                // The first frame of a new Area is a sizing pass that
                                // drops focus requests; keep requesting until it sticks.
                                if dialog.store_state {
                                    TextEdit::store_state(&ctx, input_id, Default::default());
                                    dialog.store_state = false;
                                }
                                if dialog.focus {
                                    ctx.memory_mut(|memory| memory.request_focus(input_id));
                                }
                                let resp = ui
                                    .add(
                                        TextEdit::singleline(&mut dialog.name)
                                            .id(input_id)
                                            .hint_text(&name_label)
                                            .char_limit(BOOKMARK_NAME_MAX)
                                            .desired_width(f32::INFINITY),
                                    )
                                    .accessible_name(name_label.clone());
                                if resp.has_focus() {
                                    dialog.focus = false;
                                }
                                if resp.lost_focus()
                                    && ui.input(|input| input.key_pressed(Key::Enter))
                                {
                                    close = true;
                                }
                                let clean = clean_bookmark_name(Some(dialog.name.clone()));
                                if let Some(entry) = entries
                                    .iter_mut()
                                    .find(|entry| entry.bookmark.position == dialog.position)
                                {
                                    if entry.bookmark.name != clean {
                                        entry.bookmark.name = clean;
                                        *dirty = true;
                                    }
                                }
                            });
                        });
                });
        }
        if close {
            self.dialog = None;
            ctx.memory_mut(|memory| {
                memory.surrender_focus(Id::unique("bookmark-name-input"));
            });
        }
    }

    fn show_sidebar_modal(&mut self, ctx: &egui::Context, state: &ChromeState<'_>) {
        let Some(dialog) = self.sidebar_dialog.take() else {
            return;
        };
        let i18n = state.i18n;
        let palette = state.palette;
        let width = (ctx.content_rect().width() - 60.0).min(390.0);
        match dialog {
            SidebarDialog::Rename {
                position,
                mut text,
                mut focus,
            } => {
                let title = i18n.tr("bookmark.rename_title");
                let save_label = i18n.tr("bookmark.save");
                let cancel_label = i18n.tr("bookmark.cancel");
                let name_label = i18n.tr("bookmark.name");
                let input_id = Id::unique("bookmark-rename-input");
                let mut save = false;
                let mut cancel =
                    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
                let modal = Modal::new(Id::unique("bookmark-rename-modal")).show(ctx, |ui| {
                    ui.set_width(width);
                    ui.heading(&title);
                    wrapped_label(ui, &name_label, palette.muted, true);
                    if focus {
                        ctx.memory_mut(|memory| memory.request_focus(input_id));
                    }
                    let resp = ui
                        .add(
                            TextEdit::singleline(&mut text)
                                .id(input_id)
                                .hint_text(&name_label)
                                .char_limit(BOOKMARK_NAME_MAX)
                                .desired_width(f32::INFINITY),
                        )
                        .accessible_name(name_label.clone());
                    if resp.has_focus() {
                        focus = false;
                    }
                    if resp.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if primary_button(ui, palette, &save_label).clicked() {
                            save = true;
                        }
                        if ui.button(&cancel_label).clicked() {
                            cancel = true;
                        }
                    });
                });
                if modal.should_close() {
                    cancel = true;
                }
                if save && !cancel {
                    self.apply_rename(&position, &text);
                    ctx.memory_mut(|memory| memory.surrender_focus(input_id));
                } else if cancel {
                    ctx.memory_mut(|memory| memory.surrender_focus(input_id));
                } else {
                    self.sidebar_dialog = Some(SidebarDialog::Rename {
                        position,
                        text,
                        focus,
                    });
                }
            }
            SidebarDialog::Delete { position } => {
                let title = i18n.tr("bookmark.delete_title");
                let body = i18n.tr("bookmark.delete_body");
                let delete_label = i18n.tr("bookmark.delete");
                let cancel_label = i18n.tr("bookmark.cancel");
                let target = self
                    .entries
                    .iter()
                    .find(|entry| entry.bookmark.position == position)
                    .map(|entry| entry.primary().to_owned());
                let mut delete = false;
                let mut cancel =
                    ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
                let modal = Modal::new(Id::unique("bookmark-delete-modal")).show(ctx, |ui| {
                    ui.set_width(width);
                    ui.heading(&title);
                    if let Some(target) = target.as_deref() {
                        wrapped_label(ui, target, palette.text, true);
                    }
                    wrapped_label(ui, &body, palette.muted, true);
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if danger_button(ui, palette, &delete_label).clicked() {
                            delete = true;
                        }
                        if ui.button(&cancel_label).clicked() {
                            cancel = true;
                        }
                    });
                });
                if modal.should_close() {
                    cancel = true;
                }
                if delete && !cancel {
                    self.delete_entry(&position);
                } else if !cancel {
                    self.sidebar_dialog = Some(SidebarDialog::Delete { position });
                }
            }
        }
    }

    fn apply_rename(&mut self, position: &ReadingPosition, text: &str) {
        let clean = clean_bookmark_name(Some(text.to_owned()));
        if let Some(entry) = self
            .entries
            .iter_mut()
            .find(|entry| entry.bookmark.position == *position)
        {
            if entry.bookmark.name != clean {
                entry.bookmark.name = clean;
                self.dirty = true;
            }
        }
    }

    fn delete_entry(&mut self, position: &ReadingPosition) {
        let before = self.entries.len();
        self.entries
            .retain(|entry| entry.bookmark.position != *position);
        if self.entries.len() != before {
            self.dirty = true;
        }
        if self
            .dialog
            .as_ref()
            .is_some_and(|dialog| dialog.position == *position)
        {
            self.dialog = None;
        }
        if self.pending_jump.as_ref() == Some(position) {
            self.pending_jump = None;
        }
    }

    /// Bookmarks tab of the sidebar. Double-click or Enter jumps, the context
    /// menu offers jump, rename and delete. Jumps are returned by [`Self::show`].
    pub(crate) fn sidebar_entries(
        &mut self,
        ui: &mut Ui,
        state: &ChromeState<'_>,
        overlay: bool,
        actions: &mut Vec<Action>,
    ) {
        let i18n = state.i18n;
        let palette = state.palette;
        ui.spacing_mut().item_spacing = vec2(4.0, 3.0);
        if self.entries.is_empty() {
            let empty = i18n.tr("bookmark.empty");
            wrapped_label(ui, &empty, palette.muted, true);
            ui.add_space(4.0);
            let hint = i18n.tr("bookmark.empty_hint");
            wrapped_label(ui, &hint, palette.muted, true);
            return;
        }

        let mut jump: Option<ReadingPosition> = None;
        let mut next_dialog: Option<SidebarDialog> = None;
        let mut next_focus: Option<Id> = None;
        let jump_label = i18n.tr("bookmark.jump");
        let rename_label = i18n.tr("bookmark.rename");
        let delete_label = i18n.tr("bookmark.delete");
        let unavailable_label = i18n.tr("bookmark.unavailable");
        let row_id_for = |ui: &Ui, position: &ReadingPosition| {
            ui.make_persistent_id((
                "bookmark-row",
                position.chapter.as_str(),
                position.block,
                position.char_offset,
            ))
        };

        for (index, entry) in self.entries.iter().enumerate() {
            let position = entry.bookmark.position.clone();
            let primary = entry.primary().to_owned();
            let secondary = if entry.chapter_title == primary {
                String::new()
            } else {
                entry.chapter_title.clone()
            };
            let unavailable = !entry.available;
            let font = body_font(ui);
            let hpad = 8.0_f32;
            let vpad = 5.0_f32;
            let full_w = ui.available_width().max(48.0);
            let action_size = 24.0_f32;
            let action_gap = 4.0_f32;
            let actions_w = 2.0 * action_size + action_gap;
            let label_w = (full_w - actions_w - 4.0).max(24.0);
            let text_w = (label_w - 2.0 * hpad).max(24.0);

            let mut title_job =
                LayoutJob::simple(primary.clone(), font.clone(), palette.text, text_w);
            title_job.wrap.break_anywhere = true;
            let title_galley = ui.fonts_mut(|fonts| fonts.layout_job(title_job));
            let mut sub_text = secondary;
            if unavailable {
                if !sub_text.is_empty() {
                    sub_text.push_str(" · ");
                }
                sub_text.push_str(&unavailable_label);
            }
            let mut sub_job = LayoutJob::simple(sub_text, font, palette.muted, text_w);
            sub_job.wrap.break_anywhere = true;
            let sub_galley = ui.fonts_mut(|fonts| fonts.layout_job(sub_job));
            let sub_label = sub_galley.job.text.clone();
            let has_sub = !sub_label.is_empty();
            let title_size = title_galley.size();
            let row_h = (title_size.y
                + if has_sub {
                    sub_galley.size().y + 2.0
                } else {
                    0.0
                }
                + 2.0 * vpad)
                .max(40.0);

            let (_id, row_rect) = ui.allocate_space(vec2(full_w, row_h));
            let row_id = row_id_for(ui, &position);
            let label_rect = Rect::from_min_size(row_rect.min, vec2(label_w, row_h));
            let resp = ui
                .interact(label_rect, row_id, Sense::click())
                .on_hover_cursor(CursorIcon::PointingHand);
            if resp.clicked() {
                resp.request_focus();
            }
            let accessible = if sub_label.is_empty() {
                primary.clone()
            } else {
                format!("{primary} · {sub_label}")
            };
            resp.widget_info(|| WidgetInfo::labeled(egui::Role::Button, true, accessible.clone()));

            let mut chosen: Option<RowAction> = None;
            resp.context_menu(|ui| {
                if ui.button(&jump_label).clicked() {
                    chosen = Some(RowAction::Jump);
                    ui.close();
                }
                if ui.button(&rename_label).clicked() {
                    chosen = Some(RowAction::Rename);
                    ui.close();
                }
                if ui.button(&delete_label).clicked() {
                    chosen = Some(RowAction::Delete);
                    ui.close();
                }
            });
            let actions_y = row_rect.top() + ((row_h - action_size) * 0.5).max(0.0);
            let actions_rect = Rect::from_min_max(
                pos2(row_rect.right() - actions_w, actions_y),
                pos2(row_rect.right(), actions_y + action_size),
            );
            let mut rename_clicked = false;
            let mut delete_clicked = false;
            ui.push_id(row_id, |ui| {
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(actions_rect)
                        .layout(Layout::left_to_right(Align::Center)),
                    |ui| {
                        ui.spacing_mut().item_spacing.x = action_gap;
                        let rename_tip = format!("{rename_label}: {primary}");
                        rename_clicked = icon_button(
                            ui,
                            palette,
                            Icon::Rename,
                            &rename_label,
                            &rename_tip,
                            true,
                            vec2(action_size, action_size),
                        )
                        .clicked();
                        let delete_tip = format!("{delete_label}: {primary}");
                        delete_clicked = icon_button(
                            ui,
                            palette,
                            Icon::Delete,
                            &delete_label,
                            &delete_tip,
                            true,
                            vec2(action_size, action_size),
                        )
                        .clicked();
                    },
                );
            });

            let activate = resp.double_clicked()
                || (resp.has_focus()
                    && ui.input(|input| {
                        input.key_pressed(Key::Enter) || input.key_pressed(Key::Space)
                    }));
            let action = chosen
                .or(rename_clicked.then_some(RowAction::Rename))
                .or(delete_clicked.then_some(RowAction::Delete))
                .or(activate.then_some(RowAction::Jump));
            match action {
                Some(RowAction::Jump) => jump = Some(position.clone()),
                Some(RowAction::Rename) => {
                    next_focus = Some(row_id);
                    next_dialog = Some(SidebarDialog::Rename {
                        position: position.clone(),
                        text: entry.bookmark.name.clone().unwrap_or_default(),
                        focus: true,
                    });
                }
                Some(RowAction::Delete) => {
                    let fallback = self
                        .entries
                        .get(index + 1)
                        .or_else(|| index.checked_sub(1).and_then(|prev| self.entries.get(prev)))
                        .map(|entry| row_id_for(ui, &entry.bookmark.position))
                        .unwrap_or_else(|| Id::unique(("sidebar-tab-button", "bookmarks")));
                    next_focus = Some(fallback);
                    next_dialog = Some(SidebarDialog::Delete {
                        position: position.clone(),
                    });
                }
                None => {}
            }

            if ui.is_rect_visible(row_rect) {
                let radius = CornerRadius::same(7);
                let ctx = ui.ctx().clone();
                let hover_t = ctx.animate_bool_with_time(
                    row_id.with("hover"),
                    resp.hovered() || resp.has_focus(),
                    0.12,
                );
                let sub_color = if unavailable {
                    palette.warning
                } else {
                    palette.muted
                };
                let painter = ui.painter();
                if hover_t > 0.0 {
                    painter.rect_filled(
                        label_rect,
                        radius,
                        lerp_color(palette.panel, palette.panel_alt, hover_t),
                    );
                }
                let title_pos = pos2(row_rect.left() + hpad, row_rect.top() + vpad);
                painter.galley(title_pos, title_galley, palette.text);
                if has_sub {
                    let sub_pos = pos2(title_pos.x, title_pos.y + title_size.y + 2.0);
                    painter.galley(sub_pos, sub_galley, sub_color);
                }
                if resp.has_focus() {
                    painter.rect_stroke(
                        label_rect.shrink(0.5),
                        radius,
                        Stroke::new(1.5, palette.accent),
                        StrokeKind::Inside,
                    );
                }
            }
        }

        if let Some(position) = jump {
            self.pending_jump = Some(position);
            if overlay {
                actions.push(Action::CloseSidebar);
            }
            ui.ctx().request_repaint();
        }
        if let Some(focus) = next_focus {
            self.pending_focus = Some(focus);
        }
        if next_dialog.is_some() {
            self.sidebar_dialog = next_dialog;
            ui.ctx().request_repaint();
        }
    }
}

fn reading_index<'a>(state: &ChromeState<'a>) -> Option<&'a BookIndex> {
    match &state.phase {
        Phase::Reading { index, .. } => Some(index),
        _ => None,
    }
}

/// Cheap fingerprint of the chapter list to detect renames or reopened books.
fn index_fingerprint(index: &BookIndex) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    index.id.hash(&mut hasher);
    index.chapters.len().hash(&mut hasher);
    for chapter in &index.chapters {
        chapter.path.hash(&mut hasher);
        chapter.title.hash(&mut hasher);
    }
    hasher.finish()
}

/// Short single-line excerpt starting at the bookmark position.
fn excerpt_at(chapter: &ParsedChapter, pos: &ReadingPosition) -> String {
    let Some(block) = chapter.blocks.get(pos.block) else {
        return String::new();
    };
    let chars: Vec<char> = block.plain_text.chars().collect();
    let start = pos.char_offset.min(chars.len());
    let mut text: String = chars[start..].iter().collect();
    let mut next = pos.block + 1;
    while text.chars().count() < BOOKMARK_EXCERPT_MAX / 2 && next < chapter.blocks.len() {
        let block = &chapter.blocks[next];
        if !block.plain_text.is_empty() {
            if !text.is_empty() {
                text.push(' ');
            }
            text.push_str(&block.plain_text);
        }
        next += 1;
    }
    clean_bookmark_excerpt(&text)
}

/// Confirmation button styled with the palette error colour.
fn danger_button(ui: &mut Ui, palette: &Palette, text: &str) -> egui::Response {
    ui.scope(|ui| {
        let widgets = &mut ui.visuals_mut().widgets;
        for visuals in [
            &mut widgets.inactive,
            &mut widgets.hovered,
            &mut widgets.active,
        ] {
            visuals.weak_bg_fill = palette.error;
            visuals.bg_fill = palette.error;
            visuals.fg_stroke.color = palette.on_accent;
        }
        widgets.inactive.bg_stroke = Stroke::new(1.0, palette.error);
        widgets.hovered.bg_stroke = Stroke::new(1.5, palette.on_accent);
        widgets.active.bg_stroke = Stroke::new(2.0, palette.text);
        ui.add(Button::new(text).min_size(vec2(120.0, 32.0)))
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ChapterRef, Language, LanguagePref, Preferences};
    use crate::platform::I18n;
    use crate::reader::{Block, BlockKind};
    use eframe::egui::{Event, Modifiers, PointerButton, Pos2, RawInput, Rect};

    fn chapter(blocks: &[&str]) -> ParsedChapter {
        ParsedChapter {
            blocks: blocks
                .iter()
                .map(|text| Block {
                    kind: BlockKind::Paragraph,
                    runs: Vec::new(),
                    image: None,
                    plain_text: (*text).to_owned(),
                })
                .collect(),
            anchors: Default::default(),
        }
    }

    fn index() -> BookIndex {
        BookIndex {
            id: "book-a".into(),
            title: "Book A".into(),
            chapters: vec![
                ChapterRef {
                    path: "a.xhtml".into(),
                    title: Some("Chapter A".into()),
                },
                ChapterRef {
                    path: "b.xhtml".into(),
                    title: None,
                },
            ],
            toc: None,
        }
    }

    fn pos(chapter: &str, block: usize, char_offset: usize) -> ReadingPosition {
        ReadingPosition {
            book_id: "book-a".into(),
            chapter: chapter.into(),
            block,
            char_offset,
        }
    }

    struct Fixture {
        data: AppData,
        index: BookIndex,
        parsed: ParsedChapter,
        bookmarks: Bookmarks,
    }

    impl Fixture {
        fn new() -> Self {
            let mut fixture = Self {
                data: AppData::default(),
                index: index(),
                parsed: chapter(&[
                    "First paragraph with some words",
                    "Second paragraph of chapter A",
                ]),
                bookmarks: Bookmarks::default(),
            };
            assert!(!fixture.sync());
            fixture
        }

        fn sync(&mut self) -> bool {
            self.bookmarks
                .sync(&mut self.data, &self.index, 0, &self.parsed)
        }

        fn labels(&self) -> Vec<String> {
            self.bookmarks
                .entries
                .iter()
                .map(|entry| entry.primary().to_owned())
                .collect()
        }
    }

    fn state<'a>(
        prefs: &'a Preferences,
        i18n: &'a I18n,
        palette: &'a Palette,
        index: &'a BookIndex,
    ) -> ChromeState<'a> {
        ChromeState {
            prefs,
            i18n,
            palette,
            phase: Phase::Reading { index, chapter: 0 },
            busy: false,
            notice: None,
            active_toc: None,
        }
    }

    fn texts(shapes: &[egui::epaint::ClippedShape]) -> Vec<String> {
        fn walk(shape: &egui::Shape, out: &mut Vec<String>) {
            match shape {
                egui::Shape::Text(text) => out.push(text.galley.job.text.clone()),
                egui::Shape::Vec(inner) => {
                    for shape in inner {
                        walk(shape, out);
                    }
                }
                _ => {}
            }
        }
        let mut out = Vec::new();
        for clipped in shapes {
            walk(&clipped.shape, &mut out);
        }
        out
    }

    fn text_rect(shapes: &[egui::epaint::ClippedShape], needle: &str) -> Option<Rect> {
        fn walk(shape: &egui::Shape, needle: &str) -> Option<Rect> {
            match shape {
                egui::Shape::Text(text) if text.galley.job.text.contains(needle) => {
                    Some(text.visual_bounding_rect())
                }
                egui::Shape::Vec(inner) => inner.iter().find_map(|shape| walk(shape, needle)),
                _ => None,
            }
        }
        shapes
            .iter()
            .find_map(|clipped| walk(&clipped.shape, needle))
    }

    fn run_show(
        ctx: &egui::Context,
        bookmarks: &mut Bookmarks,
        state: &ChromeState<'_>,
        events: Vec<Event>,
        time: f64,
    ) -> (Vec<String>, Option<ReadingPosition>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000.0, 700.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut jump = None;
        let mut slot = Some(state);
        let mut output = ctx.run_ui(raw, |ui| {
            let state = slot.take().expect("single pass");
            jump = bookmarks.show(ui, state);
        });
        output.textures_delta.clear();
        (texts(&output.shapes), jump)
    }

    fn run_sidebar(
        ctx: &egui::Context,
        bookmarks: &mut Bookmarks,
        state: &ChromeState<'_>,
        events: Vec<Event>,
        time: f64,
    ) -> (Vec<String>, Vec<egui::epaint::ClippedShape>) {
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(300.0, 600.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| {
            egui::CentralPanel::default().show(ui, |ui| {
                let mut actions = Vec::new();
                bookmarks.sidebar_entries(ui, state, false, &mut actions);
            });
        });
        output.textures_delta.clear();
        let found = texts(&output.shapes);
        (found, output.shapes)
    }

    fn key(key: Key) -> Vec<Event> {
        vec![
            Event::Key {
                key,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
            Event::Key {
                key,
                physical_key: None,
                pressed: false,
                repeat: false,
                modifiers: Modifiers::NONE,
            },
        ]
    }

    fn text_events(text: &str) -> Vec<Event> {
        text.chars().map(|ch| Event::Text(ch.to_string())).collect()
    }

    #[test]
    fn add_stores_excerpt_and_sync_persists_once() {
        let mut fixture = Fixture::new();
        let start = pos("a.xhtml", 0, 6);
        fixture.bookmarks.add(start.clone(), &fixture.parsed);
        assert!(fixture.bookmarks.is_open());

        assert!(fixture.sync(), "new bookmark must be reported as change");
        let stored = &fixture.data.bookmarks["book-a"];
        assert_eq!(stored.len(), 1);
        assert_eq!(stored[0].position, start);
        assert_eq!(stored[0].name, None);
        assert_eq!(
            stored[0].excerpt,
            "paragraph with some words Second paragraph of chapter A"
        );
        assert!(!fixture.sync(), "unchanged state must not save again");

        // A second bookmark at the same position reuses the existing entry.
        fixture.bookmarks.add(start.clone(), &fixture.parsed);
        assert!(!fixture.sync());
        assert_eq!(fixture.data.bookmarks["book-a"].len(), 1);
        assert!(fixture.bookmarks.is_open());
    }

    #[test]
    fn excerpt_truncates_and_missing_blocks_stay_empty() {
        let long = "Wort ".repeat(40);
        let parsed = chapter(&[&long, "next"]);
        let p = pos("a.xhtml", 0, 0);
        let excerpt = excerpt_at(&parsed, &p);
        let count = excerpt.chars().count();
        assert!((BOOKMARK_EXCERPT_MAX..=BOOKMARK_EXCERPT_MAX + 1).contains(&count));
        assert!(excerpt.ends_with('…'));
        assert!(excerpt_at(&parsed, &pos("a.xhtml", 9, 0)).is_empty());
        let end = long.chars().count();
        let tail = excerpt_at(&parsed, &pos("a.xhtml", 0, end));
        assert!(tail.starts_with("next"), "{tail:?}");
    }

    #[test]
    fn sync_orders_by_reading_order_and_resolves_chapter_titles() {
        let mut fixture = Fixture::new();
        let late = pos("b.xhtml", 0, 0);
        let early = pos("a.xhtml", 1, 2);
        fixture.bookmarks.add(late, &fixture.parsed);
        fixture.bookmarks.add(early, &fixture.parsed);
        assert!(fixture.sync());
        let stored = &fixture.data.bookmarks["book-a"];
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].position.chapter, "a.xhtml");
        assert_eq!(stored[1].position.chapter, "b.xhtml");
        let titles: Vec<&str> = fixture
            .bookmarks
            .entries
            .iter()
            .map(|entry| entry.chapter_title.as_str())
            .collect();
        // Missing chapter titles fall back to the archive path.
        assert_eq!(titles, vec!["Chapter A", "b.xhtml"]);
    }

    #[test]
    fn sync_marks_unresolvable_positions_unavailable() {
        let mut fixture = Fixture::new();
        fixture.bookmarks.add(pos("a.xhtml", 1, 0), &fixture.parsed);
        fixture
            .bookmarks
            .add(pos("gone.xhtml", 0, 0), &fixture.parsed);
        fixture.sync();
        assert!(fixture.bookmarks.entries[0].available);
        assert!(!fixture.bookmarks.entries[1].available);

        // Editing the chapter so the block no longer exists marks it too.
        fixture.parsed = chapter(&["only one block now"]);
        fixture.sync();
        assert!(!fixture.bookmarks.entries[0].available);
        // Persisted bookmarks are kept for a later restore of the chapter.
        assert_eq!(fixture.data.bookmarks["book-a"].len(), 2);
    }

    #[test]
    fn bookmarks_follow_book_switches_without_touching_other_books() {
        let mut fixture = Fixture::new();
        fixture.bookmarks.add(pos("a.xhtml", 0, 0), &fixture.parsed);
        fixture.sync();

        let mut other = index();
        other.id = "book-b".into();
        assert!(!fixture
            .bookmarks
            .sync(&mut fixture.data, &other, 0, &fixture.parsed));
        assert!(fixture.bookmarks.entries.is_empty());
        fixture.bookmarks.add(
            ReadingPosition {
                book_id: "book-b".into(),
                ..pos("a.xhtml", 0, 0)
            },
            &fixture.parsed,
        );
        assert!(fixture
            .bookmarks
            .sync(&mut fixture.data, &other, 0, &fixture.parsed));
        assert_eq!(fixture.data.bookmarks["book-a"].len(), 1);
        assert_eq!(fixture.data.bookmarks["book-b"].len(), 1);

        // Back to the first book restores its own list.
        assert!(!fixture.sync());
        assert_eq!(fixture.bookmarks.entries.len(), 1);
        assert_eq!(
            fixture.bookmarks.entries[0].bookmark.position.book_id,
            "book-a"
        );
    }

    #[test]
    fn add_before_first_sync_merges_with_persisted_bookmarks() {
        let mut fixture = Fixture::new();
        // Persisted bookmark exists in storage, but the UI state has not synced yet.
        fixture.data.bookmarks.insert(
            "book-a".into(),
            vec![Bookmark {
                position: pos("a.xhtml", 0, 0),
                name: Some("Saved".into()),
                excerpt: "First paragraph".into(),
            }],
        );
        let mut bookmarks = Bookmarks::default();
        bookmarks.add(pos("a.xhtml", 1, 0), &fixture.parsed);
        assert!(bookmarks.sync(&mut fixture.data, &fixture.index, 0, &fixture.parsed));
        let stored = &fixture.data.bookmarks["book-a"];
        assert_eq!(stored.len(), 2);
        assert_eq!(stored[0].name.as_deref(), Some("Saved"));
        assert_eq!(stored[1].position, pos("a.xhtml", 1, 0));
    }

    #[test]
    fn rename_clears_name_and_delete_removes_persisted_entry() {
        let mut fixture = Fixture::new();
        let p = pos("a.xhtml", 0, 0);
        fixture.bookmarks.add(p.clone(), &fixture.parsed);
        fixture.sync();

        fixture.bookmarks.apply_rename(&p, "  My spot  ");
        assert!(fixture.sync());
        assert_eq!(
            fixture.data.bookmarks["book-a"][0].name.as_deref(),
            Some("My spot")
        );
        assert_eq!(fixture.labels(), vec!["My spot"]);

        fixture.bookmarks.apply_rename(&p, "   ");
        assert!(fixture.sync());
        assert_eq!(fixture.data.bookmarks["book-a"][0].name, None);

        // Long names are capped.
        fixture.bookmarks.apply_rename(&p, &"x".repeat(500));
        assert!(fixture.sync());
        let name = fixture.data.bookmarks["book-a"][0].name.clone().unwrap();
        assert_eq!(name.chars().count(), BOOKMARK_NAME_MAX);

        // Closing the add panel leaves the bookmark stored.
        fixture.bookmarks.add(p.clone(), &fixture.parsed);
        fixture.bookmarks.close();
        assert!(!fixture.bookmarks.is_open());
        assert_eq!(fixture.data.bookmarks["book-a"].len(), 1);

        fixture.bookmarks.delete_entry(&p);
        assert!(fixture.sync());
        assert!(!fixture.data.bookmarks.contains_key("book-a"));
    }

    #[test]
    fn add_dialog_renders_and_edits_name_until_enter_closes() {
        let mut fixture = Fixture::new();
        let p = pos("a.xhtml", 0, 6);
        fixture.bookmarks.add(p.clone(), &fixture.parsed);
        fixture.sync();
        let prefs = Preferences::default();
        let i18n = I18n::load(LanguagePref::En, Language::En);
        let palette = Palette::light();
        let index = fixture.index.clone();
        let state = state(&prefs, &i18n, &palette, &index);
        let ctx = egui::Context::default();

        let mut clock = 0.0;
        let mut step = |bookmarks: &mut Bookmarks, events: Vec<Event>| {
            clock += 1.0 / 60.0;
            run_show(&ctx, bookmarks, &state, events, clock)
        };
        let _ = step(&mut fixture.bookmarks, Vec::new());
        let (found, _) = step(&mut fixture.bookmarks, Vec::new());
        assert!(
            found.iter().any(|text| text == "Bookmark added"),
            "{found:?}"
        );
        assert!(
            found.iter().any(|text| text == "Name (optional)"),
            "{found:?}"
        );
        assert!(fixture.bookmarks.is_open());

        // Type a name into the focused field.
        step(&mut fixture.bookmarks, text_events("Spot 1"));
        let name = fixture
            .bookmarks
            .entries
            .iter()
            .find(|entry| entry.bookmark.position == p)
            .and_then(|entry| entry.bookmark.name.clone());
        assert_eq!(name.as_deref(), Some("Spot 1"));
        assert!(fixture.sync());
        assert_eq!(
            fixture.data.bookmarks["book-a"][0].name.as_deref(),
            Some("Spot 1")
        );

        // Enter confirms and closes the panel.
        step(&mut fixture.bookmarks, key(Key::Enter));
        assert!(!fixture.bookmarks.is_open());
        let (found, _) = step(&mut fixture.bookmarks, Vec::new());
        assert!(!found.iter().any(|text| text == "Bookmark added"));
    }

    #[test]
    fn sidebar_entries_show_texts_unavailable_marker_and_keyboard_jump() {
        let mut fixture = Fixture::new();
        let p = pos("a.xhtml", 0, 0);
        fixture.bookmarks.add(p.clone(), &fixture.parsed);
        fixture.bookmarks.close();
        fixture.bookmarks.add(pos("b.xhtml", 0, 0), &fixture.parsed);
        fixture.bookmarks.close();
        fixture.sync();
        let prefs = Preferences::default();
        let i18n = I18n::load(LanguagePref::En, Language::En);
        let palette = Palette::light();
        let index = fixture.index.clone();
        let state = state(&prefs, &i18n, &palette, &index);
        let ctx = egui::Context::default();

        let (found, _) = run_sidebar(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 1.0 / 60.0);
        assert!(
            found.iter().any(|t| t.contains("First paragraph")),
            "{found:?}"
        );
        assert!(found.iter().any(|t| t == "Chapter A"), "{found:?}");
        assert!(found.iter().any(|t| t == "b.xhtml"), "{found:?}");

        // Remove the second chapter: its bookmark is marked as unavailable.
        fixture.index.chapters.truncate(1);
        fixture.sync();
        let (found, shapes) =
            run_sidebar(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 2.0 / 60.0);
        assert!(
            found.iter().any(|t| t.contains("no longer uniquely found")),
            "{found:?}"
        );

        // Click the first row to focus it, then press Enter to request the jump.
        let row = text_rect(&shapes, "First paragraph").expect("first bookmark row");
        let center = row.center();
        let press = vec![
            Event::PointerMoved(center),
            Event::PointerButton {
                pos: center,
                button: PointerButton::Primary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ];
        let release = vec![Event::PointerButton {
            pos: center,
            button: PointerButton::Primary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }];
        run_sidebar(&ctx, &mut fixture.bookmarks, &state, press, 3.0 / 60.0);
        run_sidebar(&ctx, &mut fixture.bookmarks, &state, release, 3.1 / 60.0);
        assert!(fixture.bookmarks.pending_jump.is_none());
        run_sidebar(
            &ctx,
            &mut fixture.bookmarks,
            &state,
            key(Key::Enter),
            4.0 / 60.0,
        );
        assert_eq!(fixture.bookmarks.pending_jump, Some(p.clone()));

        // The jump is handed out by show once and then cleared.
        let (_, jump) = run_show(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 5.0 / 60.0);
        assert_eq!(jump, Some(p));
        assert!(fixture.bookmarks.pending_jump.is_none());

        // Context menu offers jump, rename and delete.
        let (_, shapes) = run_sidebar(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 6.0 / 60.0);
        let row = text_rect(&shapes, "First paragraph").expect("first bookmark row");
        let center = row.center();
        let right_press = vec![
            Event::PointerMoved(center),
            Event::PointerButton {
                pos: center,
                button: PointerButton::Secondary,
                pressed: true,
                modifiers: Modifiers::NONE,
            },
        ];
        let right_release = vec![Event::PointerButton {
            pos: center,
            button: PointerButton::Secondary,
            pressed: false,
            modifiers: Modifiers::NONE,
        }];
        run_sidebar(
            &ctx,
            &mut fixture.bookmarks,
            &state,
            right_press,
            7.0 / 60.0,
        );
        let (_, _) = run_sidebar(
            &ctx,
            &mut fixture.bookmarks,
            &state,
            right_release,
            7.1 / 60.0,
        );
        let (_, _) = run_sidebar(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 7.2 / 60.0);
        let (found, shapes) =
            run_sidebar(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 7.3 / 60.0);
        assert!(found.iter().any(|t| t == "Go to"), "{found:?}");
        assert!(found.iter().any(|t| t == "Rename"), "{found:?}");
        assert!(found.iter().any(|t| t == "Delete"), "{found:?}");
        // Choosing Rename opens the rename modal on the next show frame.
        let rename = text_rect(&shapes, "Rename").expect("rename menu item");
        let center = rename.center();
        run_sidebar(
            &ctx,
            &mut fixture.bookmarks,
            &state,
            vec![
                Event::PointerMoved(center),
                Event::PointerButton {
                    pos: center,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            8.0 / 60.0,
        );
        run_sidebar(
            &ctx,
            &mut fixture.bookmarks,
            &state,
            vec![Event::PointerButton {
                pos: center,
                button: PointerButton::Primary,
                pressed: false,
                modifiers: Modifiers::NONE,
            }],
            8.1 / 60.0,
        );
        assert!(fixture.bookmarks.is_open());
        let _ = run_show(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 9.0 / 60.0);
        let (found, _) = run_show(&ctx, &mut fixture.bookmarks, &state, Vec::new(), 9.1 / 60.0);
        assert!(found.iter().any(|t| t == "Rename bookmark"), "{found:?}");
    }

    #[test]
    fn rename_modal_saves_and_delete_modal_confirms() {
        let mut fixture = Fixture::new();
        let p = pos("a.xhtml", 0, 0);
        fixture.bookmarks.add(p.clone(), &fixture.parsed);
        fixture.bookmarks.close();
        fixture.sync();
        let prefs = Preferences::default();
        let i18n = I18n::load(LanguagePref::En, Language::En);
        let palette = Palette::light();
        let index = fixture.index.clone();
        let state = state(&prefs, &i18n, &palette, &index);
        let ctx = egui::Context::default();

        let mut clock = 0.0;
        let mut step = |bookmarks: &mut Bookmarks, events: Vec<Event>| {
            clock += 1.0 / 60.0;
            run_show(&ctx, bookmarks, &state, events, clock)
        };

        fixture.bookmarks.sidebar_dialog = Some(SidebarDialog::Rename {
            position: p.clone(),
            text: "Old".into(),
            focus: true,
        });
        assert!(fixture.bookmarks.is_open());
        let _ = step(&mut fixture.bookmarks, Vec::new());
        let (found, _) = step(&mut fixture.bookmarks, Vec::new());
        assert!(found.iter().any(|t| t == "Rename bookmark"), "{found:?}");

        // Replace the text and confirm with Enter.
        step(&mut fixture.bookmarks, key(Key::Backspace));
        step(&mut fixture.bookmarks, key(Key::Backspace));
        step(&mut fixture.bookmarks, key(Key::Backspace));
        step(&mut fixture.bookmarks, text_events("New"));
        step(&mut fixture.bookmarks, key(Key::Enter));
        assert!(!fixture.bookmarks.is_open());
        assert!(fixture.sync());
        assert_eq!(
            fixture.data.bookmarks["book-a"][0].name.as_deref(),
            Some("New")
        );

        // Delete modal heading and cancel via close() keep the bookmark.
        fixture.bookmarks.sidebar_dialog = Some(SidebarDialog::Delete {
            position: p.clone(),
        });
        let _ = step(&mut fixture.bookmarks, Vec::new());
        let (found, _) = step(&mut fixture.bookmarks, Vec::new());
        assert!(found.iter().any(|t| t == "Delete bookmark?"), "{found:?}");
        fixture.bookmarks.close();
        assert!(!fixture.bookmarks.is_open());
        assert_eq!(fixture.bookmarks.entries.len(), 1);

        // Confirming the delete removes the bookmark from data.
        fixture.bookmarks.sidebar_dialog = Some(SidebarDialog::Delete {
            position: p.clone(),
        });
        step(&mut fixture.bookmarks, Vec::new());
        step(&mut fixture.bookmarks, Vec::new());
        fixture.bookmarks.delete_entry(&p);
        fixture.bookmarks.close();
        assert!(fixture.sync());
        assert!(!fixture.data.bookmarks.contains_key("book-a"));
    }
}
