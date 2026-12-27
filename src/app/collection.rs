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
    Ok(LibraryResult::Refresh {
        entries: library::list(db)?,
        errors,
        languages: library::languages(db)?,
    })
}

/// Keep existing named collections, add names introduced by books, and drop a
/// collection explicitly removed from a book unless another book still uses it.
fn merge_collections(data: &mut AppData, removed: &[String]) {
    let mut ordered: Vec<String> = Vec::new();
    for name in &data.collections {
        let explicitly_removed = removed.iter().any(|old| old.eq_ignore_ascii_case(name))
            && !data.library.values().any(|record| {
                record
                    .collections
                    .iter()
                    .any(|used| used.eq_ignore_ascii_case(name))
            });
        if explicitly_removed
            || ordered
                .iter()
                .any(|known: &String| known.eq_ignore_ascii_case(name))
        {
            continue;
        }
        ordered.push(name.clone());
    }
    for record in data.library.values() {
        for name in &record.collections {
            if !ordered.iter().any(|known| known.eq_ignore_ascii_case(name)) {
                ordered.push(name.clone());
            }
        }
    }
    data.collections = ordered;
}

fn protected_recovery_path(error: &ReaderError) -> Option<&str> {
    error
        .params
        .get("recovery_path")
        .map(String::as_str)
        .filter(|path| !path.is_empty())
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
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        if self.storage.read_only()
            && paths.is_empty()
            && !self.storage.data_dir().join("library.sqlite3").exists()
        {
            return;
        }
        self.run_library(move |db| import_files(db, paths));
    }

    pub(super) fn command(&mut self, command: Command) {
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        match command {
            Command::Backup => self.start_backup_operation(false),
            Command::Restore => self.start_backup_operation(true),
            Command::Save(..) | Command::Organize(..) if self.storage.read_only() => {
                self.library_error = Some(self.i18n.tr("notice.read_only_storage"));
            }
            Command::Organize(id, organization) => {
                if self.organize_book(id, organization) {
                    self.shelf.return_to_shelf(&self.ctx);
                }
            }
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
                    self.shelf
                        .set_draft(entry.clone(), self.data.library.get(&id));
                    self.ctx.request_repaint();
                }
            }
            Command::Save(entry, organization) => self.run_library(move |db| {
                library::save_metadata(db, &entry)?;
                Ok(LibraryResult::Saved(entry.id, organization))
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

    fn start_backup_operation(&mut self, restore: bool) {
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        if self.library_busy
            || self.chrome.speech.saving
            || self.chrome.speech.command.is_some()
            || self.dialog_in_flight
        {
            self.show_notice(Notice::key(0, Severity::Warning, "backup.busy"));
            return;
        }
        if self.storage.read_only() {
            self.storage_notice_once();
            return;
        }
        if restore
            && (self.view.book.is_some()
                || self.view.opening.is_some()
                || self.view.pending_chapter.is_some()
                || self.editor.is_some())
        {
            self.library_error = Some(self.i18n.tr("backup.restore_shelf_only"));
            return;
        }
        self.stop_speech();
        self.capture_reader_position();
        self.sync_bookmarks();
        if let Err(error) = self.persist_checked() {
            self.library_error = Some(self.i18n.error(&error));
            if self.storage.read_only() {
                self.storage_notice_once();
            }
            return;
        }
        let confirm = if restore {
            self.i18n.tr("backup.confirm_restore")
        } else {
            String::new()
        };
        self.run_library(move |db| backup::choose(db, restore, &confirm));
    }

    fn organize_book(&mut self, id: String, organization: Organization) -> bool {
        if id.trim().is_empty() || id.contains('\0') {
            return false;
        }
        if self.persist_locked {
            self.show_recovery_error();
            return false;
        }
        let previous = self.data.library.get(&id).cloned();
        let collections = self.data.collections.clone();
        self.data
            .library
            .entry(id.clone())
            .or_default()
            .apply_organization(&organization);
        let current = &self.data.library[&id].collections;
        let removed: Vec<String> = previous
            .iter()
            .flat_map(|record| &record.collections)
            .filter(|name| !current.iter().any(|kept| kept.eq_ignore_ascii_case(name)))
            .cloned()
            .collect();
        merge_collections(&mut self.data, &removed);
        self.data.sanitize();
        if self.persist_checked().is_err() {
            self.data.collections = collections;
            if let Some(record) = previous {
                self.data.library.insert(id, record);
            } else {
                self.data.library.remove(&id);
            }
            self.storage_notice_once();
            return false;
        }
        self.shelf.invalidate();
        self.ctx.request_repaint();
        true
    }

    fn apply_book_languages(&mut self, languages: &BTreeMap<String, String>) -> bool {
        let mut changed = false;
        for entry in &self.entries {
            let language = languages
                .get(&entry.id)
                .map(|code| code.trim())
                .filter(|code| !code.is_empty());
            let record = self.data.library.get(&entry.id);
            let needs_language =
                language.is_some() && record.is_none_or(|record| record.language.trim().is_empty());
            let needs_opened =
                entry.last_read > 0 && record.is_none_or(|record| record.opened == 0);
            if !needs_language && !needs_opened {
                continue;
            }
            let record = self.data.library.entry(entry.id.clone()).or_default();
            if needs_language {
                if let Some(language) = language {
                    record.language = language.to_owned();
                    changed = true;
                }
            }
            if needs_opened && record.opened == 0 {
                record.opened = entry.last_read;
                changed = true;
            }
        }
        changed
    }

    fn finish_restore(&mut self, staged: PathBuf) {
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
        let profile_dir = self.storage.data_dir().to_path_buf();
        if self.storage.read_only() {
            backup::discard_staged_restore(&profile_dir, &staged);
            self.storage_notice_once();
            return;
        }
        if self.library_busy || self.chrome.speech.saving || self.chrome.speech.command.is_some() {
            backup::discard_staged_restore(&profile_dir, &staged);
            self.show_notice(Notice::key(0, Severity::Warning, "backup.busy"));
            return;
        }
        let closed = self.view.book.is_none()
            && self.view.opening.is_none()
            && self.view.pending_chapter.is_none()
            && self.view.open_error.is_none()
            && self.editor.is_none();
        if !closed {
            backup::discard_staged_restore(&profile_dir, &staged);
            self.library_error = Some(self.i18n.tr("backup.restore_shelf_only"));
            return;
        }
        if let Err(error) = backup::install(&profile_dir, &staged) {
            if protected_recovery_path(&error).is_some() {
                self.persist_locked = true;
                self.recovery_error = Some(error);
                self.position_due = None;
                self.prefs_due = None;
                self.show_recovery_error();
                return;
            }
            backup::discard_staged_restore(&profile_dir, &staged);
            self.library_error = Some(self.i18n.error(&error));
            return;
        }
        self.reload_after_restore();
        self.show_notice(Notice::key(0, Severity::Info, "notice.restore_done"));
    }

    fn reload_after_restore(&mut self) {
        self.stop_speech();
        self.speech_seq = self.speech_seq.wrapping_add(1);
        self.open_seq = self.open_seq.wrapping_add(1);
        self.chapter_seq = self.chapter_seq.wrapping_add(1);
        while self.rx.try_recv().is_ok() {}

        let old = std::mem::take(&mut self.chrome);
        self.chrome.system_fonts = old.system_fonts;
        self.chrome.speech = old.speech;
        self.chrome.speech.rules.clear();
        self.chrome.speech.dictionary_error = None;
        self.chrome.speech.saving = false;
        self.chrome.speech.command = None;
        self.chrome.speech.active_voice_id = None;
        self.chrome.speech.playback = crate::tts::Playback::Idle;
        self.chrome.speech.cancel_sleep_timer();

        self.data = self.storage.load();
        self.stats.reset();
        self.persist_locked = false;
        self.recovery_error = None;
        self.i18n = I18n::load(self.data.preferences.language, self.system_lang);
        self.palette_apply_pending = false;
        self.font_apply_pending = false;
        self.refresh_palette();

        self.editor = None;
        self.nav.reset();
        self.view = ViewState::default();
        self.reader = ReaderView::new();
        self.position_override = None;
        self.pending_speech = None;
        self.speech_manual = false;
        self.retry_action = None;
        self.pending_anchor_notice = false;
        self.toc_pin = None;
        self.toc_pin_position = None;
        self.pending_toc_pin = None;
        self.position_due = None;
        self.prefs_due = None;
        self.library_error = None;
        self.dialog_in_flight = false;

        self.chrome.speech.dictionary_error = None;
        self.dictionary_job(None);
        self.load_reading_font();

        self.shelf = Shelf::default();
        self.entries.clear();
        self.refresh_shelf(Vec::new());
    }

    pub(super) fn finish_library(&mut self, result: Result<LibraryResult, ReaderError>) {
        self.library_busy = false;
        match result {
            Ok(LibraryResult::BackupSaved) => {
                self.show_notice(Notice::key(0, Severity::Info, "notice.backup_saved"));
            }
            Ok(LibraryResult::RestoreReady(staged)) => self.finish_restore(staged),
            Ok(LibraryResult::Refresh {
                entries,
                errors,
                languages,
            }) => {
                self.shelf.invalidate();
                self.entries = entries;
                if self.apply_book_languages(&languages)
                    && !self.persist_locked
                    && self.persist_checked().is_err()
                {
                    self.storage_notice_once();
                }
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
            Ok(LibraryResult::Saved(id, organization)) => {
                if organization.is_none_or(|org| self.organize_book(id, *org)) {
                    self.shelf.return_to_shelf(&self.ctx);
                } else {
                    self.library_error = Some(self.i18n.tr("error.organization_save"));
                }
                self.refresh_shelf(Vec::new());
            }
            Ok(LibraryResult::Deleted(id)) => {
                self.shelf.close_editor();
                self.shelf.invalidate();
                self.entries.retain(|e| e.id != id);
                let removed_collections = self
                    .data
                    .library
                    .remove(&id)
                    .map(|record| record.collections);
                let removed_record = removed_collections.is_some();
                if let Some(removed_collections) = removed_collections {
                    merge_collections(&mut self.data, &removed_collections);
                    self.data.sanitize();
                }
                let removed_bookmarks = self.data.bookmarks.remove(&id).is_some();
                let removed_position = self.data.positions.remove(&id).is_some();
                let removed_voice = self.data.book_voices.remove(&id).is_some();
                let removed_speech = self.data.speech_positions.remove(&id).is_some();
                let removed_profile = self.data.reading_profiles.remove(&id).is_some();
                if removed_record
                    || removed_position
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
        if self.persist_locked {
            self.show_recovery_error();
            return;
        }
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
        if self.persist_locked {
            self.editor = None;
            self.show_recovery_error();
            return;
        }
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
            &self.data,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::BookRecord;

    #[test]
    fn merge_collections_preserves_global_entries_and_removes_explicit_ones() {
        let mut data = AppData {
            collections: (0..60).map(|i| format!("c{i:02}")).collect(),
            ..AppData::default()
        };
        data.library.insert(
            "book".into(),
            BookRecord {
                collections: vec!["c00".into(), "Neu".into()],
                ..BookRecord::default()
            },
        );
        merge_collections(&mut data, &[]);
        assert_eq!(data.collections.len(), 61);
        assert_eq!(data.collections[0], "c00");
        assert_eq!(data.collections.last().map(String::as_str), Some("Neu"));
        data.sanitize();
        assert_eq!(data.collections.len(), 61);

        data.library
            .get_mut("book")
            .unwrap()
            .collections
            .retain(|name| name != "Neu");
        merge_collections(&mut data, &["Neu".into()]);
        assert!(!data.collections.iter().any(|name| name == "Neu"));
        assert_eq!(data.collections.len(), 60, "unrelated entries stay");
    }

    #[test]
    fn protected_recovery_path_uses_the_structured_param_only() {
        let protected = ReaderError::io("manual recovery may be required")
            .with_param("recovery_path", "C:\\data\\e-reader-previous-1");
        assert_eq!(
            protected_recovery_path(&protected),
            Some("C:\\data\\e-reader-previous-1")
        );
        let detail_only = ReaderError::io(
            "previous profile files remain in C:\\data\\e-reader-previous-1; manual recovery may be required",
        );
        assert_eq!(protected_recovery_path(&detail_only), None);
        assert_eq!(
            protected_recovery_path(&protected.with_param("recovery_path", "")),
            None
        );
    }
}
