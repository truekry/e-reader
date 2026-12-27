use super::*;

pub(super) fn file_dialog() -> rfd::FileDialog {
    rfd::FileDialog::new().add_filter(
        "e-reader",
        &[
            "epub", "pdf", "docx", "odt", "txt", "text", "md", "markdown", "html", "htm", "xhtml",
        ],
    )
}

fn import_files(db: &Path, paths: Vec<PathBuf>) -> Result<LibraryResult, ReaderError> {
    let mut errors = Vec::new();
    for path in paths {
        if let Err(error) = library::import(db, &path) {
            errors.push((file_name_of(&path), error));
        }
    }
    Ok(LibraryResult::Refresh(library::list(db)?, errors))
}

fn export_name(title: &str, extension: &str) -> String {
    let name: String = title
        .chars()
        .take(90)
        .map(|c| {
            if c.is_control() || r#"<>:"/\|?*"#.contains(c) {
                '_'
            } else {
                c
            }
        })
        .collect();
    format!(
        "{}.{}",
        name.trim_matches([' ', '.']),
        extension.to_ascii_lowercase()
    )
}

impl ReaderApp {
    fn run_library(
        &mut self,
        work: impl FnOnce(&Path) -> Result<LibraryResult, ReaderError> + Send + 'static,
    ) {
        if self.library_busy {
            return;
        }
        self.library_busy = true;
        let db = self.storage.data_dir().join("library.sqlite3");
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&db)))
                .unwrap_or_else(|_| Err(ReaderError::new(ErrorKind::InvalidArchive)));
            let _ = tx.send(WorkerResult::Library(result));
            ctx.request_repaint();
        });
    }

    pub(super) fn refresh_shelf(&mut self, paths: Vec<PathBuf>) {
        if self.storage.read_only()
            && paths.is_empty()
            && !self.storage.data_dir().join("library.sqlite3").exists()
        {
            return;
        }
        self.run_library(move |db| import_files(db, paths));
    }

    pub(super) fn command(&mut self, command: Command) {
        match command {
            Command::Import => self.run_library(|db| match file_dialog().pick_files() {
                Some(paths) => import_files(db, paths),
                None => Ok(LibraryResult::Done),
            }),
            Command::Open(id) => {
                let positions = self.data.positions.clone();
                self.run_library(move |db| {
                    let book = library::open(db, &id)?;
                    Ok(LibraryResult::Opened(Box::new(open_book_worker(
                        book, &positions,
                    )?)))
                });
            }
            Command::Delete(id) => self.run_library(move |db| {
                library::delete(db, &id)?;
                Ok(LibraryResult::Deleted(id))
            }),
            Command::Edit(id) => {
                if let Some(entry) = self.entries.iter().find(|e| e.id == id) {
                    self.shelf.set_draft(entry.clone());
                    self.ctx.request_repaint();
                }
            }
            Command::Save(entry) => self.run_library(move |db| {
                library::save_metadata(db, &entry)?;
                Ok(LibraryResult::Saved)
            }),
            Command::Export(id, original) => {
                let Some(entry) = self.entries.iter().find(|e| e.id == id) else {
                    return;
                };
                let ext = if original {
                    entry.format.clone()
                } else {
                    "epub".into()
                };
                if !ext.chars().all(|c| c.is_ascii_alphanumeric()) || ext.is_empty() {
                    return;
                }
                let name = export_name(&entry.title, &ext);
                self.run_library(move |db| {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(ext.to_ascii_uppercase(), &[&ext])
                        .set_file_name(name)
                        .save_file()
                    {
                        if !path
                            .extension()
                            .is_some_and(|s| s.eq_ignore_ascii_case(std::ffi::OsStr::new(&ext)))
                        {
                            return Err(ReaderError::io(format!(
                                "{} → .{ext}",
                                file_name_of(&path)
                            )));
                        }
                        library::export(db, &id, &path, original)?;
                    }
                    Ok(LibraryResult::Done)
                });
            }
            Command::Settings => {
                self.chrome.open_settings();
                self.ctx.request_repaint();
            }
        }
    }

    pub(super) fn finish_library(&mut self, result: Result<LibraryResult, ReaderError>) {
        self.library_busy = false;
        match result {
            Ok(LibraryResult::Refresh(entries, errors)) => {
                self.shelf.invalidate();
                self.entries = entries;
                if !errors.is_empty() {
                    self.library_error = Some(
                        errors
                            .iter()
                            .map(|(name, err)| format!("{name}: {}", self.i18n.error(err)))
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
            }
            Ok(LibraryResult::ChapterSaved(book)) => {
                self.editor = None;
                let path = self.view.book.as_ref().unwrap().source_path.clone();
                self.finish_open(path, *book);
            }
            Ok(LibraryResult::Saved) => {
                self.shelf.saved();
                self.refresh_shelf(Vec::new());
            }
            Ok(LibraryResult::Deleted(id)) => {
                self.shelf.invalidate();
                self.entries.retain(|e| e.id != id);
                let removed_bookmarks = self.data.bookmarks.remove(&id).is_some();
                let removed_position = self.data.positions.remove(&id).is_some();
                let removed_voice = self.data.book_voices.remove(&id).is_some();
                let removed_speech = self.data.speech_positions.remove(&id).is_some();
                let removed_profile = self.data.reading_profiles.remove(&id).is_some();
                if removed_position
                    || removed_bookmarks
                    || removed_voice
                    || removed_speech
                    || removed_profile
                {
                    self.persist();
                }
            }
            Ok(LibraryResult::Opened(book)) => {
                self.finish_open(self.storage.data_dir().join("library.sqlite3"), *book)
            }
            Ok(LibraryResult::Done) => {}
            Err(error) => {
                let message = self.i18n.error(&error);
                if let Some(editor) = &mut self.editor {
                    editor.error = Some(message);
                } else {
                    self.library_error = Some(message);
                }
            }
        }
    }

    pub(super) fn edit_current_chapter(&mut self) {
        if self.storage.read_only() {
            self.storage_notice_once();
            return;
        }
        let Some(book) = &self.view.book else { return };
        let (block, offset) = self.reader.visible_anchor().unwrap_or_default();
        match book.book.chapter(&book.chapter_path) {
            Ok(source) => {
                let parsed = parse_chapter(&source);
                let draft = crate::edition::editable_chapter(
                    &book.book,
                    book.chapter_idx,
                    &source,
                    &parsed.blocks,
                );
                let paragraph = parsed
                    .blocks
                    .iter()
                    .take(block)
                    .filter(|b| !b.plain_text.trim().is_empty())
                    .count();
                self.editor = Some(Editor::new(draft, paragraph, offset));
                self.ctx.request_repaint();
            }
            Err(e) => self.show_notice(Notice::error(0, e, None)),
        }
    }

    pub(super) fn show_chapter_editor(&mut self, ui: &mut egui::Ui) {
        let (Some(editor), Some(book)) = (&mut self.editor, &self.view.book) else {
            return;
        };
        let index = book.chapter_idx;
        match editor.show(
            ui,
            index,
            self.i18n.language(),
            &self.data.preferences,
            self.library_busy,
        ) {
            chapter::Outcome::Stay => (),
            chapter::Outcome::Leave => {
                self.editor = None;
                self.ctx.request_repaint();
            }
            chapter::Outcome::Save => {
                editor.error = None;
                let old = book.book.clone();
                let edit = editor.draft.clone();
                let delta = edit.text.split_whitespace().count() as i64
                    - editor.original.text.split_whitespace().count() as i64;
                let (block, char_offset) =
                    editor.resume(self.reader.visible_anchor().unwrap_or_default());
                self.run_library(move |db| {
                    let bytes = crate::edition::rewrite_parts(&old, None, [(index, &edit)])?;
                    let mut book = EpubBook::open_bytes(bytes)?;
                    book.set_id(old.index().id.clone());
                    let chapter = load_chapter_worker(&book, index)?;
                    // The editor counts non-empty text paragraphs; images and empty
                    // blocks in the preserved XHTML do not count as paragraphs.
                    let block = chapter
                        .parsed
                        .blocks
                        .iter()
                        .enumerate()
                        .filter(|(_, item)| {
                            item.image.is_none() && !item.plain_text.trim().is_empty()
                        })
                        .nth(block)
                        .map(|(block_index, _)| block_index)
                        .unwrap_or_else(|| chapter.parsed.blocks.len().saturating_sub(1));
                    let char_offset = chapter
                        .parsed
                        .blocks
                        .get(block)
                        .map_or(0, |b| char_offset.min(b.plain_text.chars().count()));
                    library::commit_chapter(db, &old, &book, delta)?;
                    Ok(LibraryResult::ChapterSaved(Box::new(OpenedBookData {
                        embedded: reader::fonts::book_font(&book),
                        book,
                        chapter_idx: index,
                        chapter,
                        start: StartPosition::Saved { block, char_offset },
                        position_reset: false,
                    })))
                });
            }
        }
    }

    pub(super) fn show_shelf(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        let ctx = ui.ctx().clone();
        let busy = self.library_busy
            || self.dialog_in_flight
            || self.chrome.settings_open()
            || self.library_error.is_some();
        if !busy && !self.shelf.editing() {
            let paths: Vec<_> = ctx.input(|i| {
                i.raw
                    .dropped_files
                    .iter()
                    .map(|f| f.path().to_path_buf())
                    .collect()
            });
            if !paths.is_empty() {
                self.refresh_shelf(paths);
            }
        }
        // The shelf only displays the configured cover width; it no longer edits it.
        if let Some(command) = self.shelf.show(
            ui,
            &self.entries,
            self.i18n.language(),
            busy || self.library_busy,
            self.data.preferences.cover_width,
        ) {
            if !busy && !self.library_busy {
                self.command(command);
            }
        }
        if self.chrome.settings_open() {
            ctx.request_discard("opening settings");
            return Vec::new();
        }
        if let Some(error) = &self.library_error {
            let modal = egui::Modal::new(egui::Id::unique("library-error")).show(&ctx, |ui| {
                ui.set_max_width(420.);
                egui::ScrollArea::vertical()
                    .max_height(240.)
                    .show(ui, |ui| ui.label(error));
                if ui.button(self.i18n.tr("notice.dismiss")).clicked() {
                    ui.close();
                }
            });
            if modal.should_close() {
                self.library_error = None;
            }
        }
        self.settings_and_notices(ui)
    }

    pub(super) fn settings_and_notices(&mut self, ui: &mut egui::Ui) -> Vec<Action> {
        let prefs = self.current_preferences();
        let state = ChromeState {
            phase: Phase::Start,
            prefs: &prefs,
            palette: &self.palette,
            i18n: &self.i18n,
            notice: self.notice.as_ref(),
            busy: self.library_busy,
            active_toc: None,
        };
        let mut actions = Vec::new();
        self.chrome.show_settings_only(ui, &state, &mut actions);
        actions
    }
}
